//! XA ADPCM: the sound sectors of a PlayStation CD (psx-spx, "CDROM XA Audio ADPCM Compression"), a sector at a time.
//!
//! A sector's sound is 18 groups of 128 bytes: 16 bytes of parameters (bytes 4..12: one for each of eight units, the shift
//! in the low 4 bits and the filter over it), then 28 words of 4 bytes, each with one 4-bit value for every unit. In stereo
//! the units alternate left and right. The samples are predicted as PS ADPCM's are ([`crate::adpcm`]), with its first four
//! filters, and each side's history goes on from sector to sector. Only 4-bit stereo is read: no music the game plays
//! is another.

use crate::adpcm::Decoder;

/// A sector's sound.
pub const SOUND_BYTES: usize = GROUPS * GROUP;
/// Stereo frames a sector decodes to.
pub const FRAMES: usize = GROUPS * 4 * 28;

const GROUPS: usize = 18;
const GROUP: usize = 128;
const FILTERS: [(i32, i32); 4] = [(0, 0), (60, 0), (115, -52), (98, -55)];

/// What a sector's subheader says about its sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Coding {
    pub rate: u32,
}

impl Coding {
    /// The subheader's coding byte (None: not 4-bit stereo).
    pub fn of(b: u8) -> Option<Coding> {
        let (stereo, half, eight) = (b & 1 != 0, b & 4 != 0, b & 0x10 != 0);
        (stereo && !eight).then_some(Coding { rate: if half { 18_900 } else { 37_800 } })
    }
}

/// The two sides' histories.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Xa {
    sides: [Decoder; 2],
}

impl Xa {
    /// One sector's frames added to `out` (what is missing of a sector cut short is left out).
    pub fn sector(&mut self, sound: &[u8], out: &mut Vec<[i16; 2]>) {
        for g in sound.as_chunks::<GROUP>().0.iter().take(GROUPS) {
            for pair in 0..4 {
                let at = out.len();
                out.resize(at + 28, [0; 2]);
                for (side, decoder) in self.sides.iter_mut().enumerate() {
                    let unit = pair * 2 + side;
                    let p = g[4 + unit];
                    // (shifts past 12 act as 9)
                    let shift = if p & 0x0F > 12 { 9 } else { p & 0x0F };
                    let (f0, f1) = FILTERS[usize::from(p >> 4 & 3)];
                    for j in 0..28 {
                        let byte = g[16 + j * 4 + pair];
                        let nibble = if side == 0 { byte & 0x0F } else { byte >> 4 };
                        let v = i32::from(((u16::from(nibble) << 12) as i16) >> shift);
                        out[at + j][side] = decoder.next(v, f0, f1);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
