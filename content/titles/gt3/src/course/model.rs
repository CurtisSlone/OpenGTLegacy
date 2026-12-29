//! A course file's `GTM1` models as the course drawing reads them: node programs (which mesh each draws, with which
//! texture set and GS state), meshes of VIF packets (VU1 triangle strips: positions, colors or normals, UVs, the GIF
//! tag's PRIM) and the `Tex1` texture sets decoded to RGBA through the GS memory ([`Gs`]).
//!
//! The reading is the legacy course export's: a packet's UNPACKs are taken by the VU address they land at, a
//! program's draws by the short op table up to the first op it does not know, its GS state by the full op table.

use ovol::format::Error;

use crate::draw::files::{Rd, Tex0};
use crate::draw::gs::Gs;

/// One node program, decoded.
#[derive(Clone, Debug, Default)]
pub struct Node {
    /// The meshes the program draws (short op table), each with the texture set bound when it is drawn.
    pub draws: Vec<(usize, Option<u8>)>,
    /// Every op in byte order with its operands (full op table).
    pub ops: Vec<(u8, Vec<u8>)>,
}

/// One packet vertex.
#[derive(Clone, Copy, Debug)]
pub struct Vertex {
    pub p: [f32; 3],
    pub uv: [f32; 2],
    /// The vertex color (GS 0x80 = 1.0); None where the packet carries normals.
    pub c: Option<[u8; 4]>,
    /// The vertex normal (V3-32 at VU address 128); None where the packet carries colors.
    pub n: Option<[f32; 3]>,
}

/// One VIF packet.
#[derive(Clone, Debug)]
pub struct Packet {
    /// Bits 0-8 the texture (1-based in the set; 0 and 0x1FF none); 0x800 and up a second pass.
    pub tex: u16,
    pub verts: Vec<Vertex>,
    /// Strip lengths (vertices).
    pub strips: Vec<usize>,
    /// The GIF tag's PRIM field (None: no tag).
    pub prim: Option<u16>,
}

/// PRIM's ABE bit (alpha blending on).
pub const PRIM_ABE: u16 = 1 << 6;
/// `(Cs - Cd) x As + Cd`: a course node's entry ALPHA.
pub const ALPHA_NORMAL: u8 = 0x44;
/// FBMSK writing color only.
pub const FBMSK_COLOR_ONLY: u32 = 0xFF00_0000;

impl Packet {
    /// PRIM.ABE: GT3 blends this packet with the program's ALPHA.
    pub fn blends(&self) -> bool {
        self.prim.is_some_and(|p| p & PRIM_ABE != 0)
    }

    /// The texture, 0-based in the set.
    pub fn tex_index(&self) -> Option<usize> {
        let i = usize::from(self.tex & 0x1FF);
        if i == 0 || i == 0x1FF { None } else { Some(i - 1) }
    }

    /// Triangles as vertex index triples, every other one of a strip turned so all face the strip's first way.
    pub fn triangles(&self) -> Vec<[usize; 3]> {
        let mut out = Vec::new();
        let mut v = 0;
        for &n in &self.strips {
            for j in 0..n.saturating_sub(2) {
                let (a, b, c) = (v + j, v + j + 1, v + j + 2);
                if c >= self.verts.len() {
                    break;
                }
                out.push(if j % 2 == 0 { [a, b, c] } else { [b, a, c] });
            }
            v += n;
        }
        out
    }
}

/// One mesh.
#[derive(Clone, Debug)]
pub struct Mesh {
    /// Header flags: the low five bits the chunk kind (1: lit, its packets carry normals), bit 8 the color scale
    /// (255 / 128 instead of 1).
    pub flags: u16,
    pub packets: Vec<Packet>,
}

impl Mesh {
    /// A lit chunk (kind 1): its packets are colored by the course's scene lights.
    pub fn lit(&self) -> bool {
        self.flags & 0x1F == 1
    }

    /// The lit color scale: 255 / 128 with flags bit 8, else 1.
    pub fn lit_scale(&self) -> f32 {
        if self.flags & 0x100 != 0 { 255.0 / 128.0 } else { 1.0 }
    }
}

/// Whether a GS CLAMP wrap mode repeats: 0 (repeat) and 3 (region repeat) do, 1 (clamp) and 2 (region clamp) do
/// not. A region mode is drawn as its whole-picture form (the renderer's sampler has no region;
/// gt4-ovol `raw::clamp_wrap`).
pub fn repeats(mode: u32) -> bool {
    matches!(mode, 0 | 3)
}

/// One texture of a set.
#[derive(Clone, Debug)]
pub struct Texture {
    pub tex0: Tex0,
    /// CLAMP's wrap modes in u and v (0 repeat, 1 clamp, 2 region clamp, 3 region repeat).
    pub wrap: [u32; 2],
    /// RGBA, the GS alpha doubled (0x80 = 255).
    pub rgba: Vec<u8>,
    /// Texels with alpha under half, and partly clear ones.
    pub clear: usize,
    pub partial: usize,
}

/// A `Tex1` set, decoded.
#[derive(Clone, Debug, Default)]
pub struct TexSet {
    pub textures: Vec<Texture>,
}

/// A `GTM1` model.
#[derive(Clone, Debug, Default)]
pub struct Model {
    pub nodes: Vec<Node>,
    pub meshes: Vec<Mesh>,
    pub sets: Vec<TexSet>,
    /// The material records (20 words each: ambient, diffuse, specular, emission, shininess, flags; header +0x14
    /// count, +0x28 offset, 0x50 bytes apart); a packet's texture word bits 9..15 name one (1-based, 0x7F none).
    pub materials: Vec<[u32; 20]>,
}

/// The GS state a node program has set when it draws a mesh: ALPHA (op 0x20), FBMSK (0x24), depth writes (0x25
/// off, 0x26 on), the alpha test (0x1A on, 0x1B off, 0x1C method and reference) and what a failing texel still
/// writes (op 0x2F, TEST.AFAIL). A course node starts from ALPHA 0x44, depth writes on, FBMSK 0, the test on,
/// GREATER 0x20, and AFAIL KEEP.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GsState {
    pub alpha: u8,
    pub fbmsk: u32,
    pub zwrite: bool,
    pub atest: bool,
    pub atst: (u8, u8),
    /// TEST.AFAIL (op 0x2F's first operand, low two bits): 0 KEEP (nothing), 1 FB_ONLY (color, no depth), 2 ZB_ONLY,
    /// 3 RGB_ONLY (facts only).
    pub afail: u8,
}

/// TEST.AFAIL FB_ONLY: a failing texel still writes the frame (no depth).
pub const AFAIL_FB_ONLY: u8 = 1;
/// TEST.AFAIL RGB_ONLY: a failing texel still writes the frame's color (no depth, no alpha).
pub const AFAIL_RGB_ONLY: u8 = 3;

impl Default for GsState {
    fn default() -> Self {
        GsState {
            alpha: ALPHA_NORMAL,
            fbmsk: 0,
            zwrite: true,
            atest: true,
            atst: (6, 0x20),
            afail: 0,
        }
    }
}

impl GsState {
    fn apply(&mut self, op: u8, a: &[u8]) {
        match op {
            0x20 if a.len() >= 2 => self.alpha = a[0],
            0x24 if a.len() >= 4 => self.fbmsk = u32::from_le_bytes([a[0], a[1], a[2], a[3]]),
            0x25 => self.zwrite = false,
            0x26 => self.zwrite = true,
            0x1A => self.atest = true,
            0x1B => self.atest = false,
            0x1C if a.len() >= 2 => self.atst = (a[0], a[1]),
            0x2F if !a.is_empty() => self.afail = a[0] & 3,
            _ => {}
        }
    }

    /// The alpha test lets every pixel through (off, ALWAYS, or GEQUAL 0).
    pub fn test_passes_all(&self) -> bool {
        !self.atest || self.atst.0 == 1 || (self.atst.0 == 5 && self.atst.1 == 0)
    }

    /// The alpha test's cutoff on texels decoded at `min(2 a, 255)` (GS alpha 0x80 = 1.0): GREATER r keeps
    /// `2 (r + 1)` and up, GEQUAL r keeps `2 r`. None: the test passes every texel, or a method not read here
    /// (NEVER, LESS, LEQUAL, EQUAL, NOTEQUAL).
    pub fn cutoff(&self) -> Option<f32> {
        if self.test_passes_all() {
            return None;
        }
        match self.atst {
            (6, r) => Some(((2 * (u32::from(r) + 1)).min(255) as f32 - 0.5) / 255.0),
            (5, r) => Some(((2 * u32::from(r)).min(255) as f32 - 0.5) / 255.0),
            _ => None,
        }
    }

    /// `(Cs - 0) x As + Cd`: the source added, weighted by its alpha.
    pub fn adds(&self) -> bool {
        adds(self.alpha)
    }

    /// Weighted by the destination's alpha (C = 1).
    pub fn by_dest_alpha(&self) -> bool {
        (self.alpha >> 4) & 3 == 1
    }
}

/// Whether ALPHA `a` is `(Cs - 0) x As + Cd`.
pub fn adds(a: u8) -> bool {
    a & 3 == 0 && (a >> 2) & 3 == 2 && (a >> 4) & 3 == 0 && (a >> 6) & 3 == 1
}

/// The short op table (operand bytes; 0x0A is variable).
fn op_len(op: u8) -> Option<usize> {
    Some(match op {
        0x00 | 0x0B | 0x1A | 0x1B | 0x22 | 0x23 | 0x25 | 0x26 | 0x2D | 0x2E => 0,
        0x04 | 0x2B | 0x2F => 1,
        0x05 | 0x1C | 0x20 => 2,
        0x21 | 0x24 => 4,
        _ => return None,
    })
}

/// The full op table's operand length, given the bytes after the op (None: no op).
fn full_op_len(op: u8, a: &[u8]) -> Option<usize> {
    let b = |i: usize| a.get(i).copied().map(usize::from);
    Some(match op {
        0x00 | 0x01 | 0x0B | 0x0C | 0x0D | 0x17 | 0x18 | 0x1A | 0x1B | 0x1D | 0x1E | 0x22 | 0x23 | 0x25 | 0x26
        | 0x2D | 0x2E | 0x30 => 0,
        0x02 | 0x04 | 0x08 | 0x0E | 0x19 | 0x1F | 0x29 | 0x2A | 0x2B | 0x2F => 1,
        0x03 | 0x05 | 0x09 | 0x1C | 0x20 | 0x2C => 2,
        0x14 | 0x15 | 0x16 | 0x21 | 0x24 | 0x27 | 0x32 | 0x34 | 0x35 | 0x36 => 4,
        0x11 | 0x12 | 0x31 => 12,
        0x13 | 0x28 | 0x33 | 0x37 => 16,
        0x0F | 0x10 => 64,
        0x06 => 3 + 2 * b(2)?,
        0x07 => 17 + 2 * b(16)?,
        0x0A => 1 + 12 * b(0)? + 2,
        _ => return None,
    })
}

/// Every op of a program in byte order until its end or a byte that is no op.
fn walk_ops(d: &[u8], s: usize, e: usize) -> Vec<(u8, Vec<u8>)> {
    let mut out = Vec::new();
    let mut o = s;
    while o < e {
        let op = d[o];
        let Some(l) = full_op_len(op, &d[(o + 1).min(e)..e]) else {
            return out;
        };
        if o + 1 + l > e {
            return out;
        }
        if op == 0x00 && d[o..e].iter().all(|&x| x == 0) {
            out.push((0, Vec::new()));
            return out;
        }
        out.push((op, d[o + 1..o + 1 + l].to_vec()));
        o += 1 + l;
    }
    out
}

/// The draws of a program by the short op table.
fn program(d: &[u8], s: usize, e: usize) -> Result<Vec<(usize, Option<u8>)>, Error> {
    let r = Rd(d);
    let mut draws = Vec::new();
    let mut o = s;
    let mut set = None;
    while o < e {
        let op = r.u8(o)?;
        o += 1;
        if op == 0x0A {
            let k = usize::from(r.u8(o)?);
            o += 1 + 12 * k + 2;
            continue;
        }
        let Some(l) = op_len(op) else { return Ok(draws) };
        match op {
            0x04 => draws.push((usize::from(r.u8(o)?), set)),
            0x05 => draws.push((usize::from(r.u16(o)?), set)),
            0x2B => set = Some(r.u8(o)?),
            0x00 => return Ok(draws),
            _ => {}
        }
        o += l;
    }
    Ok(draws)
}

/// One packet's UNPACKs by where they land: 0 positions (V3-32), 64 the strip table (S-8) and the UVs (V2-32 or
/// V3-32), 128 colors (V4-8), 192 the GIF tag (V3-32).
fn packet(d: &[u8], s: usize, e: usize, tex: u16) -> Result<Packet, Error> {
    let short = || Error(format!("packet at {s:#x}: an UNPACK past its data"));
    let f = |b: &[u8], o: usize| -> Result<f32, Error> {
        b.get(o..o + 4)
            .map(|x| f32::from_le_bytes([x[0], x[1], x[2], x[3]]))
            .ok_or_else(short)
    };
    let r = Rd(d);
    let mut pos: Vec<[f32; 3]> = Vec::new();
    let mut uv: Vec<[f32; 2]> = Vec::new();
    let mut col: Vec<[u8; 4]> = Vec::new();
    let mut nrm: Vec<[f32; 3]> = Vec::new();
    let mut strips = Vec::new();
    let mut prim = None;
    let mut o = s;
    while o + 4 <= e {
        let imm = u32::from(r.u16(o)?);
        let num = usize::from(r.u8(o + 2)?);
        let cmd = r.u8(o + 3)? & 0x7F;
        o += 4;
        if cmd >= 0x60 {
            let vt = cmd & 0xF;
            let n = if num == 0 { 256 } else { num };
            let (comp, bits) = match vt {
                0 => (1, 32),
                1 => (1, 16),
                2 => (1, 8),
                4 => (2, 32),
                5 => (2, 16),
                6 => (2, 8),
                8 => (3, 32),
                9 => (3, 16),
                10 => (3, 8),
                12 => (4, 32),
                13 => (4, 16),
                14 => (4, 8),
                _ => (1, 16),
            };
            let size = (comp * bits * n).div_ceil(32) * 4;
            let b = d.get(o..(o + size).min(e)).ok_or_else(short)?;
            match (imm & 0x3FF, vt) {
                (0, 8) => {
                    pos = (0..n)
                        .map(|i| Ok([f(b, 12 * i)?, f(b, 12 * i + 4)?, f(b, 12 * i + 8)?]))
                        .collect::<Result<_, Error>>()?
                }
                (64, 2) => {
                    let k = usize::from(*b.first().ok_or_else(short)?);
                    strips = b
                        .get(1..=k.min(b.len() - 1))
                        .ok_or_else(short)?
                        .iter()
                        .map(|&x| usize::from(x) / 3 + 2)
                        .collect();
                }
                (64, 4) => {
                    uv = (0..n)
                        .map(|i| Ok([f(b, 8 * i)?, f(b, 8 * i + 4)?]))
                        .collect::<Result<_, Error>>()?
                }
                (64, 8) => {
                    uv = (0..n)
                        .map(|i| Ok([f(b, 12 * i)?, f(b, 12 * i + 4)?]))
                        .collect::<Result<_, Error>>()?
                }
                (128, 14) => {
                    col = (0..n)
                        .map(|i| {
                            b.get(4 * i..4 * i + 4)
                                .map(|x| [x[0], x[1], x[2], x[3]])
                                .ok_or_else(short)
                        })
                        .collect::<Result<_, Error>>()?;
                }
                (128, 8) => {
                    nrm = (0..n)
                        .map(|i| Ok([f(b, 12 * i)?, f(b, 12 * i + 4)?, f(b, 12 * i + 8)?]))
                        .collect::<Result<_, Error>>()?
                }
                (192, 8) if b.len() >= 8 => {
                    prim = Some(((u32::from_le_bytes([b[4], b[5], b[6], b[7]]) >> 15) & 0x7FF) as u16);
                }
                _ => {}
            }
            o += size;
        } else {
            match cmd {
                0x00..=0x07 | 0x10 | 0x11 | 0x13 | 0x14 | 0x15 | 0x17 => {}
                0x20 => o += 4,
                0x30 | 0x31 => o += 16,
                0x50 | 0x51 => o += (if num == 0 { 256 } else { num }) * 16,
                _ => break,
            }
        }
    }
    let verts = (0..pos.len())
        .map(|i| Vertex {
            p: pos[i],
            uv: uv.get(i).copied().unwrap_or([0.0, 0.0]),
            c: col.get(i).copied(),
            n: nrm.get(i).copied(),
        })
        .collect();
    Ok(Packet {
        tex,
        verts,
        strips,
        prim,
    })
}

/// Decodes the `Tex1` set at `at`.
pub fn texset(d: &[u8], at: usize) -> Result<TexSet, Error> {
    let r = Rd(d);
    if r.bytes(at, 4)? != b"Tex1" {
        return Err(Error(format!("no Tex1 at {at:#x}")));
    }
    let size = r.us(at + 0xC)?;
    let n = usize::from(r.u16(at + 0x14)?);
    let nu = usize::from(r.u16(at + 0x16)?);
    let eo = r.us(at + 0x18)?;
    let uo = r.us(at + 0x1C)?;
    if at + size > d.len() || eo + n * 0x28 > size || (nu > 0 && uo + 4 + nu * 12 > size) {
        return Err(Error(format!("Tex1 at {at:#x}: tables past its {size} bytes")));
    }
    let mut gs = Gs::default();
    if nu > 0 {
        let mut start = r.us(at + uo)?;
        for j in 0..nu {
            let o = at + uo + 4 + 12 * j;
            let (dbp, dbw, w, h) = (r.u16(o)?, r.u16(o + 2)?, r.u16(o + 4)?, r.u16(o + 6)?);
            // every transfer is w x h PSMCT32 pixels (the last record's end word is not stored)
            let end = start + usize::from(w) * usize::from(h) * 4;
            if end > size {
                return Err(Error(format!("Tex1 at {at:#x}: upload {j} ends at {end:#x}")));
            }
            gs.write32(
                u32::from(dbp),
                u32::from(dbw),
                u32::from(w),
                u32::from(h),
                r.bytes(at + start, end - start)?,
            );
            start = end;
        }
    }
    let mut textures = Vec::with_capacity(n);
    for i in 0..n {
        let e = at + eo + i * 0x28;
        let t = Tex0::of(r.u64(e)?);
        let clamp = r.u64(e + 0x20)?;
        let cf = |s: u32| ((clamp >> s) & 3) as u32;
        let pal: Vec<[u8; 4]> = match t.psm {
            20 | 0x24 | 0x2C => (0..16).map(|c| gs.clut(t.cbp, t.cpsm, t.csa * 16 + c)).collect(),
            19 | 0x1B => (0..256).map(|c| gs.clut(t.cbp, t.cpsm, c)).collect(),
            _ => Vec::new(),
        };
        let p = |k: u8| pal.get(usize::from(k)).copied().unwrap_or([255, 0, 255, 0x80]);
        if t.tw > 2048 || t.th > 2048 {
            return Err(Error(format!("Tex1 at {at:#x}: texture {i} of {} x {}", t.tw, t.th)));
        }
        let mut rgba = Vec::with_capacity((t.tw * t.th * 4) as usize);
        let (mut clear, mut partial) = (0, 0);
        for y in 0..t.th {
            for x in 0..t.tw {
                let c = match t.psm {
                    20 => p(gs.r4(t.tbp, t.tbw, x, y)),
                    19 => p(gs.r8(t.tbp, t.tbw, x, y)),
                    0x1B => p(gs.r32(t.tbp, t.tbw, x, y)[3]),
                    0x24 => p(gs.r32(t.tbp, t.tbw, x, y)[3] & 0xF),
                    0x2C => p(gs.r32(t.tbp, t.tbw, x, y)[3] >> 4),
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
                rgba.extend_from_slice(&[c[0], c[1], c[2], a]);
            }
        }
        textures.push(Texture {
            tex0: t,
            wrap: [cf(0), cf(2)],
            rgba,
            clear,
            partial,
        });
    }
    Ok(TexSet { textures })
}

impl Model {
    /// Reads the `GTM1` model at `g` (offsets count from its tag).
    pub fn parse(d: &[u8], g: usize) -> Result<Model, Error> {
        let r = Rd(d);
        if r.bytes(g, 4)? != b"GTM1" {
            return Err(Error(format!("no GTM1 at {g:#x}")));
        }
        let nn = usize::from(r.u16(g + 0x10)?);
        let nm = usize::from(r.u16(g + 0x12)?);
        let nsets = usize::from(r.u16(g + 0x16)?);
        let tnode = r.us(g + 0x20)?;
        let tmesh = r.us(g + 0x24)?;
        let tset = r.us(g + 0x2C)?;
        let mut m = Model::default();
        let mesh_off: Vec<usize> = (0..=nm).map(|i| r.us(g + tmesh + 4 * i)).collect::<Result<_, _>>()?;
        for &mo in &mesh_off[..nm] {
            let mo = g + mo;
            let flags = r.u16(mo + 8)?;
            let np = usize::from(r.u16(mo + 10)?);
            let mut packets = Vec::with_capacity(np);
            for k in 0..np {
                let rec = mo + 0x10 + 8 * k;
                let s = mo + r.us(rec)?;
                let qw = usize::from(r.u16(rec + 4)?);
                let tx = r.u16(rec + 6)?;
                let e = (s + qw * 16).min(d.len());
                packets.push(packet(d, s, e, tx)?);
            }
            m.meshes.push(Mesh { flags, packets });
        }
        // node programs: offsets (0 = none), each ending at the next program or at the first mesh
        let prog: Vec<usize> = (0..=nn).map(|i| r.us(g + tnode + 4 * i)).collect::<Result<_, _>>()?;
        let first_mesh = mesh_off.first().copied().unwrap_or(0);
        for i in 0..nn {
            let mut node = Node::default();
            if prog[i] != 0 {
                let end = prog[i + 1..].iter().copied().find(|&x| x != 0).unwrap_or(first_mesh);
                let (s, e) = (g + prog[i], g + end);
                if s > e || e > d.len() {
                    return Err(Error(format!("GTM1 at {g:#x}: node {i}'s program past the model")));
                }
                node.draws = program(d, s, e)?;
                node.ops = walk_ops(d, s, e);
            }
            m.nodes.push(node);
        }
        let (nmat, tmat) = (usize::from(r.u16(g + 0x14)?), r.us(g + 0x28)?);
        for k in 0..nmat {
            let w = (0..20)
                .map(|i| r.u32(g + tmat + 0x50 * k + 4 * i))
                .collect::<Result<Vec<u32>, _>>()?;
            m.materials.push(std::array::from_fn(|i| w[i]));
        }
        if tset != 0 {
            for k in 0..nsets {
                let o = r.us(g + tset + 4 * k)?;
                m.sets.push(texset(d, g + o)?);
            }
        }
        Ok(m)
    }

    /// Each mesh's GS state, texture set and node at its first draw by the full op table (nodes in order; the
    /// draws op 0x04, 0x05 and 0x35; the set op 0x2B or 0x2C's first operand). None: no program draws it.
    pub fn draw_states_sets(&self) -> Vec<Option<(GsState, Option<u8>, usize)>> {
        let mut out: Vec<Option<(GsState, Option<u8>, usize)>> = vec![None; self.meshes.len()];
        for (ni, n) in self.nodes.iter().enumerate() {
            let mut gs = GsState::default();
            let mut set: Option<u8> = None;
            for (op, a) in &n.ops {
                if (*op == 0x2B || *op == 0x2C) && !a.is_empty() {
                    set = Some(a[0]);
                    continue;
                }
                let u16a = |k: usize| usize::from(u16::from_le_bytes([a[k], a[k + 1]]));
                let (base, count) = match op {
                    0x04 if !a.is_empty() => (usize::from(a[0]), 1),
                    0x05 if a.len() >= 2 => (u16a(0), 1),
                    0x35 if a.len() >= 4 => (u16a(0), u16a(2)),
                    _ => {
                        gs.apply(*op, a);
                        continue;
                    }
                };
                for slot in out.iter_mut().take((base + count).min(self.meshes.len())).skip(base) {
                    slot.get_or_insert((gs, set, ni));
                }
            }
        }
        out
    }

    /// Which meshes GT3 draws with their back faces culled (GT3PLATES). `modelset_begin_draw` turns culling on
    /// (PGL_CAP_CULL_FACE) once per model set, the context culls the back faces (PGL_CULL_BACK, counter-clockwise
    /// fronts: the packets' own winding) and no node op changes the face; op 0x2D turns culling on, 0x2E off
    /// (gt3-decomp `modelset_begin_draw`, `modelset_exec`, `gs_select_vu1_prog`; GT3 Revisited course.md, facts
    /// only). The state carries from node to node, but which nodes run depends on the vision list, so a mesh is
    /// single sided only when every draw (ops 0x04, 0x05, 0x35) culls under both readings: the state carried from
    /// the node before, and each node from the entry state. A draw after a
    /// sub-part call (ops 0x02 / 0x03, which set the states again) or under a mirroring matrix (ops 0x0F / 0x10 /
    /// 0x12 with a negative determinant; the records keep the meshes unplaced) counts as unculled.
    pub fn back_culled(&self) -> Vec<bool> {
        let mut on = vec![0u32; self.meshes.len()];
        let mut off = vec![0u32; self.meshes.len()];
        for carried in [true, false] {
            // Some(culling on), None: not known (after a sub-part call)
            let mut cull = Some(true);
            for n in &self.nodes {
                if !carried {
                    cull = Some(true);
                }
                let mut mirror = vec![false];
                for (op, a) in &n.ops {
                    let u16a = |k: usize| usize::from(u16::from_le_bytes([a[k], a[k + 1]]));
                    let (base, count) = match op {
                        0x2D => {
                            cull = Some(true);
                            continue;
                        }
                        0x2E => {
                            cull = Some(false);
                            continue;
                        }
                        0x02 | 0x03 => {
                            cull = None;
                            continue;
                        }
                        0x0C => {
                            mirror.push(mirror.last().copied().unwrap_or(false));
                            continue;
                        }
                        0x0D => {
                            if mirror.len() > 1 {
                                mirror.pop();
                            }
                            continue;
                        }
                        0x0F | 0x10 | 0x12 => {
                            let neg = matrix_mirrors(*op, a);
                            if let Some(t) = mirror.last_mut() {
                                *t = if *op == 0x0F { neg } else { *t != neg };
                            }
                            continue;
                        }
                        0x04 if !a.is_empty() => (usize::from(a[0]), 1),
                        0x05 if a.len() >= 2 => (u16a(0), 1),
                        0x35 if a.len() >= 4 => (u16a(0), u16a(2)),
                        _ => continue,
                    };
                    let culls = cull == Some(true) && !mirror.last().copied().unwrap_or(false);
                    let end = (base + count).min(self.meshes.len());
                    for k in base.min(end)..end {
                        if culls {
                            on[k] += 1;
                        } else {
                            off[k] += 1;
                        }
                    }
                }
            }
        }
        on.iter().zip(&off).map(|(&a, &b)| a > 0 && b == 0).collect()
    }
}

/// Whether a matrix op's operands mirror: op 0x12 (scale, three floats) when their product is negative, ops 0x0F /
/// 0x10 (a 4 x 4 load / multiply) when the 3 x 3 part's determinant is.
fn matrix_mirrors(op: u8, a: &[u8]) -> bool {
    let f = |k: usize| {
        a.get(4 * k..4 * k + 4)
            .map_or(1.0, |b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    if op == 0x12 {
        return f(0) * f(1) * f(2) < 0.0;
    }
    let r = |i: usize| [f(4 * i), f(4 * i + 1), f(4 * i + 2)];
    let (x, y, z) = (r(0), r(1), r(2));
    x[0] * (y[1] * z[2] - y[2] * z[1]) - x[1] * (y[0] * z[2] - y[2] * z[0]) + x[2] * (y[0] * z[1] - y[1] * z[0]) < 0.0
}

#[cfg(test)]
mod tests;
