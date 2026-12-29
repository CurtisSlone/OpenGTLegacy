//! RGBA8 pictures: PNG files in and out, resampling, and the pixel tests the shots use.

use std::path::Path;

#[derive(Clone, Debug, PartialEq)]
pub struct Rgba {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

impl Rgba {
    pub fn new(w: u32, h: u32, fill: [u8; 4]) -> Rgba {
        Rgba {
            w,
            h,
            px: fill.repeat((w * h) as usize),
        }
    }

    pub fn at(&self, x: u32, y: u32) -> [u8; 4] {
        let o = ((y * self.w + x) * 4) as usize;
        [self.px[o], self.px[o + 1], self.px[o + 2], self.px[o + 3]]
    }

    pub fn set(&mut self, x: u32, y: u32, c: [u8; 4]) {
        let o = ((y * self.w + x) * 4) as usize;
        self.px[o..o + 4].copy_from_slice(&c);
    }

    pub fn pixels(&self) -> impl Iterator<Item = [u8; 4]> + '_ {
        self.px.chunks_exact(4).map(|p| [p[0], p[1], p[2], p[3]])
    }

    /// Resampled to `w` x `h` (each output pixel the mean of the source pixels it covers; a box filter, so a
    /// downscale by 2 averages 2 x 2 blocks).
    pub fn resized(&self, w: u32, h: u32) -> Rgba {
        if (w, h) == (self.w, self.h) {
            return self.clone();
        }
        let mut out = Rgba::new(w, h, [0, 0, 0, 255]);
        let (sx, sy) = (self.w as f32 / w as f32, self.h as f32 / h as f32);
        for y in 0..h {
            let (y0, y1) = (
                (y as f32 * sy) as u32,
                (((y + 1) as f32 * sy).ceil() as u32).min(self.h),
            );
            for x in 0..w {
                let (x0, x1) = (
                    (x as f32 * sx) as u32,
                    (((x + 1) as f32 * sx).ceil() as u32).min(self.w),
                );
                let mut acc = [0u32; 4];
                let mut n = 0;
                for yy in y0..y1.max(y0 + 1) {
                    for xx in x0..x1.max(x0 + 1) {
                        let p = self.at(xx.min(self.w - 1), yy.min(self.h - 1));
                        for k in 0..4 {
                            acc[k] += u32::from(p[k]);
                        }
                        n += 1;
                    }
                }
                out.set(x, y, acc.map(|a| (a / n.max(1)) as u8));
            }
        }
        out
    }

    /// `other` drawn into this picture at (x, y), clipped.
    pub fn blit(&mut self, other: &Rgba, x: u32, y: u32) {
        for yy in 0..other.h {
            for xx in 0..other.w {
                if x + xx < self.w && y + yy < self.h {
                    self.set(x + xx, y + yy, other.at(xx, yy));
                }
            }
        }
    }
}

/// The background that shows holes: magenta.
pub const BG: [u8; 4] = [255, 0, 255, 255];

/// A pixel showing the background: the magenta hue at any brightness (exactly it; it tinted by an additive pass, a
/// reflection over a hole; or it darkened by a blended shadow or glass): red and blue close, green well under both.
pub fn shows_bg(p: [u8; 4]) -> bool {
    let (r, g, b) = (i32::from(p[0]), i32::from(p[1]), i32::from(p[2]));
    let lo = r.min(b);
    lo >= 40 && (r - b).abs() <= (r.max(b) / 5).max(24) && g * 2 + 20 <= lo
}

pub fn read_png(path: &Path) -> Result<Rgba, String> {
    let (w, h, px) = engine_ui::shot::load_png(path)?;
    Ok(Rgba { w, h, px })
}

pub fn write_png(path: &Path, img: &Rgba) -> Result<(), String> {
    crate::common::write_png(path, img.w, img.h, &img.px)
}

/// Two same-sized pictures compared: the share of pixels whose largest channel difference passes `step`, and the
/// mean absolute channel difference.
pub fn diff(a: &Rgba, b: &Rgba, step: u8) -> Option<(f64, f64)> {
    if (a.w, a.h) != (b.w, b.h) {
        return None;
    }
    let mut changed = 0u64;
    let mut sum = 0u64;
    for (p, q) in a.pixels().zip(b.pixels()) {
        let d = (0..3).map(|k| p[k].abs_diff(q[k])).max().unwrap_or(0);
        if d > step {
            changed += 1;
        }
        sum += (0..3).map(|k| u64::from(p[k].abs_diff(q[k]))).sum::<u64>();
    }
    let n = u64::from(a.w * a.h).max(1);
    Some((changed as f64 / n as f64, sum as f64 / (n * 3) as f64))
}

/// The difference picture: `now` dimmed to gray, changed pixels red (brighter the more they changed).
pub fn diff_picture(base: &Rgba, now: &Rgba, step: u8) -> Rgba {
    let mut out = Rgba::new(now.w, now.h, [0, 0, 0, 255]);
    for y in 0..now.h {
        for x in 0..now.w {
            let q = now.at(x, y);
            let gray = ((u32::from(q[0]) + u32::from(q[1]) + u32::from(q[2])) / 9) as u8;
            let c = if x < base.w && y < base.h {
                let p = base.at(x, y);
                let d = (0..3).map(|k| p[k].abs_diff(q[k])).max().unwrap_or(0);
                if d > step {
                    [255, (255 - d).min(200) / 2, 0, 255]
                } else {
                    [gray, gray, gray, 255]
                }
            } else {
                [255, 0, 0, 255]
            };
            out.set(x, y, c);
        }
    }
    out
}

/// A picture's foreground: not its background color. The background is the median of the four corners; a pixel
/// within `tol` of it in every channel is background, and on a magenta background so is a darkened magenta (a
/// flat shadow on a floor).
pub fn foreground(img: &Rgba, tol: u8) -> Vec<bool> {
    let corners = [
        img.at(0, 0),
        img.at(img.w - 1, 0),
        img.at(0, img.h - 1),
        img.at(img.w - 1, img.h - 1),
    ];
    let bg: [u8; 4] = std::array::from_fn(|k| {
        let mut v: Vec<u8> = corners.iter().map(|c| c[k]).collect();
        v.sort_unstable();
        v[1]
    });
    let magenta = shows_bg(bg);
    img.pixels()
        .map(|p| {
            let near = (0..3).all(|k| p[k].abs_diff(bg[k]) <= tol);
            let shadow = magenta && p[0].abs_diff(p[2]) <= 24 && u32::from(p[1]) * 3 < u32::from(p[0]) && p[0] > 30;
            !(near || shadow)
        })
        .collect()
}

/// Intersection over union of two masks.
pub fn iou(a: &[bool], b: &[bool]) -> f64 {
    let (mut i, mut u) = (0u64, 0u64);
    for (x, y) in a.iter().zip(b) {
        i += u64::from(*x && *y);
        u += u64::from(*x || *y);
    }
    if u == 0 { 1.0 } else { i as f64 / u as f64 }
}

/// The mean absolute difference of 16 x 12 tile luma means (0..255): how far two views of a course are apart in
/// their large shapes, light and sky, ignoring fine detail.
pub fn tile_luma_mad(a: &Rgba, b: &Rgba) -> f64 {
    let tiles = |img: &Rgba| -> Vec<f64> {
        let (tw, th) = (16u32, 12u32);
        let mut acc = vec![(0.0f64, 0u32); (tw * th) as usize];
        for y in 0..img.h {
            for x in 0..img.w {
                let p = img.at(x, y);
                let l = 0.299 * f64::from(p[0]) + 0.587 * f64::from(p[1]) + 0.114 * f64::from(p[2]);
                let t = ((y * th / img.h) * tw + x * tw / img.w) as usize;
                acc[t].0 += l;
                acc[t].1 += 1;
            }
        }
        acc.into_iter().map(|(s, n)| s / f64::from(n.max(1))).collect()
    };
    let (x, y) = (tiles(a), tiles(b));
    x.iter().zip(&y).map(|(p, q)| (p - q).abs()).sum::<f64>() / x.len() as f64
}

#[cfg(test)]
mod tests;
