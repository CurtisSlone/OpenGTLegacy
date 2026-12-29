//! The PS2 Graphics Synthesizer's local memory (4 MB) as GT3's texture uploads use it: PSMCT32 image transfers in,
//! PSMT4 / PSMT8 / PSMCT32 / PSMCT24 / PSMCT16 texels and CSM1 CLUTs out. The pixel-to-address arrangements (pages
//! of 32 blocks of 256 bytes, blocks of 4 columns) are the GS hardware's (GS User's Manual, "Local Memory").
//! Every address is masked into the 4 MB, as the hardware wraps it.

/// The memory's size.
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

// (every index below is masked into the arrays: x & 7, y & 3 and the like)
fn at<const N: usize>(t: &[[u8; N]], r: u32, c: u32) -> u32 {
    u32::from(t[r as usize % t.len()][c as usize % N])
}

impl Gs {
    /// Byte address of PSMCT32 pixel (x, y) of a buffer at block `bp`, `bw` x 64 pixels wide.
    pub fn a32(bp: u32, bw: u32, x: u32, y: u32) -> usize {
        let page = (y >> 5) * bw.max(1) + (x >> 6);
        let blk = at(&BT32, (y >> 3) & 3, (x >> 3) & 7);
        let col = (y >> 1) & 3;
        let w = at(&CT32, y & 1, x & 7);
        (((bp + page * 32 + blk) * 256 + col * 64 + w * 4) as usize) & (MEM - 1)
    }

    /// Byte address of PSMCT16 pixel (x, y).
    pub fn a16(bp: u32, bw: u32, x: u32, y: u32) -> usize {
        let page = (y >> 6) * bw.max(1) + (x >> 6);
        let blk = at(&BT16, (y >> 3) & 7, (x >> 4) & 3);
        let col = (y >> 1) & 3;
        let h = at(&CT16, y & 1, x & 15);
        (((bp + page * 32 + blk) * 256 + col * 64 + h * 2) as usize) & (MEM - 1)
    }

    /// Byte address of PSMT8 pixel (x, y).
    pub fn a8(bp: u32, bw: u32, x: u32, y: u32) -> usize {
        let page = (y >> 6) * (bw >> 1).max(1) + (x >> 7);
        let blk = at(&BT32, (y >> 4) & 3, (x >> 4) & 7);
        let col = (y >> 2) & 3;
        let t = at(if col & 1 == 0 { &CT8_EVEN } else { &CT8_ODD }, y & 3, x & 15);
        (((bp + page * 32 + blk) * 256 + col * 64 + t) as usize) & (MEM - 1)
    }

    /// Nibble address of PSMT4 pixel (x, y).
    pub fn a4(bp: u32, bw: u32, x: u32, y: u32) -> usize {
        let page = (y >> 7) * (bw >> 1).max(1) + (x >> 7);
        let blk = at(&BT16, (y >> 4) & 7, (x >> 5) & 3);
        let col = (y >> 2) & 3;
        let t = at(if col & 1 == 0 { &CT4_EVEN } else { &CT4_ODD }, y & 3, x & 31);
        ((((bp + page * 32 + blk) * 256 + col * 64) * 2 + t) as usize) & (2 * MEM - 1)
    }

    fn byte(&self, a: usize) -> u8 {
        self.m.get(a & (MEM - 1)).copied().unwrap_or(0)
    }

    /// A PSMCT32 host-to-local transfer of `w` x `h` pixels (stops where `data` ends).
    pub fn write32(&mut self, bp: u32, bw: u32, w: u32, h: u32, data: &[u8]) {
        let mut i = 0;
        for y in 0..h {
            for x in 0..w {
                let (Some(src), a) = (data.get(i..i + 4), Self::a32(bp, bw, x, y)) else {
                    return;
                };
                if let Some(dst) = self.m.get_mut(a..a + 4) {
                    dst.copy_from_slice(src);
                }
                i += 4;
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

    /// A PSMCT32 pixel.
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

    /// A PSMT8 index.
    pub fn r8(&self, bp: u32, bw: u32, x: u32, y: u32) -> u8 {
        self.byte(Self::a8(bp, bw, x, y))
    }

    /// A PSMT4 index.
    pub fn r4(&self, bp: u32, bw: u32, x: u32, y: u32) -> u8 {
        let n = Self::a4(bp, bw, x, y);
        let b = self.byte(n >> 1);
        if n & 1 != 0 { b >> 4 } else { b & 15 }
    }

    /// A CSM1 CLUT entry: PSMCT32 (cpsm 0, 1) or PSMCT16 at `cbp`, buffer width 1 (64 pixels). `i` is the entry of
    /// the 256-entry layout (4-bit textures: CSA x 16 + index): 8 x 2 strips, bits 3 and 4 swapped.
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

#[cfg(test)]
mod tests;
