//! The picture's passes around the mesh draw ([`crate::PictureLook`]; shaders in `post.wgsl`): per target an
//! internal float picture at the look's scale with its own depth, the bloom levels, the flare's state, the 8-bit
//! picture and the CRT tube (`wgpu_crt.rs`) whose phosphor carries across that target's pictures.

use std::collections::HashMap;

use super::crt::{CrtInput, CrtPass, stride_for, tube_size};
use crate::look::PictureLook;
use crate::math::{self, Mat4};
use crate::scene::Camera;

pub(super) const HDR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const LDR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/// `U` of post.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct PostU {
    ray: Mat4,
    view_proj: Mat4,
    above: [f32; 4],
    below: [f32; 4],
    sky_dir: [f32; 4],
    sky_color: [f32; 4],
    sky_more: [f32; 4],
    bloom: [f32; 4],
    misc: [f32; 4],
    flare_dir: [f32; 4],
    flare_color: [f32; 4],
    out_size: [f32; 4],
}

impl PostU {
    /// The uniforms of a picture `w` x `h` (internal) seen by `cam`.
    pub(super) fn new(cam: &Camera, w: u32, h: u32, look: &PictureLook, out: (u32, u32)) -> PostU {
        let aspect = w as f32 / h.max(1) as f32;
        let p = cam.projection(aspect);
        let v = cam.view();
        // the view ray of NDC (x, y): view direction (x / d, y / d, -1) = ((x + m20) / m00, (y + m21) / m11, -1),
        // turned into the world by the view's rotation transposed (world[r] = sum_c view[r][c] vd[c])
        let rinv = |vd: [f32; 3]| -> [f32; 4] {
            let mut o = [0.0; 4];
            for (r, x) in o.iter_mut().take(3).enumerate() {
                *x = (0..3).map(|c| v[r][c] * vd[c]).sum();
            }
            o
        };
        let ray = [
            rinv([1.0 / p[0][0], 0.0, 0.0]),
            rinv([0.0, 1.0 / p[1][1], 0.0]),
            rinv([p[2][0] / p[0][0], p[2][1] / p[1][1], -1.0]),
            [0.0; 4],
        ];
        let v3 = |a: [f32; 3], w: f32| [a[0], a[1], a[2], w];
        let mut u = PostU {
            ray,
            view_proj: math::mat4_mul(&p, &v),
            misc: [0.0, 0.0, if look.dither { 1.0 } else { 0.0 }, aspect],
            out_size: [out.0 as f32, out.1 as f32, 0.0, 0.0],
            ..PostU::default()
        };
        if let Some(hz) = look.horizon {
            u.above = v3(hz.above, 1.0);
            u.below = v3(hz.below, 1.0);
        }
        if let Some(s) = look.sky {
            u.sky_dir = v3(math::normalize(s.toward), s.halo);
            u.sky_color = v3(s.color, s.glow);
            u.sky_more = [s.horizon, if look.dither { 1.0 } else { 0.0 }, 0.0, 0.0];
        }
        if let Some(b) = look.bloom {
            u.bloom = [b.threshold, b.knee, b.near, b.far];
            u.misc[0] = b.sky;
            u.misc[1] = 1.0;
        }
        if let Some(f) = look.flare {
            u.flare_dir = v3(math::normalize(f.toward), f.strength);
            u.flare_color = v3(f.color, 0.0);
        }
        u
    }
}

/// The pipelines and fixed objects (made at the first picture with a look).
pub(super) struct Post {
    layout: wgpu::BindGroupLayout,
    pub horizon: wgpu::RenderPipeline,
    pub sky: wgpu::RenderPipeline,
    bright: wgpu::RenderPipeline,
    down: wgpu::RenderPipeline,
    blur_h: wgpu::RenderPipeline,
    blur_v: wgpu::RenderPipeline,
    mix: wgpu::RenderPipeline,
    state: wgpu::RenderPipeline,
    compose: wgpu::RenderPipeline,
    resolve: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    pub ubuf: wgpu::Buffer,
    /// A 1 x 1 depth texture for the passes that run inside the mesh pass (the picture's own depth is attached).
    no_depth: wgpu::TextureView,
    /// A 1 x 1 float texture for unused inputs.
    blank: wgpu::TextureView,
}

fn texture(
    d: &wgpu::Device,
    label: &str,
    w: u32,
    h: u32,
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    d.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: w.max(1),
            height: h.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    })
}

const RT: wgpu::TextureUsages = wgpu::TextureUsages::RENDER_ATTACHMENT.union(wgpu::TextureUsages::TEXTURE_BINDING);

impl Post {
    pub(super) fn new(d: &wgpu::Device) -> Post {
        let tex = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("post"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(size_of::<PostU>() as u64),
                    },
                    count: None,
                },
                tex(1),
                tex(2),
                tex(3),
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        // the depth as an unfilterable float (read with textureLoad on every backend, GL too)
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let pl = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("post"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let module = d.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("post.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("post.wgsl").into()),
        });
        let mk = |entry: &str, format, blend: Option<wgpu::BlendState>, depth: bool| {
            d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry),
                layout: Some(&pl),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_full"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: depth.then_some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::Always),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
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
        };
        use wgpu::{BlendComponent as C, BlendFactor as F, BlendOperation as O};
        let screen = wgpu::BlendState {
            color: C {
                src_factor: F::One,
                dst_factor: F::OneMinusSrc,
                operation: O::Add,
            },
            alpha: C {
                src_factor: F::Zero,
                dst_factor: F::One,
                operation: O::Add,
            },
        };
        let ease = wgpu::BlendState {
            color: C {
                src_factor: F::Constant,
                dst_factor: F::OneMinusConstant,
                operation: O::Add,
            },
            alpha: C {
                src_factor: F::Constant,
                dst_factor: F::OneMinusConstant,
                operation: O::Add,
            },
        };
        let ubuf = d.create_buffer(&wgpu::BufferDescriptor {
            label: Some("post"),
            size: size_of::<PostU>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let no_depth = texture(d, "post no depth", 1, 1, DEPTH, RT).create_view(&Default::default());
        let blank = texture(d, "post blank", 1, 1, HDR, RT).create_view(&Default::default());
        Post {
            horizon: mk("fs_horizon", HDR, None, true),
            sky: mk("fs_sky", HDR, Some(screen), true),
            bright: mk("fs_bright", HDR, None, false),
            down: mk("fs_down", HDR, None, false),
            blur_h: mk("fs_blur_h", HDR, None, false),
            blur_v: mk("fs_blur_v", HDR, None, false),
            mix: mk("fs_bloom_mix", HDR, None, false),
            state: mk("fs_state", HDR, Some(ease), false),
            compose: mk("fs_compose", LDR, None, false),
            resolve: mk("fs_resolve", LDR, None, false),
            sampler: d.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("post"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            ubuf,
            no_depth,
            blank,
            layout,
        }
    }

    /// A bind group over `a`, `b`, `c` (None: blank) and `depth` (None: the 1 x 1 stand-in).
    pub(super) fn group(
        &self,
        d: &wgpu::Device,
        a: Option<&wgpu::TextureView>,
        b: Option<&wgpu::TextureView>,
        c: Option<&wgpu::TextureView>,
        depth: Option<&wgpu::TextureView>,
    ) -> wgpu::BindGroup {
        fn t<'a>(v: Option<&'a wgpu::TextureView>, blank: &'a wgpu::TextureView) -> wgpu::BindingResource<'a> {
            wgpu::BindingResource::TextureView(v.unwrap_or(blank))
        }
        d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("post"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.ubuf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: t(a, &self.blank),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: t(b, &self.blank),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: t(c, &self.blank),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(depth.unwrap_or(&self.no_depth)),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        })
    }
}

/// One target's picture resources (made again when the target's or the look's size changes).
pub(super) struct LookRes {
    /// (internal width, height, output width, height).
    pub key: (u32, u32, u32, u32),
    pub hdr: wgpu::TextureView,
    pub depth: wgpu::TextureView,
    b4: [wgpu::TextureView; 3],
    b8: [wgpu::TextureView; 2],
    state: wgpu::TextureView,
    ldr: wgpu::Texture,
    ldr_view: wgpu::TextureView,
    crt_in: wgpu::Buffer,
    crt: CrtPass,
}

impl LookRes {
    pub(super) fn new(d: &wgpu::Device, q: &wgpu::Queue, key: (u32, u32, u32, u32)) -> LookRes {
        let (iw, ih) = (key.0, key.1);
        let view = |t: wgpu::Texture| t.create_view(&Default::default());
        let state = texture(d, "flare state", 1, 1, HDR, RT);
        // the flare starts unseen
        let mut enc = d.create_command_encoder(&Default::default());
        let sv = state.create_view(&Default::default());
        drop(enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("flare state clear"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &sv,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        }));
        q.submit([enc.finish()]);
        let ldr = texture(d, "picture 8-bit", iw, ih, LDR, RT | wgpu::TextureUsages::COPY_SRC);
        let ldr_view = ldr.create_view(&Default::default());
        let depth = texture(d, "picture depth", iw, ih, DEPTH, RT).create_view(&wgpu::TextureViewDescriptor {
            aspect: wgpu::TextureAspect::DepthOnly,
            ..Default::default()
        });
        // the bloom levels at 1/4 and 1/8 of the output's size, whatever the internal scale
        let (ow, oh) = (key.2.max(1), key.3.max(1));
        let (w4, h4) = ((ow / 4).max(1), (oh / 4).max(1));
        let (w8, h8) = ((ow / 8).max(1), (oh / 8).max(1));
        LookRes {
            key,
            hdr: view(texture(d, "picture", iw, ih, HDR, RT)),
            depth,
            b4: std::array::from_fn(|_| view(texture(d, "bloom 1/4", w4, h4, HDR, RT))),
            b8: std::array::from_fn(|_| view(texture(d, "bloom 1/8", w8, h8, HDR, RT))),
            state: sv,
            ldr,
            ldr_view,
            crt_in: d.create_buffer(&wgpu::BufferDescriptor {
                label: Some("crt input"),
                size: stride_for(iw) as u64 * ih as u64 * 4,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            crt: CrtPass::new(),
        }
    }
}

/// One fullscreen pass of `pipe` into `view` (cleared first when `clear`).
fn pass(
    enc: &mut wgpu::CommandEncoder,
    view: &wgpu::TextureView,
    pipe: &wgpu::RenderPipeline,
    group: &wgpu::BindGroup,
    blend_constant: Option<f64>,
) {
    let mut p = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("post"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Load,
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    p.set_pipeline(pipe);
    p.set_bind_group(0, group, &[]);
    if let Some(k) = blend_constant {
        p.set_blend_constant(wgpu::Color { r: k, g: k, b: k, a: k });
    }
    p.draw(0..3, 0..1);
}

/// The internal picture's size for an output of `w` x `h` at `scale`: `scale` x 240 lines, the output's aspect.
pub(super) fn internal_size(w: u32, h: u32, lines: u32, scale: u32, max: u32) -> (u32, u32) {
    let ih = (lines.max(1) * scale.max(1)).min(max);
    let iw = ((ih as f64 * w as f64 / h.max(1) as f64).round() as u32).clamp(1, max);
    (iw, ih)
}

/// After the mesh draw into `res.hdr`: bloom, flare, compose into 8 bits, then the CRT (or a box average) into the
/// target's `color` (`w` x `h`). `crt`: the device runs the CRT's compute passes.
#[allow(clippy::too_many_arguments)]
pub(super) fn finish(
    d: &wgpu::Device,
    q: &wgpu::Queue,
    post: &Post,
    res: &mut LookRes,
    look: &PictureLook,
    color: &wgpu::Texture,
    color_view: &wgpu::TextureView,
    crt: bool,
) -> Result<(), crate::RenderError> {
    let (iw, ih, w, h) = res.key;
    let mut enc = d.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("post") });
    if look.bloom.is_some() {
        let g = post.group(d, Some(&res.hdr), None, None, Some(&res.depth));
        pass(&mut enc, &res.b4[0], &post.bright, &g, None);
        let g = post.group(d, Some(&res.b4[0]), None, None, None);
        pass(&mut enc, &res.b8[0], &post.down, &g, None);
        for (lv, a, b) in [(0, 0, 1), (1, 0, 1)] {
            let (src, tmp) = if lv == 0 {
                (&res.b4[a], &res.b4[b])
            } else {
                (&res.b8[a], &res.b8[b])
            };
            let g = post.group(d, Some(src), None, None, None);
            pass(&mut enc, tmp, &post.blur_h, &g, None);
            let g = post.group(d, Some(tmp), None, None, None);
            pass(&mut enc, src, &post.blur_v, &g, None);
        }
        let g = post.group(d, Some(&res.b4[0]), Some(&res.b8[0]), None, None);
        pass(&mut enc, &res.b4[2], &post.mix, &g, None);
    }
    if look.flare.is_some() {
        let g = post.group(d, None, None, None, Some(&res.depth));
        pass(&mut enc, &res.state, &post.state, &g, Some(0.25));
    }
    let g = post.group(d, Some(&res.hdr), Some(&res.b4[2]), Some(&res.state), None);
    pass(&mut enc, &res.ldr_view, &post.compose, &g, None);
    if crt {
        let stride = stride_for(iw);
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &res.ldr,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &res.crt_in,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride * 4),
                    rows_per_image: Some(ih),
                },
            },
            wgpu::Extent3d {
                width: iw,
                height: ih,
                depth_or_array_layers: 1,
            },
        );
        let (tw, th) = tube_size(w, h);
        let inp = CrtInput::picture(&res.crt_in, iw, ih, stride, (ih / look.lines.max(1)).max(1));
        let (out, ostride) = res.crt.encode(d, q, &mut enc, inp, tw, th)?;
        // the tube's picture is rounded up to whole cells: the output takes its top-left w x h
        enc.copy_buffer_to_texture(
            wgpu::TexelCopyBufferInfo {
                buffer: out,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(ostride * 4),
                    rows_per_image: Some(th),
                },
            },
            wgpu::TexelCopyTextureInfo {
                texture: color,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
    } else {
        let g = post.group(d, Some(&res.ldr_view), None, None, None);
        pass(&mut enc, color_view, &post.resolve, &g, None);
    }
    q.submit([enc.finish()]);
    Ok(())
}

/// The looks' resources by target.
pub(super) type Looks = HashMap<u32, LookRes>;
