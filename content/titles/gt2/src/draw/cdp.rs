//! `.cdp` / `.cnp`: a car's texture and paints, read only. 45,984 bytes: u16 paint count, the color code letters
//! (to 0x20), 30 paint slots of 0x240 bytes (16 sub-palettes x 16 BGR555 colors, 16 u16 keep masks, a 32-byte tail
//! the loader does not read), then the 256 x 224 4-bit bitmap at 0x43A0.

use ovol::format::Error;

pub const SIZE: usize = 45_984;
pub const BITMAP: usize = 0x43A0;
pub const WIDTH: usize = 256;
pub const HEIGHT: usize = 224;
const SLOT: usize = 0x240;
const SLOTS: usize = (BITMAP - 0x20) / SLOT;

/// One paint.
#[derive(Clone, Debug)]
pub struct Paint {
    /// 16 sub-palettes x 16 BGR555 colors (bit 15 the STP bit).
    pub colors: Vec<[u16; 16]>,
    /// Per sub-palette: bit k = color k keeps its value under the car light rows (resident 80067870).
    pub keep: [u16; 16],
}

/// A texture file: its paints, their code letters, and the bitmap as one index (0..15) per texel.
#[derive(Clone, Debug)]
pub struct Texture {
    pub codes: Vec<char>,
    pub paints: Vec<Paint>,
    pub pixels: Vec<u8>,
}

/// Reads a texture file (inflated).
pub fn parse(d: &[u8]) -> Result<Texture, Error> {
    if d.len() != SIZE {
        return Err(Error(format!("{} bytes, a car texture is {SIZE}", d.len())));
    }
    let u16_at = |o: usize| u16::from_le_bytes([d[o], d[o + 1]]);
    let n = usize::from(u16_at(0));
    if n == 0 || n > SLOTS {
        return Err(Error(format!("paint count {n}")));
    }
    let code_bytes = &d[2..0x20];
    let canon = code_bytes[..n].iter().all(|&b| (0x21..0x7F).contains(&b)) && code_bytes[n..].iter().all(|&b| b == 0);
    let codes = if canon {
        code_bytes[..n].iter().map(|&b| char::from(b)).collect()
    } else {
        Vec::new()
    };
    let paints = (0..n)
        .map(|i| {
            let o = 0x20 + SLOT * i;
            Paint {
                colors: (0..16)
                    .map(|s| std::array::from_fn(|k| u16_at(o + 32 * s + 2 * k)))
                    .collect(),
                keep: std::array::from_fn(|k| u16_at(o + 512 + 2 * k)),
            }
        })
        .collect();
    let pixels = d[BITMAP..].iter().flat_map(|&b| [b & 15, b >> 4]).collect();
    Ok(Texture { codes, paints, pixels })
}

/// BGR555 (+ STP) as RGBA8: 5-bit channels expanded, 0x0000 transparent (as the GPU draws textures).
pub fn rgba(c: u16) -> [u8; 4] {
    let e = |v: u16| ((v & 31) << 3 | (v & 31) >> 2) as u8;
    [e(c), e(c >> 5), e(c >> 10), if c == 0 { 0 } else { 255 }]
}
