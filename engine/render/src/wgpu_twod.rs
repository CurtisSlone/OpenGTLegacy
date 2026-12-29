//! The wgpu side of the 2D overlay ([`crate::Overlay`]): one vertex buffer per call, quads drawn in order, each
//! with its pipeline (opaque; or, semi-transparent, its solid texels and then its STP texels blended; or smooth / crisp:
//! a bilinear or exact read blended by alpha).

use std::collections::HashMap;

use super::{OFFSCREEN_FORMAT, WgpuRenderer, blend_state};
use crate::RenderError;
use crate::overlay::{Overlay, Quad2d};
use crate::scene::{BlendMode, TargetId};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Pass {
    /// Every texel but texel 0, opaque.
    All,
    /// A semi-transparent textured quad's non-STP texels, opaque.
    Solid,
    /// The STP texels (all of an untextured quad), blended.
    Stp(BlendMode),
    /// A smooth quad: bilinear read, blended by the texel's alpha.
    Smooth,
    /// A crisp quad: exact texel fetch, blended by the texel's alpha.
    Crisp,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct V2 {
    pos: [f32; 2],
    uv: [f32; 2],
    color: [u8; 4],
}

/// The overlay's GPU objects, made at the first overlay drawn.
pub(super) struct TwoD {
    shader: wgpu::ShaderModule,
    tex_layout: wgpu::BindGroupLayout,
    layout: wgpu::PipelineLayout,
    screen_buf: wgpu::Buffer,
    screen_group: wgpu::BindGroup,
    pipelines: HashMap<(wgpu::TextureFormat, Pass), wgpu::RenderPipeline>,
    /// Texture bind groups by texture number (cleared with the resources).
    pub(super) groups: HashMap<u32, wgpu::BindGroup>,
    white: wgpu::BindGroup,
}

impl TwoD {
    fn new(r: &WgpuRenderer) -> TwoD {
        let d = &r.gpu.device;
        let shader = d.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("twod.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("twod.wgsl").into()),
        });
        let screen_layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("twod screen"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(16),
                },
                count: None,
            }],
        });
        let tex_layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("twod texture"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let layout = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("twod"),
            bind_group_layouts: &[Some(&screen_layout), Some(&tex_layout)],
            immediate_size: 0,
        });
        let screen_buf = d.create_buffer(&wgpu::BufferDescriptor {
            label: Some("twod screen"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let screen_group = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("twod screen"),
            layout: &screen_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: screen_buf.as_entire_binding(),
            }],
        });
        let white = Self::group(d, &tex_layout, &r.white);
        TwoD {
            shader,
            tex_layout,
            layout,
            screen_buf,
            screen_group,
            pipelines: HashMap::new(),
            groups: HashMap::new(),
            white,
        }
    }

    fn group(d: &wgpu::Device, layout: &wgpu::BindGroupLayout, view: &wgpu::TextureView) -> wgpu::BindGroup {
        d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("twod texture"),
            layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(view),
            }],
        })
    }

    fn pipeline(&mut self, d: &wgpu::Device, format: wgpu::TextureFormat, pass: Pass) {
        let (shader, layout) = (&self.shader, &self.layout);
        self.pipelines.entry((format, pass)).or_insert_with(|| {
            let (entry, blend) = match pass {
                Pass::All => ("fs_all", None),
                Pass::Solid => ("fs_solid", None),
                Pass::Stp(m) => ("fs_stp", Some(blend_state(m))),
                Pass::Smooth => ("fs_smooth", Some(blend_state(BlendMode::Alpha))),
                Pass::Crisp => ("fs_crisp", Some(blend_state(BlendMode::Premultiplied))),
            };
            d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("twod"),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: size_of::<V2>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Unorm8x4],
                    })],
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        });
    }
}

/// The draws of one quad, in order.
fn passes(q: &Quad2d) -> &'static [Pass] {
    match (q.semi, q.texture.is_some()) {
        (None, _) => &[Pass::All],
        (Some(BlendMode::Alpha), true) => &[Pass::Smooth],
        (Some(BlendMode::Premultiplied), true) => &[Pass::Crisp],
        (Some(_), true) => &[Pass::Solid, Pass::Stp(BlendMode::Alpha)],
        (Some(_), false) => &[Pass::Stp(BlendMode::Alpha)],
    }
}

impl WgpuRenderer {
    pub(super) fn overlay_draw(&mut self, target: TargetId, ov: &Overlay<'_>) -> Result<(), RenderError> {
        let t = self.target(target)?;
        let (view, w, h) = (t.color_view.clone(), t.width, t.height);
        if ov.quads.is_empty() {
            return Ok(());
        }
        self.overlay_into(&view, OFFSCREEN_FORMAT, (w, h), ov, None)
    }

    /// The overlay drawn into `view` (`format`, `w` x `h` pixels): over what it holds, or over `clear` first.
    pub(super) fn overlay_into(
        &mut self,
        view: &wgpu::TextureView,
        format: wgpu::TextureFormat,
        (w, h): (u32, u32),
        ov: &Overlay<'_>,
        clear: Option<[f32; 4]>,
    ) -> Result<(), RenderError> {
        if self.twod.is_none() {
            self.twod = Some(TwoD::new(self));
        }
        // the quads' vertices (pixels) and each quad's draws
        let s = ov.scale.max(1) as f32;
        let (ox, oy) = (ov.origin[0] as f32, ov.origin[1] as f32);
        let mut verts = Vec::with_capacity(ov.quads.len() * 6);
        let mut draws: Vec<(Pass, Option<u32>)> = Vec::new();
        let mut counts = Vec::new();
        for (k, q) in ov.quads.iter().enumerate() {
            if let Some(tx) = q.texture
                && tx.0 as usize >= self.textures.len()
            {
                return Err(RenderError::Invalid(format!("overlay quad {k}: no texture {}", tx.0)));
            }
            let flag = if q.texture.is_some() { 255 } else { 0 };
            for i in [0usize, 1, 2, 1, 3, 2] {
                let c = q.colors[i];
                verts.push(V2 {
                    pos: [ox + q.pts[i][0] * s, oy + q.pts[i][1] * s],
                    uv: q.uvs[i],
                    color: [c[0], c[1], c[2], flag],
                });
            }
            let ps = passes(q);
            counts.push(ps.len());
            for p in ps {
                let p = match (p, q.semi) {
                    (Pass::Stp(_), Some(m)) => Pass::Stp(m),
                    (p, _) => *p,
                };
                draws.push((p, q.texture.map(|t| t.0)));
            }
        }
        // pipelines and texture groups first
        let d = self.gpu.device.clone();
        let scope = d.push_error_scope(wgpu::ErrorFilter::Validation);
        {
            let views = &self.textures;
            let two = self
                .twod
                .as_mut()
                .ok_or_else(|| RenderError::Gpu("overlay state".into()))?;
            for (p, tx) in &draws {
                two.pipeline(&d, format, *p);
                if let Some(tx) = tx {
                    let layout = &two.tex_layout;
                    two.groups
                        .entry(*tx)
                        .or_insert_with(|| TwoD::group(&d, layout, &views[*tx as usize]));
                }
            }
        }
        if let Some(e) = pollster::block_on(scope.pop()) {
            return Err(RenderError::Gpu(format!("overlay pipelines: {e}")));
        }
        self.scoped("drawing the overlay", |r| {
            let Some(two) = r.twod.as_ref() else { return };
            let d = &r.gpu.device;
            let vb = d.create_buffer(&wgpu::BufferDescriptor {
                label: Some("twod vertices"),
                // (one vertex at least: a window frame may clear and draw nothing)
                size: (verts.len().max(1) * size_of::<V2>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            r.gpu.queue.write_buffer(&vb, 0, bytemuck::cast_slice(&verts));
            r.gpu.queue.write_buffer(
                &two.screen_buf,
                0,
                bytemuck::cast_slice(&[w as f32, h as f32, 0.0, 0.0]),
            );
            let mut enc = d.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("overlay") });
            {
                let mut p = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("overlay"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: match clear {
                                Some([r, g, b, a]) => wgpu::LoadOp::Clear(wgpu::Color {
                                    r: f64::from(r),
                                    g: f64::from(g),
                                    b: f64::from(b),
                                    a: f64::from(a),
                                }),
                                None => wgpu::LoadOp::Load,
                            },
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                p.set_bind_group(0, &two.screen_group, &[]);
                p.set_vertex_buffer(0, vb.slice(..));
                let mut k = 0;
                for (qi, n) in counts.iter().enumerate() {
                    let first = (qi * 6) as u32;
                    for (pass, tx) in &draws[k..k + n] {
                        if let Some(pl) = two.pipelines.get(&(format, *pass)) {
                            p.set_pipeline(pl);
                        }
                        if let Pass::Stp(m) = pass {
                            let c = match m {
                                BlendMode::Average => 0.5,
                                BlendMode::AddQuarter => 0.25,
                                _ => 1.0,
                            };
                            p.set_blend_constant(wgpu::Color { r: c, g: c, b: c, a: c });
                        }
                        let g = tx.and_then(|t| two.groups.get(&t)).unwrap_or(&two.white);
                        p.set_bind_group(1, g, &[]);
                        p.draw(first..first + 6, 0..1);
                    }
                    k += n;
                }
            }
            r.gpu.queue.submit([enc.finish()]);
        })
    }
}
