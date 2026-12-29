//! Two renderers around the adapter, so the checks see what `draw` hands the GPU without changing it:
//!
//! * [`Probe`]: draws nothing. It records each texture, material and mesh the adapter creates and, per mesh range,
//!   which faces get a texture and how many of them the material's alpha rule makes see-through (the census).
//! * [`Solid`]: forwards to a real renderer, but every material becomes opaque, untextured, unlit white and
//!   two-sided. A frame drawn through it is the item's full silhouette (the shots' hole mask).

use engine_render::{
    AlphaMode, Cull, DeviceInfo, Frame, Image, MaterialDesc, MaterialId, MeshData, MeshId, Overlay, RenderError,
    Renderer, ResourceMark, TargetId, TextureId, UvSource, VertexColorMode, Wrap,
};

/// How a range's alpha rule treats a texel alpha (0..=255): kept (drawn) or dropped.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AlphaRule {
    /// Every texel drawn.
    Opaque,
    /// Texels under the cutoff (0..1) dropped.
    Clip(f32),
    /// Texels of alpha 0 dropped (blended, with or without the PS1 STP split).
    Blend,
}

impl AlphaRule {
    pub fn of(a: AlphaMode) -> AlphaRule {
        match a {
            AlphaMode::Opaque => AlphaRule::Opaque,
            AlphaMode::Clip(c) => AlphaRule::Clip(c),
            AlphaMode::Blend { .. } => AlphaRule::Blend,
        }
    }

    /// Same rule as engine-render's material passes (wgpu_backend: the alpha keep range per pass).
    pub fn keeps(self, a: u8) -> bool {
        match self {
            AlphaRule::Opaque => true,
            AlphaRule::Clip(c) => f32::from(a) / 255.0 >= c,
            AlphaRule::Blend => a > 0,
        }
    }
}

/// One range of a created mesh as the GPU would get it.
#[derive(Clone, Debug, PartialEq)]
pub struct RangeSum {
    pub first: u32,
    pub count: u32,
    /// A texture is bound.
    pub textured: bool,
    /// The bound texture is clear (alpha 0) in every texel.
    pub clear_texture: bool,
    pub rule: AlphaRule,
    /// Faces whose every sampled texel the alpha rule drops (nothing drawn).
    pub see_through: u32,
    /// Faces with more than half their samples dropped (but not all).
    pub partly: u32,
}

/// A created mesh, in short.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MeshSum {
    pub vertices: usize,
    pub indices: usize,
    pub ranges: Vec<RangeSum>,
}

struct Tex {
    image: Image,
    clear: bool,
}

/// The census renderer: records, draws nothing.
#[derive(Default)]
pub struct Probe {
    textures: Vec<Tex>,
    materials: Vec<MaterialDesc>,
    pub meshes: Vec<MeshSum>,
}

impl Probe {
    pub fn mesh(&self, id: MeshId) -> Option<&MeshSum> {
        self.meshes.get(id.raw() as usize)
    }

    /// The texel `uv` lands on under `wrap` (nearest).
    fn texel(img: &Image, uv: [f32; 2], wrap: [Wrap; 2]) -> u8 {
        let axis = |t: f32, n: u32, w: Wrap| -> usize {
            let n = n.max(1) as i64;
            let x = (t * n as f32).floor() as i64;
            let x = match w {
                Wrap::Clamp => x.clamp(0, n - 1),
                Wrap::Repeat => x.rem_euclid(n),
                Wrap::Mirror => {
                    let m = x.rem_euclid(2 * n);
                    if m < n { m } else { 2 * n - 1 - m }
                }
            };
            x as usize
        };
        let x = axis(uv[0], img.width, wrap[0]);
        let y = axis(uv[1], img.height, wrap[1]);
        img.rgba.get((y * img.width as usize + x) * 4 + 3).copied().unwrap_or(0)
    }
}

/// Barycentric sample points of a face: the centroid, and points between it and each corner and each edge middle
/// (kept off the edges: a texture's padding there is often clear by design).
const SAMPLES: [[f32; 3]; 7] = [
    [1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0],
    [0.6, 0.2, 0.2],
    [0.2, 0.6, 0.2],
    [0.2, 0.2, 0.6],
    [0.4, 0.4, 0.2],
    [0.2, 0.4, 0.4],
    [0.4, 0.2, 0.4],
];

fn probe_error() -> RenderError {
    RenderError::Invalid("the census probe draws nothing".into())
}

impl Renderer for Probe {
    fn info(&self) -> DeviceInfo {
        DeviceInfo {
            name: "render-check census probe".into(),
            backend: "Cpu".into(),
            software: true,
            driver: "none (records only)".into(),
        }
    }

    fn create_texture(&mut self, image: &Image, _mips: bool) -> Result<TextureId, RenderError> {
        let clear = image.rgba.chunks_exact(4).all(|p| p[3] == 0);
        self.textures.push(Tex {
            image: image.clone(),
            clear,
        });
        Ok(TextureId::from_raw(self.textures.len() as u32 - 1))
    }

    fn create_material(&mut self, m: &MaterialDesc) -> Result<MaterialId, RenderError> {
        self.materials.push(m.clone());
        Ok(MaterialId::from_raw(self.materials.len() as u32 - 1))
    }

    fn create_mesh(&mut self, mesh: &MeshData) -> Result<MeshId, RenderError> {
        let mut sum = MeshSum {
            vertices: mesh.vertices.len(),
            indices: mesh.indices.len(),
            ranges: Vec::with_capacity(mesh.ranges.len()),
        };
        for r in &mesh.ranges {
            let m = self
                .materials
                .get(r.material.raw() as usize)
                .ok_or_else(|| RenderError::Invalid("probe: unknown material".into()))?;
            let rule = AlphaRule::of(m.alpha);
            let tex = m.texture.and_then(|t| self.textures.get(t.raw() as usize));
            let mut rs = RangeSum {
                first: r.first,
                count: r.count,
                textured: tex.is_some(),
                clear_texture: tex.is_some_and(|t| t.clear),
                rule,
                see_through: 0,
                partly: 0,
            };
            // sphere-mapped passes take no mesh coordinates: nothing to sample
            if let Some(t) = tex
                && m.uv == UvSource::Mesh
                && rule != AlphaRule::Opaque
            {
                let idx = mesh
                    .indices
                    .get(r.first as usize..(r.first + r.count) as usize)
                    .unwrap_or(&[]);
                for f in idx.chunks_exact(3) {
                    let uv = |k: usize| mesh.vertices.get(f[k] as usize).map(|v| v.uv).unwrap_or([0.0; 2]);
                    let (a, b, c) = (uv(0), uv(1), uv(2));
                    let kept = SAMPLES
                        .iter()
                        .filter(|w| {
                            let p = [
                                w[0] * a[0] + w[1] * b[0] + w[2] * c[0],
                                w[0] * a[1] + w[1] * b[1] + w[2] * c[1],
                            ];
                            rule.keeps(Probe::texel(&t.image, p, m.wrap))
                        })
                        .count();
                    if kept == 0 {
                        rs.see_through += 1;
                    } else if kept * 2 < SAMPLES.len() {
                        rs.partly += 1;
                    }
                }
            }
            sum.ranges.push(rs);
        }
        self.meshes.push(sum);
        Ok(MeshId::from_raw(self.meshes.len() as u32 - 1))
    }

    fn clear_resources(&mut self) {
        self.textures.clear();
        self.materials.clear();
        self.meshes.clear();
    }

    fn resource_mark(&self) -> ResourceMark {
        ResourceMark {
            textures: self.textures.len() as u32,
            materials: self.materials.len() as u32,
            meshes: self.meshes.len() as u32,
        }
    }

    fn create_target(&mut self, _w: u32, _h: u32) -> Result<TargetId, RenderError> {
        Err(probe_error())
    }

    fn render(&mut self, _t: TargetId, _f: &Frame<'_>) -> Result<(), RenderError> {
        Err(probe_error())
    }

    fn render_overlay(&mut self, _t: TargetId, _o: &Overlay<'_>) -> Result<(), RenderError> {
        Err(probe_error())
    }

    fn read_rgba(&mut self, _t: TargetId) -> Result<Vec<u8>, RenderError> {
        Err(probe_error())
    }

    fn target_texture(&mut self, _t: TargetId) -> Result<TextureId, RenderError> {
        Err(probe_error())
    }
}

/// The silhouette renderer: materials made solid, everything else forwarded. Opaque and alpha-tested materials
/// become opaque white and untextured: the surfaces meant to cover what is behind them. Blended materials (glass,
/// shadows, glows) draw nothing: they are see-through by design, so they cannot leave a hole. `two_sided`: every
/// face drawn from both sides (cars: a face wound the wrong way shows as a hole); otherwise each material keeps its
/// culling (courses: the far side of single-sided scenery is not meant to be seen).
pub struct Solid<'r> {
    pub inner: &'r mut dyn Renderer,
    two_sided: bool,
    /// Made materials: (culling, the solid material), and the one that draws nothing.
    solid: Vec<(Cull, MaterialId)>,
    none: Option<MaterialId>,
}

impl<'r> Solid<'r> {
    pub fn new(inner: &'r mut dyn Renderer, two_sided: bool) -> Self {
        Solid {
            inner,
            two_sided,
            solid: Vec::new(),
            none: None,
        }
    }

    fn desc(cull: Cull) -> MaterialDesc {
        MaterialDesc {
            texture: None,
            light_mask: None,
            base_color: [1.0; 4],
            alpha: AlphaMode::Opaque,
            vertex_color: VertexColorMode::Ignore,
            cull,
            depth_write: None,
            lit: false,
            shading: None,
            uv: UvSource::Mesh,
            ..MaterialDesc::default()
        }
    }
}

impl Renderer for Solid<'_> {
    fn info(&self) -> DeviceInfo {
        self.inner.info()
    }

    fn create_texture(&mut self, image: &Image, mips: bool) -> Result<TextureId, RenderError> {
        self.inner.create_texture(image, mips)
    }

    fn create_material(&mut self, m: &MaterialDesc) -> Result<MaterialId, RenderError> {
        if let AlphaMode::Blend { .. } = m.alpha {
            if let Some(id) = self.none {
                return Ok(id);
            }
            // a cutoff over 1 drops every fragment
            let id = self.inner.create_material(&MaterialDesc {
                alpha: AlphaMode::Clip(2.0),
                ..Solid::desc(Cull::None)
            })?;
            self.none = Some(id);
            return Ok(id);
        }
        let cull = if self.two_sided { Cull::None } else { m.cull };
        if let Some((_, id)) = self.solid.iter().find(|(c, _)| *c == cull) {
            return Ok(*id);
        }
        let id = self.inner.create_material(&Solid::desc(cull))?;
        self.solid.push((cull, id));
        Ok(id)
    }

    fn create_mesh(&mut self, mesh: &MeshData) -> Result<MeshId, RenderError> {
        self.inner.create_mesh(mesh)
    }

    fn clear_resources(&mut self) {
        self.solid.clear();
        self.none = None;
        self.inner.clear_resources()
    }

    fn create_target(&mut self, w: u32, h: u32) -> Result<TargetId, RenderError> {
        self.inner.create_target(w, h)
    }

    fn render(&mut self, t: TargetId, f: &Frame<'_>) -> Result<(), RenderError> {
        self.inner.render(t, f)
    }

    fn render_overlay(&mut self, t: TargetId, o: &Overlay<'_>) -> Result<(), RenderError> {
        self.inner.render_overlay(t, o)
    }

    fn read_rgba(&mut self, t: TargetId) -> Result<Vec<u8>, RenderError> {
        self.inner.read_rgba(t)
    }

    fn target_texture(&mut self, t: TargetId) -> Result<TextureId, RenderError> {
        self.inner.target_texture(t)
    }
}

#[cfg(test)]
mod tests;
