//! The mesh pass: the frame and item uniforms, the draw list and its order, and the draws themselves.

use super::pipeline::{PassKind, PipeKey};
use super::WgpuRenderer;
use crate::frame_stats::{self, Stat};
use crate::math::{self, Mat4};
use crate::scene::{BlendMode, Cull, Frame, Layer};
use crate::RenderError;

pub(super) const ITEM_STRIDE: u64 = 256;
pub(super) const ITEM_SIZE: u64 = size_of::<ItemU>() as u64;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct FrameU {
    pub(super) view_proj: Mat4,
    pub(super) view: Mat4,
    pub(super) eye: [f32; 4],
    /// rgb the ambient, w the specular model's floor.
    pub(super) ambient: [f32; 4],
    /// Per light three rows: toward it (w 1), its color, its specular color (up to four).
    pub(super) lights: [[f32; 4]; 12],
    /// x: the exposure, y: the lamps in use, z: the lights present.
    pub(super) grade: [f32; 4],
    /// Per lamp two rows: (place, height), (color, fade).
    pub(super) lamps: [[f32; 4]; 2 * crate::MAX_LAMPS],
    /// The coat's maps: x the sky probe's face size (0: none), y the live cube's (0: none), z 1 / the
    /// parallax sphere's radius (0: none).
    pub(super) env: [f32; 4],
    /// The live cube's center (xyz); w the highlight limit's ceiling (env.w its shoulder).
    pub(super) probe: [f32; 4],
}

/// The frame light's lights as `FrameU::lights` rows.
pub(super) fn frame_lights(l: &crate::scene::Light) -> [[f32; 4]; 12] {
    let mut out = [[0.0; 4]; 12];
    for (k, d) in l.lights().take(4).enumerate() {
        out[3 * k] = [d.toward[0], d.toward[1], d.toward[2], 1.0];
        out[3 * k + 1] = [d.color[0], d.color[1], d.color[2], 0.0];
        out[3 * k + 2] = [d.specular[0], d.specular[1], d.specular[2], 0.0];
    }
    out
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct ItemU {
    pub(super) model: Mat4,
    pub(super) tint: [f32; 4],
    /// The light row: color, factor.
    pub(super) row: [f32; 4],
    /// x: the screen-door share.
    pub(super) door: [f32; 4],
    /// x: the coat's strength (0: none), y: the live cube's share.
    pub(super) coat: [f32; 4],
}

/// `after_backdrop` before the scene's first draw (the sky glow, over the backdrop).
#[derive(Default)]
pub(super) struct Hooks {
    pub(super) background: Option<(wgpu::RenderPipeline, wgpu::BindGroup)>,
    pub(super) after_backdrop: Option<(wgpu::RenderPipeline, wgpu::BindGroup)>,
    pub(super) lamps: crate::Lamps,
}

impl WgpuRenderer {
    /// The frame's bind group: its uniforms, the sky probe, the live cube and their sampler.
    pub(super) fn frame_group_of(
        d: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        buf: &wgpu::Buffer,
        sky: &wgpu::TextureView,
        cube: &wgpu::TextureView,
        sampler: &wgpu::Sampler,
    ) -> wgpu::BindGroup {
        d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("frame"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(sky),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(cube),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        })
    }

    pub(super) fn item_buffer(
        d: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        n: u64,
    ) -> (wgpu::Buffer, wgpu::BindGroup) {
        let buf = d.create_buffer(&wgpu::BufferDescriptor {
            label: Some("items"),
            size: n * ITEM_STRIDE,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("items"),
            layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &buf,
                    offset: 0,
                    size: wgpu::BufferSize::new(ITEM_SIZE),
                }),
            }],
        });
        (buf, group)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw(
        &mut self,
        color: &wgpu::TextureView,
        depth: &wgpu::TextureView,
        format: wgpu::TextureFormat,
        width: u32,
        height: u32,
        frame: &Frame<'_>,
        hooks: Option<&Hooks>,
    ) -> Result<(), RenderError> {
        let cam = &frame.camera;
        let view = cam.view();
        let vp = math::mat4_mul(&cam.projection(width as f32 / height.max(1) as f32), &view);
        let l = &frame.light;
        let mut fu = FrameU {
            view_proj: vp,
            view,
            eye: [cam.eye[0], cam.eye[1], cam.eye[2], 1.0],
            ambient: [l.ambient[0], l.ambient[1], l.ambient[2], l.floor],
            lights: frame_lights(l),
            grade: [frame.exposure, 0.0, l.lights().count() as f32, 0.0],
            lamps: [[0.0; 4]; 2 * crate::MAX_LAMPS],
            env: [0.0, 0.0, 0.0, crate::scene::LIMIT.shoulder],
            probe: [0.0, 0.0, 0.0, crate::scene::LIMIT.ceiling],
        };
        // the coat's maps: the sky probe, the live cube (when drawn)
        let env = frame.env.unwrap_or_default();
        let sky = match env.sky {
            Some(p) => Some((
                self.textures
                    .get(p.texture.0 as usize)
                    .cloned()
                    .ok_or_else(|| RenderError::Invalid(format!("sky probe: no texture {}", p.texture.0)))?,
                p.size,
            )),
            None => None,
        };
        let live = match (env.cube, env.cube.and_then(|c| self.cubes.get(usize::from(c.slot))?.as_ref())) {
            (Some(c), Some(st)) if st.size == c.size && st.drawn => Some((st.view.clone(), c)),
            _ => None,
        };
        if let Some((_, n)) = &sky {
            fu.env[0] = *n as f32;
        }
        if let Some((_, c)) = &live {
            fu.env[1] = c.size as f32;
            fu.env[2] = if c.parallax > 0.0 { 1.0 / c.parallax } else { 0.0 };
            fu.probe = [c.center[0], c.center[1], c.center[2], fu.probe[3]];
        }
        let env_group = (sky.is_some() || live.is_some()).then(|| {
            Self::frame_group_of(
                &self.gpu.device,
                &self.frame_layout,
                &self.frame_buf,
                sky.as_ref().map_or(&self.black, |s| &s.0),
                live.as_ref().map_or(&self.black, |l| &l.0),
                &self.env_sampler,
            )
        });
        if let Some(h) = hooks {
            let used = h.lamps.used();
            fu.grade[1] = used.len() as f32;
            for (k, l) in used.iter().enumerate() {
                fu.lamps[2 * k] = [l.at[0], l.at[1], l.at[2], l.height];
                fu.lamps[2 * k + 1] = [l.color[0], l.color[1], l.color[2], l.fade];
            }
        }

        // The draws: (layer, pass order key, item, mesh, range, material, part). The sky, then the backdrop, each
        // in item and range order; then the scene in its four steps ([`Step`]): opaque by draw layer (lower first)
        // and grouped by pipeline, blended far to near by the item's bounds center, a tie (one item) by draw layer.
        struct Draw {
            layer: Layer,
            step: Step,
            dist: f32,
            draw_layer: i8,
            item: u32,
            mesh: u32,
            first: u32,
            count: u32,
            mat: u32,
            part: u32,
        }
        let mut draws = Vec::new();
        for (k, it) in frame.items.iter().enumerate() {
            let m = self
                .meshes
                .get(it.mesh.0 as usize)
                .ok_or_else(|| RenderError::Invalid(format!("draw item {k}: no mesh {}", it.mesh.0)))?;
            let c = math::mat4_transform_point(&it.transform, m.center);
            let dv = math::sub(c, cam.eye);
            let dist = math::dot(dv, dv);
            if let Some(o) = it.material
                && o.0 as usize >= self.materials.len()
            {
                return Err(RenderError::Invalid(format!("draw item {k}: no material {}", o.0)));
            }
            if it.door == 0.0 {
                // hidden (a section out of view, a level out of reach): kept in the list, not drawn
                continue;
            }
            for &(first, count, own) in &m.ranges {
                let mat = it.material.unwrap_or(own);
                let mt = &self.materials[mat.0 as usize];
                for (p, part) in mt.parts.iter().enumerate() {
                    let blend = matches!(part.pass, PassKind::Blend(_));
                    draws.push(Draw {
                        layer: it.layer,
                        step: Step::of(it.ground, blend, mt.ground),
                        dist,
                        draw_layer: mt.layer,
                        item: k as u32,
                        mesh: it.mesh.0,
                        first,
                        count,
                        mat: mat.0,
                        part: p as u32,
                    });
                }
            }
        }
        // (a stable sort: the backdrop keeps the order the draws were listed in)
        draws.sort_by(|a, b| {
            draw_order(
                (a.layer, a.step, a.dist, a.draw_layer, a.mat, a.part),
                (b.layer, b.step, b.dist, b.draw_layer, b.mat, b.part),
            )
        });
        // one render pass per layer present: the depth is cleared before each, the color only before the first
        let mut spans: Vec<(usize, usize)> = Vec::new();
        for (k, d) in draws.iter().enumerate() {
            match spans.last_mut() {
                Some(sp) if draws[sp.0].layer == d.layer => sp.1 = k + 1,
                _ => spans.push((k, k + 1)),
            }
        }
        if spans.is_empty() {
            spans.push((0, 0));
        }
        // the sky glow goes first in the scene's span (after the backdrop): a span of its own when there is none
        let scene_span = match spans
            .iter()
            .position(|&(f, _)| draws.get(f).is_none_or(|d| d.layer == Layer::Scene))
        {
            Some(k) => k,
            None => {
                spans.push((draws.len(), draws.len()));
                spans.len() - 1
            }
        };

        let n = frame.items.len().max(1) as u64;
        if n > self.item_capacity {
            let cap = n.next_power_of_two();
            frame_stats::add(Stat::ItemBufferGrow, 1);
            frame_stats::add(Stat::ItemBufferBytes, cap * ITEM_STRIDE);
            let (b, g) = Self::item_buffer(&self.gpu.device, &self.item_layout, cap);
            self.item_buf = b;
            self.item_group = g;
            self.item_capacity = cap;
        }
        let mut items = vec![0u8; (frame.items.len() as u64 * ITEM_STRIDE) as usize];
        for (k, it) in frame.items.iter().enumerate() {
            let row = it.light_row.unwrap_or_default();
            let u = ItemU {
                model: it.transform,
                tint: it.tint,
                row: [row.color[0], row.color[1], row.color[2], row.factor],
                door: [it.door, it.lamp, if it.highlight { 1.0 } else { 0.0 }, 0.0],
                coat: [it.coat.max(0.0), it.coat_cube.clamp(0.0, 1.0), 0.0, 0.0],
            };
            let o = k * ITEM_STRIDE as usize;
            items[o..o + ITEM_SIZE as usize].copy_from_slice(bytemuck::bytes_of(&u));
        }

        // the pipelines first (they borrow self mutably)
        let mut keys = Vec::with_capacity(draws.len());
        for d in &draws {
            let mt = &self.materials[d.mat as usize];
            let part = &mt.parts[d.part as usize];
            // a mirroring item turns its faces' screen winding around: its front stays its front
            let mirrored = math::mat4_mirrors(&frame.items[d.item as usize].transform);
            keys.push(PipeKey {
                format,
                pass: part.pass,
                cull: match (mt.cull, mirrored) {
                    (Cull::BackCcw, true) => Cull::BackCw,
                    (Cull::BackCw, true) => Cull::BackCcw,
                    (c, _) => c,
                },
                depth_write: part.depth_write,
                layer: mt.layer,
            });
        }
        let scope = self.gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
        // Every material's pipelines for a picture's format (a look draw: the race), made at its first picture
        // and again after new materials (a course section or a mirrored item first seen mid-race made its own
        // before); plain offscreen draws (the shadow masks, the tools' views) only make what they draw
        if hooks.is_some() {
            self.warm_pipelines(format);
        }
        for k in &keys {
            self.pipeline(*k);
        }
        let t_pop = std::time::Instant::now();
        let popped = pollster::block_on(scope.pop());
        frame_stats::since(Stat::ScopeNs, t_pop);
        if let Some(e) = popped {
            return Err(RenderError::Gpu(format!("pipelines: {e}")));
        }
        frame_stats::add(Stat::MeshDraw, 1);
        frame_stats::add(Stat::ItemBytes, items.len() as u64);

        self.scoped("drawing", |s| {
            s.gpu.queue.write_buffer(&s.frame_buf, 0, bytemuck::bytes_of(&fu));
            if !items.is_empty() {
                s.gpu.queue.write_buffer(&s.item_buf, 0, &items);
            }
            let mut enc = s
                .gpu
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("frame") });
            for (n, &(from, to)) in spans.iter().enumerate() {
                let c = frame.clear;
                let mut p = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("meshes"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: color,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: if n == 0 {
                                // alpha 0: no light mark yet (only additive passes write it)
                                wgpu::LoadOp::Clear(wgpu::Color {
                                    r: c[0] as f64,
                                    g: c[1] as f64,
                                    b: c[2] as f64,
                                    a: if hooks.is_some() { 0.0 } else { c[3] as f64 },
                                })
                            } else {
                                wgpu::LoadOp::Load
                            },
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: depth,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(0.0),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                if let Some(h) = hooks {
                    if n == 0
                        && let Some((pl, g)) = &h.background
                    {
                        p.set_pipeline(pl);
                        p.set_bind_group(0, g, &[]);
                        p.draw(0..3, 0..1);
                    }
                    if n == scene_span
                        && let Some((pl, g)) = &h.after_backdrop
                    {
                        p.set_pipeline(pl);
                        p.set_bind_group(0, g, &[]);
                        p.draw(0..3, 0..1);
                    }
                }
                p.set_bind_group(0, env_group.as_ref().unwrap_or(&s.frame_group), &[]);
                let mut last_key = None;
                let mut last_mesh = u32::MAX;
                let mut last_mat = (u32::MAX, u32::MAX);
                let mut last_item = u32::MAX;
                for (d, key) in draws[from..to].iter().zip(&keys[from..to]) {
                    if last_key != Some(*key) {
                        if let Some(pl) = s.pipelines.get(key) {
                            p.set_pipeline(pl);
                        }
                        if let PassKind::Blend(m) = key.pass {
                            let k = match m {
                                BlendMode::Average => 0.5,
                                BlendMode::AddQuarter => 0.25,
                                _ => 1.0,
                            };
                            p.set_blend_constant(wgpu::Color { r: k, g: k, b: k, a: k });
                        }
                        last_key = Some(*key);
                    }
                    if last_item != d.item {
                        p.set_bind_group(1, &s.item_group, &[(d.item as u64 * ITEM_STRIDE) as u32]);
                        last_item = d.item;
                    }
                    if last_mat != (d.mat, d.part) {
                        p.set_bind_group(2, &s.materials[d.mat as usize].parts[d.part as usize].group, &[]);
                        last_mat = (d.mat, d.part);
                    }
                    if last_mesh != d.mesh {
                        let m = &s.meshes[d.mesh as usize];
                        p.set_vertex_buffer(0, m.vertices.slice(..));
                        p.set_index_buffer(m.indices.slice(..), wgpu::IndexFormat::Uint32);
                        last_mesh = d.mesh;
                    }
                    p.draw_indexed(d.first..d.first + d.count, 0, 0..1);
                }
            }
            let t_submit = std::time::Instant::now();
            s.gpu.queue.submit([enc.finish()]);
            frame_stats::since(Stat::SubmitNs, t_submit);
        })
    }
}

/// The scene's steps, in draw order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Step {
    /// The ground items' ([`crate::DrawItem::ground`]) opaque and clipped draws.
    GroundOpaque,
    /// Their ground decals ([`crate::MaterialDesc::ground`]): over the ground, under everything standing on it.
    GroundDecal,
    /// Every other opaque and clipped draw.
    Opaque,
    /// Every other blended draw.
    Blended,
}

impl Step {
    /// The step of a draw of an item (`ground`) with a part (`blend`) of a material (`decal`).
    pub(super) fn of(ground: bool, blend: bool, decal: bool) -> Step {
        match (ground, blend) {
            (true, false) => Step::GroundOpaque,
            (true, true) if decal => Step::GroundDecal,
            (_, false) => Step::Opaque,
            (_, true) => Step::Blended,
        }
    }

    pub(super) fn blended(self) -> bool {
        matches!(self, Step::GroundDecal | Step::Blended)
    }
}

/// A draw's sort key: (item layer, step, squared distance, draw layer, material, part).
pub(super) type DrawKey = (Layer, Step, f32, i8, u32, u32);

/// The frame's draw order (a stable sort keeps the listed order on ties): the sky, then the backdrop, each in its
/// listed order;
/// then the scene by [`Step`]: in an opaque step by draw layer (lower first: the passes), then by material and part
/// (grouped by pipeline); in a blended step far to near, one distance (one item) by draw layer.
pub(super) fn draw_order(a: DrawKey, b: DrawKey) -> std::cmp::Ordering {
    a.0.cmp(&b.0).then_with(|| {
        if a.0 != Layer::Scene {
            return std::cmp::Ordering::Equal;
        }
        a.1.cmp(&b.1).then_with(|| {
            if a.1.blended() {
                b.2.total_cmp(&a.2).then(a.3.cmp(&b.3))
            } else {
                (a.3, a.4, a.5).cmp(&(b.3, b.4, b.5))
            }
        })
    })
}
