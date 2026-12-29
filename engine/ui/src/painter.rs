//! egui's output to the renderer's UI meshes.
//!
//! egui's own textures (its font atlas, images a tool loads with `Context::load_texture`) are kept here as RGBA
//! copies and created in the renderer on first use; a partial update writes into the renderer's texture. After the
//! renderer's `clear_resources` ([`crate::Gfx::clear_resources`]) every kept texture is created again at the next
//! paint, so a tool can drop all of a car's resources without losing its panels.
//!
//! `egui::TextureId::User(n)` is the renderer's texture `n` (`TextureId::raw`): a 3D view's target
//! ([`crate::View3d`]), drawn with its alpha taken as 1.

use std::collections::HashMap;

use egui::TexturesDelta;
use egui::epaint::{ClippedPrimitive, ImageData, Primitive};
use engine_render::{Image, RenderError, Renderer, TextureId, UiMesh, UiVertex};

struct Kept {
    image: Image,
    /// The renderer's texture (None: not created since the last clear).
    id: Option<TextureId>,
}

/// egui's textures and the conversion of its meshes.
#[derive(Default)]
pub struct Painter {
    kept: HashMap<egui::TextureId, Kept>,
    /// The renderer's resource generation the kept textures were made in.
    generation: u64,
}

/// An egui image as RGBA8 (premultiplied, as egui keeps it).
fn rgba(img: &ImageData) -> Image {
    let ImageData::Color(c) = img;
    Image {
        width: c.size[0] as u32,
        height: c.size[1] as u32,
        rgba: c.pixels.iter().flat_map(|p| p.to_array()).collect(),
    }
}

impl Painter {
    pub fn new() -> Painter {
        Painter::default()
    }

    /// The renderer dropped its resources: every kept texture is created again at the next paint.
    pub fn invalidate(&mut self) {
        for k in self.kept.values_mut() {
            k.id = None;
        }
    }

    /// The renderer's resources are at `generation` ([`crate::Gfx::generation`]): when it moved on since the last
    /// call, every kept texture is made again.
    pub fn sync(&mut self, generation: u64) {
        if generation != self.generation {
            self.invalidate();
            self.generation = generation;
        }
    }

    /// How many egui textures are kept.
    pub fn kept(&self) -> usize {
        self.kept.len()
    }

    /// Applies egui's texture changes of one frame (before [`Painter::meshes`]): new textures, partial updates.
    pub fn set_textures(&mut self, r: &mut dyn Renderer, delta: &TexturesDelta) -> Result<(), RenderError> {
        for (id, d) in &delta.set {
            let img = rgba(&d.image);
            match d.pos {
                None => {
                    self.kept.insert(*id, Kept { image: img, id: None });
                }
                Some([x, y]) => {
                    let Some(k) = self.kept.get_mut(id) else {
                        return Err(RenderError::Invalid(format!(
                            "egui texture {id:?}: update before creation"
                        )));
                    };
                    let (x, y) = (x as u32, y as u32);
                    if x + img.width > k.image.width || y + img.height > k.image.height {
                        return Err(RenderError::Invalid(format!(
                            "egui texture {id:?}: update past its size"
                        )));
                    }
                    let w = k.image.width as usize;
                    for row in 0..img.height as usize {
                        let dst = ((y as usize + row) * w + x as usize) * 4;
                        let src = row * img.width as usize * 4;
                        k.image.rgba[dst..dst + img.width as usize * 4]
                            .copy_from_slice(&img.rgba[src..src + img.width as usize * 4]);
                    }
                    if let Some(t) = k.id {
                        r.update_texture(t, x, y, &img)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// Forgets the textures egui freed this frame (after painting it).
    pub fn free_textures(&mut self, delta: &TexturesDelta) {
        for id in &delta.free {
            self.kept.remove(id);
        }
    }

    fn texture(&mut self, r: &mut dyn Renderer, id: egui::TextureId) -> Result<(Option<TextureId>, bool), RenderError> {
        match id {
            egui::TextureId::User(n) => Ok((Some(TextureId::from_raw(n as u32)), true)),
            egui::TextureId::Managed(_) => match self.kept.get_mut(&id) {
                None => Ok((None, false)),
                Some(k) => {
                    if k.id.is_none() {
                        k.id = Some(r.create_texture(&k.image, false)?);
                    }
                    Ok((k.id, false))
                }
            },
        }
    }

    /// egui's tessellated frame as UI meshes in pixels (`ppp` pixels per point). Textures are created as needed.
    pub fn meshes(
        &mut self,
        r: &mut dyn Renderer,
        prims: &[ClippedPrimitive],
        ppp: f32,
    ) -> Result<Vec<UiMesh>, RenderError> {
        let mut out = Vec::with_capacity(prims.len());
        for p in prims {
            let Primitive::Mesh(m) = &p.primitive else { continue };
            if m.indices.is_empty() {
                continue;
            }
            let (texture, opaque) = self.texture(r, m.texture_id)?;
            let c = p.clip_rect;
            out.push(UiMesh {
                clip: [c.min.x * ppp, c.min.y * ppp, c.max.x * ppp, c.max.y * ppp],
                texture,
                opaque,
                vertices: m
                    .vertices
                    .iter()
                    .map(|v| UiVertex {
                        pos: [v.pos.x * ppp, v.pos.y * ppp],
                        uv: [v.uv.x, v.uv.y],
                        color: v.color.to_array(),
                    })
                    .collect(),
                indices: m.indices.clone(),
            });
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests;
