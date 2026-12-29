//! CAR.DAT's model pairs as the car builder reads them (cut
//! down to what the drawing records need): `@(#)GT-CTEX` (the texture and its paints) and `@(#)GT-CAR` (the wheels,
//! the tire sizes, the LOD table and the levels of detail). Axes as stored: +y up, +z the car's front, +x its right.
//!
//! Not read here (no drawing record holds them): the CTEX masks at 0x20, the normals, the face flag bits, the
//! shadow block after the last LOD.

use ovol::format::Error;

fn u16_at(d: &[u8], o: usize) -> Result<u16, Error> {
    d.get(o..o + 2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .ok_or_else(|| Error(format!("{} bytes: no u16 at {o:#x}", d.len())))
}

fn i16_at(d: &[u8], o: usize) -> Result<i16, Error> {
    u16_at(d, o).map(|v| v as i16)
}

fn u32_at(d: &[u8], o: usize) -> Result<u32, Error> {
    d.get(o..o + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or_else(|| Error(format!("{} bytes: no u32 at {o:#x}", d.len())))
}

fn u8_at(d: &[u8], o: usize) -> Result<u8, Error> {
    d.get(o)
        .copied()
        .ok_or_else(|| Error(format!("{} bytes: no byte at {o:#x}", d.len())))
}

/// `@(#)GT-CTEX`: one 256 x 256 4-bit bitmap and its paints.
#[derive(Clone, Debug, PartialEq)]
pub struct Ctex {
    /// 0x10: one color code character per paint (count at 0x0E, 1..16).
    pub codes: String,
    /// 0x60: the bitmap, 256 x 256 at 4 bits a texel, low nibble the left texel (32,768 bytes).
    pub bitmap: Vec<u8>,
    /// 0x8060: per paint 256 BGR555 colors (16 sub-palettes of 16).
    pub paints: Vec<Vec<u16>>,
}

/// The bitmap's bytes.
pub const BITMAP_BYTES: usize = 0x8000;

impl Ctex {
    /// Reads a CTEX file (its size must be 0x8060 + 512 bytes a paint).
    pub fn parse(d: &[u8]) -> Result<Ctex, Error> {
        if d.len() < 0x60 || d.get(..12) != Some(b"@(#)GT-CTEX\0") {
            return Err(Error("not a @(#)GT-CTEX".into()));
        }
        let n = usize::from(u16_at(d, 0xE)?);
        if n > 16 || d.len() != 0x8060 + 512 * n {
            return Err(Error(format!("GT-CTEX: {} bytes for {n} paints", d.len())));
        }
        let paints = (0..n)
            .map(|p| {
                (0..256)
                    .map(|k| u16_at(d, 0x8060 + 512 * p + 2 * k))
                    .collect::<Result<Vec<_>, _>>()
            })
            .collect::<Result<_, _>>()?;
        Ok(Ctex {
            codes: d[0x10..0x10 + n].iter().map(|&b| char::from(b)).collect(),
            bitmap: d[0x60..0x60 + BITMAP_BYTES].to_vec(),
            paints,
        })
    }
}

/// Face record sizes by kind (f3, f4, g3, g4, ft3, ft4, gt3, gt4; GTMAIN's table at `8008E294`).
pub const FACE_SIZE: [usize; 8] = [16, 16, 24, 28, 28, 28, 36, 40];

/// A textured face's corner UVs and CLUT word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FaceTex {
    /// +16, +20, +24, +26: u, v per corner (a triangle's fourth as stored).
    pub uv: [[u8; 2]; 4],
    /// +18: the CLUT word; the sub-palette `s` is stored as `(s >> 2) << 6 | (s & 3)`.
    pub clut: u16,
}

impl FaceTex {
    /// The sub-palette (0..15) the CLUT word names.
    pub fn band(&self) -> u16 {
        ((self.clut >> 6) * 4 + (self.clut & 3)) & 15
    }
}

/// One face.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Face {
    /// Vertex indices (word 0 bits 0-8, 9-17, 18-26; a quad's fourth word 1 bits 0-8).
    pub v: Vec<u16>,
    /// Word 3 on (color 0xCCBBGGRR and GPU code), then a Gouraud face's further corner colors.
    pub colors: Vec<u32>,
    /// Textured faces: UVs and CLUT.
    pub tex: Option<FaceTex>,
}

/// One level of detail.
#[derive(Clone, Debug, PartialEq)]
pub struct Lod {
    /// +0x24: one unit = 2^(scale - 16) / 4096 m.
    pub scale: u16,
    /// The vertices {x, y, z, w}.
    pub vertices: Vec<[i16; 4]>,
    /// The faces by kind (f3, f4, g3, g4, ft3, ft4, gt3, gt4).
    pub faces: Vec<Vec<Face>>,
}

/// `@(#)GT-CAR`: the model.
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    /// 0x10: wheel points FL, FR, RL, RR {x, y, z, 0}, 1/4096 m: each the tire's outer face.
    pub wheels: [[i16; 4]; 4],
    /// 0x30: front width, front radius, rear width, rear radius, 1/4096 m.
    pub wheel_sizes: [u16; 4],
    /// 0x40: per LOD {0, max distance, pointer slot (two u16)}; count at 0x3C.
    pub lod_table: Vec<[u16; 4]>,
    /// 0x80: the levels of detail.
    pub lods: Vec<Lod>,
}

impl Model {
    /// Reads a GT-CAR file.
    pub fn parse(d: &[u8]) -> Result<Model, Error> {
        if d.len() < 0x80 || d.get(..11) != Some(b"@(#)GT-CAR\0") {
            return Err(Error("not a @(#)GT-CAR".into()));
        }
        let n = u32_at(d, 0x3C)? as usize;
        if n > 3 {
            return Err(Error(format!("GT-CAR: {n} LODs")));
        }
        let mut wheels = [[0i16; 4]; 4];
        for (i, w) in wheels.iter_mut().enumerate() {
            for (k, x) in w.iter_mut().enumerate() {
                *x = i16_at(d, 0x10 + 8 * i + 2 * k)?;
            }
        }
        let mut wheel_sizes = [0u16; 4];
        for (k, x) in wheel_sizes.iter_mut().enumerate() {
            *x = u16_at(d, 0x30 + 2 * k)?;
        }
        let lod_table = (0..n)
            .map(|i| -> Result<[u16; 4], Error> {
                let o = 0x40 + 8 * i;
                Ok([u16_at(d, o)?, u16_at(d, o + 2)?, u16_at(d, o + 4)?, u16_at(d, o + 6)?])
            })
            .collect::<Result<_, _>>()?;
        let mut lods = Vec::with_capacity(n);
        let mut h = 0x80;
        for li in 0..n {
            let (lod, end) = lod(d, h).map_err(|e| Error(format!("LOD {li}: {}", e.0)))?;
            // 40 bytes of pointer slots before the next LOD
            h = if li + 1 < n { end + 40 } else { end };
            lods.push(lod);
        }
        Ok(Model {
            wheels,
            wheel_sizes,
            lod_table,
            lods,
        })
    }
}

fn lod(d: &[u8], h: usize) -> Result<(Lod, usize), Error> {
    let (nv, nn) = (usize::from(u16_at(d, h)?), usize::from(u16_at(d, h + 2)?));
    let mut p = h + 0x28;
    let vertices = (0..nv)
        .map(|i| -> Result<[i16; 4], Error> {
            let o = p + 8 * i;
            Ok([i16_at(d, o)?, i16_at(d, o + 2)?, i16_at(d, o + 4)?, i16_at(d, o + 6)?])
        })
        .collect::<Result<_, _>>()?;
    p += 8 * nv + 8 * nn;
    let mut faces = Vec::with_capacity(8);
    for (kind, size) in FACE_SIZE.iter().enumerate() {
        let count = usize::from(u16_at(d, h + 4 + 2 * kind)?);
        let mut v = Vec::with_capacity(count);
        for _ in 0..count {
            v.push(face(d, p, kind, *size)?);
            p += size;
        }
        faces.push(v);
    }
    Ok((
        Lod {
            scale: u16_at(d, h + 0x24)?,
            vertices,
            faces,
        },
        p,
    ))
}

fn face(d: &[u8], p: usize, kind: usize, size: usize) -> Result<Face, Error> {
    let (w0, w1) = (u32_at(d, p)?, u32_at(d, p + 4)?);
    let mut v = vec![
        (w0 & 0x1FF) as u16,
        ((w0 >> 9) & 0x1FF) as u16,
        ((w0 >> 18) & 0x1FF) as u16,
    ];
    if kind & 1 == 1 {
        v.push((w1 & 0x1FF) as u16);
    }
    let textured = kind >= 4;
    let color_end = if textured { 16 } else { size };
    let colors = (12..color_end)
        .step_by(4)
        .map(|o| u32_at(d, p + o))
        .collect::<Result<_, _>>()?;
    let tex = if textured {
        Some(FaceTex {
            uv: [
                [u8_at(d, p + 16)?, u8_at(d, p + 17)?],
                [u8_at(d, p + 20)?, u8_at(d, p + 21)?],
                [u8_at(d, p + 24)?, u8_at(d, p + 25)?],
                [u8_at(d, p + 26)?, u8_at(d, p + 27)?],
            ],
            clut: u16_at(d, p + 18)?,
        })
    } else {
        None
    };
    // the face's end must be inside the file too
    u8_at(d, p + size - 1)?;
    Ok(Face { v, colors, tex })
}

/// One GT-ARC entry, inflated when the archive says so (as `crate::rows::arc` reads every entry, one at a time
/// here so a car reads only its own pairs).
pub fn arc_entry(d: &[u8], i: usize) -> Result<Vec<u8>, Error> {
    if d.get(..10) != Some(b"@(#)GT-ARC") {
        return Err(Error("not a GT-ARC".into()));
    }
    let (flags, n) = (u16_at(d, 0x0C)?, usize::from(u16_at(d, 0x0E)?));
    if i >= n {
        return Err(Error(format!("GT-ARC entry {i} of {n}")));
    }
    let o = 0x10 + 12 * i;
    let (off, stored, size) = (
        u32_at(d, o)? as usize,
        u32_at(d, o + 4)? as usize,
        u32_at(d, o + 8)? as usize,
    );
    let past = || Error(format!("GT-ARC entry {i}: past the end"));
    if flags & 0x8000 != 0 {
        crate::rows::lz(d.get(off..off + stored).ok_or_else(past)?, size)
    } else {
        Ok(d.get(off..off + size).ok_or_else(past)?.to_vec())
    }
}

/// A GT-ARC's entry count.
pub fn arc_len(d: &[u8]) -> Result<usize, Error> {
    if d.get(..10) != Some(b"@(#)GT-ARC") {
        return Err(Error("not a GT-ARC".into()));
    }
    Ok(usize::from(u16_at(d, 0x0E)?))
}
