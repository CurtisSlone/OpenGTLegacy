//! A model set's programs walked under one choice of switch cases, and its shapes as triangle lists.
//!
//! * A shape is one or more **batches**. A batch starts with the GIF tag UNPACK (V3-32, one element, VU address
//!   0xC0) and fills VU memory: positions at 0, texture coordinates at 0x40 (V2-16 / 4096, V2-8, V2-32, or V3-32
//!   with q), normals at 0x80 (V3-8 / 127, or V3-32) or vertex colors at 0x80 (V4-8, GS scale: 0x80 = 1.0), and the
//!   **strip table**: a masked S-8 UNPACK at 0x40 (u8 count, then 3 x (length - 2) per strip). Strips alternate their
//!   winding.
//! * Batch `k`'s texture word is the u16 at shape + 0x16 + 8k: bits 0..8 the texture (1-based in the texture set the
//!   program selected; 0 = none).
//! * Program jumps: 0x08 (u8) and 0x09 (u16) go to the operand's own position + the operand; switch (0x06 / 0x4D)
//!   case k goes to its table entry's position + the entry; the default is the code after the table. 0x07 (LOD)
//!   level k the same way.
//! * The GS state a program sets before each shape (0x20 ALPHA, 0x24 FRAME's FBMSK, 0x25 / 0x26 depth writes) and
//!   the batch's own GIF PRIM (ABE) give its draw pass: frame-buffer-alpha passes (the sheen and its masks) are left
//!   out, the rest drawn opaque, blended or added.

use ovol::format::Error;

use super::mdls::{self, Set, Shape, byte, f32at, u16at, u32at};

/// The GS state a program has set when it draws a shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GsState {
    /// The ALPHA register's low byte (A bits 0-1, B 2-3, C 4-5, D 6-7).
    pub alpha: u8,
    /// The ALPHA register's FIX byte.
    pub fix: u8,
    /// Depth writes on.
    pub zwrite: bool,
    /// FRAME's FBMSK (bits set are not written).
    pub fbmask: u32,
    /// The alpha test operand of op 0x2F.
    pub atest: Option<u8>,
    /// The alpha test on (0x1A) or off (0x1B).
    pub ate: bool,
    /// Its method and reference (0x1C).
    pub atst: (u8, u8),
}

impl Default for GsState {
    fn default() -> Self {
        GsState {
            alpha: 0x44,
            fix: 0,
            zwrite: true,
            fbmask: 0,
            atest: None,
            ate: true,
            atst: (6, 0x20),
        }
    }
}

const FBMSK_ALPHA_ONLY: u32 = 0x00FF_FFFF;
const PRIM_ABE: u16 = 1 << 6;

impl GsState {
    /// Applies the state op at `o` (any other op leaves the state as it is).
    pub fn apply(&mut self, d: &[u8], o: usize) {
        match d.get(o) {
            Some(0x20) => {
                if let (Some(&a), Some(&f)) = (d.get(o + 1), d.get(o + 2)) {
                    self.alpha = a;
                    self.fix = f;
                }
            }
            Some(0x24) => {
                if let Some(b) = d.get(o + 1..o + 5) {
                    self.fbmask = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                }
            }
            Some(0x25) => self.zwrite = false,
            Some(0x26) => self.zwrite = true,
            Some(0x2F) => self.atest = d.get(o + 1).copied(),
            Some(0x1A) => self.ate = true,
            Some(0x1B) => self.ate = false,
            Some(0x1C) => {
                if let (Some(&m), Some(&r)) = (d.get(o + 1), d.get(o + 2)) {
                    self.atst = (m, r);
                }
            }
            _ => {}
        }
    }
}

impl GsState {
    /// The lowest picture alpha (the GS alpha x 2, as [`super::gs::Picture`] stores it) the alpha test keeps; 0 when
    /// every texel is written. The test is TEST's ATE / ATST / AREF (ops 0x1A, 0x1B, 0x1C); a fail mode that still
    /// writes color (op 0x2F: 1 FB_ONLY, 3 RGB_ONLY) writes every texel. Methods: 1 ALWAYS, 5 GEQUAL, 6 GREATER
    /// (every car and course draw on the disc uses GREATER 0 or GREATER 0x20, a few GREATER 0x7F); the others are
    /// read as GREATER 0x3F (half alpha, the export's old cut).
    pub fn keep_min(&self) -> u8 {
        if matches!(self.atest, Some(1 | 3)) {
            return 0;
        }
        self.pass_min()
    }

    /// The lowest picture alpha that passes the alpha test, whatever the fail mode does with the rest (0: every
    /// texel passes; methods as in [`GsState::keep_min`]).
    pub fn pass_min(&self) -> u8 {
        if !self.ate {
            return 0;
        }
        let r = u16::from(self.atst.1);
        let min = match self.atst.0 {
            1 => 0,
            5 => 2 * r,
            6 => 2 * r + 1,
            _ => 0x80,
        };
        min.min(255) as u8
    }
}

/// The GS alpha blend `(Cs - Cd) x As + Cd`.
const ALPHA_NORMAL: u8 = 0x44;

/// A blended batch drawn as the GS draws it under a test that passes only full alpha ([`Batch::full_split`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Split {
    /// The lowest picture alpha that passes (0xFF): those texels are drawn opaque, depth written.
    pub keep: u8,
    /// The texels that fail still blend (fail mode 1 FB_ONLY or 3 RGB_ONLY), without depth; else they are dropped.
    pub fail_blends: bool,
}

/// How a kept batch is drawn without frame-buffer alpha.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Look {
    /// Opaque (cut where the texture is clear).
    Opaque,
    /// Alpha blended: texel alpha x vertex alpha.
    Blend,
    /// Added over what is there.
    Add,
}

impl Look {
    /// The look's name in material names.
    pub fn name(self) -> &'static str {
        match self {
            Look::Opaque => "opaque",
            Look::Blend => "blend",
            Look::Add => "add",
        }
    }

    /// A GS vertex color (0x80 = 1.0) as the drawing records hold it.
    pub fn color(self, c: [u8; 4]) -> [f32; 4] {
        let f = |x: u8| (f32::from(x) / 128.0).min(1.0);
        match self {
            Look::Opaque => [f(c[0]), f(c[1]), f(c[2]), 1.0],
            Look::Blend => [f(c[0]), f(c[1]), f(c[2]), f(c[3])],
            Look::Add => [f(c[0]) * f(c[3]), f(c[1]) * f(c[3]), f(c[2]) * f(c[3]), 1.0],
        }
    }
}

/// A shape vertex.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    pub p: [f32; 3],
    pub n: Option<[f32; 3]>,
    /// GS scale (0x80 = 1.0).
    pub c: Option<[u8; 4]>,
    pub uv: [f32; 2],
}

/// A batch as a triangle list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Batch {
    pub verts: Vec<Vertex>,
    pub tris: Vec<[u32; 3]>,
    /// The texture word (bits 0..8: 1-based texture in the selected set; 0 none).
    pub tex: u16,
    /// The GIF tag's PRIM field when its PRE bit is set.
    pub prim: Option<u16>,
    /// The GS state of the draw that drew this batch.
    pub gs: GsState,
}

impl Batch {
    /// The batch's texture (0-based), if any.
    pub fn texture(&self) -> Option<usize> {
        let t = usize::from(self.tex & 0x1FF);
        if t == 0 || t == 0x1FF { None } else { Some(t - 1) }
    }

    /// How the batch is drawn; None for a pass left out (a frame-buffer alpha mask, or a sheen weighted by the
    /// frame buffer's alpha).
    pub fn look(&self) -> Option<Look> {
        let gs = &self.gs;
        if gs.fbmask & FBMSK_ALPHA_ONLY == FBMSK_ALPHA_ONLY {
            return None;
        }
        let abe = self.prim.is_some_and(|p| p & PRIM_ABE != 0);
        let c = (gs.alpha >> 4) & 3;
        if abe && c == 1 {
            return None;
        }
        if abe {
            let (a, b, d) = (gs.alpha & 3, (gs.alpha >> 2) & 3, (gs.alpha >> 6) & 3);
            // (Cs - 0) x As + Cd: added; anything else drawn as ordinary blending
            return Some(if a == 0 && b == 2 && c == 0 && d == 1 {
                Look::Add
            } else {
                Look::Blend
            });
        }
        // (a color-only write, FBMSK 0xFF000000, is drawn as seen)
        Some(Look::Opaque)
    }
}

impl Batch {
    /// A blended batch (ALPHA 0x44, `(Cs - Cd) x As + Cd`) that writes color and depth under an alpha test passing
    /// only full alpha (GREATER 0x7F, GEQUAL 0x80; GT4 sets GREATER 0x7F with fail mode 3 RGB_ONLY on courses' cards
    /// and some car bodies): the texels that pass have As 1.0, so the GS draws them opaque and writes their depth;
    /// the rest blend without depth (fail modes 1 / 3) or are dropped. Drawn as one blend pass without depth, such a
    /// body shows what is behind it (`gt4-ford0013`). None for any other batch, and when a vertex alpha under 0x80
    /// makes every texel fail.
    pub fn full_split(&self) -> Option<Split> {
        let g = &self.gs;
        if self.look() != Some(Look::Blend)
            || g.alpha != ALPHA_NORMAL
            || !g.zwrite
            || g.fbmask & 0x00FF_FFFF != 0
            || g.pass_min() < 0xFF
            || self.verts.iter().any(|v| v.c.is_some_and(|c| c[3] < 0x80))
        {
            return None;
        }
        Some(Split {
            keep: 0xFF,
            fail_blends: matches!(g.atest, Some(1 | 3)),
        })
    }
}

impl Batch {
    /// GT4's light-shadow hull: an untextured blended batch whose every vertex is black with alpha under 0x80 (the
    /// body's model 1 on 803 of 807 cars, 93,124 triangles at LOD 0, alpha 0 at its outer edge to 0x4D). It is
    /// GT3's light shadow (node 1, which GT3 draws sheared onto the ground along the car light; GT3 Revisited
    /// car_model.md, facts) in GT4's set: drawn where it lies it is a see-through black shell from the roof line to
    /// the road. Legacy left it out (gt2-ovol `render::light_shadow_out`; its).
    pub fn is_light_shadow(&self) -> bool {
        self.texture().is_none()
            && self.look() == Some(Look::Blend)
            && !self.verts.is_empty()
            && self
                .verts
                .iter()
                .all(|v| v.c.is_some_and(|c| c[0] == 0 && c[1] == 0 && c[2] == 0 && c[3] < 0x80))
    }
}

#[derive(Default)]
struct Acc {
    pos: Vec<[f32; 3]>,
    nrm: Vec<[f32; 3]>,
    col: Vec<[u8; 4]>,
    uv: Vec<[f32; 2]>,
    uv_at: Vec<Option<[f32; 2]>>,
    strips: Vec<usize>,
}

fn finish(d: &[u8], s: &Shape, out: &mut Vec<Batch>, prim: Option<u16>, a: &mut Acc) -> Result<(), Error> {
    if !a.uv_at.is_empty() {
        // (a slot no UNPACK wrote keeps 0)
        a.uv.clear();
        a.uv.extend(a.uv_at.iter().map(|c| c.unwrap_or([0.0; 2])));
    }
    a.uv_at.clear();
    let k = out.len();
    let tex = if k < usize::from(s.batches) {
        u16at(d, s.offset + 0x16 + 8 * k)?
    } else {
        0
    };
    let verts: Vec<Vertex> = (0..a.pos.len())
        .map(|i| Vertex {
            p: a.pos[i],
            n: a.nrm.get(i).copied(),
            c: a.col.get(i).copied(),
            uv: a.uv.get(i).copied().unwrap_or([0.0, 0.0]),
        })
        .collect();
    let mut tris = Vec::new();
    let mut v = 0usize;
    for &n in &a.strips {
        for j in 0..n.saturating_sub(2) {
            let (p, q, r) = ((v + j) as u32, (v + j + 1) as u32, (v + j + 2) as u32);
            if r as usize >= verts.len() {
                break;
            }
            tris.push(if j % 2 == 0 { [p, q, r] } else { [q, p, r] });
        }
        v += n;
    }
    a.strips.clear();
    out.push(Batch {
        verts,
        tris,
        tex,
        prim,
        gs: GsState::default(),
    });
    a.pos.clear();
    a.nrm.clear();
    a.col.clear();
    a.uv.clear();
    Ok(())
}

/// The shape's batches as triangle lists, the texture coordinates read as the VIF writes them: every unmasked V2-32
/// / V2-16 / V2-8 UNPACK into the coordinates' slots (VU 0x40..0x7F) at its own slot, through the row registers in
/// offset and difference mode.
pub fn shape_batches(d: &[u8], s: &Shape, end: usize) -> Result<Vec<Batch>, Error> {
    shape_batches_rows(d, s, end, true)
}

/// [`shape_batches`], or with `uv_rows` false the texture coordinates:
/// only the V2-16 (/ 4096) and V2-32 UNPACKs at VU 0x40, appended in order, without the row registers.
pub fn shape_batches_rows(d: &[u8], s: &Shape, end: usize, uv_rows: bool) -> Result<Vec<Batch>, Error> {
    let mut out: Vec<Batch> = Vec::new();
    let (mut uv_row, mut uv_set) = ([0i32; 2], u32::MAX);
    let mut a = Acc::default();
    let mut started = false;
    let mut prim: Option<u16> = None;
    let positions = mdls::shape_positions_by_unpack(d, s, end)?;
    for (u, ps) in mdls::shape_unpacks(d, s, end)?.into_iter().zip(positions) {
        let n = u.count;
        match (u.addr, u.format, u.masked) {
            (0xC0, 0x8, false) if n == 1 => {
                if started {
                    finish(d, s, &mut out, prim, &mut a)?;
                }
                started = true;
                // the GIF tag's second word: PRE at bit 14, PRIM at bits 15..25
                let w1 = u32at(d, u.data + 4)?;
                prim = (w1 & 0x4000 != 0).then_some(((w1 >> 15) & 0x7FF) as u16);
            }
            (addr, _, false) if addr < 0x40 && !ps.is_empty() => a.pos.extend(ps),
            (0x40, 0x2, true) => {
                let k = usize::from(byte(d, u.data)?);
                a.strips = (1..=k.min(n.saturating_sub(1)))
                    .map(|i| byte(d, u.data + i).map(|b| usize::from(b) / 3 + 2))
                    .collect::<Result<_, _>>()?;
            }
            (addr, 0x4..=0x6, false) if uv_rows && (0x40..0x80).contains(&addr) => {
                if u.row_set != uv_set {
                    uv_row = [u.row[0], u.row[1]];
                    uv_set = u.row_set;
                }
                let at = usize::from(addr - 0x40);
                // V2-32: floats on most shapes, integers in 1 / 4096 where an UNPACK holds a nonzero word whose float
                // exponent is 0 or 255
                let ints = u.format == 0x4
                    && (0..2 * n).any(|k| {
                        u32at(d, u.data + 4 * k)
                            .is_ok_and(|w| w & 0x7FFF_FFFF != 0 && matches!((w >> 23) & 0xFF, 0 | 0xFF))
                    });
                if a.uv_at.len() < at + n {
                    a.uv_at.resize(at + n, None);
                }
                for i in 0..n {
                    let mut c = [0f32; 2];
                    for (k, ck) in c.iter_mut().enumerate() {
                        let raw: i32 = match u.format {
                            0x4 => u32at(d, u.data + 8 * i + 4 * k)? as i32,
                            0x5 => {
                                let r = u16at(d, u.data + 4 * i + 2 * k)?;
                                if u.unsigned { i32::from(r) } else { i32::from(r as i16) }
                            }
                            _ => {
                                let r = byte(d, u.data + 2 * i + k)?;
                                if u.unsigned { i32::from(r) } else { i32::from(r as i8) }
                            }
                        };
                        let x = if u.mode != 0 { raw.wrapping_add(uv_row[k]) } else { raw };
                        if u.mode == 2 {
                            uv_row[k] = x;
                        }
                        *ck = if u.format == 0x4 && !ints {
                            f32::from_bits(x as u32)
                        } else {
                            x as f32 / 4096.0
                        };
                    }
                    a.uv_at[at + i] = Some(c);
                }
            }
            (0x40, 0x5, false) => {
                for i in 0..n {
                    let c = |k: usize| u16at(d, u.data + 4 * i + 2 * k).map(|r| f32::from(r as i16) / 4096.0);
                    a.uv.push([c(0)?, c(1)?]);
                }
            }
            (0x40, 0x4, false) => {
                for i in 0..n {
                    a.uv.push([f32at(d, u.data + 8 * i)?, f32at(d, u.data + 8 * i + 4)?]);
                }
            }
            (0x40, 0x8, false) => {
                // (s, t, q): the GS divides by q
                for i in 0..n {
                    let q = f32at(d, u.data + 12 * i + 8)?;
                    let q = if q.abs() > 1e-6 { q } else { 1.0 };
                    a.uv.push([f32at(d, u.data + 12 * i)? / q, f32at(d, u.data + 12 * i + 4)? / q]);
                }
            }
            (0x80, 0xA, false) => {
                for i in 0..n {
                    let b = |k: usize| byte(d, u.data + 3 * i + k).map(|x| f32::from(x as i8) / 127.0);
                    a.nrm.push([b(0)?, b(1)?, b(2)?]);
                }
            }
            (0x80, 0x8, false) => {
                for i in 0..n {
                    a.nrm.push([
                        f32at(d, u.data + 12 * i)?,
                        f32at(d, u.data + 12 * i + 4)?,
                        f32at(d, u.data + 12 * i + 8)?,
                    ]);
                }
            }
            (0x80, 0xE, false) => {
                for i in 0..n {
                    let b = |k: usize| byte(d, u.data + 4 * i + k);
                    a.col.push([b(0)?, b(1)?, b(2)?, b(3)?]);
                }
            }
            _ => {}
        }
    }
    if started {
        finish(d, s, &mut out, prim, &mut a)?;
    }
    Ok(out)
}

/// A 4x4 matrix for row vectors (p' = [x y z 1] M; row 3 the translation), as GT4's programs keep them.
pub type Place = [f32; 16];

const IDENTITY: Place = [
    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
];

/// `a` then `b` (row vectors: a point goes through `a` first).
fn place_mul(a: &Place, b: &Place) -> Place {
    let mut r = [0f32; 16];
    for i in 0..4 {
        for j in 0..4 {
            r[4 * i + j] = (0..4).map(|k| a[4 * i + k] * b[4 * k + j]).sum();
        }
    }
    r
}

/// The turn by `rad` about the unit axis, right-handed, for row vectors.
fn turn(axis: [f32; 3], rad: f32) -> Place {
    let l = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
    if l.is_nan() || l <= 0.0 || !rad.is_finite() {
        return IDENTITY;
    }
    let [x, y, z] = axis.map(|a| a / l);
    let (s, c) = rad.sin_cos();
    let t = 1.0 - c;
    let col = [
        [t * x * x + c, t * x * y - s * z, t * x * z + s * y],
        [t * x * y + s * z, t * y * y + c, t * y * z - s * x],
        [t * x * z - s * y, t * y * z + s * x, t * z * z + c],
    ];
    let mut r = IDENTITY;
    for i in 0..3 {
        for j in 0..3 {
            r[4 * i + j] = col[j][i];
        }
    }
    r
}

/// A point through a [`Place`].
pub fn place_point(m: &Place, p: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|j| p[0] * m[j] + p[1] * m[4 + j] + p[2] * m[8 + j] + m[12 + j])
}

/// A direction through a [`Place`]'s linear part, renormalized only when the part scales.
pub fn place_dir(m: &Place, n: [f32; 3]) -> [f32; 3] {
    let v: [f32; 3] = std::array::from_fn(|j| n[0] * m[j] + n[1] * m[4 + j] + n[2] * m[8 + j]);
    let (l0, l) = (
        (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt(),
        (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt(),
    );
    if l > 0.0 && (l - l0).abs() > 1e-4 {
        v.map(|x| x * l0 / l)
    } else {
        v
    }
}

/// True when a [`Place`] mirrors (its linear part's determinant is negative).
pub fn place_mirrors(m: &Place) -> bool {
    let d =
        m[0] * (m[5] * m[10] - m[6] * m[9]) - m[1] * (m[4] * m[10] - m[6] * m[8]) + m[2] * (m[4] * m[9] - m[5] * m[8]);
    d < 0.0
}

/// One matrix op of a program on the stack's top (each op applies locally): 0x0F load, 0x10 multiply, 0x11
/// translate, 0x12 scale, 0x13 turn about an axis (radians), 0x14 / 0x15 / 0x16 turn about x / y / z (degrees).
fn place_op(d: &[u8], o: usize, top: &mut Place) {
    let f = |k: usize| {
        d.get(o + 1 + 4 * k..o + 5 + 4 * k)
            .map_or(0.0, |b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    match d.get(o).copied() {
        Some(0x0F) => *top = std::array::from_fn(f),
        Some(0x10) => *top = place_mul(&std::array::from_fn(f), top),
        Some(0x11) => {
            let t = [f(0), f(1), f(2)];
            for j in 0..4 {
                top[12 + j] += t[0] * top[j] + t[1] * top[4 + j] + t[2] * top[8 + j];
            }
        }
        Some(0x12) => {
            for r in 0..3 {
                let k = f(r);
                for j in 0..4 {
                    top[4 * r + j] *= k;
                }
            }
        }
        Some(0x13) => *top = place_mul(&turn([f(0), f(1), f(2)], f(3)), top),
        Some(op @ 0x14..=0x16) => {
            let mut axis = [0.0; 3];
            axis[usize::from(op - 0x14)] = 1.0;
            *top = place_mul(&turn(axis, f(0).to_radians()), top);
        }
        _ => {}
    }
}

/// One shape drawn by a program.
#[derive(Clone, Debug, PartialEq)]
pub struct Draw {
    pub shape: u16,
    /// The texture set selected by op 0x2B.
    pub set: Option<u8>,
    /// The GS draw state at this draw.
    pub gs: GsState,
    /// The program's matrix at this draw (None: the identity).
    pub xf: Option<Place>,
    /// The outside slot the program selected (ops 0x50 / 0x51; cleared by 0x2B / 0x2C).
    pub outside: Option<u8>,
}

/// The switches met on a walk: (variable, cases).
pub type Switches = Vec<(u16, u8)>;

/// Walks a program from `start` taking LOD level `lod` at a LOD switch and, at each switch, the case `pick` returns
/// (`u8::MAX` = the default), the matrix stack applied when `place`. Returns the draws in order and the switches met.
/// A suspension link's scope (callbacks 20..35) is walked over: its shapes stay as stored.
pub fn walk(
    d: &[u8],
    start: usize,
    lod: u8,
    place: bool,
    pick: &dyn Fn(u16) -> u8,
) -> Result<(Vec<Draw>, Switches), Error> {
    walk_lods(d, start, lod, place, pick, &mut Vec::new())
}

/// A LOD switch (op 0x07) met on a walk: its offset, its four floats as stored and its level count.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LodSeen {
    pub at: usize,
    pub operands: [f32; 4],
    pub levels: u8,
}

/// [`walk`], also listing the LOD switches it meets (in order, each time it meets one).
pub fn walk_lods(
    d: &[u8],
    start: usize,
    lod: u8,
    place: bool,
    pick: &dyn Fn(u16) -> u8,
    lods: &mut Vec<LodSeen>,
) -> Result<(Vec<Draw>, Switches), Error> {
    let mut o = start;
    let mut set = None;
    let mut gs = GsState::default();
    let mut draws = Vec::new();
    let mut sw: Switches = Vec::new();
    let mut stack: Vec<(Place, bool)> = vec![(IDENTITY, false)];
    let mut outside: Option<u8> = None;
    let xf = |st: &Vec<(Place, bool)>| st.last().map(|t| t.0).filter(|m| place && *m != IDENTITY);
    for _ in 0..1_000_000 {
        let op = byte(d, o).map_err(|_| Error("program runs past the end".into()))?;
        let n = mdls::op_len(d, o)?;
        let mut next = o + n;
        gs.apply(d, o);
        match op {
            0x00 => return Ok((draws, sw)),
            0x2B => {
                set = Some(byte(d, o + 1)?);
                outside = None;
            }
            0x04 => draws.push(Draw {
                shape: u16::from(byte(d, o + 1)?),
                set,
                gs,
                xf: xf(&stack),
                outside,
            }),
            0x05 => draws.push(Draw {
                shape: u16at(d, o + 1)?,
                set,
                gs,
                xf: xf(&stack),
                outside,
            }),
            0x2C => outside = None,
            0x50 | 0x51 => outside = d.get(o + 1).copied(),
            0x0C if place => {
                let top = *stack.last().unwrap_or(&(IDENTITY, false));
                stack.push(top);
            }
            0x0D if place => {
                if stack.len() > 1 {
                    stack.pop();
                }
            }
            0x0F..=0x16 if place => {
                if let Some(top) = stack.last_mut().filter(|t| !t.1) {
                    place_op(d, o, &mut top.0);
                }
            }
            0x59 if place && (20..=35).contains(&byte(d, o + 1)?) => {
                if let Some(top) = stack.last_mut() {
                    top.1 = true;
                }
            }
            0x08 => next = o + 1 + usize::from(byte(d, o + 1)?),
            0x09 => next = o + 1 + usize::from(u16at(d, o + 1)?),
            0x07 => {
                let lv = byte(d, o + 17)?;
                lods.push(LodSeen {
                    at: o,
                    operands: [f32at(d, o + 1)?, f32at(d, o + 5)?, f32at(d, o + 9)?, f32at(d, o + 13)?],
                    levels: lv,
                });
                let k = usize::from(lod.min(lv.saturating_sub(1)));
                let p = o + 18 + 2 * k;
                next = p + usize::from(u16at(d, p)?);
            }
            0x06 | 0x4D => {
                let var = u16at(d, o + 1)?;
                let nc = byte(d, o + 3)?;
                if place
                    && op == 0x06
                    && (20..=35).contains(&var)
                    && let Some(top) = stack.last_mut()
                {
                    top.1 = true;
                }
                if !sw.contains(&(var, nc)) {
                    sw.push((var, nc));
                }
                let k = pick(var);
                if k < nc {
                    let p = o + 4 + 2 * usize::from(k);
                    next = p + usize::from(u16at(d, p)?);
                }
            }
            _ => {}
        }
        o = next;
    }
    Err(Error("program walk did not end".into()))
}

/// A model's program start.
pub fn program_start(set: &Set, model: usize) -> Result<usize, Error> {
    let mo = u32at(&set.bytes, 0x38)? as usize;
    if model >= usize::from(set.m.models) {
        return Err(Error(format!("model {model} of {}", set.m.models)));
    }
    Ok(u32at(&set.bytes, mo + 0x28 * model + 0x18)? as usize)
}

/// Switch choices: variable -> case. Variables not listed take case 0.
pub type Picks = std::collections::BTreeMap<u16, u8>;

/// The LOD switches model `model` meets at LOD `lod` under `picks`.
pub fn model_lods(set: &Set, model: usize, lod: u8, picks: &Picks) -> Result<Vec<LodSeen>, Error> {
    let start = program_start(set, model)?;
    let mut out = Vec::new();
    walk_lods(
        &set.bytes,
        start,
        lod,
        set.place,
        &|v| picks.get(&v).copied().unwrap_or(0),
        &mut out,
    )?;
    Ok(out)
}

/// The draws of model `model` at LOD `lod` under `picks`.
pub fn model_draws(set: &Set, model: usize, lod: u8, picks: &Picks) -> Result<(Vec<Draw>, Switches), Error> {
    let start = program_start(set, model)?;
    walk(&set.bytes, start, lod, set.place, &|v| {
        picks.get(&v).copied().unwrap_or(0)
    })
}

/// A batch through its draw's program matrix: positions and normals, the winding turned over under a mirror.
fn place_batch(b: &mut Batch, m: &Place) {
    for v in &mut b.verts {
        v.p = place_point(m, v.p);
        if let Some(n) = v.n {
            v.n = Some(place_dir(m, n));
        }
    }
    if place_mirrors(m) {
        for t in &mut b.tris {
            t.swap(0, 1);
        }
    }
}

/// All batches drawn by `draws`, with the texture set each one reads.
pub fn draw_batches(set: &Set, draws: &[Draw]) -> Result<Vec<(Batch, Option<usize>)>, Error> {
    let mut out = Vec::new();
    for d in draws {
        let i = usize::from(d.shape);
        let Some(shape) = set.m.shapes.get(i) else { continue };
        let end = mdls::shape_end(&set.m, i, set.m.size as usize);
        for mut b in shape_batches_rows(&set.bytes, shape, end, set.uv_rows)? {
            b.gs = d.gs;
            if set.place
                && let Some(m) = &d.xf
            {
                place_batch(&mut b, m);
            }
            out.push((b, set.tex_index(d.set)));
        }
    }
    Ok(out)
}

/// `Pat0`, a paint patch file: u16 paints at 0x10, u16 patches per paint at 0x12, then paints x patches u32 offsets
/// of records {u32 target offset in the model set, u32 size, size bytes}. Paint `p` = its patches applied.
pub struct Pat0 {
    pub paints: u16,
    /// Per paint: (target, bytes).
    pub patches: Vec<Vec<(usize, Vec<u8>)>>,
}

/// Reads a `Pat0` file.
pub fn pat0(d: &[u8]) -> Result<Pat0, Error> {
    if d.get(..4) != Some(b"Pat0".as_slice()) {
        return Err(Error("not Pat0".into()));
    }
    let paints = u16at(d, 0x10)?;
    let per = usize::from(u16at(d, 0x12)?);
    let mut patches = Vec::new();
    for p in 0..usize::from(paints) {
        let mut v = Vec::new();
        for k in 0..per {
            let r = u32at(d, 0x20 + 4 * (p * per + k))? as usize;
            let t = u32at(d, r)? as usize;
            let n = u32at(d, r + 4)? as usize;
            v.push((
                t,
                d.get(r + 8..r + 8 + n)
                    .ok_or_else(|| Error("Pat0 record past the end".into()))?
                    .to_vec(),
            ));
        }
        patches.push(v);
    }
    Ok(Pat0 { paints, patches })
}

impl Pat0 {
    /// A copy of the model set with paint `p` applied.
    pub fn apply(&self, model: &[u8], p: usize) -> Result<Vec<u8>, Error> {
        let mut m = model.to_vec();
        for (t, b) in self
            .patches
            .get(p)
            .ok_or_else(|| Error(format!("paint {p} of {}", self.paints)))?
        {
            m.get_mut(*t..*t + b.len())
                .ok_or_else(|| Error(format!("patch at {t:#x} past the model set")))?
                .copy_from_slice(b);
        }
        Ok(m)
    }
}

#[cfg(test)]
mod tests;
