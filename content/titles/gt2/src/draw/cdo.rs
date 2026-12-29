//! `.cdo` / `.cno`: one car model (day or night), read only. The layout is the game's (resident 800616A8 and
//! its loader): a 0x18-byte head, the menu wheel sizes at 0x18, four wheels at 0x20, the LOD table at 0x868
//! (u32 count, then {u16 key, u16 max distance, u32 offset}; the offset is not read: the blocks follow each other),
//! the LOD blocks, then the flat shadow block.

use ovol::format::Error;

/// Offset of the LOD table.
const LOD_TABLE: usize = 0x868;

pub(crate) struct Rd<'a>(pub &'a [u8]);

impl Rd<'_> {
    pub fn u8(&self, o: usize) -> Result<u8, Error> {
        self.0
            .get(o)
            .copied()
            .ok_or_else(|| Error(format!("read past the end at {o:#x}")))
    }
    pub fn u16(&self, o: usize) -> Result<u16, Error> {
        Ok(u16::from_le_bytes([self.u8(o)?, self.u8(o + 1)?]))
    }
    pub fn i16(&self, o: usize) -> Result<i16, Error> {
        Ok(self.u16(o)? as i16)
    }
    pub fn u32(&self, o: usize) -> Result<u32, Error> {
        Ok(u32::from_le_bytes([
            self.u8(o)?,
            self.u8(o + 1)?,
            self.u8(o + 2)?,
            self.u8(o + 3)?,
        ]))
    }
    pub fn i32(&self, o: usize) -> Result<i32, Error> {
        Ok(self.u32(o)? as i32)
    }
}

/// One body face. Record: u8 v0..v3; u32 word4 (bits 0-4 order, 5-13 normal 0, 28-31 flags); u32 word8 (normals
/// 1-3 at bits 1, 10, 19); u32 color (GPU code << 24 | BGR888); textured faces add u0 v0, CLUT, u1 v1, tpage, u2 v2,
/// u3 v3.
#[derive(Clone, Debug, Default)]
pub struct Face {
    /// Vertex indices, one per corner.
    pub v: [u8; 4],
    /// Normal indices, one per corner.
    pub n: [u16; 4],
    /// Word 4 bits 0-4: bit 0 sorts by the farthest corner, bits 1-4 the slot offset + 8.
    pub order: u8,
    /// Word 4 bits 28-31: 4 brake lamp, 8 reflective.
    pub flags: u8,
    /// The color word (BGR888 in the low 24 bits).
    pub color: u32,
    /// Texture coordinates per corner (textured faces).
    pub uv: [[u8; 2]; 4],
    /// The sub-palette (textured faces).
    pub palette: u8,
}

/// One LOD block.
#[derive(Clone, Debug, Default)]
pub struct Lod {
    /// Units = 2^(scale - 16) / 4096 m.
    pub scale: u16,
    /// +0x4E, not decoded.
    pub unknown_4e: u16,
    pub vertices: Vec<[i16; 3]>,
    /// Three signed 10-bit components at bits 2, 12, 22 (1.0 = 500).
    pub normals: Vec<u32>,
    /// The face lists F3, F4, FT3, FT4.
    pub lists: [Vec<Face>; 4],
}

impl Lod {
    /// Meters per model unit.
    pub fn unit(&self) -> f64 {
        2f64.powi(i32::from(self.scale) - 16) / 4096.0
    }
    pub fn face_count(&self) -> usize {
        self.lists.iter().map(Vec::len).sum()
    }
}

/// Whether list `k` (F3, F4, FT3, FT4) is textured.
pub fn textured(k: usize) -> bool {
    k >= 2
}

/// The corner count of list `k`.
pub fn corners(k: usize) -> usize {
    if k & 1 == 1 { 4 } else { 3 }
}

/// One shadow face: 6-bit indices at bits 0, 6, 12, 18 and bit 31.
#[derive(Clone, Debug)]
pub struct ShadowFace {
    pub v: [u8; 4],
    pub b31: bool,
}

/// The flat shadow block.
#[derive(Clone, Debug, Default)]
pub struct Shadow {
    /// The plane's height (both y words of the bounds when equal, else 0).
    pub y: i16,
    pub scale: u16,
    pub unknown: u16,
    pub vertices: Vec<[i16; 2]>,
    pub tris: Vec<ShadowFace>,
    pub quads: Vec<ShadowFace>,
}

/// A whole model.
#[derive(Clone, Debug, Default)]
pub struct Model {
    /// Front radius, front width, rear radius, rear width (1/4096 m).
    pub menu_wheels: [u16; 4],
    /// Four wheels {x, y, z, menu x} (1/4096 m).
    pub wheels: [[i16; 4]; 4],
    /// The LOD table's max distances.
    pub lod_dist: Vec<u16>,
    pub lods: Vec<Lod>,
    pub shadow: Shadow,
}

impl Model {
    /// Sub-palettes the textured faces use, ascending.
    pub fn used_palettes(&self) -> Vec<u8> {
        let mut s = std::collections::BTreeSet::new();
        for l in &self.lods {
            for f in l.lists[2].iter().chain(&l.lists[3]) {
                s.insert(f.palette);
            }
        }
        s.into_iter().collect()
    }
}

/// Decodes a normal word to x, y, z (1.0 = 500).
pub fn normal_xyz(w: u32) -> [f64; 3] {
    let c = |s: u32| f64::from(((w >> s) & 0x3FF) as i32 - if (w >> s) & 0x200 != 0 { 0x400 } else { 0 }) / 500.0;
    [c(2), c(12), c(22)]
}

fn face(r: &Rd, o: usize, list: usize) -> Result<Face, Error> {
    let w4 = r.u32(o + 4)?;
    let w8 = r.u32(o + 8)?;
    let mut f = Face {
        v: [r.u8(o)?, r.u8(o + 1)?, r.u8(o + 2)?, r.u8(o + 3)?],
        n: [
            ((w4 >> 5) & 0x1FF) as u16,
            ((w8 >> 1) & 0x1FF) as u16,
            ((w8 >> 10) & 0x1FF) as u16,
            ((w8 >> 19) & 0x1FF) as u16,
        ],
        order: (w4 & 0x1F) as u8,
        flags: (w4 >> 28) as u8,
        color: r.u32(o + 12)?,
        ..Face::default()
    };
    if textured(list) {
        let t = o + 16;
        f.uv = [
            [r.u8(t)?, r.u8(t + 1)?],
            [r.u8(t + 4)?, r.u8(t + 5)?],
            [r.u8(t + 8)?, r.u8(t + 9)?],
            [r.u8(t + 10)?, r.u8(t + 11)?],
        ];
        let clut = r.u16(t + 2)?;
        f.palette = (((clut >> 6) * 4 + (clut & 3)) & 15) as u8;
    }
    Ok(f)
}

fn lod(r: &Rd, o: usize) -> Result<(Lod, usize), Error> {
    let nv = usize::from(r.u16(o)?);
    let nn = usize::from(r.u16(o + 2)?);
    let mut counts = [0usize; 8];
    for (k, c) in counts.iter_mut().enumerate() {
        *c = usize::from(r.u16(o + 4 + 2 * k)?);
    }
    if counts[2] + counts[3] + counts[6] + counts[7] != 0 {
        return Err(Error(format!(
            "LOD at {o:#x}: gouraud faces (cars use F3, F4, FT3, FT4 only)"
        )));
    }
    let mut l = Lod {
        scale: r.u16(o + 0x4C)?,
        unknown_4e: r.u16(o + 0x4E)?,
        ..Lod::default()
    };
    let mut p = o + 0x50;
    for _ in 0..nv {
        l.vertices.push([r.i16(p)?, r.i16(p + 2)?, r.i16(p + 4)?]);
        p += 8;
    }
    for _ in 0..nn {
        l.normals.push(r.u32(p)?);
        p += 4;
    }
    for (li, slot) in [0usize, 1, 4, 5].into_iter().enumerate() {
        let size = if textured(li) { 28 } else { 16 };
        for _ in 0..counts[slot] {
            l.lists[li].push(face(r, p, li)?);
            p += size;
        }
    }
    Ok((l, p))
}

fn shadow(r: &Rd, o: usize) -> Result<(Shadow, usize), Error> {
    let (nv, nt, nq) = (
        usize::from(r.u16(o)?),
        usize::from(r.u16(o + 2)?),
        usize::from(r.u16(o + 4)?),
    );
    let (y0, y1) = (r.i16(o + 10)?, r.i16(o + 18)?);
    let mut s = Shadow {
        y: if y0 == y1 { y0 } else { 0 },
        scale: r.u16(o + 24)?,
        unknown: r.u16(o + 26)?,
        ..Shadow::default()
    };
    let mut p = o + 28;
    for _ in 0..nv {
        s.vertices.push([r.i16(p)?, r.i16(p + 2)?]);
        p += 4;
    }
    for (quad, n) in [(false, nt), (true, nq)] {
        for _ in 0..n {
            let w = r.u32(p)?;
            p += 4;
            let f = ShadowFace {
                v: std::array::from_fn(|k| ((w >> (6 * k)) & 63) as u8),
                b31: w >> 31 != 0,
            };
            if quad {
                s.quads.push(f);
            } else {
                s.tris.push(f);
            }
        }
    }
    Ok((s, p))
}

/// Reads a model (inflated).
pub fn parse(d: &[u8]) -> Result<Model, Error> {
    let r = Rd(d);
    if d.len() < LOD_TABLE + 4 {
        return Err(Error(format!("{} bytes: too short for a car model", d.len())));
    }
    let mut m = Model {
        menu_wheels: std::array::from_fn(|k| r.u16(0x18 + 2 * k).unwrap_or(0)),
        wheels: std::array::from_fn(|i| std::array::from_fn(|k| r.i16(0x20 + 8 * i + 2 * k).unwrap_or(0))),
        ..Model::default()
    };
    let n = r.u32(LOD_TABLE)? as usize;
    if n == 0 || n > 8 {
        return Err(Error(format!("LOD count {n}")));
    }
    let mut p = LOD_TABLE + 4 + 8 * n;
    for i in 0..n {
        m.lod_dist.push(r.u16(LOD_TABLE + 4 + 8 * i + 2)?);
        let (l, end) = lod(&r, p)?;
        m.lods.push(l);
        p = end;
    }
    let (s, end) = shadow(&r, p)?;
    if end != d.len() {
        return Err(Error(format!(
            "{} bytes after the shadow block",
            d.len().saturating_sub(end)
        )));
    }
    m.shadow = s;
    Ok(m)
}
