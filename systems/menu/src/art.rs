//! Disc menu art: each installed title's `gtN-menu` Ui2d record, pieces named by role (`tile.events`,
//! `license.b`, `logo.gt`). A title that is not installed has no record, so its pictures never show. The layout
//! names a role and the titles to try in order; the first installed title holding the role gives the picture.

use std::path::PathBuf;

use engine_render::Image;
use ovol::io::Ovol;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::ui2d::{Ui2d, menu_id};

/// The titles tried when a layout entry names none.
pub const DEFAULT_ORDER: [&str; 4] = ["gt4", "gt3", "gt2", "gt1"];

/// The installed titles' menu art records.
#[derive(Default)]
pub struct MenuArt {
    by_title: Vec<(String, Ui2d)>,
}

impl MenuArt {
    /// Reads `gt1-menu` .. `gt4-menu` from the first root holding each; a record that fails to read is logged and
    /// left out.
    pub fn load(roots: &[(PathBuf, std::sync::Arc<Ovol>)]) -> MenuArt {
        let mut by_title = Vec::new();
        for t in ["gt1", "gt2", "gt3", "gt4"] {
            let key = Key {
                id: menu_id(t),
                kind: Kind::Ui2d.tag(),
                sub: 0,
            };
            for (root, o) in roots {
                match o.read_record::<Ui2d>(&key) {
                    Some(Ok(u)) => {
                        crate::log(&format!(
                            "menu art {}: {} pieces from {}",
                            key.id,
                            u.pieces.len(),
                            root.display()
                        ));
                        by_title.push((t.to_string(), u));
                        break;
                    }
                    Some(Err(e)) => crate::log(&format!("menu art {} in {}: {e}", key.id, root.display())),
                    None => {}
                }
            }
        }
        if by_title.is_empty() {
            crate::log("no menu art installed: tiles keep their renders and stand-ins");
        }
        MenuArt { by_title }
    }

    /// The picture for `role` from the first installed title of `titles` (empty: [`DEFAULT_ORDER`]) that has it,
    /// as RGBA, and the title it came from.
    pub fn picture(&self, role: &str, titles: &[String]) -> Option<(String, Image)> {
        let order: Vec<&str> = if titles.is_empty() {
            DEFAULT_ORDER.to_vec()
        } else {
            titles.iter().map(String::as_str).collect()
        };
        for t in order {
            let Some((_, ui)) = self.by_title.iter().find(|(n, _)| n == t) else {
                continue;
            };
            let Some(p) = ui.piece(role) else {
                continue;
            };
            let Some(tex) = ui.images.get(p.image as usize) else {
                continue;
            };
            let Some(full) = hud::art::rgba(tex, p.palette) else {
                continue;
            };
            return crop(&full, p.rect.x, p.rect.y, p.rect.w, p.rect.h).map(|img| (t.to_string(), img));
        }
        None
    }
}

/// A rectangle of an RGBA image; None when it reaches outside.
pub fn crop(img: &Image, x: u16, y: u16, w: u16, h: u16) -> Option<Image> {
    let (x, y, w, h) = (usize::from(x), usize::from(y), usize::from(w), usize::from(h));
    let iw = img.width as usize;
    if w == 0 || h == 0 || x + w > iw || y + h > img.height as usize {
        return None;
    }
    let mut rgba = Vec::with_capacity(w * h * 4);
    for row in y..y + h {
        let s = (row * iw + x) * 4;
        rgba.extend_from_slice(img.rgba.get(s..s + w * 4)?);
    }
    Some(Image {
        width: w as u32,
        height: h as u32,
        rgba,
    })
}

/// How a picture fills a box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fit {
    /// Covers the box, centered, the overflow cut (big pictures).
    Cover,
    /// Fits inside the box, centered, its aspect kept.
    Contain,
    /// Whole-number scale that fits, centered (small pixel art stays sharp).
    Center,
    /// Cover when the picture is at least half the box each way, else center.
    #[default]
    Auto,
}

impl Fit {
    /// The fit `Auto` stands for with this picture and box.
    pub fn resolve(self, (pw, ph): (u32, u32), (bw, bh): (u32, u32)) -> Fit {
        match self {
            Fit::Auto if pw * 2 >= bw && ph * 2 >= bh => Fit::Cover,
            Fit::Auto => Fit::Center,
            f => f,
        }
    }
}

/// `img` placed in a `w` x `h` image as `fit` says, nearest texels, clear around it.
pub fn fit_into(img: &Image, (w, h): (u32, u32), fit: Fit) -> Image {
    let (pw, ph) = (img.width.max(1) as f32, img.height.max(1) as f32);
    let (bw, bh) = (w as f32, h as f32);
    let scale = match fit.resolve((img.width, img.height), (w, h)) {
        Fit::Cover => (bw / pw).max(bh / ph),
        Fit::Contain => (bw / pw).min(bh / ph),
        _ => (bw / pw).min(bh / ph).floor().max(1.0),
    };
    let (sw, sh) = (pw * scale, ph * scale);
    let (ox, oy) = ((bw - sw) * 0.5, (bh - sh) * 0.5);
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        let sy = ((y as f32 + 0.5 - oy) / scale).floor();
        if sy < 0.0 || sy >= ph {
            continue;
        }
        for x in 0..w {
            let sx = ((x as f32 + 0.5 - ox) / scale).floor();
            if sx < 0.0 || sx >= pw {
                continue;
            }
            let s = ((sy as usize) * img.width as usize + sx as usize) * 4;
            let d = ((y * w + x) * 4) as usize;
            if let (Some(src), Some(dst)) = (img.rgba.get(s..s + 4), rgba.get_mut(d..d + 4)) {
                dst.copy_from_slice(src);
            }
        }
    }
    Image {
        width: w,
        height: h,
        rgba,
    }
}

#[cfg(test)]
mod tests;
