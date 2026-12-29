//! A GT1 course's textures straight from its TIM bundle (COURSE.DAT entry `2k`): the bundle uploaded into VRAM in
//! order, as the course loader does (GTMAIN `800310E8`), then each TIM a face draws from kept as one palette texture
//! of its own size, with one palette per CLUT the faces draw it with (read from VRAM after the upload). Nothing is
//! packed or moved: a face's page coordinates become coordinates inside its TIM.

use std::collections::{BTreeMap, BTreeSet};

use ovol::format::Error;
use ovol::models::records::texture::{Pixels, TexRef, Texture};

use super::gtps::Rd;

/// One TIM of the bundle.
#[derive(Clone, Debug, PartialEq)]
pub struct Tim {
    /// Its name in the bundle (`1kanban.tim`).
    pub name: String,
    /// Bits a texel: 4, 8 or 16.
    pub bits: u8,
    /// The image's VRAM rectangle, halfwords: x, y, w, h.
    pub rect: [u16; 4],
    /// The image data (rows of `w` halfwords).
    pub data: Vec<u8>,
    /// The CLUT's VRAM rectangle, halfwords (None: the TIM has no CLUT).
    pub clut: Option<[u16; 4]>,
}

impl Tim {
    /// Texels a halfword holds.
    pub fn per_halfword(&self) -> usize {
        match self.bits {
            4 => 4,
            8 => 2,
            _ => 1,
        }
    }

    /// Width in texels.
    pub fn width(&self) -> usize {
        usize::from(self.rect[2]) * self.per_halfword()
    }
}

/// VRAM: 1024 x 512 halfwords.
pub struct Vram(Vec<u16>);

impl Vram {
    fn upload(&mut self, rect: [u16; 4], data: &[u8]) {
        let [bx, by, w, h] = rect.map(usize::from);
        for y in 0..h {
            for x in 0..w {
                let o = 2 * (y * w + x);
                let v = data.get(o..o + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]));
                self.0[((by + y) & 511) * 1024 + ((bx + x) & 1023)] = v;
            }
        }
    }

    /// A halfword.
    pub fn at(&self, x: usize, y: usize) -> u16 {
        self.0[(y & 511) * 1024 + (x & 1023)]
    }
}

/// A TIM block (u32 length, x, y, w, h, data) at `o`: its rectangle, data and end.
fn block(r: &Rd, o: usize) -> Result<([u16; 4], Vec<u8>, usize), Error> {
    let rect = [r.u16(o + 4)?, r.u16(o + 6)?, r.u16(o + 8)?, r.u16(o + 10)?];
    let n = 2 * usize::from(rect[2]) * usize::from(rect[3]);
    let data =
        r.0.get(o + 12..o + 12 + n)
            .ok_or_else(|| Error(format!("TIM block at {o:#x} past the end")))?
            .to_vec();
    Ok((rect, data, o + 12 + n))
}

/// The bundle (u32 count, count x (name[16], u32 offset), the TIMs) read, and VRAM with every TIM uploaded in
/// order (CLUT first, then the image).
pub fn bundle(d: &[u8]) -> Result<(Vec<Tim>, Vram), Error> {
    let r = &Rd(d);
    let n = r.u32(0)? as usize;
    if n.saturating_mul(20) > d.len() {
        return Err(Error(format!("TIM bundle: {n} entries")));
    }
    let mut vram = Vram(vec![0; 1024 * 512]);
    let mut tims = Vec::with_capacity(n);
    for k in 0..n {
        let e = 4 + 20 * k;
        let name_bytes = d
            .get(e..e + 16)
            .ok_or_else(|| Error("TIM bundle: name past the end".into()))?;
        let name: String = name_bytes
            .iter()
            .take_while(|&&b| b != 0)
            .map(|&b| char::from(b))
            .collect();
        let o = r.u32(e + 16)? as usize;
        if r.u32(o)? & 0xFF != 0x10 {
            return Err(Error(format!("TIM bundle: {name} is not a TIM")));
        }
        let flags = r.u32(o + 4)?;
        let mut p = o + 8;
        let mut clut = None;
        if flags & 8 != 0 {
            let (rect, data, end) = block(r, p)?;
            vram.upload(rect, &data);
            clut = Some(rect);
            p = end;
        }
        let (rect, data, _) = block(r, p)?;
        vram.upload(rect, &data);
        let bits = match flags & 3 {
            0 => 4,
            1 => 8,
            _ => 16,
        };
        tims.push(Tim {
            name,
            bits,
            rect,
            data,
            clut,
        });
    }
    Ok((tims, vram))
}

/// A BGR555 color and its STP bit as RGBA8: 0x0000 is clear (the PS1 draws no texel), every other color opaque.
pub fn rgba(c: u16) -> [u8; 4] {
    let e = |v: u16| ((v & 31) << 3 | (v & 31) >> 2) as u8;
    [e(c), e(c >> 5), e(c >> 10), if c == 0 { 0 } else { 255 }]
}

/// The textures the faces draw from, collected as faces ask for them.
pub struct Textures<'a> {
    tims: &'a [Tim],
    vram: &'a Vram,
    /// TIM number -> (its texture number, the CLUTs used in first-use order).
    used: BTreeMap<usize, (usize, Vec<u16>)>,
    order: Vec<usize>,
    /// Faces whose texels lie in no single TIM (drawn untextured).
    pub misses: usize,
    /// Textures a face (not a billboard) draws from.
    pub by_faces: BTreeSet<u32>,
}

impl<'a> Textures<'a> {
    pub fn new(tims: &'a [Tim], vram: &'a Vram) -> Textures<'a> {
        Textures {
            tims,
            vram,
            used: BTreeMap::new(),
            order: Vec::new(),
            misses: 0,
            by_faces: BTreeSet::new(),
        }
    }

    /// The texture and palette of a face drawn from page `tpage` through `clut` at `uv` (page texels). The TIM is
    /// the last one uploaded whose image holds every corner (a later upload covers an earlier one). `billboard`:
    /// asked for by a billboard, not a face.
    pub fn place(&mut self, tpage: u16, clut: u16, uv: &[[u8; 2]], billboard: bool) -> Option<(TexRef, Vec<[f32; 2]>)> {
        let bits = match (tpage >> 7) & 3 {
            0 => 4,
            1 => 8,
            _ => 16,
        };
        let (px, py) = (usize::from(tpage & 15) * 64, usize::from((tpage >> 4) & 1) * 256);
        let tpw = 16 / bits as usize;
        let inside = |t: &Tim, u: usize, v: usize| {
            let (x, y) = (px + u / tpw, py + v);
            let [tx, ty, tw, th] = t.rect.map(usize::from);
            x >= tx && x < tx + tw && y >= ty && y < ty + th
        };
        let found = self
            .tims
            .iter()
            .enumerate()
            .rev()
            .find(|(_, t)| t.bits == bits && uv.iter().all(|c| inside(t, usize::from(c[0]), usize::from(c[1]))));
        let Some((k, t)) = found else {
            self.misses += 1;
            return None;
        };
        let next = self.order.len();
        let entry = self.used.entry(k).or_insert_with(|| (next, Vec::new()));
        if entry.0 == next {
            self.order.push(k);
        }
        if !billboard {
            self.by_faces.insert(entry.0 as u32);
        }
        let palette = match entry.1.iter().position(|&c| c == clut) {
            Some(p) => p,
            None => {
                entry.1.push(clut);
                entry.1.len() - 1
            }
        };
        // the corner's texel in the TIM: its page texel less the TIM's place in the page (the TIM may start left of
        // or above the page's corner)
        let ox = (px as f32 - f32::from(t.rect[0])) * tpw as f32;
        let oy = py as f32 - f32::from(t.rect[1]);
        let (w, h) = (t.width() as f32, f32::from(t.rect[3]));
        let uvs = uv
            .iter()
            .map(|c| [(ox + f32::from(c[0]) + 0.5) / w, (oy + f32::from(c[1]) + 0.5) / h])
            .collect();
        Some((
            TexRef {
                texture: entry.0 as u32,
                palette: palette as u16,
            },
            uvs,
        ))
    }

    /// The textures, in first-use order: each TIM's index image and a palette per CLUT it was drawn with (16-bit
    /// TIMs as RGBA8).
    pub fn textures(&self) -> Vec<Texture> {
        self.order
            .iter()
            .map(|&k| {
                let t = &self.tims[k];
                let cluts = &self.used[&k].1;
                let (w, h) = (t.width() as u32, u32::from(t.rect[3]));
                let pixels = if t.bits == 16 {
                    Pixels::Rgba8(
                        t.data
                            .chunks_exact(2)
                            .flat_map(|b| rgba(u16::from_le_bytes([b[0], b[1]])))
                            .collect(),
                    )
                } else {
                    let n = 1usize << t.bits;
                    Pixels::Palette {
                        bits: t.bits,
                        indices: t.data.clone(),
                        palettes: cluts
                            .iter()
                            .map(|&c| {
                                let (cx, cy) = (usize::from(c & 63) * 16, usize::from(c >> 6) & 511);
                                (0..n).map(|i| rgba(self.vram.at(cx + i, cy))).collect()
                            })
                            .collect(),
                    }
                };
                Texture {
                    name: t.name.clone(),
                    width: w,
                    height: h,
                    mips: true,
                    pixels,
                }
            })
            .collect()
    }
}
