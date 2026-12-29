//! Supersampled input: a render at 3x (960x720 for 4:3, 1280x720 for 16:9) averaged down to the beam's line count.
//! Every beam line is the area mean of the 3x rows it covers, so edges are anti-aliased with no extra pass.
//!
//! - Vertically: box (area) average from the render's rows to the signal grid's lines: exact 3:1 for 240 lines from
//!   720, 2:1 for 360, 1:1 for native (720). Other ratios use fractional row weights (still an area mean).
//! - Horizontally the render stays at its width: the signal stage box-averages each pixel over its exact clock span
//!   (signal.rs) and the cable's bandwidth filters it, which is the horizontal average-down.
//! - The mean is taken in the tube's linear light (value ^ gamma) by default, so an edge averages to the brightness
//!   the eye would see, not a darker gamma-space mean; `Average::Signal` averages the voltages instead.
//! - Always progressive: 480i screens rendered at 3x become one progressive picture (no interlace).

#[cfg(test)]
use crate::tube::Frame;

/// The beam's line count per field.
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum SignalLines {
    /// 240 lines (the PS1's own 240p raster; 3:1 from a 3x render).
    L240,
    /// 360 lines (2:1 from a 3x render).
    L360,
    /// Every render row is a beam line (720 for a 3x render).
    Native,
}

/// What the mean of the rows is taken of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Average {
    /// Mean of value ^ gamma, back to a value (default).
    Linear,
    /// Mean of the values (the video voltages).
    Signal,
}

/// A render at `scale` x the source resolution (`w` x `h` RGB8) -> the signal-grid frame for the tube.
/// The picture's height in 240p lines is h / scale (h / scale / 2 for a 480-line screen).
#[cfg(test)]
pub(crate) fn to_signal(
    rgb: &[u8],
    w: usize,
    h: usize,
    scale: f64,
    lines: SignalLines,
    avg: Average,
    gamma: f32,
) -> Frame {
    let mut pic = h as f64 / scale;
    if pic >= 400.0 {
        pic /= 2.0;
    }
    let n = match lines {
        SignalLines::L240 => pic.round() as usize,
        SignalLines::L360 => (pic * 1.5).round() as usize,
        SignalLines::Native => h,
    }
    .max(1);
    let out = average_rows(rgb, w, h, n, avg, gamma);
    Frame {
        w,
        h: n,
        rgb: out,
        sx: scale,
        sy: n as f64 / pic,
    }
}

/// Area-average `h` rows down to `n` rows (n <= h; n = h copies).
pub fn average_rows(rgb: &[u8], w: usize, h: usize, n: usize, avg: Average, gamma: f32) -> Vec<u8> {
    if n == h {
        return rgb[..w * h * 3].to_vec();
    }
    let lut: Vec<f32> = (0..256)
        .map(|v| {
            if avg == Average::Linear {
                (v as f32 / 255.0).powf(gamma)
            } else {
                v as f32 / 255.0
            }
        })
        .collect();
    let inv = 1.0 / gamma;
    let mut out = vec![0u8; w * n * 3];
    let step = h as f64 / n as f64;
    let mut acc = vec![0.0f32; w * 3];
    for i in 0..n {
        let (a, b) = (i as f64 * step, (i + 1) as f64 * step);
        acc.iter_mut().for_each(|v| *v = 0.0);
        let mut y = a.floor() as usize;
        while (y as f64) < b - 1e-9 && y < h {
            let wt = ((y + 1) as f64).min(b) - (y as f64).max(a);
            let wt = (wt / step) as f32;
            let row = &rgb[y * w * 3..(y + 1) * w * 3];
            for (o, &v) in acc.iter_mut().zip(row) {
                *o += wt * lut[v as usize];
            }
            y += 1;
        }
        let dst = &mut out[i * w * 3..(i + 1) * w * 3];
        for (d, &v) in dst.iter_mut().zip(&acc) {
            let e = if avg == Average::Linear {
                v.max(0.0).powf(inv)
            } else {
                v
            };
            *d = (e * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
        }
    }
    out
}

#[cfg(test)]
mod tests;
