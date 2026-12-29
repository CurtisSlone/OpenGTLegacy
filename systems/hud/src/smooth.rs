//! Smooth text from a title's bitmap fonts: each glyph's ink is traced into outlines (glyph-trace, the same tracing
//! as tools/gt2-fonts) from the installed Ui2d record at startup, then rasterized with
//! antialiasing into a glyph atlas at each size drawn. The letterforms, advances and kerning stay the title's own;
//! only the pixels are made anew at the target size. No font file is read: the record is the only source.
//!
//! Ink is a texel's luma over the brightest opaque texel of its (image, palette) across the font, so a white letter
//! with a black edge traces as the white letter; a glyph whose own peak is under 0.6 (GT2's dim menu colon) is
//! scaled by its own peak.

use std::collections::HashMap;

use engine_render::Image;
use glyph_trace::trace::{self, Contour};
use ovol::models::records::ui2d::{Font, Ui2d};

use crate::HudError;

/// A glyph traced: its outlines in texels, from the pen on the baseline (x right, y down).
#[derive(Clone, Debug)]
pub struct TracedGlyph {
    pub contours: Vec<Contour>,
    /// Where the traced bitmap's top left is from the pen and the baseline, texels.
    pub origin: (i32, i32),
}

/// A font's glyphs traced, by character code.
#[derive(Clone, Debug, Default)]
pub struct TracedFont {
    pub name: String,
    pub glyphs: HashMap<u32, TracedGlyph>,
    /// The cap height: the top of the traced 'H' above the baseline, texels (the font's 'H' images' top when it
    /// has no traced 'H').
    pub cap: f64,
}

/// The font's cap height in texels: the top of 'H' above the baseline (8 when it has none).
pub fn cap_height(f: &Font) -> i32 {
    f.glyph(u32::from(b'H'))
        .filter(|g| g.code == u32::from(b'H'))
        .and_then(|g| g.images.iter().map(|im| -im.y).max())
        .unwrap_or(8)
}

/// Luma of an RGBA texel, 0..1.
fn luma(p: &[u8]) -> f32 {
    (0.299 * f32::from(p[0]) + 0.587 * f32::from(p[1]) + 0.114 * f32::from(p[2])) / 255.0
}

/// Every glyph of `font` traced from `ui`'s images.
pub fn trace_font(ui: &Ui2d, font: &Font) -> Result<TracedFont, HudError> {
    // the images through their palettes, and the brightest opaque texel of each over the font's glyph rectangles
    let mut sheets: HashMap<(u32, u16), Image> = HashMap::new();
    let mut peaks: HashMap<(u32, u16), f32> = HashMap::new();
    for g in &font.glyphs {
        for im in &g.images {
            let key = (im.image, im.palette);
            let s = match sheets.entry(key) {
                std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                std::collections::hash_map::Entry::Vacant(e) => {
                    let t = ui
                        .images
                        .get(im.image as usize)
                        .ok_or_else(|| HudError(format!("font {}: no image {}", font.name, im.image)))?;
                    let img = crate::art::rgba(t, im.palette).ok_or_else(|| {
                        HudError(format!("font {}: image {} palette {}", font.name, im.image, im.palette))
                    })?;
                    e.insert(img)
                }
            };
            let mut m = 0f32;
            for (x, y) in rect_texels(im.rect, s) {
                let p = &s.rgba[(y * s.width as usize + x) * 4..][..4];
                if p[3] != 0 {
                    m = m.max(luma(p));
                }
            }
            let e = peaks.entry(key).or_insert(0.0);
            *e = e.max(m);
        }
    }
    let mut out = TracedFont {
        name: font.name.clone(),
        glyphs: HashMap::new(),
        cap: f64::from(cap_height(font)),
    };
    for g in &font.glyphs {
        if g.images.is_empty() {
            continue;
        }
        let x0 = g.images.iter().map(|i| i.x).min().unwrap_or(0);
        let y0 = g.images.iter().map(|i| i.y).min().unwrap_or(0);
        let x1 = g.images.iter().map(|i| i.x + i32::from(i.rect.w)).max().unwrap_or(0);
        let y1 = g.images.iter().map(|i| i.y + i32::from(i.rect.h)).max().unwrap_or(0);
        let (w, h) = ((x1 - x0).max(0) as usize, (y1 - y0).max(0) as usize);
        if w == 0 || h == 0 {
            continue;
        }
        let mut ink = vec![0f32; w * h];
        for im in &g.images {
            let key = (im.image, im.palette);
            let s = &sheets[&key];
            let pk = peaks.get(&key).copied().unwrap_or(1.0).max(1e-3);
            for (sx, sy) in rect_texels(im.rect, s) {
                let p = &s.rgba[(sy * s.width as usize + sx) * 4..][..4];
                if p[3] == 0 {
                    continue;
                }
                let x = (im.x - x0) as usize + (sx - usize::from(im.rect.x));
                let y = (im.y - y0) as usize + (sy - usize::from(im.rect.y));
                ink[y * w + x] = (luma(p) / pk).min(1.0);
            }
        }
        let top = ink.iter().copied().fold(0f32, f32::max);
        if top > 0.05 && top < 0.6 {
            ink.iter_mut().for_each(|v| *v /= top);
        }
        let contours = trace::trace(&ink, w, h, &trace::DEFAULT);
        if !contours.is_empty() {
            out.glyphs.insert(
                g.code,
                TracedGlyph {
                    contours,
                    origin: (x0, y0),
                },
            );
        }
    }
    if let Some(h) = out.glyphs.get(&u32::from(b'H')) {
        let top = h
            .contours
            .iter()
            .flat_map(|c| {
                std::iter::once(c.start).chain(c.segs.iter().map(|s| match *s {
                    trace::Seg::Line(p) | trace::Seg::Cubic(_, _, p) => p,
                }))
            })
            .map(|p| p.y)
            .fold(f64::MAX, f64::min);
        if top < f64::MAX {
            out.cap = -(f64::from(h.origin.1) + top);
        }
    }
    Ok(out)
}

/// The texels of `r` that lie inside the image, as (x, y).
fn rect_texels(r: ovol::models::records::ui2d::Rect, s: &Image) -> impl Iterator<Item = (usize, usize)> {
    let (w, h) = (s.width as usize, s.height as usize);
    let (x0, y0) = (usize::from(r.x), usize::from(r.y));
    let (x1, y1) = ((x0 + usize::from(r.w)).min(w), (y0 + usize::from(r.h)).min(h));
    (y0..y1).flat_map(move |y| (x0..x1).map(move |x| (x, y)))
}

/// A glyph's place in an atlas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AtlasGlyph {
    /// x, y, w, h in the atlas, pixels.
    pub rect: [u32; 4],
    /// From the pen on the baseline (whole pixels) to the rectangle's top left.
    pub offset: (i32, i32),
}

/// A font rasterized at one size: white texels whose alpha is the coverage (times the opacity asked for).
#[derive(Clone, Debug)]
pub struct Atlas {
    pub image: Image,
    pub glyphs: HashMap<u32, AtlasGlyph>,
    /// Pixels per texel.
    pub scale: f64,
}

/// The atlas's row width, pixels.
const ATLAS_W: u32 = 1024;

/// `font` rasterized at `scale` pixels per texel, antialiased; `opacity` (0..1) scales every alpha. Glyphs are packed
/// in rows with a pixel of space around each.
pub fn atlas(font: &TracedFont, scale: f64, opacity: f32) -> Atlas {
    let mut codes: Vec<u32> = font.glyphs.keys().copied().collect();
    codes.sort_unstable();
    // (code, coverage, width, height, pixel offset)
    type Placed = (u32, Vec<f32>, u32, u32, (i32, i32));
    let mut placed: Vec<Placed> = Vec::new();
    for c in codes {
        let g = &font.glyphs[&c];
        let polys = glyph_trace::outline_polys(&g.contours, scale, (0.0, 0.0));
        let (mut lx, mut ly, mut hx, mut hy) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for &(x, y) in polys.iter().flatten() {
            lx = lx.min(x);
            ly = ly.min(y);
            hx = hx.max(x);
            hy = hy.max(y);
        }
        if lx > hx {
            continue;
        }
        // the glyph's pixel box: its bitmap origin in pixels plus the outline's extent
        let ox = f64::from(g.origin.0) * scale;
        let oy = f64::from(g.origin.1) * scale;
        let bx = (ox + lx).floor() as i32 - 1;
        let by = (oy + ly).floor() as i32 - 1;
        let w = ((ox + hx).ceil() as i32 + 1 - bx).max(1) as u32;
        let h = ((oy + hy).ceil() as i32 + 1 - by).max(1) as u32;
        let polys = glyph_trace::outline_polys(&g.contours, scale, (ox - f64::from(bx), oy - f64::from(by)));
        let cov = glyph_trace::raster::coverage(&polys, w as usize, h as usize);
        placed.push((c, cov, w, h, (bx, by)));
    }
    // shelf packing
    let (mut x, mut y, mut row) = (1u32, 1u32, 0u32);
    let mut spots = Vec::with_capacity(placed.len());
    for (_, _, w, h, _) in &placed {
        if x + w + 1 > ATLAS_W {
            x = 1;
            y += row + 1;
            row = 0;
        }
        spots.push((x, y));
        x += w + 1;
        row = row.max(*h);
    }
    let height = (y + row + 1).max(1);
    let mut rgba = vec![0u8; (ATLAS_W * height * 4) as usize];
    let mut glyphs = HashMap::new();
    for ((c, cov, w, h, off), (sx, sy)) in placed.into_iter().zip(spots) {
        for r in 0..h {
            for q in 0..w {
                let a = (cov[(r * w + q) as usize] * opacity * 255.0).round().clamp(0.0, 255.0) as u8;
                let i = (((sy + r) * ATLAS_W + sx + q) * 4) as usize;
                rgba[i..i + 4].copy_from_slice(&[255, 255, 255, a]);
            }
        }
        glyphs.insert(
            c,
            AtlasGlyph {
                rect: [sx, sy, w, h],
                offset: off,
            },
        );
    }
    Atlas {
        image: Image {
            width: ATLAS_W,
            height,
            rgba,
        },
        glyphs,
        scale,
    }
}

#[cfg(test)]
mod tests;
