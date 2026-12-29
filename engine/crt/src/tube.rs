//! The tube: beam, mask, persistent phosphor, glass, and the mapping to an sRGB display.
//!
//! Order of the model (one field at a time, state kept between fields):
//! 1. signal: every frame line -> analog voltage at 28.64 MHz (signal.rs), then the tube's gamma -> beam current;
//! 2. beam: each gun's spot sweeps the line; its size grows with its current (blooming). Horizontally the sweep is
//!    an area-normalized splat; vertically the spot profile (super-Gaussian) spreads the line over the display rows,
//!    so dark gaps appear between 240p lines when the spot is smaller than the line pitch;
//! 3. glass geometry: curvature warps where the beam lands;
//! 4. mask: only the light that lands on matching phosphor counts (mask.rs);
//! 5. phosphor: a line excited at time t emits exp(-dt/tau) shaped light from t on (a fast part and a slow tail per
//!    color); the output of a window [a, b) is the light integrated over it. The fast part (tens of microseconds)
//!    is emitted in the window it was excited in (what spills past the window end goes to the next one). The tail is
//!    the persistent buffer: it lives in phosphor.rs at mask-cell resolution and reduced depth, carries over to the
//!    next window and field, and is never reset between frames. Windows: 1 per field (60 Hz) or 2 (120 Hz, the cap:
//!    each 120 Hz frame shows the half of the field the beam drew in it, plus the tails);
//! 6. glass optics: glow (small diffusion) and halation (wide scatter in the faceplate), rounded corners;
//! 7. display: phosphor primaries -> sRGB primaries, exposure, highlight knee, sRGB encoding.
//!
//! All CPU, deterministic (fixed loop order per pixel; threads only split independent rows, and the calling thread
//! does them alone when no thread can start).

use crate::mask::Mask;
use crate::phosphor::{CellState, Depth};
use crate::profile::{Primaries, Profile, REC709};
use crate::signal::{self, SignalStage};

/// A frame for the tube, RGB8 `w` x `h`, always progressive: a signal-grid frame (supersample.rs), a
/// high-resolution render averaged down to the beam's line count. `sx` = frame pixels per source pixel across
/// (a source pixel: one pixel of a PS1 video mode, the unit of the signal's clocks), `sy` = frame rows (beam
/// lines) per 240p line (1 = 240 lines, 1.5 = 360, 3 = 720).
#[derive(Clone)]
pub struct Frame {
    pub w: usize,
    pub h: usize,
    pub rgb: Vec<u8>,
    pub sx: f64,
    pub sy: f64,
}

impl Frame {
    /// Beam lines per field (every frame is progressive).
    pub(crate) fn lines(&self) -> usize {
        self.h
    }

    /// Line pitch in 240p line units.
    pub fn pitch(&self) -> f64 {
        1.0 / self.sy
    }

    /// GPU clocks per frame pixel.
    pub fn clocks(&self) -> f64 {
        signal::pixel_clocks(self.w, self.sx)
    }
}

pub type Planes = [Vec<f32>; 3];

/// See [`Tube::timing_tables`].
pub struct TimingTables {
    /// Per channel, per display row: (window, remaining share of the fast part at the window's end).
    pub rows: [Vec<(usize, f32)>; 3],
    /// Per channel, per cell row: (window, remaining share of the tail's excitation at the window's end).
    pub crow: [Vec<(usize, f32)>; 3],
    /// Per channel: the tail's decay over one window.
    pub dw: [f32; 3],
}

/// See [`Tube::geometry`]: the visible window (first clock / first line, pixels per clock / per line pitch) and
/// the integral of the vertical spot profile.
#[derive(Clone, Copy, Debug)]
pub struct Geometry {
    pub x0c: f64,
    pub y0l: f64,
    pub ppc: f64,
    pub ppl: f64,
    pub spot_area: f32,
}

fn planes(n: usize) -> Planes {
    [vec![0.0; n], vec![0.0; n], vec![0.0; n]]
}

/// Split `buf` (rows of `w`) over `threads` scoped threads; `f(y, row)` fills one row. A thread that cannot start
/// leaves its rows to the others (the calling thread at least): each row is computed alone, so the same numbers.
fn par_rows<F: Fn(usize, &mut [f32]) + Sync>(buf: &mut [f32], w: usize, threads: usize, f: F) {
    let h = buf.len() / w;
    let per = h.div_ceil(threads.max(1)).max(1);
    let chunks: Vec<(usize, &mut [f32])> = buf.chunks_mut(per * w).enumerate().collect();
    engine_core::par::each(chunks, threads, |(i, chunk)| {
        for (j, row) in chunk.chunks_mut(w).enumerate() {
            f(i * per + j, row);
        }
    });
}

/// Separable blur approximating a Gaussian of `sigma` px (three box passes), zero outside the screen.
#[allow(clippy::needless_range_loop, reason = "one counter indexes several planes; the sum order stays")]
fn blur(src: &[f32], w: usize, h: usize, sigma: f32, threads: usize) -> Vec<f32> {
    let r = ((((4.0 * sigma * sigma + 1.0).sqrt() - 1.0) / 2.0).round() as usize).max(1);
    let mut a = src.to_vec();
    let mut tmp = vec![0.0f32; w.max(h)];
    for _ in 0..3 {
        // horizontal
        par_rows(&mut a, w, threads, |_, row| {
            let mut out = vec![0.0f32; w];
            let mut acc = 0.0f32;
            for x in 0..=r.min(w - 1) {
                acc += row[x];
            }
            let norm = 1.0 / (2 * r + 1) as f32;
            for x in 0..w {
                out[x] = acc * norm;
                if x + r + 1 < w {
                    acc += row[x + r + 1];
                }
                if x >= r {
                    acc -= row[x - r];
                }
            }
            row.copy_from_slice(&out);
        });
        // vertical, column running sums
        let norm = 1.0 / (2 * r + 1) as f32;
        let mut acc = vec![0.0f32; w];
        for y in 0..=r.min(h - 1) {
            for x in 0..w {
                acc[x] += a[y * w + x];
            }
        }
        let mut out = vec![0.0f32; w * h];
        for y in 0..h {
            for x in 0..w {
                out[y * w + x] = acc[x] * norm;
            }
            if y + r + 1 < h {
                let o = (y + r + 1) * w;
                for x in 0..w {
                    acc[x] += a[o + x];
                }
            }
            if y >= r {
                let o = (y - r) * w;
                for x in 0..w {
                    acc[x] -= a[o + x];
                }
            }
        }
        a = out;
        let _ = &mut tmp;
    }
    a
}

fn xyz_matrix(p: &Primaries) -> [[f64; 3]; 3] {
    let col = |(x, y): (f64, f64)| [x / y, 1.0, (1.0 - x - y) / y];
    let (r, g, b, w) = (col(p.r), col(p.g), col(p.b), col(p.white));
    let m = [[r[0], g[0], b[0]], [r[1], g[1], b[1]], [r[2], g[2], b[2]]];
    let inv = inv3(&m);
    let s = [
        inv[0][0] * w[0] + inv[0][1] * w[1] + inv[0][2] * w[2],
        inv[1][0] * w[0] + inv[1][1] * w[1] + inv[1][2] * w[2],
        inv[2][0] * w[0] + inv[2][1] * w[1] + inv[2][2] * w[2],
    ];
    let mut o = m;
    for row in &mut o {
        for c in 0..3 {
            row[c] *= s[c];
        }
    }
    o
}

fn inv3(m: &[[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
    let d = 1.0 / det;
    [
        [
            (m[1][1] * m[2][2] - m[1][2] * m[2][1]) * d,
            (m[0][2] * m[2][1] - m[0][1] * m[2][2]) * d,
            (m[0][1] * m[1][2] - m[0][2] * m[1][1]) * d,
        ],
        [
            (m[1][2] * m[2][0] - m[1][0] * m[2][2]) * d,
            (m[0][0] * m[2][2] - m[0][2] * m[2][0]) * d,
            (m[0][2] * m[1][0] - m[0][0] * m[1][2]) * d,
        ],
        [
            (m[1][0] * m[2][1] - m[1][1] * m[2][0]) * d,
            (m[0][1] * m[2][0] - m[0][0] * m[2][1]) * d,
            (m[0][0] * m[1][1] - m[0][1] * m[1][0]) * d,
        ],
    ]
}

fn mul3(a: &[[f64; 3]; 3], b: &[[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let mut o = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            o[i][j] = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    o
}

/// Phosphor primaries -> linear sRGB (Rec. 709) primaries, same white.
pub fn color_matrix(p: &Primaries) -> [[f32; 3]; 3] {
    let m = mul3(&inv3(&xyz_matrix(&REC709)), &xyz_matrix(p));
    let mut o = [[0.0f32; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            o[i][j] = m[i][j] as f32;
        }
    }
    o
}

fn srgb_encode(v: f32) -> u8 {
    let v = v.clamp(0.0, 1.0);
    let e = if v <= 0.0031308 {
        12.92 * v
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    };
    (e * 255.0 + 0.5) as u8
}

pub struct Tube {
    pub(crate) p: Profile,
    pub(crate) w: usize,
    pub(crate) h: usize,
    pub(crate) threads: usize,
    sig: SignalStage,
    pub mask: Mask,
    /// The persistent phosphor tail, per mask cell.
    pub cells: CellState,
    /// Mean mask transmission per cell and channel (to spread a cell's tail light over its phosphor).
    cell_mask: Vec<f32>,
    /// Fields scanned since power-on.
    pub(crate) fields: u64,
    /// Visible window: first clock / first line and pixels per clock / per line pitch.
    x0c: f64,
    y0l: f64,
    ppc: f64,
    ppl: f64,
    /// Integral of exp(-|u|^shape / 2) du (the vertical spot's area).
    spot_area: f32,
    /// Spot size factor for the frame being scanned: 1, or the line pitch when `spot_pitch` = 1.
    spot_k: f32,
}

impl Tube {
    pub fn new(p: Profile, w: usize, h: usize, threads: usize) -> Tube {
        Tube::with_depth(p, w, h, threads, Depth::Log8)
    }

    pub fn with_depth(p: Profile, w: usize, h: usize, threads: usize, depth: Depth) -> Tube {
        let ov = p.overscan as f64;
        let vis_c = signal::SCAN_CLOCKS * (1.0 - 2.0 * ov);
        let ov_v = p.overscan_v.unwrap_or(p.overscan) as f64;
        let vis_l = signal::SCAN_LINES * (1.0 - 2.0 * ov_v);
        let shape = p.spot_shape.max(0.5) as f64;
        let mut area = 0.0f64;
        let du = 1e-3;
        let mut u: f64 = -12.0;
        while u < 12.0 {
            area += (-0.5 * u.abs().powf(shape)).exp() * du;
            u += du;
        }
        let mask = Mask::build(&p, w, h);
        let cells = CellState::new(w, h, mask.period_px.round() as usize, depth);
        let (cp, cw, chh) = (cells.cell_px, cells.cw, cells.ch);
        let mut cell_mask = vec![0.0f32; 3 * cw * chh];
        let mut cnt = vec![0.0f32; cw * chh];
        for y in 0..h {
            for x in 0..w {
                let ci = (y / cp) * cw + x / cp;
                cnt[ci] += 1.0;
                for c in 0..3 {
                    cell_mask[c * cw * chh + ci] += mask.t[c][y * w + x];
                }
            }
        }
        for c in 0..3 {
            for ci in 0..cw * chh {
                cell_mask[c * cw * chh + ci] /= cnt[ci].max(1.0);
            }
        }
        Tube {
            sig: SignalStage::new(&p),
            mask,
            cells,
            cell_mask,
            fields: 0,
            x0c: signal::SCAN_CLOCKS * ov,
            y0l: signal::SCAN_LINES * ov_v,
            ppc: w as f64 / vis_c,
            ppl: h as f64 / vis_l,
            spot_area: area as f32,
            spot_k: 1.0,
            p,
            w,
            h,
            threads,
        }
    }

    /// Clear the phosphor (power-on).
    pub(crate) fn reset(&mut self) {
        self.cells.clear();
        self.fields = 0;
    }

    /// When each display row's fast light and each cell row's tail are excited, per channel: (window, the share of
    /// the excitation that is still to come at the window's end), and the tail's decay over one window. The CPU
    /// field and the GPU path use the same tables.
    pub fn timing_tables(&self, windows: usize) -> TimingTables {
        let t_line = signal::LINE_CLOCKS / signal::GPU_CLOCK_HZ;
        let t_field = 263.0 * t_line;
        let wl = t_field / windows as f64;
        let row_t = |y: f64| (signal::VBLANK_LINES + self.y0l + y / self.ppl) * t_line;
        let cp = self.cells.cell_px;
        let at = |t: f64, tau: f64| {
            let j = ((t / wl) as usize).min(windows - 1);
            (j, (-((j + 1) as f64 * wl - t) / tau).exp() as f32)
        };
        let rows = std::array::from_fn(|c| {
            (0..self.h)
                .map(|y| at(row_t(y as f64 + 0.5), self.p.decay[c].tau_fast))
                .collect()
        });
        let crow = std::array::from_fn(|c| {
            (0..self.cells.ch)
                .map(|cy| at(row_t((cy * cp) as f64 + cp as f64 / 2.0), self.p.decay[c].tau_slow))
                .collect()
        });
        let dw = std::array::from_fn(|c| (-wl / self.p.decay[c].tau_slow).exp() as f32);
        TimingTables { rows, crow, dw }
    }

    /// The visible window and the spot's area.
    pub fn geometry(&self) -> Geometry {
        Geometry {
            x0c: self.x0c,
            y0l: self.y0l,
            ppc: self.ppc,
            ppl: self.ppl,
            spot_area: self.spot_area,
        }
    }

    /// Mean mask transmission per cell, planar: `[c][cell]`.
    pub fn cell_mask(&self) -> &[f32] {
        &self.cell_mask
    }

    /// The signal stage (its FIR taps).
    pub fn signal_stage(&self) -> &SignalStage {
        &self.sig
    }

    fn sigma(&self, l: f32) -> f32 {
        let b = if self.p.bloom_exp == 1.0 {
            l
        } else {
            l.max(0.0).powf(self.p.bloom_exp)
        };
        (self.p.spot + self.p.bloom * b.min(1.5)) * self.spot_k
    }

    /// Scan one field of `f` into the phosphor and return the light emitted in `windows` equal slices of the field
    /// period (1 = one image per field at the field rate).
    #[allow(clippy::needless_range_loop, reason = "one counter indexes several planes; the sum order stays")]
    pub(crate) fn field(&mut self, f: &Frame, windows: usize) -> Vec<Planes> {
        self.spot_k = if self.p.spot_pitch >= 0.5 {
            f.pitch() as f32
        } else {
            1.0
        };
        let (w, h, th) = (self.w, self.h, self.threads);
        let nl = f.lines();
        let lp = f.pitch();
        let div = f.clocks();
        // line k's center sits at base_y + k x lp (240p line units); lp < 1 for a 360 / 720 line signal grid
        let base_y = (signal::SCAN_LINES - nl as f64 * lp) / 2.0 + 0.5 * lp;
        let line0 = self.fields * 263;
        let ns = signal::samples_per_line();
        let (gamma, black) = (self.p.gamma, self.p.black);

        // 1. signal -> beam current per sample (light units), lines x [R|G|B] x ns
        let mut light = vec![0.0f32; nl * 3 * ns];
        {
            let sig = &self.sig;
            par_rows(&mut light, 3 * ns, th, |k, out| {
                let row = &f.rgb[k * f.w * 3..(k + 1) * f.w * 3];
                let mut v = [Vec::new(), Vec::new(), Vec::new()];
                sig.line(row, f.w, div, line0 + signal::VBLANK_LINES as u64 + k as u64, &mut v);
                for c in 0..3 {
                    for s in 0..ns {
                        let x = ((v[c][s] + black) / (1.0 + black)).max(0.0);
                        out[c * ns + s] = x.powf(gamma);
                    }
                }
            });
        }

        // 2a. horizontal sweep: splat every sample with its own spot width onto display columns, per gun
        let sample_px = (signal::CLOCKS_PER_SAMPLE * self.ppc) as f32;
        let mut prof: Planes = planes(nl * w);
        for c in 0..3 {
            let dx = self.p.convergence[c].0 * self.ppl as f32;
            let light = &light;
            let this = &*self;
            par_rows(&mut prof[c], w, th, |k, row| {
                let src = &light[(k * 3 + c) * ns..(k * 3 + c + 1) * ns];
                let mut wts = [0.0f32; 64];
                for (s, &l) in src.iter().enumerate() {
                    if l <= 0.0 {
                        continue;
                    }
                    let x = ((s as f64 + 0.5) * signal::CLOCKS_PER_SAMPLE - this.x0c) * this.ppc - 0.5 + dx as f64;
                    let sg = (this.sigma(l) * this.p.spot_h * this.ppl as f32)
                        .max(0.6 * sample_px)
                        .max(0.5);
                    let r = (3.0 * sg).ceil().min(31.0) as i64;
                    let xc = x.round() as i64;
                    let mut sum = 0.0f32;
                    for (i, d) in (-r..=r).enumerate() {
                        let dd = (xc + d) as f32 - x as f32;
                        let g = (-0.5 * dd * dd / (sg * sg)).exp();
                        wts[i] = g;
                        sum += g;
                    }
                    let e = l * sample_px / sum;
                    for (i, d) in (-r..=r).enumerate() {
                        let xx = xc + d;
                        if xx >= 0 && (xx as usize) < w {
                            row[xx as usize] += e * wts[i];
                        }
                    }
                }
            });
        }

        // 2b. vertical spot: gather nearby lines into display rows (tube space, before curvature)
        let mut dep: Planes = planes(w * h);
        let smax = (self.p.spot + self.p.bloom * 1.5) * self.spot_k;
        let min_s = (0.6 / self.ppl) as f32;
        let reach = 3.5 * smax.max(min_s) as f64 * (if self.p.spot_shape < 2.0 { 2.0 } else { 1.0 });
        for c in 0..3 {
            let dy = self.p.convergence[c].1 as f64;
            let prof = &prof[c];
            let this = &*self;
            par_rows(&mut dep[c], w, th, |y, row| {
                let lc = this.y0l + (y as f64 + 0.5) / this.ppl - dy;
                let k0 = (((lc - base_y - reach) / lp).floor().max(0.0)) as usize;
                let k1 = (((lc - base_y + reach) / lp).ceil().max(0.0) as usize).min(nl.saturating_sub(1));
                if nl == 0 || k0 > k1 {
                    return;
                }
                let shape = this.p.spot_shape;
                let lpf = lp as f32;
                for k in k0..=k1 {
                    let d = (lc - (base_y + k as f64 * lp)) as f32;
                    let pr = &prof[k * w..(k + 1) * w];
                    for x in 0..w {
                        let l = pr[x];
                        if l <= 0.0 {
                            continue;
                        }
                        let s = this.sigma(l).max(min_s);
                        let u = (d / s).abs();
                        let g = if shape == 2.0 {
                            (-0.5 * u * u).exp()
                        } else {
                            (-0.5 * u.powf(shape)).exp()
                        };
                        // lines lp apart: each carries lp of the height, so the sum over lines keeps the energy
                        row[x] += l * g * lpf / (s * this.spot_area);
                    }
                }
            });
        }

        // 3. curvature: where the beam lands on curved glass, seen from the front
        if self.p.curvature > 0.0 {
            let k = self.p.curvature;
            let a = w as f32 / h as f32;
            let n = 1.0 + a * a;
            for c in 0..3 {
                let src = &dep[c];
                let mut out = vec![0.0f32; w * h];
                par_rows(&mut out, w, th, |y, row| {
                    let v = (y as f32 + 0.5) / h as f32 * 2.0 - 1.0;
                    for x in 0..w {
                        let u = (x as f32 + 0.5) / w as f32 * 2.0 - 1.0;
                        let s = 1.0 + k * ((u * a) * (u * a) + v * v) / n;
                        let sx = ((u * s) + 1.0) / 2.0 * w as f32 - 0.5;
                        let sy = ((v * s) + 1.0) / 2.0 * h as f32 - 0.5;
                        let (x0, y0) = (sx.floor(), sy.floor());
                        let (fx, fy) = (sx - x0, sy - y0);
                        let get = |xx: f32, yy: f32| {
                            if xx < 0.0 || yy < 0.0 || xx >= w as f32 || yy >= h as f32 {
                                0.0
                            } else {
                                src[yy as usize * w + xx as usize]
                            }
                        };
                        row[x] = (get(x0, y0) * (1.0 - fx) + get(x0 + 1.0, y0) * fx) * (1.0 - fy)
                            + (get(x0, y0 + 1.0) * (1.0 - fx) + get(x0 + 1.0, y0 + 1.0) * fx) * fy;
                    }
                });
                dep[c] = out;
            }
        }

        // 4 + 5. mask, then the phosphor: fast part per pixel, tail per mask cell (persistent, reduced depth)
        assert!(
            windows == 1 || windows == 2,
            "windows per field: 1 (60 Hz) or 2 (120 Hz, the cap)"
        );
        let tt = self.timing_tables(windows);
        let mut outs: Vec<Planes> = (0..windows).map(|_| planes(w * h)).collect();
        let (cp, cw, chh) = (self.cells.cell_px, self.cells.cw, self.cells.ch);
        let nc = cw * chh;
        for c in 0..3 {
            let dc = self.p.decay[c];
            let ff = dc.fast_frac;
            let rows = &tt.rows[c];
            let crow = &tt.crow[c];
            let mask = &self.mask.t[c];
            let dep = &dep[c];
            // per cell: tail excitation and fast spill past the field end (mean energy per pixel)
            let mut exc = vec![0.0f32; nc];
            let mut spill = vec![0.0f32; nc];
            let mut cnt = vec![0.0f32; nc];
            for y in 0..h {
                let (jt, k) = rows[y];
                let crow_i = (y / cp) * cw;
                for x in 0..w {
                    let i = y * w + x;
                    let e = dep[i] * mask[i];
                    let ci = crow_i + x / cp;
                    cnt[ci] += 1.0;
                    exc[ci] += e * (1.0 - ff);
                    let fe = e * ff;
                    outs[jt][c][i] += fe * (1.0 - k);
                    if jt + 1 < windows {
                        outs[jt + 1][c][i] += fe * k;
                    } else {
                        spill[ci] += fe * k;
                    }
                }
            }
            // tails: decay, excite, emit per window; store at the chosen depth
            let dw = tt.dw[c];
            let mut em = vec![0.0f32; windows * nc];
            for cy in 0..chh {
                let (jt, k) = crow[cy];
                for cx in 0..cw {
                    let ci = cy * cw + cx;
                    let si = c * nc + ci;
                    let old = self.cells.get(si);
                    let mut r = old;
                    let en = exc[ci] / cnt[ci].max(1.0);
                    for j in 0..windows {
                        let mut e = r * (1.0 - dw);
                        r *= dw;
                        if j == jt {
                            e += en * (1.0 - k);
                            r += en * k;
                        }
                        em[j * nc + ci] = e;
                    }
                    r += spill[ci] / cnt[ci].max(1.0);
                    self.cells.set(si, r, old);
                }
            }
            for j in 0..windows {
                let o = &mut outs[j][c];
                for y in 0..h {
                    let crow_i = (y / cp) * cw;
                    for x in 0..w {
                        let ci = crow_i + x / cp;
                        let m = self.cell_mask[c * nc + ci];
                        if m > 0.0 {
                            o[y * w + x] += em[j * nc + ci] * mask[y * w + x] / m;
                        }
                    }
                }
            }
        }
        self.fields += 1;
        outs
    }

    /// A still as the eye sees it: power on, scan the frame until the phosphor is in steady state, and return the
    /// light of the last field.
    pub fn still(&mut self, f: &Frame) -> Planes {
        self.reset();
        let mut last = None;
        for _ in 0..3 {
            last = self.field(f, 1).pop();
        }
        last.unwrap()
    }

    /// Glass optics and display mapping: light (tube units) -> sRGB8 image.
    pub fn encode(&self, light: &Planes) -> Vec<u8> {
        self.encode_gain(light, 1.0)
    }

    fn tone(&self, v: f32) -> f32 {
        let (ex, knee) = (self.p.exposure, self.p.knee);
        let v = v.max(0.0) * ex;
        if v <= knee {
            v
        } else {
            knee + (1.0 - knee) * (1.0 - (-(v - knee) / (1.0 - knee)).exp())
        }
    }

    #[allow(clippy::needless_range_loop, reason = "one counter indexes several planes; the sum order stays")]
    fn glass(&self, light: &Planes, gain: f32) -> Planes {
        let (w, h, th) = (self.w, self.h, self.threads);
        let mut l: Planes = light.clone();
        if gain != 1.0 {
            for c in &mut l {
                c.iter_mut().for_each(|v| *v *= gain);
            }
        }
        for c in 0..3 {
            if self.p.glow > 0.0 {
                let b = blur(&l[c], w, h, self.p.glow_radius * self.ppl as f32, th);
                let g = self.p.glow;
                l[c].iter_mut().zip(&b).for_each(|(a, b)| *a = (1.0 - g) * *a + g * b);
            }
            if self.p.halation > 0.0 {
                let b = blur(&l[c], w, h, self.p.halation_radius * h as f32, th);
                let g = self.p.halation;
                l[c].iter_mut().zip(&b).for_each(|(a, b)| *a = (1.0 - g) * *a + g * b);
            }
        }
        l
    }

    /// As [`Tube::encode`], the light first multiplied by `gain`. A 120 Hz slice holds the light of half a field
    /// period: shown for half the time, its radiance is twice its energy, so `gain` = windows per field keeps the
    /// time-averaged brightness of the 60 Hz picture (Talbot-Plateau).
    pub(crate) fn encode_gain(&self, light: &Planes, gain: f32) -> Vec<u8> {
        let (w, h) = (self.w, self.h);
        let l = self.glass(light, gain);
        let m = color_matrix(&self.p.primaries);
        let tone = |v: f32| self.tone(v);
        let corner = self.p.corner * h as f32;
        let mut out = vec![0u8; w * h * 3];
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                let mut a = 1.0f32;
                if corner > 0.0 {
                    let cx = (x as f32 + 0.5).min(w as f32 - x as f32 - 0.5);
                    let cy = (y as f32 + 0.5).min(h as f32 - y as f32 - 0.5);
                    if cx < corner && cy < corner {
                        let d = ((corner - cx).powi(2) + (corner - cy).powi(2)).sqrt();
                        a = (corner - d + 0.5).clamp(0.0, 1.0);
                    }
                }
                let (r, g, b) = (l[0][i], l[1][i], l[2][i]);
                for c in 0..3 {
                    let v = m[c][0] * r + m[c][1] * g + m[c][2] * b;
                    out[i * 3 + c] = srgb_encode(tone(v.max(0.0)) * a);
                }
            }
        }
        out
    }

    /// Display position (pixels, tube space) of pixel (x, y) of a frame shaped like `f` (its pixel data unused).
    #[cfg(test)]
    pub(crate) fn frame_to_display(&self, f: &Frame, x: f64, y: f64) -> (f64, f64) {
        let lp = f.pitch();
        let nl = f.lines() as f64;
        let div = f.clocks();
        let start = (signal::SCAN_CLOCKS - f.w as f64 * div) / 2.0;
        let top = (signal::SCAN_LINES - nl * lp) / 2.0;
        let ly = y * lp;
        (
            (start + x * div - self.x0c) * self.ppc,
            (top + ly - self.y0l) * self.ppl,
        )
    }
}

#[cfg(test)]
mod tests;
