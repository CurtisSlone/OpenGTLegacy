//! `MDLS`, GT4's model set, as far as the drawing records need: the header counts, the shape
//! headers, the model programs' starts, the `Tex1` texture sets, and each shape's VIF stream (the UNPACKs into VU1
//! memory and the positions they carry).
//!
//! Header (offsets from the tag): 0x10 u32 size; 0x16 u16 models, u16 shapes, u16 materials, u16 texture sets;
//! 0x38 u32 model records (0x28 bytes each; +0x04 the bounding box, +0x18 the program), 0x3C the shape offset
//! table, 0x44 the texture set table (u32 -> texture-set-count x u32 offsets of `Tex1` sets).
//!
//! Shape header (0x10 bytes, then one 0x10 record per batch): +0x04 f32 the scale of integer positions, +0x08 u16
//! vertex format flags, +0x0A u16 batches, +0x0C u16 vertices, +0x0E u16 triangles, +0x10 u32 the header size; the
//! VIF stream follows (positions at VU address 0, texture coordinates at 0x40, normals or colors at 0x80, the GIF
//! tag at 0xC0).

use ovol::format::Error;
use ovol::models::records::material::Wrap;

use super::gs::{self, Gs, Picture};

pub(crate) fn u16at(d: &[u8], o: usize) -> Result<u16, Error> {
    d.get(o..o + 2)
        .map(|x| u16::from_le_bytes([x[0], x[1]]))
        .ok_or_else(|| Error(format!("offset {o:#x} past the end")))
}

pub(crate) fn u32at(d: &[u8], o: usize) -> Result<u32, Error> {
    d.get(o..o + 4)
        .map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]))
        .ok_or_else(|| Error(format!("offset {o:#x} past the end")))
}

pub(crate) fn f32at(d: &[u8], o: usize) -> Result<f32, Error> {
    u32at(d, o).map(f32::from_bits)
}

pub(crate) fn byte(d: &[u8], o: usize) -> Result<u8, Error> {
    d.get(o)
        .copied()
        .ok_or_else(|| Error(format!("offset {o:#x} past the end")))
}

/// Bytes after the op byte, for the fixed-length program ops.
pub fn op_args(op: u8) -> Option<usize> {
    Some(match op {
        0x00 | 0x0B | 0x0C | 0x0D | 0x1A | 0x1B | 0x1D | 0x1E | 0x22 | 0x23 | 0x25 | 0x26 | 0x2D | 0x2E => 0,
        0x17 | 0x18 | 0x43 | 0x4E | 0x4F | 0x56 | 0x57 | 0x58 => 0,
        0x04 | 0x08 | 0x1F | 0x29 | 0x2B | 0x2F | 0x50 | 0x59 => 1,
        0x05 | 0x09 | 0x1C | 0x20 | 0x45 | 0x48 | 0x4A | 0x4C => 2,
        0x21 | 0x24 | 0x32 | 0x35 => 4,
        0x14..=0x16 => 4,
        0x54 => 8,
        0x11 | 0x12 => 12,
        0x33 | 0x52 => 16,
        0x10 => 64,
        _ => return None,
    })
}

/// Length of the program instruction at `o` (op byte included).
pub fn op_len(d: &[u8], o: usize) -> Result<usize, Error> {
    let op = byte(d, o).map_err(|_| Error("program past the end".into()))?;
    let at = |k: usize| {
        byte(d, o + k)
            .map(usize::from)
            .map_err(|_| Error(format!("op {op:#04x} at {o:#x} cut short")))
    };
    Ok(match op {
        0x0A => 2 + 12 * at(1)? + 2,
        // switch: u16 variable, u8 cases, cases x u16 (0x4D the same encoding)
        0x06 | 0x4D => 4 + 2 * at(3)?,
        0x07 => 18 + 2 * at(17)?,
        _ => 1 + op_args(op).ok_or_else(|| Error(format!("unknown op {op:#04x} at {o:#x}")))?,
    })
}

/// The lighting materials of a model set (CARLIGHT2): the
/// table at the `MDLS` +0x40 offset, header +0x1A of them, 0x50 bytes each as GT3's `GTM1`: Ma (words 0..3), Md
/// (4..7), Ms (8..11), Me (12..15), the shininess (16). Empty when the set holds no table; an error when a
/// value is cut short or not finite.
pub fn lit_materials(d: &[u8]) -> Result<Vec<ovol::models::records::car::LitMaterial>, Error> {
    let n = usize::from(u16at(d, 0x1A)?);
    let at = u32at(d, 0x40)? as usize;
    if n == 0 || at == 0 {
        return Ok(Vec::new());
    }
    (0..n)
        .map(|i| {
            let o = at + 0x50 * i;
            let f = |k: usize| -> Result<f32, Error> {
                let x = f32at(d, o + 4 * k)?;
                if x.is_finite() {
                    Ok(x)
                } else {
                    Err(Error(format!("lighting material {i}: word {k} not finite")))
                }
            };
            let row =
                |k: usize| -> Result<[f32; 4], Error> { Ok([f(4 * k)?, f(4 * k + 1)?, f(4 * k + 2)?, f(4 * k + 3)?]) };
            Ok(ovol::models::records::car::LitMaterial {
                ambient: row(0)?,
                diffuse: row(1)?,
                specular: row(2)?,
                emission: row(3)?,
                shininess: f(16)?,
                lamp: false,
            })
        })
        .collect()
}

/// A shape's header.
#[derive(Clone, Debug, Default)]
pub struct Shape {
    pub offset: usize,
    pub scale: f32,
    pub batches: u16,
}

/// A model set's header and shapes.
#[derive(Clone, Debug, Default)]
pub struct Mdls {
    pub size: u32,
    pub models: u16,
    pub shapes: Vec<Shape>,
    /// Offsets (from the tag) of the `Tex1` sets.
    pub tex1: Vec<usize>,
}

/// Reads a model set's header, shapes and texture set table.
pub fn parse(d: &[u8]) -> Result<Mdls, Error> {
    if d.get(..4) != Some(b"MDLS".as_slice()) {
        return Err(Error("not MDLS".into()));
    }
    let size = u32at(d, 0x10)?;
    let (nm, ns, nts) = (u16at(d, 0x16)?, u16at(d, 0x18)?, u16at(d, 0x1C)?);
    let (so, tso) = (u32at(d, 0x3C)? as usize, u32at(d, 0x44)? as usize);
    let mut shapes = Vec::with_capacity(usize::from(ns));
    for i in 0..usize::from(ns) {
        let s = u32at(d, so + 4 * i)? as usize;
        shapes.push(Shape {
            offset: s,
            scale: f32at(d, s + 4)?,
            batches: u16at(d, s + 0x0A)?,
        });
    }
    let mut tex1 = Vec::new();
    if tso != 0 && nts > 0 {
        let list = u32at(d, tso)? as usize;
        for i in 0..usize::from(nts) {
            let o = u32at(d, list + 4 * i)? as usize;
            if d.get(o..o + 4) == Some(b"Tex1".as_slice()) {
                tex1.push(o);
            }
        }
    }
    // the model programs must be readable
    let mo = u32at(d, 0x38)? as usize;
    for k in 0..usize::from(nm) {
        let mut o = u32at(d, mo + 0x28 * k + 0x18)? as usize;
        let mut ops = 0usize;
        loop {
            let op = byte(d, o).map_err(|_| Error("program runs past the end".into()))?;
            let n = op_len(d, o)?;
            ops += 1;
            if op == 0x00 {
                break;
            }
            o += n;
            if ops > 1_000_000 {
                return Err(Error("program longer than a million ops".into()));
            }
        }
    }
    Ok(Mdls {
        size,
        models: nm,
        shapes,
        tex1,
    })
}

/// End of shape `i`'s bytes: the next shape's start above it, or `limit`.
pub fn shape_end(m: &Mdls, i: usize, limit: usize) -> usize {
    let s = m.shapes.get(i).map_or(0, |x| x.offset);
    m.shapes
        .iter()
        .map(|x| x.offset)
        .filter(|&o| o > s)
        .min()
        .unwrap_or(limit)
        .min(limit)
}

/// One VIF UNPACK.
#[derive(Clone, Debug, PartialEq)]
pub struct Unpack {
    /// vn << 2 | vl (0x8 = V3-32, 0x9 = V3-16, 0xC = V4-32, ...).
    pub format: u8,
    pub addr: u16,
    pub count: usize,
    pub unsigned: bool,
    pub masked: bool,
    /// Data offset (from the tag).
    pub data: usize,
    /// The VIF STMOD mode in force (0 plain, 1 offset: + row, 2 difference: + row, row = result).
    pub mode: u8,
    /// The VIF row registers set by the last STROW.
    pub row: [i32; 4],
    /// How many STROWs came before this UNPACK.
    pub row_set: u32,
}

fn unpack_bytes(format: u8, n: usize) -> usize {
    let (vn, vl) = (usize::from(format >> 2) + 1, usize::from(format & 3));
    let bits = if format == 0xF { 16 } else { vn * (32 >> vl) };
    (bits * n).div_ceil(32) * 4
}

/// The VIF codes of shape `s` (from its header end to `end`); every UNPACK's data is one value per written slot.
pub fn shape_unpacks(d: &[u8], s: &Shape, end: usize) -> Result<Vec<Unpack>, Error> {
    let hs = u32at(d, s.offset + 0x10)? as usize;
    let mut o = s.offset + hs.max(0x14);
    let mut out = Vec::new();
    let mut mode = 0u8;
    let mut row = [0i32; 4];
    let mut row_set = 0u32;
    while o + 4 <= end {
        let imm = u16at(d, o)?;
        let num = usize::from(byte(d, o + 2)?);
        let cmd = byte(d, o + 3)? & 0x7F;
        o += 4;
        match cmd {
            0x60..=0x7F => {
                let f = cmd & 0xF;
                let n = if num == 0 { 256 } else { num };
                out.push(Unpack {
                    format: f,
                    addr: imm & 0x3FF,
                    count: n,
                    unsigned: imm & 0x4000 != 0,
                    masked: cmd & 0x10 != 0,
                    data: o,
                    mode,
                    row,
                    row_set,
                });
                o += unpack_bytes(f, n);
            }
            0x20 => o += 4,
            0x30 => {
                for (k, r) in row.iter_mut().enumerate() {
                    *r = u32at(d, o + 4 * k)? as i32;
                }
                row_set += 1;
                o += 16;
            }
            0x05 => mode = (imm & 3) as u8,
            0x31 => o += 16,
            0x50 | 0x51 => o += 16 * if imm == 0 { 65536 } else { usize::from(imm) },
            // NOP, STCYCL, OFFSET, BASE, ITOP, STMOD, MSKPATH3, MARK, FLUSHE, FLUSH, FLUSHA, MSCAL, MSCALF, MSCNT
            0x00..=0x04 | 0x06 | 0x07 | 0x10 | 0x11 | 0x13 | 0x14 | 0x15 | 0x17 => {}
            // anything else: the shape's stream has ended
            _ => break,
        }
    }
    Ok(out)
}

/// Per UNPACK of the shape (in [`shape_unpacks`] order): the positions it carries (empty for other unpacks).
/// Positions are the unmasked V3-32 / V3-16 / V3-8 UNPACKs into VU addresses 0..0x3F. A shape whose scale word is 0
/// holds V3-32 floats (meters); otherwise integers in units of the scale, added to the VIF row registers in offset
/// and difference mode (difference mode also writes the sum back). A batch keeps the first NLOOP positions (its GIF
/// tag's count): positions past it are a second key pose.
pub fn shape_positions_by_unpack(d: &[u8], s: &Shape, end: usize) -> Result<Vec<Vec<[f32; 3]>>, Error> {
    let mut out = Vec::new();
    let mut row = [0i32; 4];
    let mut set = u32::MAX;
    let mut nloop = usize::MAX;
    let mut have = 0usize;
    for u in shape_unpacks(d, s, end)? {
        let mut v = Vec::new();
        if u.addr == 0xC0 && u.format == 0x8 && u.count == 1 && !u.masked {
            nloop = usize::from(u16at(d, u.data)? & 0x7FFF);
            have = 0;
        } else if have >= nloop {
            out.push(v);
            continue;
        } else if u.addr < 0x40 && !u.masked && matches!(u.format, 0x8..=0xA) {
            if u.row_set != set {
                row = u.row;
                set = u.row_set;
            }
            for i in 0..u.count {
                if u.format == 0x8 && s.scale == 0.0 {
                    v.push([
                        f32at(d, u.data + 12 * i)?,
                        f32at(d, u.data + 12 * i + 4)?,
                        f32at(d, u.data + 12 * i + 8)?,
                    ]);
                    continue;
                }
                let mut p = [0f32; 3];
                for (k, pk) in p.iter_mut().enumerate() {
                    let mut x = match u.format {
                        0x8 => u32at(d, u.data + 12 * i + 4 * k)? as i32,
                        0x9 => {
                            let raw = u16at(d, u.data + 6 * i + 2 * k)?;
                            if u.unsigned {
                                i32::from(raw)
                            } else {
                                i32::from(raw as i16)
                            }
                        }
                        _ => {
                            let raw = byte(d, u.data + 3 * i + k)?;
                            if u.unsigned {
                                i32::from(raw)
                            } else {
                                i32::from(raw as i8)
                            }
                        }
                    };
                    if u.mode != 0 {
                        x = x.wrapping_add(row[k]);
                    }
                    if u.mode == 2 {
                        row[k] = x;
                    }
                    *pk = x as f32 * s.scale;
                }
                v.push(p);
            }
        }
        if !v.is_empty() {
            let keep = nloop.saturating_sub(have).min(v.len());
            v.truncate(keep);
            have += keep;
        }
        out.push(v);
    }
    Ok(out)
}

/// A `Tex1` texture set (the header and entry layout are GT3's; empty placeholder sets have entry table offset 0):
/// per texture its TEX0 word and CLAMP word (entry +0x20), and the PSMCT32 uploads that fill GS memory.
#[derive(Clone, Debug, Default)]
pub struct Tex1 {
    /// Per texture: TEX0.
    pub entries: Vec<u64>,
    /// Per texture: the GS CLAMP register (WMS bits 0..1, WMT bits 2..3; [`clamp_wrap`]).
    pub clamps: Vec<u64>,
    /// (dbp, dbw, w, h, data offset).
    pub uploads: Vec<(u16, u16, u16, u16, usize)>,
}

/// Reads the `Tex1` set at `at` of `d`.
pub fn tex1(d: &[u8], at: usize) -> Result<Tex1, Error> {
    if d.get(at..at + 4) != Some(b"Tex1".as_slice()) {
        return Err(Error(format!("no Tex1 at {at:#x}")));
    }
    let n = usize::from(u16at(d, at + 0x14)?);
    let nu = usize::from(u16at(d, at + 0x16)?);
    let eo = u32at(d, at + 0x18)? as usize;
    let uo = u32at(d, at + 0x1C)? as usize;
    let mut s = Tex1::default();
    if eo == 0 || n == 0 {
        return Ok(s);
    }
    for i in 0..n {
        let e = at + eo + 0x28 * i;
        s.entries
            .push(u64::from(u32at(d, e)?) | u64::from(u32at(d, e + 4)?) << 32);
        s.clamps
            .push(u64::from(u32at(d, e + 0x20)?) | u64::from(u32at(d, e + 0x24)?) << 32);
    }
    if nu > 0 {
        let mut p = at + u32at(d, at + uo)? as usize;
        for j in 0..nu {
            let r = at + uo + 4 + 12 * j;
            let u = (u16at(d, r)?, u16at(d, r + 2)?, u16at(d, r + 4)?, u16at(d, r + 6)?, p);
            p += usize::from(u.2) * usize::from(u.3) * 4;
            if p > d.len() {
                return Err(Error(format!("Tex1 at {at:#x}: upload {j} runs past the data")));
            }
            s.uploads.push(u);
        }
    }
    Ok(s)
}

/// The wrap per axis (u, v) of a GS CLAMP register: modes 0 (repeat) and 3 (region repeat) repeat, 1 (clamp) and
/// 2 (region clamp) clamp; a region mode is drawn as its whole-picture form (the renderer's sampler has no region).
pub fn clamp_wrap(clamp: u64) -> [Wrap; 2] {
    let m = |at: u32| match (clamp >> at) & 3 {
        0 | 3 => Wrap::Repeat,
        _ => Wrap::Clamp,
    };
    [m(0), m(2)]
}

impl Tex1 {
    /// Texture `t`'s wrap ([`clamp_wrap`]; clamp when the set has no such entry).
    pub fn wrap(&self, t: usize) -> [Wrap; 2] {
        self.clamps.get(t).map_or([Wrap::Clamp; 2], |&c| clamp_wrap(c))
    }

    /// GS memory after the set's uploads.
    pub fn gs(&self, d: &[u8]) -> Gs {
        let mut g = Gs::default();
        for &(dbp, dbw, w, h, data) in &self.uploads {
            let n = usize::from(w) * usize::from(h) * 4;
            if let Some(b) = d.get(data..data + n) {
                g.write32(u32::from(dbp), u32::from(dbw), u32::from(w), u32::from(h), b);
            }
        }
        g
    }
}

/// One model set with its texture sets.
pub struct Set {
    pub bytes: Vec<u8>,
    pub m: Mdls,
    pub tex: Vec<Tex1>,
    /// The draws' program matrices are applied to their batches (a car body set).
    pub place: bool,
    /// Texture coordinates read through the VIF row registers (the car export's reading).
    pub uv_rows: bool,
}

impl Set {
    /// Reads a model set.
    pub fn new(bytes: Vec<u8>) -> Result<Set, Error> {
        let m = parse(&bytes)?;
        let tex = m.tex1.iter().map(|&o| tex1(&bytes, o)).collect::<Result<_, _>>()?;
        Ok(Set {
            bytes,
            m,
            tex,
            place: false,
            uv_rows: true,
        })
    }

    /// A car's body set (CAR4 slot 2): its shapes placed by their program's matrices.
    pub fn car_body(bytes: Vec<u8>) -> Result<Set, Error> {
        let mut s = Set::new(bytes)?;
        s.place = true;
        Ok(s)
    }

    /// The texture set a draw selected, if the set has it.
    pub fn tex_index(&self, set: Option<u8>) -> Option<usize> {
        set.map(usize::from).filter(|&s| s < self.tex.len())
    }

    /// A course or sky model set: texture coordinates read.
    pub fn course(bytes: Vec<u8>) -> Result<Set, Error> {
        let mut s = Set::new(bytes)?;
        s.uv_rows = false;
        Ok(s)
    }

    /// The RGBA picture of texture `t` of texture set `s` (None if absent).
    pub fn picture(&self, s: usize, t: usize) -> Option<Picture> {
        let set = self.tex.get(s)?;
        let e = *set.entries.get(t)?;
        Some(gs::picture(&set.gs(&self.bytes), e))
    }

    /// The wrap of texture `t` of texture set `s` (clamp if absent).
    pub fn wrap(&self, s: usize, t: usize) -> [Wrap; 2] {
        self.tex.get(s).map_or([Wrap::Clamp; 2], |x| x.wrap(t))
    }
}

#[cfg(test)]
mod tests;
