//! The PS2 Graphics Synthesizer's local memory (4 MB) as GT4's texture sets use it: PSMCT32 image transfers in,
//! PSMT4 / PSMT8 / PSMCT32 / PSMCT24 / PSMCT16 texels and CSM1 CLUTs out, and a texture read as an RGBA picture.
//! The pixel-to-address arrangements (pages of 32 blocks of 256 bytes, blocks of 4 columns) are the GS hardware's
//! (GS User's Manual, "Local Memory").

/// The memory's size, bytes.
pub const MEM: usize = 4 << 20;

const BT32: [[u8; 8]; 4] = [
    [0, 1, 4, 5, 16, 17, 20, 21],
    [2, 3, 6, 7, 18, 19, 22, 23],
    [8, 9, 12, 13, 24, 25, 28, 29],
    [10, 11, 14, 15, 26, 27, 30, 31],
];
const BT16: [[u8; 4]; 8] = [
    [0, 2, 8, 10],
    [1, 3, 9, 11],
    [4, 6, 12, 14],
    [5, 7, 13, 15],
    [16, 18, 24, 26],
    [17, 19, 25, 27],
    [20, 22, 28, 30],
    [21, 23, 29, 31],
];
const CT32: [[u8; 8]; 2] = [[0, 1, 4, 5, 8, 9, 12, 13], [2, 3, 6, 7, 10, 11, 14, 15]];
const CT16: [[u8; 16]; 2] = [
    [0, 2, 8, 10, 16, 18, 24, 26, 1, 3, 9, 11, 17, 19, 25, 27],
    [4, 6, 12, 14, 20, 22, 28, 30, 5, 7, 13, 15, 21, 23, 29, 31],
];
const CT8_EVEN: [[u8; 16]; 4] = [
    [0, 4, 16, 20, 32, 36, 48, 52, 2, 6, 18, 22, 34, 38, 50, 54],
    [8, 12, 24, 28, 40, 44, 56, 60, 10, 14, 26, 30, 42, 46, 58, 62],
    [33, 37, 49, 53, 1, 5, 17, 21, 35, 39, 51, 55, 3, 7, 19, 23],
    [41, 45, 57, 61, 9, 13, 25, 29, 43, 47, 59, 63, 11, 15, 27, 31],
];
const CT8_ODD: [[u8; 16]; 4] = [
    [32, 36, 48, 52, 0, 4, 16, 20, 34, 38, 50, 54, 2, 6, 18, 22],
    [40, 44, 56, 60, 8, 12, 24, 28, 42, 46, 58, 62, 10, 14, 26, 30],
    [1, 5, 17, 21, 33, 37, 49, 53, 3, 7, 19, 23, 35, 39, 51, 55],
    [9, 13, 25, 29, 41, 45, 57, 61, 11, 15, 27, 31, 43, 47, 59, 63],
];
const CT4_EVEN: [[u8; 32]; 4] = [
    [
        0, 8, 32, 40, 64, 72, 96, 104, 2, 10, 34, 42, 66, 74, 98, 106, 4, 12, 36, 44, 68, 76, 100, 108, 6, 14, 38, 46,
        70, 78, 102, 110,
    ],
    [
        16, 24, 48, 56, 80, 88, 112, 120, 18, 26, 50, 58, 82, 90, 114, 122, 20, 28, 52, 60, 84, 92, 116, 124, 22, 30,
        54, 62, 86, 94, 118, 126,
    ],
    [
        65, 73, 97, 105, 1, 9, 33, 41, 67, 75, 99, 107, 3, 11, 35, 43, 69, 77, 101, 109, 5, 13, 37, 45, 71, 79, 103,
        111, 7, 15, 39, 47,
    ],
    [
        81, 89, 113, 121, 17, 25, 49, 57, 83, 91, 115, 123, 19, 27, 51, 59, 85, 93, 117, 125, 21, 29, 53, 61, 87, 95,
        119, 127, 23, 31, 55, 63,
    ],
];
const CT4_ODD: [[u8; 32]; 4] = [
    [
        64, 72, 96, 104, 0, 8, 32, 40, 66, 74, 98, 106, 2, 10, 34, 42, 68, 76, 100, 108, 4, 12, 36, 44, 70, 78, 102,
        110, 6, 14, 38, 46,
    ],
    [
        80, 88, 112, 120, 16, 24, 48, 56, 82, 90, 114, 122, 18, 26, 50, 58, 84, 92, 116, 124, 20, 28, 52, 60, 86, 94,
        118, 126, 22, 30, 54, 62,
    ],
    [
        1, 9, 33, 41, 65, 73, 97, 105, 3, 11, 35, 43, 67, 75, 99, 107, 5, 13, 37, 45, 69, 77, 101, 109, 7, 15, 39, 47,
        71, 79, 103, 111,
    ],
    [
        17, 25, 49, 57, 81, 89, 113, 121, 19, 27, 51, 59, 83, 91, 115, 123, 21, 29, 53, 61, 85, 93, 117, 125, 23, 31,
        55, 63, 87, 95, 119, 127,
    ],
];

/// The GS memory.
pub struct Gs {
    m: Vec<u8>,
}

impl Default for Gs {
    fn default() -> Self {
        Gs { m: vec![0; MEM] }
    }
}

impl Gs {
    /// Byte address of PSMCT32 pixel (x, y) of a buffer at block `bp`, `bw` x 64 pixels wide.
    pub fn a32(bp: u32, bw: u32, x: u32, y: u32) -> usize {
        let page = (y >> 5) * bw.max(1) + (x >> 6);
        let blk = u32::from(BT32[((y >> 3) & 3) as usize][((x >> 3) & 7) as usize]);
        let col = (y >> 1) & 3;
        let w = u32::from(CT32[(y & 1) as usize][(x & 7) as usize]);
        ((bp.wrapping_add(page * 32).wrapping_add(blk))
            .wrapping_mul(256)
            .wrapping_add(col * 64 + w * 4) as usize)
            & (MEM - 1)
    }

    /// Byte address of PSMCT16 pixel (x, y).
    pub fn a16(bp: u32, bw: u32, x: u32, y: u32) -> usize {
        let page = (y >> 6) * bw.max(1) + (x >> 6);
        let blk = u32::from(BT16[((y >> 3) & 7) as usize][((x >> 4) & 3) as usize]);
        let col = (y >> 1) & 3;
        let h = u32::from(CT16[(y & 1) as usize][(x & 15) as usize]);
        ((bp.wrapping_add(page * 32).wrapping_add(blk))
            .wrapping_mul(256)
            .wrapping_add(col * 64 + h * 2) as usize)
            & (MEM - 1)
    }

    /// Byte address of PSMT8 texel (x, y).
    pub fn a8(bp: u32, bw: u32, x: u32, y: u32) -> usize {
        let page = (y >> 6) * (bw >> 1).max(1) + (x >> 7);
        let blk = u32::from(BT32[((y >> 4) & 3) as usize][((x >> 4) & 7) as usize]);
        let col = (y >> 2) & 3;
        let t = u32::from(if col & 1 == 0 { CT8_EVEN } else { CT8_ODD }[(y & 3) as usize][(x & 15) as usize]);
        ((bp.wrapping_add(page * 32).wrapping_add(blk))
            .wrapping_mul(256)
            .wrapping_add(col * 64 + t) as usize)
            & (MEM - 1)
    }

    /// Nibble address of PSMT4 texel (x, y).
    pub fn a4(bp: u32, bw: u32, x: u32, y: u32) -> usize {
        let page = (y >> 7) * (bw >> 1).max(1) + (x >> 7);
        let blk = u32::from(BT16[((y >> 4) & 7) as usize][((x >> 5) & 3) as usize]);
        let col = (y >> 2) & 3;
        let t = u32::from(if col & 1 == 0 { CT4_EVEN } else { CT4_ODD }[(y & 3) as usize][(x & 31) as usize]);
        ((((bp.wrapping_add(page * 32).wrapping_add(blk))
            .wrapping_mul(256)
            .wrapping_add(col * 64))
        .wrapping_mul(2))
        .wrapping_add(t) as usize)
            & (2 * MEM - 1)
    }

    /// A PSMCT32 host-to-local transfer of `w` x `h` pixels (stops where `data` ends).
    pub fn write32(&mut self, bp: u32, bw: u32, w: u32, h: u32, data: &[u8]) {
        let mut px = data.chunks_exact(4);
        for y in 0..h {
            for x in 0..w {
                let Some(p) = px.next() else { return };
                let a = Self::a32(bp, bw, x, y);
                if let Some(d) = self.m.get_mut(a..a + 4) {
                    d.copy_from_slice(p);
                }
            }
        }
    }

    /// A host-to-local transfer of `w` x `h` pixels in format `psm` (0 PSMCT32, 1 PSMCT24, 2 / 10 PSMCT16, 19 PSMT8,
    /// 20 PSMT4: 4-bit texels low nibble first), as menu pictures upload their indices in their own format. Stops
    /// where `data` ends; another format is an error.
    pub fn write(&mut self, psm: u32, bp: u32, bw: u32, w: u32, h: u32, data: &[u8]) -> Result<(), String> {
        let mut k = 0usize;
        for y in 0..h {
            for x in 0..w {
                match psm {
                    0 => {
                        let Some(p) = data.get(4 * k..4 * k + 4) else {
                            return Ok(());
                        };
                        let a = Self::a32(bp, bw, x, y);
                        if let Some(d) = self.m.get_mut(a..a + 4) {
                            d.copy_from_slice(p);
                        }
                    }
                    1 => {
                        let Some(p) = data.get(3 * k..3 * k + 3) else {
                            return Ok(());
                        };
                        let a = Self::a32(bp, bw, x, y);
                        if let Some(d) = self.m.get_mut(a..a + 3) {
                            d.copy_from_slice(p);
                        }
                    }
                    2 | 10 => {
                        let Some(p) = data.get(2 * k..2 * k + 2) else {
                            return Ok(());
                        };
                        let a = Self::a16(bp, bw, x, y);
                        if let Some(d) = self.m.get_mut(a..a + 2) {
                            d.copy_from_slice(p);
                        }
                    }
                    19 => {
                        let Some(&v) = data.get(k) else { return Ok(()) };
                        let a = Self::a8(bp, bw, x, y);
                        if let Some(d) = self.m.get_mut(a) {
                            *d = v;
                        }
                    }
                    20 => {
                        let Some(&b) = data.get(k / 2) else { return Ok(()) };
                        let v = if k & 1 == 0 { b & 15 } else { b >> 4 };
                        let n = Self::a4(bp, bw, x, y);
                        if let Some(d) = self.m.get_mut(n >> 1) {
                            *d = if n & 1 == 0 {
                                (*d & 0xF0) | v
                            } else {
                                (*d & 0x0F) | (v << 4)
                            };
                        }
                    }
                    _ => return Err(format!("upload format {psm}")),
                }
                k += 1;
            }
        }
        Ok(())
    }

    fn byte(&self, a: usize) -> u8 {
        self.m.get(a).copied().unwrap_or(0)
    }

    /// PSMCT32 pixel (x, y), as stored.
    pub fn r32(&self, bp: u32, bw: u32, x: u32, y: u32) -> [u8; 4] {
        let a = Self::a32(bp, bw, x, y);
        [self.byte(a), self.byte(a + 1), self.byte(a + 2), self.byte(a + 3)]
    }

    /// PSMCT16 as RGBA8 (alpha 0x80 when the STP bit is set, as the GS expands it with TEXA's defaults).
    pub fn r16(&self, bp: u32, bw: u32, x: u32, y: u32) -> [u8; 4] {
        let a = Self::a16(bp, bw, x, y);
        let v = u16::from(self.byte(a)) | u16::from(self.byte(a + 1)) << 8;
        let c = |s: u16| (((v >> s) & 31) << 3) as u8;
        [c(0), c(5), c(10), if v & 0x8000 != 0 { 0x80 } else { 0 }]
    }

    /// PSMT8 texel.
    pub fn r8(&self, bp: u32, bw: u32, x: u32, y: u32) -> u8 {
        self.byte(Self::a8(bp, bw, x, y))
    }

    /// PSMT4 texel.
    pub fn r4(&self, bp: u32, bw: u32, x: u32, y: u32) -> u8 {
        let n = Self::a4(bp, bw, x, y);
        let b = self.byte(n >> 1);
        if n & 1 != 0 { b >> 4 } else { b & 15 }
    }

    /// A CSM1 CLUT entry: PSMCT32 (cpsm 0), PSMCT24 (1) or PSMCT16 (2) at `cbp`, buffer width 1 (64 pixels). `i` is
    /// the entry of the 256-entry layout (4-bit textures: CSA x 16 + index): 8 x 2 strips, bits 3 and 4 swapped.
    pub fn clut(&self, cbp: u32, cpsm: u32, i: u32) -> [u8; 4] {
        let j = (i & 0xE7) | ((i & 8) << 1) | ((i & 16) >> 1);
        let (x, y) = (j & 15, j >> 4);
        if cpsm == 0 || cpsm == 1 {
            let mut c = self.r32(cbp, 1, x, y);
            if cpsm == 1 {
                c[3] = 0x80;
            }
            c
        } else {
            self.r16(cbp, 1, x, y)
        }
    }
}

/// A texture's fields, decoded from its TEX0 word.
#[derive(Clone, Copy, Debug)]
pub struct Tex0 {
    pub tbp: u32,
    pub tbw: u32,
    pub psm: u32,
    pub tw: u32,
    pub th: u32,
    pub tcc: u32,
    pub cbp: u32,
    pub cpsm: u32,
    pub csa: u32,
}

impl Tex0 {
    /// The fields of TEX0 word `v`.
    pub fn of(v: u64) -> Tex0 {
        let f = |s: u32, w: u32| ((v >> s) & ((1u64 << w) - 1)) as u32;
        Tex0 {
            tbp: f(0, 14),
            tbw: f(14, 6),
            psm: f(20, 6),
            tw: 1 << f(26, 4),
            th: 1 << f(30, 4),
            tcc: f(34, 1),
            cbp: f(37, 14),
            cpsm: f(51, 4),
            csa: f(56, 5),
        }
    }
}

/// One decoded picture: RGBA, the GS alpha (0x80 = 1.0) scaled to 255.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
    /// Texels with alpha below half (cut-outs).
    pub clear: usize,
    /// Texels partly clear.
    pub partial: usize,
}

/// Reads texture `tex0` out of GS memory as an RGBA picture (at most 2048 x 2048). PSMT4HL (0x24) / PSMT4HH (0x2C)
/// keep their 4-bit indices in bits 24..27 / 28..31 of a PSMCT32 pixel, PSMT8H (0x1B) its 8-bit index in the alpha
/// byte; any other format reads as magenta.
pub fn picture(gs: &Gs, tex0: u64) -> Picture {
    let t = Tex0::of(tex0);
    let pal: Vec<[u8; 4]> = match t.psm {
        20 | 0x24 | 0x2C => (0..16).map(|c| gs.clut(t.cbp, t.cpsm, t.csa * 16 + c)).collect(),
        19 | 0x1B => (0..256).map(|c| gs.clut(t.cbp, t.cpsm, c)).collect(),
        _ => Vec::new(),
    };
    let entry = |i: u8| pal.get(usize::from(i)).copied().unwrap_or([0; 4]);
    let (tw, th) = (t.tw.min(2048), t.th.min(2048));
    let mut rgba = Vec::with_capacity((tw * th * 4) as usize);
    let (mut clear, mut partial) = (0, 0);
    for y in 0..th {
        for x in 0..tw {
            let c = match t.psm {
                20 => entry(gs.r4(t.tbp, t.tbw, x, y)),
                19 => entry(gs.r8(t.tbp, t.tbw, x, y)),
                0x1B => entry(gs.r32(t.tbp, t.tbw, x, y)[3]),
                0x24 => entry(gs.r32(t.tbp, t.tbw, x, y)[3] & 0xF),
                0x2C => entry(gs.r32(t.tbp, t.tbw, x, y)[3] >> 4),
                0 => gs.r32(t.tbp, t.tbw, x, y),
                1 => {
                    let mut c = gs.r32(t.tbp, t.tbw, x, y);
                    c[3] = 0x80;
                    c
                }
                2 => gs.r16(t.tbp, t.tbw, x, y),
                _ => [255, 0, 255, 0x80],
            };
            let a = (u32::from(c[3]) * 2).min(255) as u8;
            if a < 0x80 {
                clear += 1;
            } else if a < 0xF8 {
                partial += 1;
            }
            rgba.extend_from_slice(&[c[0], c[1], c[2], if t.tcc == 0 { 255 } else { a }]);
        }
    }
    Picture {
        w: tw,
        h: th,
        rgba,
        clear,
        partial,
    }
}

#[cfg(test)]
mod tests;
