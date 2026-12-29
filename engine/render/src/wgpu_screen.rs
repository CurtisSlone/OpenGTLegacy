//! The screen CRT: one tube for the whole composed screen. A window frame (a 3D picture with its 2D drawing, a
//! 2D page, a tool screen) is drawn into the screen texture first, at the window's size; the tube (`wgpu_crt.rs`)
//! then scans it as `lines` beam lines and its picture is copied into the window's image. Offscreen,
//! [`ScreenCrt::encode`] runs the tube over a target in place (a headless run's shots).
//!
//! The tube runs once per displayed frame over everything the screen shows, its phosphor kept across frames while
//! the size stays.

use std::collections::HashMap;

use super::OFFSCREEN_FORMAT;
use super::crt::{CrtInput, CrtPass, stride_for, tube_size};
use crate::RenderError;

/// Fields scanned over the first picture of a fresh tube, so its phosphor holds its tail from the first frame.
const WARM_FIELDS: u32 = 3;

/// The composed screen: the window's size, the offscreen format.
pub(super) struct Screen {
    pub w: u32,
    pub h: u32,
    pub color: wgpu::Texture,
    pub view: wgpu::TextureView,
}

/// The copy into the window's image, per surface format.
struct Copy {
    layout: wgpu::BindGroupLayout,
    pl: wgpu::PipelineLayout,
    module: wgpu::ShaderModule,
    pipes: HashMap<wgpu::TextureFormat, wgpu::RenderPipeline>,
}

/// The screen's tube and its objects.
pub(super) struct ScreenCrt {
    /// The beam lines the next frames are scanned as (240 in a race, 480 on the other screens).
    pub lines: u32,
    screen: Option<Screen>,
    /// The tube's input: (width, height, an RGBA8 buffer at `stride_for(width)` words a row).
    input: Option<(u32, u32, wgpu::Buffer)>,
    tube: CrtPass,
    copy: Option<Copy>,
}

impl ScreenCrt {
    pub fn new(lines: u32) -> ScreenCrt {
        ScreenCrt {
            lines,
            screen: None,
            input: None,
            tube: CrtPass::screen(),
            copy: None,
        }
    }

    /// The screen texture for a window of `w` x `h` (made again when the size changed).
    pub fn screen(&mut self, d: &wgpu::Device, w: u32, h: u32) -> Result<&Screen, RenderError> {
        let (w, h) = (w.max(1), h.max(1));
        if !self.screen.as_ref().is_some_and(|s| s.w == w && s.h == h) {
            let color = d.create_texture(&wgpu::TextureDescriptor {
                label: Some("screen"),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: OFFSCREEN_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::COPY_SRC
                    | wgpu::TextureUsages::COPY_DST
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let view = color.create_view(&Default::default());
            self.screen = Some(Screen { w, h, color, view });
        }
        self.screen
            .as_ref()
            .ok_or_else(|| RenderError::Gpu("screen texture missing".into()))
    }

    /// Encodes the tube over `color` (`w` x `h`, RGBA8 with `COPY_SRC` and `COPY_DST`) in place: the picture into
    /// the tube's input, one field (three on a fresh tube), the tube's picture back into `color`.
    #[allow(clippy::too_many_arguments)]
    pub fn encode(
        &mut self,
        d: &wgpu::Device,
        q: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        color: &wgpu::Texture,
        w: u32,
        h: u32,
    ) -> Result<(), RenderError> {
        let stride = stride_for(w);
        if !self.input.as_ref().is_some_and(|i| i.0 == w && i.1 == h) {
            let b = d.create_buffer(&wgpu::BufferDescriptor {
                label: Some("screen crt input"),
                size: stride as u64 * h as u64 * 4,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.input = Some((w, h, b));
        }
        let Some((_, _, input)) = self.input.as_ref() else {
            return Err(RenderError::Gpu("screen crt input missing".into()));
        };
        let extent = wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        };
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: color,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: input,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride * 4),
                    rows_per_image: Some(h),
                },
            },
            extent,
        );
        let (tw, th) = tube_size(w, h);
        let fields = if self.tube.fields == 0 { WARM_FIELDS } else { 1 };
        let inp = CrtInput::screen(input, w, h, stride, self.lines);
        for _ in 1..fields {
            self.tube.encode(d, q, enc, inp, tw, th)?;
        }
        let (out, ostride) = self.tube.encode(d, q, enc, inp, tw, th)?;
        // the tube's picture is rounded up to whole cells: the screen takes its top-left w x h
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
            extent,
        );
        Ok(())
    }

    /// Encodes the screen texture's copy into the window's image `out` (of `format`, the screen's size).
    pub fn copy_out(
        &mut self,
        d: &wgpu::Device,
        enc: &mut wgpu::CommandEncoder,
        out: &wgpu::TextureView,
        format: wgpu::TextureFormat,
    ) -> Result<(), RenderError> {
        let Some(screen) = self.screen.as_ref() else {
            return Err(RenderError::Gpu("screen texture missing".into()));
        };
        let c = self.copy.get_or_insert_with(|| {
            let layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("screen copy"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                }],
            });
            let pl = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("screen copy"),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            });
            let module = d.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("screen.wgsl"),
                source: wgpu::ShaderSource::Wgsl(include_str!("screen.wgsl").into()),
            });
            Copy {
                layout,
                pl,
                module,
                pipes: HashMap::new(),
            }
        });
        let pipe = c.pipes.entry(format).or_insert_with(|| {
            d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("screen copy"),
                layout: Some(&c.pl),
                vertex: wgpu::VertexState {
                    module: &c.module,
                    entry_point: Some("vs_full"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &c.module,
                    entry_point: Some(if format.is_srgb() { "fs_copy_srgb" } else { "fs_copy" }),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        });
        let group = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("screen copy"),
            layout: &c.layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&screen.view),
            }],
        });
        let mut p = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("screen copy"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: out,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        p.set_pipeline(pipe);
        p.set_bind_group(0, &group, &[]);
        p.draw(0..3, 0..1);
        Ok(())
    }
}
