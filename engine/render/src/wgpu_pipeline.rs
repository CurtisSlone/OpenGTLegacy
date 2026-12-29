//! The mesh pipelines: one per target format, pass, winding, depth write and draw layer, made on demand and
//! ahead of a picture (the warm-up).

use super::{DEPTH_FORMAT, WgpuRenderer, post};
use crate::frame_stats::{self, Stat};
use crate::scene::{BlendMode, Cull, Vertex};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum PassKind {
    Opaque,
    Blend(BlendMode),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) struct PipeKey {
    pub(super) format: wgpu::TextureFormat,
    pub(super) pass: PassKind,
    pub(super) cull: Cull,
    pub(super) depth_write: bool,
    /// The draw layer ([`MaterialDesc::layer`]): its depth bias steps.
    pub(super) layer: i8,
}

impl WgpuRenderer {
    pub(super) fn pipeline(&mut self, key: PipeKey) -> &wgpu::RenderPipeline {
        let (d, shader, layout) = (&self.gpu.device, &self.shader, &self.pipeline_layout);
        let cache = self.gpu.pcache.as_ref().map(|p| &p.cache);
        self.pipelines.entry(key).or_insert_with(|| {
            let t0 = std::time::Instant::now();
            let blend = match key.pass {
                PassKind::Opaque => None,
                PassKind::Blend(m) => Some(blend_state(m)),
            };
            let (front_face, cull_mode) = match key.cull {
                Cull::None => (wgpu::FrontFace::Ccw, None),
                Cull::BackCcw => (wgpu::FrontFace::Ccw, Some(wgpu::Face::Back)),
                Cull::BackCw => (wgpu::FrontFace::Cw, Some(wgpu::Face::Back)),
            };
            let pipeline = d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("mesh"),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: size_of::<Vertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![
                            0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Unorm8x4
                        ],
                    })],
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    front_face,
                    cull_mode,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(key.depth_write),
                    depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                    stencil: Default::default(),
                    bias: layer_bias(key.layer),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    // color only, but for light: the target's alpha is the picture's light mark (what
                    // the bloom may take). Only the additive passes ([`adds_light`]) add to it; every other pass
                    // leaves the clear's 0 (texel alpha is a clip key or a blend weight there, never coverage)
                    targets: &[Some(wgpu::ColorTargetState {
                        format: key.format,
                        blend,
                        write_mask: match key.pass {
                            PassKind::Blend(m) if adds_light(m) && key.format == post::HDR => wgpu::ColorWrites::ALL,
                            _ => wgpu::ColorWrites::COLOR,
                        },
                    })],
                }),
                multiview_mask: None,
                cache,
            });
            frame_stats::add(Stat::PipelineNew, 1);
            frame_stats::since(Stat::PipelineNs, t0);
            pipeline
        })
    }

    /// The pipelines of every material made since the last call for `format` (both windings for a culled one:
    /// a mirrored item turns it), so a material first seen mid-race (a section out of view at the start, a car's
    /// shadow) does not compile its pipeline in that frame. A key already made is a lookup.
    pub(super) fn warm_pipelines(&mut self, format: wgpu::TextureFormat) {
        // (off: a measuring aid, pipelines made at first sight)
        if !self.warm {
            return;
        }
        let from = self.warmed.get(&format).copied().unwrap_or(0);
        if from >= self.materials.len() {
            return;
        }
        let mut keys = Vec::new();
        for mt in &self.materials[from..] {
            for part in &mt.parts {
                let culls: &[Cull] = match mt.cull {
                    Cull::None => &[Cull::None],
                    _ => &[Cull::BackCcw, Cull::BackCw],
                };
                for &cull in culls {
                    keys.push(PipeKey {
                        format,
                        pass: part.pass,
                        cull,
                        depth_write: part.depth_write,
                        layer: mt.layer,
                    });
                }
            }
        }
        self.warmed.insert(format, self.materials.len());
        for k in keys {
            if !self.pipelines.contains_key(&k) {
                frame_stats::add(Stat::PipelineWarm, 1);
                self.pipeline(k);
            }
        }
    }
}

/// A draw layer's depth bias ([`MaterialDesc::layer`]): reversed Z, toward the camera is positive.
pub(super) fn layer_bias(layer: i8) -> wgpu::DepthBiasState {
    wgpu::DepthBiasState {
        constant: crate::LAYER_BIAS_CONSTANT * i32::from(layer),
        slope_scale: crate::LAYER_BIAS_SLOPE * f32::from(layer),
        clamp: 0.0,
    }
}

pub(super) fn blend_state(m: BlendMode) -> wgpu::BlendState {
    use wgpu::{BlendFactor as F, BlendOperation as O};
    let c = |src, dst, op| wgpu::BlendComponent {
        src_factor: src,
        dst_factor: dst,
        operation: op,
    };
    let color = match m {
        BlendMode::Alpha => c(F::SrcAlpha, F::OneMinusSrcAlpha, O::Add),
        BlendMode::Average => c(F::Constant, F::OneMinusConstant, O::Add),
        BlendMode::Add => c(F::One, F::One, O::Add),
        BlendMode::Subtract => c(F::One, F::One, O::ReverseSubtract),
        BlendMode::AddQuarter => c(F::Constant, F::One, O::Add),
        BlendMode::Darken => c(F::One, F::One, O::Min),
        BlendMode::Premultiplied => c(F::One, F::OneMinusSrcAlpha, O::Add),
        BlendMode::AddAlpha => c(F::SrcAlpha, F::One, O::Add),
        BlendMode::Multiply => c(F::Dst, F::Zero, O::Add),
    };
    wgpu::BlendState {
        color,
        // an additive pass adds its alpha to the light mark; the others leave it (their write mask is
        // color only)
        // (written only into the look's picture: other targets keep their alpha, the write mask says)
        alpha: if adds_light(m) {
            c(F::One, F::One, O::Add)
        } else {
            c(F::Zero, F::One, O::Add)
        },
    }
}

/// Whether a blend mode adds light to the picture: the additive passes (lamp glows,
/// GT2's light sprites, sheen and reflection passes). Only what they draw marks the picture for the bloom; a lit or
/// pre-lit surface, however white, never glows.
pub(super) fn adds_light(m: BlendMode) -> bool {
    matches!(m, BlendMode::Add | BlendMode::AddQuarter | BlendMode::AddAlpha)
}
