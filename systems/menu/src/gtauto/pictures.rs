//! The disc art of GT Auto's pages: the pieces named `shop.*` in GT2's and GT3's menu art,
//! worked over once as they are read, and where each is drawn. The photos are shown in gray, so that two games' pictures
//! look like one set. Without the pieces (an install from before they had names) the page draws plain boxes.

use engine_render::Image;

use crate::draw::page::Page;
use crate::layout::Rgb;

/// What is done to a picture before it is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Tone {
    /// As it is.
    Plain,
    /// GT3's photo of a shop: cut to what is in focus, gray, from black to white.
    Photo,
    /// GT2's shop background, its orange buttons and dots out, the same way.
    Back,
    /// Gray, all of it.
    Gray,
    /// Light lines on a dark box: the lines alone, white.
    Light,
    /// The same without the lettering at the box's foot.
    LightTop,
    /// Dark lines on white: the lines alone, white.
    Dark,
}

/// The warm gray of the photos (times the brightness).
const WARM: [f32; 3] = [255.0, 236.0, 200.0];

fn luma(p: &[u8]) -> f32 {
    0.299 * f32::from(p[0]) + 0.587 * f32::from(p[1]) + 0.114 * f32::from(p[2])
}

/// The part `[x, y, w, h]` of `img` (inside it).
fn cut(img: &Image, [x, y, w, h]: [u32; 4]) -> Image {
    let (x, y) = (x.min(img.width), y.min(img.height));
    let (w, h) = (w.min(img.width - x), h.min(img.height - y));
    let row = |j: u32| {
        let a = ((j * img.width + x) * 4) as usize;
        img.rgba.get(a..a + (w * 4) as usize).unwrap_or(&[])
    };
    Image { width: w, height: h, rgba: (y..y + h).flat_map(row).copied().collect() }
}

/// The gray picture, its darkest hundredth black and its lightest white.
fn gray(mut img: Image) -> Image {
    let mut count = [0usize; 256];
    for p in img.rgba.chunks_exact(4) {
        count[luma(p) as usize & 255] += 1;
    }
    let part = img.rgba.len() / 400;
    // (the first level past the part, from either end)
    let past = |n: &mut usize, k: usize| {
        *n += count[k];
        *n > part
    };
    let (mut low, mut high) = (0, 0);
    let lo = (0..256).find(|&k| past(&mut low, k)).unwrap_or(0) as f32;
    let hi = (0..256).rev().find(|&k| past(&mut high, k)).unwrap_or(255) as f32;
    for p in img.rgba.chunks_exact_mut(4) {
        let v = ((luma(p) - lo) / (hi - lo).max(1.0) * 255.0).clamp(0.0, 255.0) as u8;
        p.copy_from_slice(&[v, v, v, 255]);
    }
    img
}

/// White, see-through by `f` of each texel.
fn lines(mut img: Image, f: impl Fn(&[u8]) -> f32) -> Image {
    for p in img.rgba.chunks_exact_mut(4) {
        let a = f(p).clamp(0.0, 255.0) as u8;
        p.copy_from_slice(&[255, 255, 255, a]);
    }
    img
}

pub(crate) fn toned(img: Image, tone: Tone) -> Image {
    match tone {
        Tone::Plain => img,
        Tone::Photo => gray(cut(&img, [70, 50, 500, 398])),
        Tone::Back => {
            let mut img = cut(&img, [0, 90, 512, 310]);
            for p in img.rgba.chunks_exact_mut(4) {
                let (hi, lo) = (p[0].max(p[1]).max(p[2]), p[0].min(p[1]).min(p[2]));
                if hi - lo > 24 {
                    p[..3].fill(0);
                }
            }
            gray(img)
        }
        Tone::Gray => gray(img),
        Tone::Light | Tone::LightTop => {
            let h = if tone == Tone::Light { img.height } else { img.height * 37 / 50 };
            let img = cut(&img, [2, 2, img.width.saturating_sub(4), h.saturating_sub(4)]);
            let ls = || img.rgba.chunks_exact(4).map(luma);
            let (lo, hi) = (ls().fold(255.0, f32::min) + 8.0, ls().fold(0.0, f32::max));
            lines(img, |p| (luma(p) - lo) / (hi - lo).max(1.0) * 255.0)
        }
        Tone::Dark => lines(img, |p| (255.0 - luma(p)) * f32::from(p[3]) / 255.0),
    }
}

/// How a picture sits in its box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Fit {
    /// All of it, in the middle.
    Inside,
    /// The box full, what is over cut off.
    Cover,
}

/// The box to draw a `w` x `h` picture over and the texels of it, for box `r`.
fn place(r: [f32; 4], fit: Fit, w: f32, h: f32) -> ([f32; 4], [f32; 4]) {
    let (kx, ky) = (r[2] / w.max(1.0), r[3] / h.max(1.0));
    match fit {
        Fit::Inside => {
            let k = kx.min(ky);
            let (dw, dh) = (w * k, h * k);
            ([r[0] + (r[2] - dw) * 0.5, r[1] + (r[3] - dh) * 0.5, dw, dh], [0.0, 0.0, w, h])
        }
        Fit::Cover => {
            let k = kx.max(ky);
            let (tw, th) = (r[2] / k, r[3] / k);
            (r, [(w - tw) * 0.5, (h - th) * 0.5, tw, th])
        }
    }
}

/// The piece `shop.name` over `r`, its texels times `color`. False: not installed.
pub(crate) fn draw(p: &mut Page<'_>, name: &str, tone: Tone, r: [f32; 4], fit: Fit, color: Rgb) -> bool {
    // (128: the texel as it is)
    let half = color.map(|c| (f32::from(c) * 128.0 / 255.0).round() as u8);
    p.smooth_art(&format!("shop.{name}"), &format!("{tone:?}"), |img| toned(img, tone), |w, h| place(r, fit, w, h), half)
}

/// A photo over `r` at brightness `k`, in the photos' warm gray.
pub(crate) fn photo(p: &mut Page<'_>, name: &str, tone: Tone, r: [f32; 4], k: f32) -> bool {
    draw(p, name, tone, r, Fit::Cover, WARM.map(|c| (c * k).clamp(0.0, 255.0) as u8))
}

#[cfg(test)]
mod tests;
