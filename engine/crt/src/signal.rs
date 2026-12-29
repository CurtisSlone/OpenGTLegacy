//! Signal stage: one line of a frame -> the analog video voltage the set receives, sampled at 8x the color
//! subcarrier (28.64 MHz), on the PS1's real clocks:
//! - GPU clock 53.693175 MHz = 15 x the NTSC subcarrier (3.579545 MHz);
//! - a line is 3413 GPU clocks (227.53 subcarrier cycles, so the color phase drifts 0.533 cycle per line and the
//!   pattern repeats every 15 lines / fields: the PS1's own dot crawl);
//! - a pixel lasts `divisor` GPU clocks (256 px: 10, 320: 8, 368: 7, 512: 5, 640: 4), so every mode spans about the
//!   same 2560 clocks and narrower modes get wider pixels on the tube.
//!
//! Samples are box-averaged over each pixel's exact clock span (the DAC holds a pixel for its whole duration), then
//! filtered like the chosen cable.

use crate::profile::{Cable, Profile};

pub(crate) const GPU_CLOCK_HZ: f64 = 53_693_175.0;
const FSC_HZ: f64 = GPU_CLOCK_HZ / 15.0;
/// Clocks per signal sample (8 samples per subcarrier cycle).
pub const CLOCKS_PER_SAMPLE: f64 = 15.0 / 8.0;
const SAMPLE_HZ: f64 = GPU_CLOCK_HZ / CLOCKS_PER_SAMPLE;
pub(crate) const LINE_CLOCKS: f64 = 3413.0;
/// The scanned (active) part of a line on the tube, in GPU clocks (about 52.4 us).
pub const SCAN_CLOCKS: f64 = 2816.0;
/// The scanned field height in lines (NTSC: about 242.5 active lines per field).
pub const SCAN_LINES: f64 = 243.0;
/// Lines from the start of a field to the first scanned line (vertical blanking).
pub const VBLANK_LINES: f64 = 17.0;

/// The PS1's dot clock divisor for a display width (the standard mode whose width is nearest).
fn dot_divisor(width: usize) -> u32 {
    let mut best = (u32::MAX, 8);
    for d in [10u32, 8, 7, 5, 4] {
        let err = (width as i64 * d as i64 - 2560).unsigned_abs() as u32;
        if err < best.0 {
            best = (err, d);
        }
    }
    best.1
}

/// The standard active span of a line (GPU clocks): every PS1 mode's width x divisor lands near it.
const ACTIVE_CLOCKS: f64 = 2560.0;

/// GPU clocks one pixel of a frame lasts. `sx` = frame pixels per source pixel (1 = a frame at source size: the
/// mode's dot divisor; 3 = a 3x supersampled render: a third of it). A width that is no PS1 mode (a widescreen
/// render, e.g. 1280 / 3 = 426.7 source pixels) spans the standard 2560 clocks: the wider picture is squeezed into
/// the same line (anamorphic), and a 16:9 tube shows it at its full width.
pub(crate) fn pixel_clocks(w: usize, sx: f64) -> f64 {
    if sx == 1.0 {
        return dot_divisor(w) as f64;
    }
    let nw = w as f64 / sx;
    let d = dot_divisor(nw.round() as usize) as f64;
    if (nw * d - ACTIVE_CLOCKS).abs() <= 0.05 * ACTIVE_CLOCKS {
        d / sx
    } else {
        ACTIVE_CLOCKS / w as f64
    }
}

/// Number of signal samples per scanned line.
pub fn samples_per_line() -> usize {
    (SCAN_CLOCKS / CLOCKS_PER_SAMPLE).ceil() as usize
}

/// Blackman-windowed sinc low-pass, unity DC gain.
fn lowpass(cut_hz: f64, taps: usize) -> Vec<f32> {
    let fc = (cut_hz / SAMPLE_HZ).min(0.49);
    let m = (taps - 1) as f64;
    let mut h: Vec<f64> = (0..taps)
        .map(|i| {
            let x = i as f64 - m / 2.0;
            let s = if x == 0.0 {
                2.0 * fc
            } else {
                (2.0 * std::f64::consts::PI * fc * x).sin() / (std::f64::consts::PI * x)
            };
            let w = 0.42 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / m).cos()
                + 0.08 * (4.0 * std::f64::consts::PI * i as f64 / m).cos();
            s * w
        })
        .collect();
    let sum: f64 = h.iter().sum();
    h.iter_mut().for_each(|v| *v /= sum);
    h.into_iter().map(|v| v as f32).collect()
}

/// Zero-phase FIR (taps centered), edges held at the end values.
fn fir(x: &[f32], h: &[f32], out: &mut [f32]) {
    let n = x.len() as isize;
    let r = (h.len() / 2) as isize;
    for i in 0..n {
        let mut acc = 0.0f32;
        for (k, &hk) in h.iter().enumerate() {
            let j = (i + k as isize - r).clamp(0, n - 1);
            acc += hk * x[j as usize];
        }
        out[i as usize] = acc;
    }
}

pub struct SignalStage {
    cable: Cable,
    luma: Vec<f32>,
    chroma: Vec<f32>,
    band_lo: Vec<f32>,
    band_hi: Vec<f32>,
    contrast: f32,
}

impl SignalStage {
    /// The FIR taps (the GPU path runs the same filters): luma / video, chroma, band low, band high.
    pub fn taps(&self) -> [&[f32]; 4] {
        [&self.luma, &self.chroma, &self.band_lo, &self.band_hi]
    }

    pub(crate) fn new(p: &Profile) -> SignalStage {
        SignalStage {
            cable: p.cable,
            luma: lowpass(p.video_bw, 31),
            chroma: lowpass(p.chroma_bw, 81),
            band_lo: lowpass(FSC_HZ - p.notch_half, 61),
            band_hi: lowpass(FSC_HZ + p.notch_half, 61),
            contrast: p.contrast,
        }
    }

    /// Turn one frame row (`w` RGB8 pixels) into `samples_per_line()` voltage samples per channel (planar R, G, B in
    /// `out`, each 0..1 nominal). `global_line` counts lines since power-on (sets the subcarrier phase). `div` =
    /// GPU clocks per pixel ([`pixel_clocks`]; a frame at source size: the mode's dot divisor).
    #[allow(clippy::needless_range_loop, reason = "one counter indexes several planes; the sum order stays")]
    pub(crate) fn line(&self, row: &[u8], w: usize, div: f64, global_line: u64, out: &mut [Vec<f32>; 3]) {
        let n = samples_per_line();
        let active = w as f64 * div;
        let start = (SCAN_CLOCKS - active) / 2.0;
        for c in 0..3 {
            out[c].clear();
            out[c].resize(n, 0.0);
        }
        // box-average each sample's clock span over the held pixels
        for s in 0..n {
            let a = s as f64 * CLOCKS_PER_SAMPLE - start;
            let b = a + CLOCKS_PER_SAMPLE;
            if b <= 0.0 || a >= active {
                continue;
            }
            let (a, b) = (a.max(0.0), b.min(active));
            let mut acc = [0.0f64; 3];
            let mut p = (a / div).floor() as usize;
            let mut t = a;
            while t < b - 1e-9 && p < w {
                let e = ((p + 1) as f64 * div).min(b);
                let wt = e - t;
                for c in 0..3 {
                    acc[c] += wt * row[p * 3 + c] as f64;
                }
                t = e;
                p += 1;
            }
            for c in 0..3 {
                out[c][s] = (acc[c] / CLOCKS_PER_SAMPLE / 255.0) as f32 * self.contrast;
            }
        }
        match self.cable {
            Cable::Rgb => {
                let mut tmp = vec![0.0f32; n];
                for c in 0..3 {
                    fir(&out[c], &self.luma, &mut tmp);
                    out[c].copy_from_slice(&tmp);
                }
            }
            Cable::SVideo | Cable::Composite => {
                let mut y = vec![0.0f32; n];
                let mut i = vec![0.0f32; n];
                let mut q = vec![0.0f32; n];
                for s in 0..n {
                    let (r, g, b) = (out[0][s], out[1][s], out[2][s]);
                    y[s] = 0.299 * r + 0.587 * g + 0.114 * b;
                    i[s] = 0.596 * r - 0.274 * g - 0.322 * b;
                    q[s] = 0.211 * r - 0.523 * g + 0.312 * b;
                }
                let mut y2 = vec![0.0f32; n];
                let mut i2 = vec![0.0f32; n];
                let mut q2 = vec![0.0f32; n];
                if self.cable == Cable::SVideo {
                    fir(&y, &self.luma, &mut y2);
                    fir(&i, &self.chroma, &mut i2);
                    fir(&q, &self.chroma, &mut q2);
                } else {
                    // encoder: chroma QAM on the subcarrier; phase from the PS1 line clock (3413 clocks = 227.53 cycles)
                    let line_clock = global_line as f64 * LINE_CLOCKS;
                    let phase = |s: usize| {
                        let cyc = (line_clock + 300.0 + s as f64 * CLOCKS_PER_SAMPLE) / 15.0;
                        2.0 * std::f64::consts::PI * cyc.fract()
                    };
                    let comp: Vec<f32> = (0..n)
                        .map(|s| {
                            let ph = phase(s);
                            y[s] + i[s] * ph.cos() as f32 + q[s] * ph.sin() as f32
                        })
                        .collect();
                    // decoder: band pass around the subcarrier = chroma, the rest (notch) = luma
                    let mut lo = vec![0.0f32; n];
                    let mut hi = vec![0.0f32; n];
                    fir(&comp, &self.band_lo, &mut lo);
                    fir(&comp, &self.band_hi, &mut hi);
                    let chroma: Vec<f32> = (0..n).map(|s| hi[s] - lo[s]).collect();
                    let notched: Vec<f32> = (0..n).map(|s| comp[s] - chroma[s]).collect();
                    fir(&notched, &self.luma, &mut y2);
                    let di: Vec<f32> = (0..n).map(|s| 2.0 * chroma[s] * phase(s).cos() as f32).collect();
                    let dq: Vec<f32> = (0..n).map(|s| 2.0 * chroma[s] * phase(s).sin() as f32).collect();
                    fir(&di, &self.chroma, &mut i2);
                    fir(&dq, &self.chroma, &mut q2);
                }
                for s in 0..n {
                    let (yy, ii, qq) = (y2[s], i2[s], q2[s]);
                    out[0][s] = yy + 0.956 * ii + 0.621 * qq;
                    out[1][s] = yy - 0.272 * ii - 0.647 * qq;
                    out[2][s] = yy - 1.106 * ii + 1.703 * qq;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
