//! The wgpu side of the tool UI meshes ([`crate::UiMesh`]): one vertex and one index buffer per call, meshes drawn
//! in order with their clip rectangle as the scissor.

use std::collections::HashMap;

use super::{OFFSCREEN_FORMAT, WgpuRenderer, blend_state};
use crate::RenderError;
use crate::scene::{BlendMode, TargetId, TextureId};
use crate::ui::{UiMesh, UiVertex};

/// The UI's GPU objects, made at the first UI drawn.
pub(super) struct UiGpu {
    shader: wgpu::ShaderModule,
    tex_layout: wgpu::BindGroupLayout,
    layout: wgpu::PipelineLayout,
    screen_buf: wgpu::Buffer,
    screen_group: wgpu::BindGroup,
    sampler: wgpu::Sampler,
    /// By target format and opaque or not.
    pipelines: HashMap<(wgpu::TextureFormat, bool), wgpu::RenderPipeline>,
    /// Texture bind groups by texture number (cleared with the resources).
    pub(super) groups: HashMap<u32, wgpu::BindGroup>,
    white: wgpu::BindGroup,
}

/// One mesh's draw: scissor, first index, index count, base vertex, texture, opaque.
type Draw = ([u32; 4], u32, u32, i32, Option<TextureId>, bool);

impl UiGpu {
    fn new(r: &WgpuRenderer) -> UiGpu {
        let d = &r.gpu.device;
        let shader = d.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ui.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("ui.wgsl").into()),
        });
        let screen_layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ui screen"),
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
            label: Some("ui texture"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let layout = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ui"),
            bind_group_layouts: &[Some(&screen_layout), Some(&tex_layout)],
            immediate_size: 0,
        });
        let screen_buf = d.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ui screen"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let screen_group = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ui screen"),
            layout: &screen_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: screen_buf.as_entire_binding(),
            }],
        });
        let sampler = d.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("ui"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });
        let white = Self::group(d, &tex_layout, &r.white, &sampler);
        UiGpu {
            shader,
            tex_layout,
            layout,
            screen_buf,
            screen_group,
            sampler,
            pipelines: HashMap::new(),
            groups: HashMap::new(),
            white,
        }
    }

    fn group(
        d: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        view: &wgpu::TextureView,
        sampler: &wgpu::Sampler,
    ) -> wgpu::BindGroup {
        d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ui texture"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        })
    }

    fn pipeline(&mut self, d: &wgpu::Device, format: wgpu::TextureFormat, opaque: bool) {
        let (shader, layout) = (&self.shader, &self.layout);
        self.pipelines.entry((format, opaque)).or_insert_with(|| {
            d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("ui"),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: size_of::<UiVertex>() as u64,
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
                    entry_point: Some(if opaque { "fs_opaque" } else { "fs_main" }),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(blend_state(BlendMode::Premultiplied)),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        });
    }
}

impl WgpuRenderer {
    pub(super) fn ui_draw(&mut self, target: TargetId, meshes: &[UiMesh]) -> Result<(), RenderError> {
        let t = self.target(target)?;
        let (view, w, h) = (t.color_view.clone(), t.width, t.height);
        self.ui_into(&view, OFFSCREEN_FORMAT, (w, h), meshes, None)
    }

    /// The UI meshes drawn into `view` (`format`, `w` x `h` pixels): over what it holds, or over `clear` first.
    pub(super) fn ui_into(
        &mut self,
        view: &wgpu::TextureView,
        format: wgpu::TextureFormat,
        (w, h): (u32, u32),
        meshes: &[UiMesh],
        clear: Option<[f32; 4]>,
    ) -> Result<(), RenderError> {
        for (k, m) in meshes.iter().enumerate() {
            m.check(k).map_err(RenderError::Invalid)?;
            if let Some(tx) = m.texture
                && tx.0 as usize >= self.textures.len()
            {
                return Err(RenderError::Invalid(format!("ui mesh {k}: no texture {}", tx.0)));
            }
        }
        if self.ui.is_none() {
            self.ui = Some(UiGpu::new(self));
        }
        // one buffer for every mesh's vertices and one for the indices
        let mut verts: Vec<UiVertex> = Vec::new();
        let mut idx: Vec<u32> = Vec::new();
        let mut draws: Vec<Draw> = Vec::new();
        for m in meshes {
            let Some(sc) = m.scissor(w, h) else { continue };
            if m.indices.is_empty() {
                continue;
            }
            draws.push((
                sc,
                idx.len() as u32,
                m.indices.len() as u32,
                verts.len() as i32,
                m.texture,
                m.opaque,
            ));
            verts.extend_from_slice(&m.vertices);
            idx.extend_from_slice(&m.indices);
        }
        let d = self.gpu.device.clone();
        let scope = d.push_error_scope(wgpu::ErrorFilter::Validation);
        {
            let views = &self.textures;
            let ui = self.ui.as_mut().ok_or_else(|| RenderError::Gpu("ui state".into()))?;
            for (_, _, _, _, tx, opaque) in &draws {
                ui.pipeline(&d, format, *opaque);
                if let Some(tx) = tx {
                    let (layout, sampler) = (&ui.tex_layout, &ui.sampler);
                    ui.groups
                        .entry(tx.0)
                        .or_insert_with(|| UiGpu::group(&d, layout, &views[tx.0 as usize], sampler));
                }
            }
        }
        if let Some(e) = pollster::block_on(scope.pop()) {
            return Err(RenderError::Gpu(format!("ui pipelines: {e}")));
        }
        self.scoped("drawing the ui", |r| {
            let Some(ui) = r.ui.as_ref() else { return };
            let d = &r.gpu.device;
            let vb = d.create_buffer(&wgpu::BufferDescriptor {
                label: Some("ui vertices"),
                // (one vertex at least: a window frame may clear and draw nothing)
                size: (verts.len().max(1) * size_of::<UiVertex>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let ib = d.create_buffer(&wgpu::BufferDescriptor {
                label: Some("ui indices"),
                size: (idx.len().max(1) * 4) as u64,
                usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            if !verts.is_empty() {
                r.gpu.queue.write_buffer(&vb, 0, bytemuck::cast_slice(&verts));
            }
            if !idx.is_empty() {
                r.gpu.queue.write_buffer(&ib, 0, bytemuck::cast_slice(&idx));
            }
            r.gpu
                .queue
                .write_buffer(&ui.screen_buf, 0, bytemuck::cast_slice(&[w as f32, h as f32, 0.0, 0.0]));
            let mut enc = d.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("ui") });
            {
                let mut p = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("ui"),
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
                p.set_bind_group(0, &ui.screen_group, &[]);
                p.set_vertex_buffer(0, vb.slice(..));
                p.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                for (sc, first, count, base, tx, opaque) in &draws {
                    if let Some(pl) = ui.pipelines.get(&(format, *opaque)) {
                        p.set_pipeline(pl);
                    }
                    let g = tx.and_then(|t| ui.groups.get(&t.0)).unwrap_or(&ui.white);
                    p.set_bind_group(1, g, &[]);
                    p.set_scissor_rect(sc[0], sc[1], sc[2], sc[3]);
                    p.draw_indexed(*first..first + count, *base, 0..1);
                }
            }
            r.gpu.queue.submit([enc.finish()]);
        })
    }

    /// Writes `image` into texture `id` at (`x`, `y`), its first level only.
    pub(super) fn texture_write(
        &mut self,
        id: TextureId,
        x: u32,
        y: u32,
        image: &crate::Image,
    ) -> Result<(), RenderError> {
        if image.width == 0 || image.height == 0 || image.rgba.len() != (image.width * image.height * 4) as usize {
            return Err(RenderError::Invalid(format!(
                "image {}x{} with {} bytes",
                image.width,
                image.height,
                image.rgba.len()
            )));
        }
        let view = self
            .textures
            .get(id.0 as usize)
            .ok_or_else(|| RenderError::Invalid(format!("no texture {}", id.0)))?;
        let tex = view.texture().clone();
        // a target's texture (drawn into; its COPY_DST is for the CRT's picture) is not written from images
        if !tex.usage().contains(wgpu::TextureUsages::COPY_DST)
            || tex.usage().contains(wgpu::TextureUsages::RENDER_ATTACHMENT)
        {
            return Err(RenderError::Invalid(format!(
                "texture {} cannot be written (a target's texture)",
                id.0
            )));
        }
        if x + image.width > tex.width() || y + image.height > tex.height() {
            return Err(RenderError::Invalid(format!(
                "image {}x{} at ({x}, {y}) past texture {} of {}x{}",
                image.width,
                image.height,
                id.0,
                tex.width(),
                tex.height()
            )));
        }
        crate::frame_stats::add(crate::frame_stats::Stat::TextureWrite, 1);
        crate::frame_stats::add(crate::frame_stats::Stat::TextureWriteBytes, image.rgba.len() as u64);
        self.scoped("texture write", |s| {
            s.gpu.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x, y, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                &image.rgba,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4 * image.width),
                    rows_per_image: Some(image.height),
                },
                wgpu::Extent3d {
                    width: image.width,
                    height: image.height,
                    depth_or_array_layers: 1,
                },
            )
        })?;
        self.uploaded(image.rgba.len());
        Ok(())
    }
}
