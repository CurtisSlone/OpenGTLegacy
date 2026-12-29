//! Ui2d images to renderer textures: one RGBA texture per (record, image, palette) used, made at first use. The
//! palette's alpha carries the PS1's facts through (0 transparent, 128 STP, 255 opaque), which the overlay pass
//! reads.

use std::collections::HashMap;

use engine_render::{Image, Renderer, TextureId};
use ovol::models::records::texture::{Pixels, Texture};

use crate::HudError;

/// A palette image's texels through palette `palette`, as RGBA rows; an RGBA8 image as it is. None: another kind of
/// texels (block-compressed) or a palette it does not have.
pub fn rgba(t: &Texture, palette: u16) -> Option<Image> {
    let (w, h) = (t.width as usize, t.height as usize);
    let rgba = match &t.pixels {
        Pixels::Palette {
            bits,
            indices,
            palettes,
        } => {
            let pal = palettes.get(usize::from(palette))?;
            let stride = (w * usize::from(*bits)).div_ceil(8);
            let mut out = Vec::with_capacity(w * h * 4);
            for y in 0..h {
                for x in 0..w {
                    let i = match bits {
                        4 => (indices.get(y * stride + x / 2).copied().unwrap_or(0) >> ((x & 1) * 4)) & 15,
                        _ => indices.get(y * stride + x).copied().unwrap_or(0),
                    };
                    out.extend_from_slice(&pal.get(usize::from(i)).copied().unwrap_or([0; 4]));
                }
            }
            out
        }
        Pixels::Rgba8(v) if v.len() == w * h * 4 => v.clone(),
        _ => return None,
    };
    Some(Image {
        width: t.width,
        height: t.height,
        rgba,
    })
}

/// Textures made from Ui2d records' images, by (source, image, palette); `source` is the caller's number for the
/// record (0 the title's art, 1 the course's map).
#[derive(Default)]
pub struct Textures {
    made: HashMap<(u32, u32, u16), TextureId>,
}

impl Textures {
    /// The texture of `images[image]` through `palette`, made on first use.
    pub fn get(
        &mut self,
        r: &mut dyn Renderer,
        source: u32,
        images: &[Texture],
        image: u32,
        palette: u16,
    ) -> Result<TextureId, HudError> {
        if let Some(t) = self.made.get(&(source, image, palette)) {
            return Ok(*t);
        }
        let t = images
            .get(image as usize)
            .ok_or_else(|| HudError(format!("no image {image}")))?;
        let img = rgba(t, palette).ok_or_else(|| HudError(format!("image {image}: no palette {palette}")))?;
        let id = r.create_texture(&img, false).map_err(|e| HudError(e.to_string()))?;
        self.made.insert((source, image, palette), id);
        Ok(id)
    }
}
