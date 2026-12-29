//! The course's sky probe (COAT): what a car's clear coat reflects of the sky, built once per
//! course at load and drawn by `engine_render::probe` (the coat) beside the live cube.
//!
//! * [`SkyDome`] (read with the course's look, [`crate::CourseLook::dome`]): the painted sky (the camera-centered
//!   items, their texels times their vertex colors) over a cube of [`PROBE_SIZE`] px faces; where no sky item
//!   covers a direction, the horizon's fills (GT1 / GT2), else the mean sky above the horizon and
//!   [`GROUND_SHARE`] of it below.
//! * [`SkyProbe::build`] (per course and car light, [`crate::SkyLight`]): the dome with the sun added by day and at
//!   dusk (a soft spot toward the sun the cars are lit from, [`SUN_SPOT_DEG`]), half of it blurred
//!   ([`BLUR_SIGMA_DEG`], legacy's soft map), in shown units (times the course's exposure), as an RGBA8 strip.
//!
//! Deterministic: no randomness, no threads, a fixed tap pattern.

use engine_render::Image;
use engine_render::probe::{dir_of, face_of};

use crate::skylight::Sun;

/// The probe's face size (px).
pub const PROBE_SIZE: u32 = 64;
/// Below the horizon with no fill: this share of the mean sky (a ground stand-in).
pub const GROUND_SHARE: f32 = 0.35;
/// The sun spot's angular radius (degrees: its light falls to 1 / e there) and its peak (shown units, before the
/// clamp at 1).
pub const SUN_SPOT_DEG: f32 = 4.0;
pub const SUN_PEAK: f32 = 1.0;
/// The blurred half: a Gaussian of this sigma (degrees), legacy's soft map (sigma 2.5 texels of 128 on GT2's
/// sphere map: about 5 degrees of reflected view); the probe is half sharp, half blurred.
pub const BLUR_SIGMA_DEG: f32 = 5.0;
pub const BLUR_MIX: f32 = 0.5;

/// The painted sky over a cube of directions (unexposed: the texels as stored times the vertex colors).
#[derive(Clone, PartialEq)]
pub struct SkyDome {
    pub size: u32,
    /// Per texel (face, row, column) its color, holes filled.
    pub texels: Vec<[f32; 3]>,
    /// The share of directions a sky item covers.
    pub covered: f32,
    /// The course's exposure (GT4: 2).
    pub exposure: f32,
    /// How long the dome took to read (ms).
    pub ms: f32,
}

impl std::fmt::Debug for SkyDome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "SkyDome({} px, {:.0} % covered, exposure {}, {:.1} ms)",
            self.size,
            self.covered * 100.0,
            self.exposure,
            self.ms
        )
    }
}

fn luma(c: [f32; 3]) -> f32 {
    0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]
}

fn unit(d: [f32; 3]) -> [f32; 3] {
    let r = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if r > 1e-12 { d.map(|x| x / r) } else { [0.0, 1.0, 0.0] }
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

impl SkyDome {
    /// The dome of `texels` covered by `cover` (per texel, 0..1), its holes filled from `horizon` or the sky.
    pub fn new(
        size: u32,
        mut texels: Vec<[f32; 3]>,
        cover: Vec<f32>,
        horizon: Option<engine_render::Horizon>,
        exposure: f32,
        ms: f32,
    ) -> SkyDome {
        let n = size as usize;
        let up_of = |o: usize| {
            let f = o / (n * n);
            let (y, x) = ((o / n) % n, o % n);
            dir_of(f, (x as f32 + 0.5) / n as f32, (y as f32 + 0.5) / n as f32)[1] >= 0.0
        };
        // the mean sky above the horizon (weighted by coverage)
        let (mut sum, mut w) = ([0.0f32; 3], 0.0f32);
        for (o, (t, c)) in texels.iter().zip(&cover).enumerate() {
            if *c > 0.0 && up_of(o) {
                for k in 0..3 {
                    sum[k] += t[k] * c;
                }
                w += c;
            }
        }
        let mean = if w > 0.0 { sum.map(|x| x / w) } else { [0.5, 0.6, 0.7] };
        let above = horizon.map_or(mean, |h| h.above);
        let below = horizon.map_or(mean.map(|x| x * GROUND_SHARE), |h| h.below);
        for (o, t) in texels.iter_mut().enumerate() {
            let c = cover.get(o).copied().unwrap_or(0.0);
            let fill = if up_of(o) { above } else { below };
            *t = std::array::from_fn(|k| t[k] * c + fill[k] * (1.0 - c));
        }
        let covered = if cover.is_empty() {
            0.0
        } else {
            cover.iter().sum::<f32>() / cover.len() as f32
        };
        SkyDome {
            size,
            texels,
            covered,
            exposure,
            ms,
        }
    }

    /// The dome along `d` (nearest texel).
    pub fn at(&self, d: [f32; 3]) -> [f32; 3] {
        let n = self.size as usize;
        let (f, u, v) = face_of(d);
        let x = ((u * n as f32) as usize).min(n - 1);
        let y = ((v * n as f32) as usize).min(n - 1);
        self.texels.get((f * n + y) * n + x).copied().unwrap_or([0.0; 3])
    }

    /// The mean luma above the horizon (the census).
    pub fn mean_luma(&self) -> f32 {
        let n = self.size as usize;
        let mut s = 0.0;
        let mut k = 0;
        for (o, t) in self.texels.iter().enumerate() {
            let f = o / (n * n);
            let (y, x) = ((o / n) % n, o % n);
            if dir_of(f, (x as f32 + 0.5) / n as f32, (y as f32 + 0.5) / n as f32)[1] >= 0.0 {
                s += luma(*t);
                k += 1;
            }
        }
        if k > 0 { s / k as f32 } else { 0.0 }
    }
}

/// A course's sky probe as the renderer takes it: six faces in a strip ([`engine_render::probe::FACES`]), RGBA8,
/// shown units.
#[derive(Clone, Debug)]
pub struct SkyProbe {
    pub size: u32,
    pub image: Image,
    /// How long the build took (ms; the dome not counted: [`SkyDome::ms`]).
    pub ms: f32,
}

/// The blur's taps: (tangent x, tangent y, weight), a fixed sunflower pattern within 2 sigma.
fn taps() -> Vec<(f32, f32, f32)> {
    const N: usize = 24;
    let sigma = BLUR_SIGMA_DEG.to_radians();
    let golden = std::f32::consts::PI * (3.0 - 5f32.sqrt());
    let mut out = vec![(0.0, 0.0, 1.0)];
    for i in 1..N {
        let r = 2.0 * sigma * (i as f32 / (N - 1) as f32).sqrt();
        let a = golden * i as f32;
        out.push((
            r.tan() * a.cos(),
            r.tan() * a.sin(),
            (-(r * r) / (2.0 * sigma * sigma)).exp(),
        ));
    }
    out
}

impl SkyProbe {
    /// The probe of `dome` with `sun` (by day and at dusk the course's: [`crate::SkyLight::shining`]).
    pub fn build(dome: &SkyDome, sun: Option<&Sun>) -> SkyProbe {
        let t0 = std::time::Instant::now();
        let n = dome.size as usize;
        let sun = sun.map(|s| {
            let c = s.color;
            let m = c[0].max(c[1]).max(c[2]).max(1.0);
            (unit(s.toward), c.map(|x| x / m * SUN_PEAK))
        });
        let k = 1.0 - SUN_SPOT_DEG.to_radians().cos();
        let radiance = |d: [f32; 3]| -> [f32; 3] {
            let mut c = dome.at(d);
            if let Some((t, s)) = sun {
                let g = ((dot(unit(d), t) - 1.0) / k).exp();
                for i in 0..3 {
                    c[i] += s[i] * g / dome.exposure;
                }
            }
            c
        };
        let taps = taps();
        let wsum: f32 = taps.iter().map(|t| t.2).sum();
        let mut rgba = vec![0u8; 6 * n * n * 4];
        for f in 0..6 {
            for y in 0..n {
                for x in 0..n {
                    let d = unit(dir_of(f, (x as f32 + 0.5) / n as f32, (y as f32 + 0.5) / n as f32));
                    let a = if d[1].abs() < 0.9 {
                        [0.0, 1.0, 0.0]
                    } else {
                        [1.0, 0.0, 0.0]
                    };
                    let t1 = unit([
                        d[1] * a[2] - d[2] * a[1],
                        d[2] * a[0] - d[0] * a[2],
                        d[0] * a[1] - d[1] * a[0],
                    ]);
                    let t2 = [
                        d[1] * t1[2] - d[2] * t1[1],
                        d[2] * t1[0] - d[0] * t1[2],
                        d[0] * t1[1] - d[1] * t1[0],
                    ];
                    let sharp = radiance(d);
                    let mut blur = [0.0f32; 3];
                    for &(tx, ty, w) in &taps {
                        let c = radiance(std::array::from_fn(|i| d[i] + tx * t1[i] + ty * t2[i]));
                        for i in 0..3 {
                            blur[i] += c[i] * w;
                        }
                    }
                    let o = ((y * 6 * n) + f * n + x) * 4;
                    for i in 0..3 {
                        let v = (sharp[i] + (blur[i] / wsum - sharp[i]) * BLUR_MIX) * dome.exposure;
                        rgba[o + i] = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                    }
                    rgba[o + 3] = 255;
                }
            }
        }
        SkyProbe {
            size: dome.size,
            image: Image {
                width: 6 * dome.size,
                height: dome.size,
                rgba,
            },
            ms: t0.elapsed().as_secs_f32() * 1000.0,
        }
    }
}

#[cfg(test)]
mod tests;
