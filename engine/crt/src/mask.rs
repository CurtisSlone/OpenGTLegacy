//! Mask stage: where on the glass each gun's light can land. Built once per display size as a per-pixel, per-channel
//! transmission (area-sampled, so a 3 px period draws without aliasing), normalized to mean 1 per channel so the mask
//! moves light around instead of dimming it.

use crate::profile::{MaskKind, Profile};

/// Fraction of [x0, x1) covered by the periodic interval [start, start + width) (mod period).
fn periodic_cover(x0: f64, x1: f64, period: f64, start: f64, width: f64) -> f64 {
    let cum = |t: f64| {
        let u = t - start;
        let k = (u / period).floor();
        let r = u - k * period;
        k * width + r.min(width)
    };
    (cum(x1) - cum(x0)) / (x1 - x0)
}

/// The mask of one display size.
pub struct Mask {
    /// Transmission per pixel, planar: [c][y * w + x].
    pub t: [Vec<f32>; 3],
    /// The period actually drawn (display pixels).
    pub(crate) period_px: f32,
}

impl Mask {
    #[allow(clippy::needless_range_loop, reason = "one counter indexes several planes; the sum order stays")]
    pub(crate) fn build(p: &Profile, w: usize, h: usize) -> Mask {
        let period = (w as f32 / p.mask_triads.max(1.0)).max(p.mask_min_px) as f64;
        let fill = p.mask_fill.clamp(0.05, 1.0) as f64;
        let fill_v = p.mask_fill_v.clamp(0.05, 1.0) as f64;
        let mut t = [vec![0.0f32; w * h], vec![0.0f32; w * h], vec![0.0f32; w * h]];
        const SS: usize = 4;
        match p.mask {
            MaskKind::Grille => {
                // vertical stripes only: one row, copied
                for c in 0..3 {
                    let sw = period / 3.0 * fill;
                    let st = (c as f64 + (1.0 - fill) / 2.0) * period / 3.0;
                    let row: Vec<f32> = (0..w)
                        .map(|x| periodic_cover(x as f64, x as f64 + 1.0, period, st, sw) as f32)
                        .collect();
                    for y in 0..h {
                        t[c][y * w..(y + 1) * w].copy_from_slice(&row);
                    }
                }
            }
            MaskKind::Slot | MaskKind::Cell => {
                let cell = p.mask == MaskKind::Cell;
                let rgb = !cell || p.cell_rgb >= 0.5;
                // slot: vertical period 2 x pitch, neighbors staggered half a period; cell: square grid, no stagger
                let vper = if cell { period } else { 2.0 * period };
                for y in 0..h {
                    for x in 0..w {
                        let mut acc = [0.0f64; 3];
                        for sy in 0..SS {
                            for sx in 0..SS {
                                let fx = x as f64 + (sx as f64 + 0.5) / SS as f64;
                                let fy = y as f64 + (sy as f64 + 0.5) / SS as f64;
                                let col = (fx / period).floor();
                                let ux = fx / period - col;
                                let stagger = if cell { 0.0 } else { (col.rem_euclid(2.0)) * 0.5 };
                                let uy = (fy / vper + stagger).fract();
                                if uy >= fill_v {
                                    continue;
                                }
                                if rgb {
                                    let c = ((ux * 3.0).floor() as usize).min(2);
                                    let us = ux * 3.0 - c as f64;
                                    if (us - 0.5).abs() < fill / 2.0 {
                                        acc[c] += 1.0;
                                    }
                                } else if ux < fill {
                                    for a in &mut acc {
                                        *a += 1.0;
                                    }
                                }
                            }
                        }
                        for c in 0..3 {
                            t[c][y * w + x] = (acc[c] / (SS * SS) as f64) as f32;
                        }
                    }
                }
            }
        }
        let s = p.mask_strength.clamp(0.0, 1.0);
        for plane in t.iter_mut() {
            let mean = plane.iter().map(|&v| v as f64).sum::<f64>() / plane.len() as f64;
            let inv = if mean > 0.0 { 1.0 / mean as f32 } else { 1.0 };
            plane.iter_mut().for_each(|v| *v = (1.0 - s) + s * *v * inv);
        }
        Mask {
            t,
            period_px: period as f32,
        }
    }
}

impl Mask {
    /// The smallest tile (tx, ty) the mask repeats with exactly (the GPU keeps only the tile), searched up to
    /// 64 x 64 display pixels; (w, h) when there is none (a period that is not a whole number of pixels).
    pub fn tile(&self, w: usize, h: usize) -> (usize, usize) {
        let rep_x = |tx: usize| {
            (0..3).all(|c| (0..h).all(|y| (tx..w).all(|x| self.t[c][y * w + x] == self.t[c][y * w + x - tx])))
        };
        let rep_y = |ty: usize| {
            (0..3).all(|c| (ty..h).all(|y| (0..w).all(|x| self.t[c][y * w + x] == self.t[c][(y - ty) * w + x])))
        };
        let tx = (1..=64.min(w)).find(|&t| rep_x(t)).unwrap_or(w);
        let ty = (1..=64.min(h)).find(|&t| rep_y(t)).unwrap_or(h);
        (tx, ty)
    }
}

#[cfg(test)]
mod tests;
