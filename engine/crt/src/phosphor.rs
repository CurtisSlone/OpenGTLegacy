//! The persistent phosphor buffer: the slow part of every phosphor's light (its tail), kept between updates at
//! mask-cell resolution (one value per channel per cell of about one mask period square, not per display pixel),
//! stored at a reduced depth.
//!
//! Depths (no 16-bit float state; 10 bits per channel, or 8 bits on a perceptual curve):
//! - `F32`: reference only (the exact model), 12 bytes per cell;
//! - `Lin10`: 10-bit linear, packed R10G10B10A2 = 4 bytes per cell (kept to show why linear is not enough near black);
//! - `Log10`: 10-bit on a log curve, 4 bytes per cell;
//! - `Log8`: 8-bit on a log curve, 3 bytes per cell (default).
//!
//! Log curve: q = round(N * ln(1 + v / v0) / ln(1 + vmax / v0)), so steps are a constant ratio (about 3% at 8 bits)
//! down to v0 and linear (tiny) below it: more steps near black, where a fading tail lives.
//! No-stick rule: when a value decays (new < old) but rounds back to the same code, the code steps down by one, so a
//! tail always reaches exactly zero instead of sticking at a low level.

/// How the stored tail is coded.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Depth {
    F32,
    Lin10,
    Log10,
    Log8,
}

/// Largest tail energy stored (tube light units; a white field excites about 1 per field on average, peaks ~4).
pub const VMAX: f32 = 8.0;

/// The tails of all cells, three channels each.
pub struct CellState {
    pub(crate) depth: Depth,
    pub cell_px: usize,
    pub cw: usize,
    pub ch: usize,
    q: Vec<u16>,
    f: Vec<f32>,
    n: f32,
    v0: f32,
    l: f32,
}

impl CellState {
    pub(crate) fn new(w: usize, h: usize, cell_px: usize, depth: Depth) -> CellState {
        let cell_px = cell_px.max(1);
        let (cw, ch) = (w.div_ceil(cell_px), h.div_ceil(cell_px));
        let (n, v0) = match depth {
            Depth::F32 | Depth::Lin10 => (1023.0, VMAX),
            Depth::Log10 => (1023.0, VMAX / 65536.0),
            Depth::Log8 => (255.0, VMAX / 4096.0),
        };
        CellState {
            depth,
            cell_px,
            cw,
            ch,
            q: vec![0; cw * ch * 3],
            f: if depth == Depth::F32 {
                vec![0.0; cw * ch * 3]
            } else {
                Vec::new()
            },
            n,
            v0,
            l: (1.0 + VMAX / v0).ln(),
        }
    }

    /// The code curve (the GPU state uses the same): (N, v0, ln(1 + vmax / v0)).
    pub fn curve(&self) -> (f32, f32, f32) {
        (self.n, self.v0, self.l)
    }

    pub(crate) fn clear(&mut self) {
        self.q.iter_mut().for_each(|v| *v = 0);
        self.f.iter_mut().for_each(|v| *v = 0.0);
    }

    fn encode(&self, v: f32) -> u16 {
        let v = v.clamp(0.0, VMAX);
        match self.depth {
            Depth::F32 => 0,
            Depth::Lin10 => (v / VMAX * self.n + 0.5) as u16,
            Depth::Log10 | Depth::Log8 => ((1.0 + v / self.v0).ln() / self.l * self.n + 0.5) as u16,
        }
    }

    fn decode(&self, q: u16) -> f32 {
        match self.depth {
            Depth::F32 => 0.0,
            Depth::Lin10 => q as f32 / self.n * VMAX,
            Depth::Log10 | Depth::Log8 => self.v0 * ((q as f32 / self.n * self.l).exp() - 1.0),
        }
    }

    /// Stored value of cell `i` (planar index c * cw * ch + cell).
    pub(crate) fn get(&self, i: usize) -> f32 {
        if self.depth == Depth::F32 {
            self.f[i]
        } else {
            self.decode(self.q[i])
        }
    }

    /// Store a new value; `old` is the value it was computed from (for the no-stick rule).
    pub(crate) fn set(&mut self, i: usize, v: f32, old: f32) {
        if self.depth == Depth::F32 {
            self.f[i] = v.max(0.0);
            return;
        }
        let q_old = self.q[i];
        let mut q = self.encode(v);
        if v < old && q >= q_old && q_old > 0 {
            q = q_old - 1;
        }
        self.q[i] = q;
    }
}

#[cfg(test)]
mod tests;
