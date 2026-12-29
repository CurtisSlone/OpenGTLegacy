//! A renderer that records instead of drawing ([`Deferred`]): for converting content off the draw thread. A worker
//! runs the same conversion code against a `Deferred` (it hands out the ids the real renderer will give, counted
//! from the real renderer's [`ResourceMark`] when the work started) and the draw thread then creates the recorded
//! textures (with their mip chains made on the worker), materials and meshes on the real renderer in the same order
//! ([`Deferred::apply`]). Nothing here is
//! shared between threads: the recording is plain data handed over when the worker is done.

use crate::{
    DeviceInfo, Frame, Image, MaterialDesc, MaterialId, MeshData, MeshId, Overlay, RenderError, Renderer, ResourceMark,
    TargetId, TextureId,
};

enum Op {
    /// A texture's levels: the image alone, or its whole mip chain (made by [`Deferred::finish`], on the worker);
    /// `true` while the chain is still to be made.
    Texture(Vec<Image>, bool),
    Material(Box<MaterialDesc>),
    Mesh(MeshData),
}

/// The recording: the creates in call order, ids counted from `base`.
pub struct Deferred {
    info: DeviceInfo,
    base: ResourceMark,
    next: ResourceMark,
    ops: Vec<Op>,
}

impl Deferred {
    /// A recording whose ids follow `base` (the real renderer's [`Renderer::resource_mark`] now) on device `info`.
    pub fn new(info: DeviceInfo, base: ResourceMark) -> Deferred {
        Deferred {
            info,
            base,
            next: base,
            ops: Vec::new(),
        }
    }

    /// How many creates were recorded.
    pub fn len(&self) -> usize {
        self.ops.len()
    }

    /// True when nothing was recorded.
    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }

    /// Makes the recorded textures' mip chains (a few threads, each chain made whole by one: the same bytes as one
    /// at a time; on this thread alone when no other can start). Call on the worker when the recording is done;
    /// [`Deferred::apply`] calls it for what is left.
    pub fn finish(&mut self) {
        let todo: Vec<&mut Vec<Image>> = self
            .ops
            .iter_mut()
            .filter_map(|op| match op {
                Op::Texture(levels, true) => Some(levels),
                _ => None,
            })
            .collect();
        if todo.is_empty() {
            return;
        }
        // a thread that cannot start leaves its chains to the others (the calling thread at least)
        engine_core::par::each(todo, engine_core::par::threads(4), |levels| {
            let chain = crate::mip_chain(&levels[0]);
            *levels = chain;
        });
        for op in &mut self.ops {
            if let Op::Texture(_, m) = op {
                *m = false;
            }
        }
    }

    /// Creates what was recorded on `r`, in order. `r` must hold exactly what it held when the recording started
    /// (its mark the recording's base), so every id comes out as recorded; otherwise nothing is created and the
    /// error says so (the caller converts again on `r`).
    pub fn apply(mut self, r: &mut dyn Renderer) -> Result<(), RenderError> {
        let now = r.resource_mark();
        if now != self.base {
            return Err(RenderError::Invalid(format!(
                "deferred: the renderer changed since the recording started (mark {:?}, recorded from {:?})",
                now, self.base
            )));
        }
        self.finish();
        let mut want = self.base;
        for op in &self.ops {
            let ok = match op {
                Op::Texture(levels, _) => {
                    let id = r.create_texture_levels(levels)?;
                    want.textures += 1;
                    id.raw() + 1 == want.textures
                }
                Op::Material(m) => {
                    let id = r.create_material(m)?;
                    want.materials += 1;
                    id.raw() + 1 == want.materials
                }
                Op::Mesh(m) => {
                    let id = r.create_mesh(m)?;
                    want.meshes += 1;
                    id.raw() + 1 == want.meshes
                }
            };
            if !ok {
                return Err(RenderError::Invalid(
                    "deferred: the renderer gave another id than recorded".into(),
                ));
            }
        }
        Ok(())
    }

    fn not_here(what: &str) -> RenderError {
        RenderError::Invalid(format!("deferred: {what} is not recorded (create calls only)"))
    }
}

impl Renderer for Deferred {
    fn info(&self) -> DeviceInfo {
        self.info.clone()
    }

    fn create_texture(&mut self, image: &Image, mips: bool) -> Result<TextureId, RenderError> {
        if image.width == 0 || image.height == 0 || image.rgba.len() != (image.width * image.height * 4) as usize {
            return Err(RenderError::Invalid(format!(
                "image {}x{} with {} bytes",
                image.width,
                image.height,
                image.rgba.len()
            )));
        }
        self.ops.push(Op::Texture(vec![image.clone()], mips));
        self.next.textures += 1;
        Ok(TextureId::from_raw(self.next.textures - 1))
    }

    fn create_material(&mut self, material: &MaterialDesc) -> Result<MaterialId, RenderError> {
        for t in [material.texture, material.light_mask].into_iter().flatten() {
            if t.raw() >= self.next.textures {
                return Err(RenderError::Invalid(format!("material: no texture {}", t.raw())));
            }
        }
        self.ops.push(Op::Material(Box::new(material.clone())));
        self.next.materials += 1;
        Ok(MaterialId::from_raw(self.next.materials - 1))
    }

    fn create_mesh(&mut self, mesh: &MeshData) -> Result<MeshId, RenderError> {
        self.ops.push(Op::Mesh(mesh.clone()));
        self.next.meshes += 1;
        Ok(MeshId::from_raw(self.next.meshes - 1))
    }

    fn clear_resources(&mut self) {
        self.ops.clear();
        self.next = self.base;
    }

    fn resource_mark(&self) -> ResourceMark {
        self.next
    }

    fn create_target(&mut self, _: u32, _: u32) -> Result<TargetId, RenderError> {
        Err(Self::not_here("a target"))
    }

    fn render(&mut self, _: TargetId, _: &Frame<'_>) -> Result<(), RenderError> {
        Err(Self::not_here("a frame"))
    }

    fn render_overlay(&mut self, _: TargetId, _: &Overlay<'_>) -> Result<(), RenderError> {
        Err(Self::not_here("an overlay"))
    }

    fn read_rgba(&mut self, _: TargetId) -> Result<Vec<u8>, RenderError> {
        Err(Self::not_here("a read back"))
    }

    fn target_texture(&mut self, _: TargetId) -> Result<TextureId, RenderError> {
        Err(Self::not_here("a target's texture"))
    }
}

#[cfg(test)]
mod tests;
