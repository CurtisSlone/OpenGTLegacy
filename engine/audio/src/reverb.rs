//! A reverb unit in the shape of the PlayStation SPU's (psx-spx "SPU Reverb Registers", "SPU Reverb Formula",
//! "Reverb Buffer Resampling"). A title hands it a [`Preset`] (the 32 registers and the work area's size) and an
//! output depth; the mixer feeds it the sum of the voices whose send is on and adds its output to the mix.
//!
//! The unit runs at 22.05 kHz in a work buffer of 16-bit values: one 44.1 kHz cycle computes the left side, the next
//! the right side, then the buffer position moves by one. Every buffer offset in the formula is relative to the
//! current position and wraps inside the work buffer. Per side (left shown; the right side swaps L and R, its
//! different-side reflection reading the other side's `d?DIFF`):
//!
//! ```text
//! Lin = vLIN * LeftInput
//! [mLSAME] = (Lin + [dLSAME]*vWALL - [mLSAME-2])*vIIR + [mLSAME-2]
//! [mLDIFF] = (Lin + [dRDIFF]*vWALL - [mLDIFF-2])*vIIR + [mLDIFF-2]
//! Lout = vCOMB1*[mLCOMB1] + vCOMB2*[mLCOMB2] + vCOMB3*[mLCOMB3] + vCOMB4*[mLCOMB4]
//! Lout = Lout - vAPF1*[mLAPF1-dAPF1], [mLAPF1] = Lout, Lout = Lout*vAPF1 + [mLAPF1-dAPF1]
//! Lout = Lout - vAPF2*[mLAPF2-dAPF2], [mLAPF2] = Lout, Lout = Lout*vAPF2 + [mLAPF2-dAPF2]
//! LeftOutput = Lout * depth
//! ```
//!
//! Products are divided by 8000h (an arithmetic shift right by 15); values written to the buffer are saturated to
//! 16 bits. The input is decimated and the output interpolated with psx-spx's 39-tap half-band filter (the output
//! carries a value every other cycle and zeros between, hence the factor 2 on the way out). The SPU's vIIR = -8000h
//! negation quirk is not modelled (no known preset uses it).
//!
//! `Reverb` runs at 44.1 kHz, the rate the registers' delays are counted in. `Resampled` runs it under a mixer at
//! another rate (48 kHz on most devices): its input is held from the mixer's frame and its output linearly
//! interpolated between the unit's cycles, so the delays and the tone are the preset's at any output rate.

/// The rate the unit's cycles run at (two cycles per 22.05 kHz reverb step).
const CYCLE_RATE: u32 = 44_100;

/// psx-spx's 39-tap reverb resampling filter (unity gain at DC: the taps sum to 0x7FFE).
const FIR: [i32; 39] = [
    -0x0001, 0x0000, 0x0002, 0x0000, -0x000A, 0x0000, 0x0023, 0x0000, //
    -0x0067, 0x0000, 0x010A, 0x0000, -0x0268, 0x0000, 0x0534, 0x0000, //
    -0x0B90, 0x0000, 0x2806, 0x4000, 0x2806, 0x0000, -0x0B90, 0x0000, //
    0x0534, 0x0000, -0x0268, 0x0000, 0x010A, 0x0000, -0x0067, 0x0000, //
    0x0023, 0x0000, -0x000A, 0x0000, 0x0002, 0x0000, -0x0001,
];

const HIST: usize = 64;

/// The registers' order in a [`Preset`] (the SPU's 0x1F801DC0 + 2 x index).
mod reg {
    pub(super) const DAPF1: usize = 0;
    pub(super) const DAPF2: usize = 1;
    pub(super) const VIIR: usize = 2;
    pub(super) const VCOMB1: usize = 3;
    pub(super) const VCOMB2: usize = 4;
    pub(super) const VCOMB3: usize = 5;
    pub(super) const VCOMB4: usize = 6;
    pub(super) const VWALL: usize = 7;
    pub(super) const VAPF1: usize = 8;
    pub(super) const VAPF2: usize = 9;
    pub(super) const MLSAME: usize = 10;
    pub(super) const MRSAME: usize = 11;
    pub(super) const MLCOMB1: usize = 12;
    pub(super) const MRCOMB1: usize = 13;
    pub(super) const MLCOMB2: usize = 14;
    pub(super) const MRCOMB2: usize = 15;
    pub(super) const DLSAME: usize = 16;
    pub(super) const DRSAME: usize = 17;
    pub(super) const MLDIFF: usize = 18;
    pub(super) const MRDIFF: usize = 19;
    pub(super) const MLCOMB3: usize = 20;
    pub(super) const MRCOMB3: usize = 21;
    pub(super) const MLCOMB4: usize = 22;
    pub(super) const MRCOMB4: usize = 23;
    pub(super) const DLDIFF: usize = 24;
    pub(super) const DRDIFF: usize = 25;
    pub(super) const MLAPF1: usize = 26;
    pub(super) const MRAPF1: usize = 27;
    pub(super) const MLAPF2: usize = 28;
    pub(super) const MRAPF2: usize = 29;
    pub(super) const VLIN: usize = 30;
    pub(super) const VRIN: usize = 31;
}

/// A reverb preset: the 32 registers (the `m?` and `d?` offsets in 8-byte units, the `v?` gains as signed Q15) and
/// the work area's size in bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preset {
    pub registers: [u16; 32],
    pub work_bytes: u32,
}

/// The unit: the preset, its work buffer and the resampling filters' history.
#[derive(Clone, Debug)]
struct Reverb {
    regs: [u16; 32],
    /// The work buffer, 16-bit values (the work area's halfwords).
    work: Vec<i16>,
    /// The current position in `work`.
    cur: usize,
    /// Which side the next cycle computes (0 left, 1 right).
    phase: usize,
    in_hist: [[i16; HIST]; 2],
    out_hist: [[i16; HIST]; 2],
    pos: usize,
}

#[inline]
fn sat(v: i32) -> i32 {
    v.clamp(-0x8000, 0x7FFF)
}

#[inline]
fn mul(a: i32, b: i32) -> i32 {
    (a * b) >> 15
}

fn fir(hist: &[i16; HIST], newest: usize) -> i32 {
    let mut s = 0i32;
    for (k, &c) in FIR.iter().enumerate() {
        if c != 0 {
            s += c * i32::from(hist[(newest + HIST - k) % HIST]);
        }
    }
    s
}

impl Reverb {
    /// A silent unit for `preset` (a work area under 16 bytes is taken as 16).
    fn new(preset: &Preset) -> Reverb {
        let halfwords = (preset.work_bytes as usize / 2).max(8);
        Reverb {
            regs: preset.registers,
            work: vec![0; halfwords],
            cur: 0,
            phase: 0,
            in_hist: [[0; HIST]; 2],
            out_hist: [[0; HIST]; 2],
            pos: 0,
        }
    }

    fn v(&self, i: usize) -> i32 {
        i32::from(self.regs[i] as i16)
    }

    /// Register `i` as an offset in halfwords (the register counts 8-byte units).
    fn m(&self, i: usize) -> isize {
        self.regs[i] as isize * 4
    }

    /// The buffer index `offset` halfwords from the current position, wrapped in the work buffer.
    fn at(&self, offset: isize) -> usize {
        let n = self.work.len() as isize;
        (self.cur as isize + offset).rem_euclid(n) as usize
    }

    fn rd(&self, offset: isize) -> i32 {
        i32::from(self.work[self.at(offset)])
    }

    fn wr(&mut self, offset: isize, v: i32) {
        let i = self.at(offset);
        self.work[i] = sat(v) as i16;
    }

    /// One 44.1 kHz cycle: this cycle's input (both sides, 16-bit scale), one side computed, and the output for both
    /// sides (16-bit scale) after the depth `depth` (Q15 per side).
    fn cycle(&mut self, input: [i32; 2], depth: [i16; 2]) -> [i32; 2] {
        self.pos = (self.pos + 1) % HIST;
        for (s, v) in input.iter().enumerate() {
            self.in_hist[s][self.pos] = sat(*v) as i16;
        }
        let side = self.phase;
        let x = sat(fir(&self.in_hist[side], self.pos) >> 15);
        let y = self.side(side, x, depth[side]);
        self.out_hist[side][self.pos] = sat(y) as i16;
        self.out_hist[1 - side][self.pos] = 0;
        if side == 1 {
            self.cur = (self.cur + 1) % self.work.len();
        }
        self.phase ^= 1;
        [
            sat(fir(&self.out_hist[0], self.pos) >> 14),
            sat(fir(&self.out_hist[1], self.pos) >> 14),
        ]
    }

    fn side(&mut self, side: usize, input: i32, depth: i16) -> i32 {
        use reg::*;
        let (msame, dsame, mdiff, ddiff_other, combs, apf1, apf2, vin) = if side == 0 {
            (
                MLSAME,
                DLSAME,
                MLDIFF,
                DRDIFF,
                [MLCOMB1, MLCOMB2, MLCOMB3, MLCOMB4],
                MLAPF1,
                MLAPF2,
                VLIN,
            )
        } else {
            (
                MRSAME,
                DRSAME,
                MRDIFF,
                DLDIFF,
                [MRCOMB1, MRCOMB2, MRCOMB3, MRCOMB4],
                MRAPF1,
                MRAPF2,
                VRIN,
            )
        };
        let lin = mul(self.v(vin), input);
        let (viir, vwall) = (self.v(VIIR), self.v(VWALL));
        // psx-spx's order: dSAME, mSAME-2, dDIFF(other), write mSAME, mDIFF-2, mCOMB1, write mDIFF, mCOMB2, mCOMB3,
        // mCOMB4, mAPF1-dAPF1, mAPF2-dAPF2, write mAPF1, write mAPF2
        let d_same = self.rd(self.m(dsame));
        let m_same_prev = self.rd(self.m(msame) - 1);
        let d_diff = self.rd(self.m(ddiff_other));
        let same = sat(mul(lin + mul(d_same, vwall) - m_same_prev, viir) + m_same_prev);
        self.wr(self.m(msame), same);
        let m_diff_prev = self.rd(self.m(mdiff) - 1);
        let c1 = self.rd(self.m(combs[0]));
        let diff = sat(mul(lin + mul(d_diff, vwall) - m_diff_prev, viir) + m_diff_prev);
        self.wr(self.m(mdiff), diff);
        let c2 = self.rd(self.m(combs[1]));
        let c3 = self.rd(self.m(combs[2]));
        let c4 = self.rd(self.m(combs[3]));
        let t1 = self.rd(self.m(apf1) - self.m(DAPF1));
        let t2 = self.rd(self.m(apf2) - self.m(DAPF2));
        // four 16 x 16-bit products can pass i32: the sum wraps, as the SPU's does
        let comb = (self.v(VCOMB1) * c1)
            .wrapping_add(self.v(VCOMB2) * c2)
            .wrapping_add(self.v(VCOMB3) * c3)
            .wrapping_add(self.v(VCOMB4) * c4)
            >> 15;
        let (vapf1, vapf2) = (self.v(VAPF1), self.v(VAPF2));
        let a1 = sat(comb - mul(vapf1, t1));
        let out1 = sat(mul(a1, vapf1) + t1);
        let a2 = sat(out1 - mul(vapf2, t2));
        let out2 = sat(mul(a2, vapf2) + t2);
        self.wr(self.m(apf1), a1);
        self.wr(self.m(apf2), a2);
        mul(out2, i32::from(depth))
    }
}

/// A [`Reverb`] under a mixer at another rate: the input held per mixer frame, the output interpolated between the
/// unit's 44.1 kHz cycles.
#[derive(Clone, Debug)]
pub(crate) struct Resampled {
    unit: Reverb,
    depth: [i16; 2],
    /// Unit cycles per mixer frame.
    step: f64,
    /// How far (in cycles) the mixer's time is past the last cycle run.
    t: f64,
    prev: [f32; 2],
    last: [f32; 2],
}

impl Resampled {
    /// The unit for `preset` at output depth `depth` (Q15 per side), under a mixer at `rate` frames a second.
    pub(crate) fn new(preset: &Preset, depth: [i16; 2], rate: u32) -> Resampled {
        Resampled {
            unit: Reverb::new(preset),
            depth,
            step: f64::from(CYCLE_RATE) / f64::from(rate.max(1)),
            t: 0.0,
            prev: [0.0; 2],
            last: [0.0; 2],
        }
    }

    /// One mixer frame: its reverb input (the sends' sum, -1..1 scale) in, the reverb's output (-1..1 scale) out.
    pub(crate) fn frame(&mut self, input: [f32; 2]) -> [f32; 2] {
        let to16 = |v: f32| (v * 32768.0).round().clamp(-32768.0, 32767.0) as i32;
        let inp = [to16(input[0]), to16(input[1])];
        self.t += self.step;
        while self.t >= 1.0 {
            self.t -= 1.0;
            self.prev = self.last;
            let o = self.unit.cycle(inp, self.depth);
            self.last = [o[0] as f32 / 32768.0, o[1] as f32 / 32768.0];
        }
        // t: how far past the last cycle this frame is, as a share of a cycle; the output runs one cycle late so it
        // can interpolate between the last two
        let f = self.t as f32;
        [0, 1].map(|ch| self.prev[ch] + (self.last[ch] - self.prev[ch]) * f)
    }
}

#[cfg(test)]
mod tests;
