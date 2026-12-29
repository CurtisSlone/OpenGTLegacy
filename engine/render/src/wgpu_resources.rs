//! The resources: textures, samplers, materials, meshes and targets on the device, the upload guard and the
//! read back of a target.

use super::device::Gpu;
use super::pipeline::PassKind;
use super::{DEPTH_FORMAT, OFFSCREEN_FORMAT, WgpuRenderer, mips};
use crate::frame_stats::{self, Stat};
use crate::load_stats;
use crate::mipchain::{mip_chain, mip_count};
use crate::scene::{
    AlphaMode, Cull, Filter, Image, MaterialDesc, MaterialId, MeshData, MeshId, TargetId, TextureId, UvSource,
    VertexColorMode, Wrap,
};
use crate::RenderError;

pub(super) struct Part {
    pub(super) pass: PassKind,
    pub(super) depth_write: bool,
    pub(super) group: wgpu::BindGroup,
}

pub(super) struct Mat {
    pub(super) cull: Cull,
    /// The draw layer ([`MaterialDesc::layer`], clamped).
    pub(super) layer: i8,
    /// A ground decal ([`MaterialDesc::ground`]).
    pub(super) ground: bool,
    pub(super) parts: Vec<Part>,
}

pub(super) struct GpuMesh {
    pub(super) vertices: wgpu::Buffer,
    pub(super) indices: wgpu::Buffer,
    pub(super) ranges: Vec<(u32, u32, MaterialId)>,
    /// Bounds center (local), for sorting blended draws.
    pub(super) center: [f32; 3],
    /// Half the bounds' diagonal (local): the live cube's face culling.
    pub(super) radius: f32,
}

pub(super) struct Target {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) color: wgpu::Texture,
    pub(super) color_view: wgpu::TextureView,
    pub(super) depth_view: wgpu::TextureView,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct MaterialU {
    pub(super) base: [f32; 4],
    pub(super) params: [f32; 4],
    /// x: sphere-map coordinates, y: light rows apply, z: own lit terms.
    pub(super) flags: [f32; 4],
    pub(super) ambient: [f32; 4],
    pub(super) diffuse: [f32; 4],
    pub(super) emission: [f32; 4],
    /// rgb the specular term, w the exponent.
    pub(super) specular: [f32; 4],
    /// The reflection model: x f0, y 1 with the knee, z the paint's vertex color rule.
    pub(super) weight: [f32; 4],
    /// The knee: the luma ramp, the shoulder, the ceiling; then its cut.
    pub(super) knee: [f32; 4],
    pub(super) knee_cut: [f32; 4],
    /// The material's own light (`OwnLight::light`): toward, color, ambient.
    pub(super) own_toward: [f32; 4],
    pub(super) own_light: [f32; 4],
    pub(super) own_ambient: [f32; 4],
    /// z: the lit sum's ceiling (0: none), w: 1 with its own light (x, y unused).
    pub(super) own: [f32; 4],
}

/// A vertex color rule as the shaders take it.
fn vertex_color_code(m: VertexColorMode) -> f32 {
    match m {
        VertexColorMode::Ignore => 0.0,
        VertexColorMode::Modulate => 1.0,
        VertexColorMode::Double => 2.0,
    }
}

impl WgpuRenderer {
    /// Counts uploaded bytes; past 64 MB since the last submit, submits and waits so the staging memory is freed
    /// (loading a whole scene writes hundreds of MB before its first frame).
    pub(super) fn uploaded(&mut self, bytes: usize) {
        self.pending_upload += bytes;
        if self.pending_upload > 64 << 20 {
            self.flush_uploads(true);
        }
    }

    /// Submits the queued writes; `wait`: and waits for the device (it frees dropped resources and staging).
    pub(super) fn flush_uploads(&mut self, wait: bool) {
        self.gpu.queue.submit([]);
        if wait {
            // a timeout only delays the freeing; nothing to report (a lost device is reported by the next draw)
            if !self.gpu.is_lost() {
                let t0 = std::time::Instant::now();
                let _ = self.gpu.device.poll(wgpu::PollType::wait_indefinitely());
                frame_stats::add(Stat::UploadWait, 1);
                frame_stats::since(Stat::UploadWaitNs, t0);
            }
        }
        self.pending_upload = 0;
    }

    pub(super) fn upload(gpu: &Gpu, image: &Image, mips: bool) -> wgpu::TextureView {
        let t0 = std::time::Instant::now();
        let levels = if mips { mip_chain(image) } else { vec![image.clone()] };
        if mips {
            load_stats::add(&load_stats::MIP_NS, t0.elapsed().as_nanos() as u64);
            load_stats::add(&load_stats::MIP_N, 1);
        }
        Self::upload_levels(gpu, &levels)
    }

    /// A texture of the given levels (the first the image, each next one half its size, as [`mip_chain`] makes).
    pub(super) fn upload_levels(gpu: &Gpu, levels: &[Image]) -> wgpu::TextureView {
        let image = &levels[0];
        let tex = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("texture"),
            size: wgpu::Extent3d {
                width: image.width,
                height: image.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: levels.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for (k, l) in levels.iter().enumerate() {
            gpu.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &tex,
                    mip_level: k as u32,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &l.rgba,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(l.width * 4),
                    rows_per_image: Some(l.height),
                },
                wgpu::Extent3d {
                    width: l.width,
                    height: l.height,
                    depth_or_array_layers: 1,
                },
            );
        }
        tex.create_view(&Default::default())
    }

    pub(super) fn depth_view(&self, width: u32, height: u32) -> wgpu::TextureView {
        self.gpu
            .device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("depth"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: DEPTH_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&Default::default())
    }

    pub(super) fn sampler(&mut self, filter: Filter, wrap: [Wrap; 2]) -> wgpu::Sampler {
        let d = &self.gpu.device;
        self.samplers
            .entry((filter, wrap[0], wrap[1]))
            .or_insert_with(|| {
                let am = |w| match w {
                    Wrap::Clamp => wgpu::AddressMode::ClampToEdge,
                    Wrap::Repeat => wgpu::AddressMode::Repeat,
                    Wrap::Mirror => wgpu::AddressMode::MirrorRepeat,
                };
                let (f, m) = match filter {
                    Filter::Nearest => (wgpu::FilterMode::Nearest, wgpu::MipmapFilterMode::Nearest),
                    Filter::Linear => (wgpu::FilterMode::Linear, wgpu::MipmapFilterMode::Linear),
                };
                d.create_sampler(&wgpu::SamplerDescriptor {
                    label: Some("material"),
                    address_mode_u: am(wrap[0]),
                    address_mode_v: am(wrap[1]),
                    address_mode_w: wgpu::AddressMode::ClampToEdge,
                    mag_filter: f,
                    min_filter: f,
                    mipmap_filter: m,
                    // GT3 / GT4 texels at grazing angles (the road ahead): anisotropic 8
                    anisotropy_clamp: if filter == Filter::Linear { 8 } else { 1 },
                    // nearest reads the first level only (no mips, the PS1 rule), even from a texture with mips: a
                    // level averages a PS1 page's black alpha-0 texels into fences and thin lines
                    lod_max_clamp: if filter == Filter::Nearest { 0.0 } else { 32.0 },
                    ..Default::default()
                })
            })
            .clone()
    }

    /// A target's color and depth textures.
    pub(super) fn new_target(&self, width: u32, height: u32) -> Result<Target, RenderError> {
        frame_stats::add(Stat::TargetNew, 1);
        let max = self.gpu.device.limits().max_texture_dimension_2d;
        if width == 0 || height == 0 || width > max || height > max {
            return Err(RenderError::Invalid(format!("target {width}x{height} (1 to {max})")));
        }
        self.scoped("target", |s| {
            let color = s.gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("target"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: OFFSCREEN_FORMAT,
                // TEXTURE_BINDING: a target can be read as a texture (`target_texture`)
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::COPY_SRC
                    | wgpu::TextureUsages::COPY_DST
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let color_view = color.create_view(&Default::default());
            let depth_view = s.depth_view(width, height);
            Target {
                width,
                height,
                color,
                color_view,
                depth_view,
            }
        })
    }

    pub(super) fn texture_new(&mut self, image: &Image, mips: bool) -> Result<TextureId, RenderError> {
        if image.width == 0 || image.height == 0 || image.rgba.len() != (image.width * image.height * 4) as usize {
            return Err(RenderError::Invalid(format!(
                "image {}x{} with {} bytes",
                image.width,
                image.height,
                image.rgba.len()
            )));
        }
        let max = self.gpu.device.limits().max_texture_dimension_2d;
        if image.width > max || image.height > max {
            return Err(RenderError::Invalid(format!(
                "image {}x{} over the device's {max}",
                image.width, image.height
            )));
        }
        let t0 = std::time::Instant::now();
        // the GPU pass on hardware adapters only: on a software adapter it is the CPU again, and slower than the chain
        if mips && self.mipgen.is_none() && !self.gpu.info.software {
            let g = self.scoped("mip pass", |s| mips::MipGen::new(&s.gpu.device));
            self.mipgen = Some(g.ok().flatten());
        }
        let view = self.scoped("texture", |s| {
            match (mips, s.mipgen.as_ref().and_then(Option::as_ref)) {
                (true, Some(g)) => {
                    let t1 = std::time::Instant::now();
                    let v = g
                        .texture(&s.gpu.device, &s.gpu.queue, image)
                        .create_view(&Default::default());
                    load_stats::add(&load_stats::MIP_NS, t1.elapsed().as_nanos() as u64);
                    load_stats::add(&load_stats::MIP_N, 1);
                    v
                }
                _ => Self::upload(&s.gpu, image, mips),
            }
        })?;
        self.uploaded(image.rgba.len() * if mips { 2 } else { 1 });
        load_stats::add(&load_stats::TEX_NS, t0.elapsed().as_nanos() as u64);
        load_stats::add(&load_stats::TEX_N, 1);
        load_stats::add(&load_stats::TEX_BYTES, image.rgba.len() as u64);
        self.textures.push(view);
        Ok(TextureId(self.textures.len() as u32 - 1))
    }

    pub(super) fn texture_levels_new(&mut self, levels: &[Image]) -> Result<TextureId, RenderError> {
        let Some(first) = levels.first() else {
            return Err(RenderError::Invalid("texture: no levels".into()));
        };
        if levels.len() == 1 {
            return self.texture_new(first, false);
        }
        let chain = levels.len() == mip_count(first.width, first.height)
            && levels
                .windows(2)
                .all(|w| (w[1].width, w[1].height) == ((w[0].width / 2).max(1), (w[0].height / 2).max(1)))
            && levels
                .iter()
                .all(|l| l.width > 0 && l.height > 0 && l.rgba.len() == (l.width * l.height * 4) as usize);
        if !chain {
            return Err(RenderError::Invalid(format!(
                "texture levels: not a whole mip chain of {}x{}",
                first.width, first.height
            )));
        }
        let max = self.gpu.device.limits().max_texture_dimension_2d;
        if first.width > max || first.height > max {
            return Err(RenderError::Invalid(format!(
                "image {}x{} over the device's {max}",
                first.width, first.height
            )));
        }
        let t0 = std::time::Instant::now();
        let view = self.scoped("texture", |s| Self::upload_levels(&s.gpu, levels))?;
        self.uploaded(first.rgba.len() * 2);
        load_stats::add(&load_stats::TEX_NS, t0.elapsed().as_nanos() as u64);
        load_stats::add(&load_stats::TEX_N, 1);
        load_stats::add(&load_stats::TEX_BYTES, first.rgba.len() as u64);
        self.textures.push(view);
        Ok(TextureId(self.textures.len() as u32 - 1))
    }

    pub(super) fn material_new(&mut self, m: &MaterialDesc) -> Result<MaterialId, RenderError> {
        frame_stats::add(Stat::MaterialNew, 1);
        let view = match m.texture {
            None => self.white.clone(),
            Some(t) => self
                .textures
                .get(t.0 as usize)
                .cloned()
                .ok_or_else(|| RenderError::Invalid(format!("material: no texture {}", t.0)))?,
        };
        let mask = match m.light_mask {
            None => self.white.clone(),
            Some(t) => self
                .textures
                .get(t.0 as usize)
                .cloned()
                .ok_or_else(|| RenderError::Invalid(format!("material: no light mask texture {}", t.0)))?,
        };
        let sampler = self.sampler(m.filter, m.wrap);
        let sh = m.shading.unwrap_or_default();
        let (model, weight) = match sh.model {
            crate::scene::LightModel::Plain => (0.0, [0.0; 4]),
            crate::scene::LightModel::Specular => (1.0, [0.0; 4]),
            crate::scene::LightModel::Reflection { f0, knee, paint } => (
                2.0,
                [f0, if knee.is_some() { 1.0 } else { 0.0 }, vertex_color_code(paint), 0.0],
            ),
        };
        let flags = [
            if m.uv == UvSource::SphereMap { 1.0 } else { 0.0 },
            // (a reflection pass's mask slot holds the paint under it: no light rows)
            if m.light_mask.is_some() && model != 2.0 {
                1.0
            } else {
                0.0
            },
            if m.shading.is_some_and(|s| s.terms) { 1.0 } else { 0.0 },
            model,
        ];
        // the knee's slots: a reflection pass's own knee; else the highlight limit's ramp and cut (`limit` reads them)
        let (knee, knee_cut) = match sh.model {
            crate::scene::LightModel::Reflection { knee: Some(k), .. } => {
                ([k.ramp.0, k.ramp.1, k.shoulder, k.ceiling], k.cut)
            }
            _ => {
                let l = crate::scene::LIMIT;
                ([l.ramp.0, l.ramp.1, 0.0, 0.0], l.cut)
            }
        };
        let v4 = |v: [f32; 3]| [v[0], v[1], v[2], 0.0];
        let vc = vertex_color_code(m.vertex_color);
        let lit = if m.lit { 1.0 } else { 0.0 };
        let cs = m.own_light.unwrap_or_default();
        let own = cs
            .light
            .unwrap_or(crate::scene::Light::new([0.0, 1.0, 0.0], [0.0; 3], [0.0; 3]));
        // (pass, lowest alpha kept, highest alpha kept, depth write)
        let low = 0.5 / 255.0;
        let mut parts: Vec<(PassKind, f32, f32, bool)> = match m.alpha {
            AlphaMode::Opaque => vec![(PassKind::Opaque, -1.0, 2.0, true)],
            AlphaMode::Clip(c) => vec![(PassKind::Opaque, c, 2.0, true)],
            AlphaMode::Blend { mode, stp: false } => vec![(PassKind::Blend(mode), low, 2.0, false)],
            AlphaMode::Blend { mode, stp: true } => {
                vec![
                    (PassKind::Opaque, 0.75, 2.0, true),
                    (PassKind::Blend(mode), low, 0.75, false),
                ]
            }
        };
        if let Some(dw) = m.depth_write {
            for p in &mut parts {
                p.3 = dw;
            }
        }
        let built = self.scoped("material", |s| {
            parts
                .iter()
                .map(|&(pass, lo, hi, dw)| {
                    let u = MaterialU {
                        base: m.base_color,
                        params: [lo, hi, vc, lit],
                        flags,
                        ambient: [
                            sh.ambient[0],
                            sh.ambient[1],
                            sh.ambient[2],
                            if sh.floor() { 1.0 } else { 0.0 },
                        ],
                        diffuse: v4(sh.diffuse),
                        emission: v4(sh.emission),
                        specular: [sh.specular[0], sh.specular[1], sh.specular[2], sh.power],
                        weight,
                        knee,
                        knee_cut: [knee_cut, 0.0, 0.0, 0.0],
                        own_toward: v4(own.toward),
                        own_light: v4(own.color),
                        own_ambient: v4(own.ambient),
                        own: [
                            0.0,
                            0.0,
                            cs.light_max.unwrap_or(0.0),
                            if cs.light.is_some() { 1.0 } else { 0.0 },
                        ],
                    };
                    let buf = s.gpu.device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("material"),
                        size: size_of::<MaterialU>() as u64,
                        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    });
                    s.gpu.queue.write_buffer(&buf, 0, bytemuck::bytes_of(&u));
                    let group = s.gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("material"),
                        layout: &s.material_layout,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: buf.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::TextureView(&view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: wgpu::BindingResource::Sampler(&sampler),
                            },
                            wgpu::BindGroupEntry {
                                binding: 3,
                                resource: wgpu::BindingResource::TextureView(&mask),
                            },
                        ],
                    });
                    Part {
                        pass,
                        depth_write: dw,
                        group,
                    }
                })
                .collect::<Vec<_>>()
        })?;
        self.materials.push(Mat {
            cull: m.cull,
            layer: m.layer.clamp(-crate::MAX_LAYER, crate::MAX_LAYER),
            ground: m.ground,
            parts: built,
        });
        Ok(MaterialId(self.materials.len() as u32 - 1))
    }

    pub(super) fn mesh_new(&mut self, mesh: &MeshData) -> Result<MeshId, RenderError> {
        let t0 = std::time::Instant::now();
        let nv = mesh.vertices.len() as u32;
        if let Some(i) = mesh.indices.iter().find(|&&i| i >= nv) {
            return Err(RenderError::Invalid(format!("mesh: index {i} past its {nv} vertices")));
        }
        for r in &mesh.ranges {
            if r.count % 3 != 0 || r.first as u64 + r.count as u64 > mesh.indices.len() as u64 {
                return Err(RenderError::Invalid(format!(
                    "mesh: range {}+{} of {} indices",
                    r.first,
                    r.count,
                    mesh.indices.len()
                )));
            }
            if r.material.0 as usize >= self.materials.len() {
                return Err(RenderError::Invalid(format!("mesh: no material {}", r.material.0)));
            }
        }
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for v in &mesh.vertices {
            for a in 0..3 {
                lo[a] = lo[a].min(v.position[a]);
                hi[a] = hi[a].max(v.position[a]);
            }
        }
        let center = if mesh.vertices.is_empty() {
            [0.0; 3]
        } else {
            std::array::from_fn(|a| 0.5 * (lo[a] + hi[a]))
        };
        let radius = if mesh.vertices.is_empty() {
            0.0
        } else {
            0.5 * (0..3).map(|a| (hi[a] - lo[a]).powi(2)).sum::<f32>().sqrt()
        };
        let make = |s: &Self, label, bytes: &[u8], usage| {
            // a buffer of at least 4 bytes (empty meshes keep valid buffers)
            let size = (bytes.len() as u64).max(4).div_ceil(4) * 4;
            let b = s.gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            if !bytes.is_empty() {
                s.gpu.queue.write_buffer(&b, 0, bytes);
            }
            b
        };
        let (vertices, indices) = self.scoped("mesh", |s| {
            (
                make(
                    s,
                    "vertices",
                    bytemuck::cast_slice(&mesh.vertices),
                    wgpu::BufferUsages::VERTEX,
                ),
                make(
                    s,
                    "indices",
                    bytemuck::cast_slice(&mesh.indices),
                    wgpu::BufferUsages::INDEX,
                ),
            )
        })?;
        let ranges = mesh
            .ranges
            .iter()
            .filter(|r| r.count > 0)
            .map(|r| (r.first, r.count, r.material))
            .collect();
        self.uploaded(std::mem::size_of_val(mesh.vertices.as_slice()) + mesh.indices.len() * 4);
        load_stats::add(&load_stats::MESH_NS, t0.elapsed().as_nanos() as u64);
        load_stats::add(&load_stats::MESH_N, 1);
        load_stats::add(
            &load_stats::MESH_BYTES,
            (std::mem::size_of_val(mesh.vertices.as_slice()) + mesh.indices.len() * 4) as u64,
        );
        self.meshes.push(GpuMesh {
            radius,
            vertices,
            indices,
            ranges,
            center,
        });
        Ok(MeshId(self.meshes.len() as u32 - 1))
    }

    /// Target `target`, or the error every call gives for an ID that names none.
    pub(super) fn target(&self, target: TargetId) -> Result<&Target, RenderError> {
        self.targets
            .get(target.0 as usize)
            .ok_or_else(|| RenderError::Invalid(format!("no target {}", target.0)))
    }

    pub(super) fn target_texture_of(&mut self, target: TargetId) -> Result<TextureId, RenderError> {
        let view = self.target(target)?.color_view.clone();
        // one texture a target: after a resize it takes the old picture's place, which is then let go
        if let Some(id) = self.target_textures.get(&target.0).copied()
            && let Some(slot) = self.textures.get_mut(id as usize)
        {
            if *slot != view {
                *slot = view;
                if let Some(t) = &mut self.twod {
                    t.groups.remove(&id);
                }
                if let Some(u) = &mut self.ui {
                    u.groups.remove(&id);
                }
            }
            return Ok(TextureId(id));
        }
        self.textures.push(view);
        let id = self.textures.len() as u32 - 1;
        self.target_textures.insert(target.0, id);
        Ok(TextureId(id))
    }

    pub(super) fn target_read(&mut self, target: TargetId) -> Result<Vec<u8>, RenderError> {
        let t = self.target(target)?;
        let row = (t.width * 4) as usize;
        self.read_back(&t.color, "read back", |data, stride| {
            let mut out = Vec::with_capacity(row * t.height as usize);
            for y in 0..t.height as usize {
                out.extend_from_slice(&data[y * stride..][..row]);
            }
            for a in out.iter_mut().skip(3).step_by(4) {
                *a = 255;
            }
            out
        })
    }

    /// A 4-byte-a-texel texture (made with `COPY_SRC`) copied out and mapped: `read(bytes, stride)` gets its rows,
    /// each `stride` bytes apart. `what` names the job in errors.
    pub(super) fn read_back<T>(
        &self,
        tex: &wgpu::Texture,
        what: &str,
        read: impl FnOnce(&[u8], usize) -> T,
    ) -> Result<T, RenderError> {
        let (w, h) = (tex.width(), tex.height());
        let stride = (w * 4).div_ceil(256) * 256;
        let buf = self.scoped(what, |s| {
            let buf = s.gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("read back"),
                size: u64::from(stride) * u64::from(h),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            let mut enc = s.gpu.device.create_command_encoder(&Default::default());
            enc.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &buf,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(stride),
                        rows_per_image: Some(h),
                    },
                },
                wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
            );
            s.gpu.queue.submit([enc.finish()]);
            buf
        })?;
        let (tx, rx) = std::sync::mpsc::channel();
        buf.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        // Some drivers end a wait early (Mesa's d3d12 GL on WSL times out on large frames): wait again, up to a
        // limit, until the map's callback has run.
        let mut tries = 0;
        let mapped = loop {
            if self.gpu.is_lost() {
                self.take_stray()?;
                return Err(RenderError::Gpu("device lost".into()));
            }
            match self.gpu.device.poll(wgpu::PollType::wait_indefinitely()) {
                Ok(_) | Err(wgpu::PollError::Timeout) => {}
                Err(e) => return Err(RenderError::Gpu(format!("device poll: {e}"))),
            }
            match rx.try_recv() {
                Ok(r) => break r,
                Err(std::sync::mpsc::TryRecvError::Empty) if tries < 600 => tries += 1,
                Err(e) => {
                    return Err(RenderError::Gpu(format!(
                        "{what} not finished: {e} after {tries} waits"
                    )));
                }
            }
        };
        mapped.map_err(|e| RenderError::Gpu(format!("map: {e}")))?;
        let data = buf
            .slice(..)
            .get_mapped_range()
            .map_err(|e| RenderError::Gpu(format!("mapped range: {e:?}")))?;
        let out = read(&data, stride as usize);
        drop(data);
        buf.unmap();
        Ok(out)
    }
}
