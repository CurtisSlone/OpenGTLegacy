//! PS ADPCM (the PlayStation sound chip's 4-bit sample format, also GT3's and GT4's engine banks): 16-byte frames,
//! each 28 samples. Byte 0: the shift (low 4 bits) and the filter (high 4 bits); byte 1: the flags (bit 0 loop end,
//! bit 1 repeat, bit 2 loop start); bytes 2..16: 28 signed 4-bit values, low nibble first. A sample is
//! `(value << 12) >> shift` plus the filter's prediction from the two samples before it, clamped to 16 bits.
//! A filter past 4 (GT1's one odd frame) plays as filter 4.

/// Samples a frame decodes to.
pub const SAMPLES_PER_FRAME: usize = 28;
/// Bytes a frame takes.
pub const FRAME_BYTES: usize = 16;

/// The prediction filters' two coefficients, in 64ths.
const FILTERS: [(i32, i32); 5] = [(0, 0), (60, 0), (115, -52), (98, -55), (122, -60)];

/// Decodes frame by frame: the two samples before the next one, as a stream's pieces need them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Decoder {
    s1: i32,
    s2: i32,
}

impl Decoder {
    /// One frame's samples.
    pub fn frame(&mut self, f: &[u8; FRAME_BYTES]) -> [i16; SAMPLES_PER_FRAME] {
        let shift = u32::from(f[0] & 0x0F);
        let (f0, f1) = FILTERS[usize::from(f[0] >> 4).min(4)];
        let mut out = [0; SAMPLES_PER_FRAME];
        for (k, o) in out.iter_mut().enumerate() {
            let byte = f[2 + k / 2];
            let nibble = if k % 2 == 0 { byte & 0x0F } else { byte >> 4 };
            // the 4-bit value in the top of 16 bits, shifted down (the engine banks use shifts 0..12)
            let v = i32::from(((u16::from(nibble) << 12) as i16) >> shift.min(15));
            *o = self.next(v, f0, f1);
        }
        out
    }

    /// The sample of value `v` (already shifted) under a filter's two coefficients.
    pub(crate) fn next(&mut self, v: i32, f0: i32, f1: i32) -> i16 {
        let s = (v + ((self.s1 * f0 + self.s2 * f1 + 32) >> 6)).clamp(i32::from(i16::MIN), i32::from(i16::MAX));
        (self.s2, self.s1) = (self.s1, s);
        s as i16
    }
}

/// Decodes whole frames (a trailing part of a frame is ignored), starting from silence.
pub fn decode(frames: &[u8]) -> Vec<i16> {
    let mut d = Decoder::default();
    frames.as_chunks::<FRAME_BYTES>().0.iter().flat_map(|f| d.frame(f)).collect()
}

#[cfg(test)]
mod tests;
