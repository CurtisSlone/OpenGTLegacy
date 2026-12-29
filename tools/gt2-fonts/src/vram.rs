//! A model of the PS1's 1024 x 512 halfword VRAM, filled the way the game fills it for its fonts, and the texel
//! lookup of a textured sprite (texture page word, CLUT word, u, v).

use crate::Error;

pub const W: usize = 1024;
pub const H: usize = 512;

/// VRAM halfwords, row-major.
pub struct Vram {
    pub px: Vec<u16>,
}

/// A texel as the GPU looks it up: the 16-bit color (0 = transparent; bit 15 the STP bit) and its luma 0..1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Texel {
    pub colour: u16,
    pub luma: f32,
}

impl Texel {
    pub fn transparent(&self) -> bool {
        self.colour == 0
    }
}

fn u16le(b: &[u8], o: usize) -> Option<u16> {
    b.get(o..o + 2).map(|c| u16::from_le_bytes([c[0], c[1]]))
}

fn u32le(b: &[u8], o: usize) -> Option<u32> {
    b.get(o..o + 4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
}

/// The luma of a 15-bit color, 0..1.
pub fn luma(c: u16) -> f32 {
    let r = f32::from(c & 31);
    let g = f32::from((c >> 5) & 31);
    let b = f32::from((c >> 10) & 31);
    (0.299 * r + 0.587 * g + 0.114 * b) / 31.0
}

/// The RGBA of a 15-bit color (0 transparent).
pub fn rgba(c: u16) -> [u8; 4] {
    let e = |v: u16| ((v & 31) << 3 | (v & 31) >> 2) as u8;
    [e(c), e(c >> 5), e(c >> 10), if c == 0 { 0 } else { 255 }]
}

impl Vram {
    pub fn new() -> Vram {
        Vram { px: vec![0; W * H] }
    }

    /// Writes a `w` x `h` halfword block at (`x`, `y`).
    pub fn put(&mut self, x: usize, y: usize, w: usize, h: usize, data: &[u8]) -> Result<(), Error> {
        if x + w > W || y + h > H || data.len() < 2 * w * h {
            return Err(Error(format!("VRAM block {w}x{h} at ({x}, {y}) does not fit")));
        }
        for r in 0..h {
            for c in 0..w {
                let o = 2 * (r * w + c);
                self.px[(y + r) * W + x + c] = u16::from_le_bytes([data[o], data[o + 1]]);
            }
        }
        Ok(())
    }

    /// Uploads a TIM's image at (`x`, `y`) whatever its header says, and its CLUT rows (if any) side by side on
    /// row `clut_y` from `clut_x` (a 16 x 3 CLUT block becomes three CLUTs at x, x + 16, x + 32).
    pub fn put_tim_at(&mut self, d: &[u8], x: usize, y: usize, clut_at: Option<(usize, usize)>) -> Result<(), Error> {
        let bad = || Error("TIM: short or malformed".into());
        let flags = u32le(d, 4).ok_or_else(bad)?;
        let mut o = 8;
        let mut clut = None;
        if flags & 8 != 0 {
            clut = Some(o);
            o += u32le(d, o).ok_or_else(bad)? as usize;
        }
        let w = usize::from(u16le(d, o + 8).ok_or_else(bad)?);
        let h = usize::from(u16le(d, o + 10).ok_or_else(bad)?);
        let data = d.get(o + 12..o + 12 + 2 * w * h).ok_or_else(bad)?;
        self.put(x, y, w, h, data)?;
        // the CLUTs go in after the image (they may sit on its first row)
        if let (Some(o), Some((cx, cy))) = (clut, clut_at) {
            let w = usize::from(u16le(d, o + 8).ok_or_else(bad)?);
            let h = usize::from(u16le(d, o + 10).ok_or_else(bad)?);
            for r in 0..h {
                let row = d.get(o + 12 + 2 * w * r..o + 12 + 2 * w * (r + 1)).ok_or_else(bad)?;
                self.put(cx + w * r, cy, w, 1, row)?;
            }
        }
        Ok(())
    }

    /// The texel a sprite with texture page word `tpage` and CLUT word `clut` reads at (`u`, `v`).
    pub fn texel(&self, tpage: u16, clut: u16, u: usize, v: usize) -> Texel {
        let px = usize::from(tpage & 15) * 64;
        let py = usize::from((tpage >> 4) & 1) * 256;
        let depth = (tpage >> 7) & 3;
        let (cx, cy) = (usize::from(clut & 63) * 16, usize::from((clut >> 6) & 511));
        let (u, v) = (u & 255, v & 255);
        let at = |x: usize, y: usize| self.px[(y % H) * W + (x % W)];
        let colour = match depth {
            0 => {
                let w = at(px + u / 4, py + v);
                let i = usize::from((w >> ((u % 4) * 4)) & 15);
                at(cx + i, cy)
            }
            1 => {
                let w = at(px + u / 2, py + v);
                let i = usize::from((w >> ((u % 2) * 8)) & 255);
                at(cx + i, cy)
            }
            _ => at(px + u, py + v),
        };
        Texel {
            colour,
            luma: luma(colour & 0x7FFF),
        }
    }
}
