//! The `.tro` course file, read-only: header, instance groups, sections (high and low meshes, walls, collision
//! grid, visibility list), texture table, object LOD table, object models and the AI lines. The camera records are
//! stepped over here (nothing the install builds reads them); [`super::cameras`] reads them on their own.
//!
//! Layout (pointers are file offsets; ovl0 `8002714C` adds the load address), in file order: header (0x19C) |
//! 33 instance groups | section table | sections (each: 0xA4 struct, the inline high mesh, the low mesh, walls,
//! collision grid, visibility list, zero pad to 4) | texture table | object LOD table and its level lists | model
//! list and the models | camera table and records | AI lines to the end of the file.

use std::collections::HashMap;

use ovol::format::Error;

use crate::draw::cdo::Rd;

pub const HEADER_LEN: usize = 0x19C;
pub const GROUPS: usize = 33;
pub const SECTION_LEN: usize = 0xA4;
pub const TRACK_MESH_HDR: usize = 0x44;
pub const MODEL_MESH_HDR: usize = 0x58;
/// The face lists: f3, f4, g3, g4, ft3, ft4, gt3, gt4.
pub const LIST_NAMES: [&str; 8] = ["f3", "f4", "g3", "g4", "ft3", "ft4", "gt3", "gt4"];
/// Words per face record, track meshes (9-bit indices, UVs through the texture table).
pub const TRACK_WORDS: [usize; 8] = [3, 3, 5, 6, 3, 3, 5, 6];
/// Words per face record, object models (10-bit indices, UVs inline).
pub const MODEL_WORDS: [usize; 8] = [3, 3, 5, 6, 6, 6, 8, 9];

pub fn is_quad(list: usize) -> bool {
    list % 2 == 1
}
pub fn is_textured(list: usize) -> bool {
    list >= 4
}
pub fn is_gouraud(list: usize) -> bool {
    list % 4 >= 2
}

/// Everything outside the sections and the models.
#[derive(Clone, Debug, PartialEq)]
pub struct Head {
    /// 0x24: sector splits in use (0..8).
    pub split_count: i32,
    /// 0x28: sector-split track distances.
    pub splits: [i32; 8],
    /// 0x48: the start/finish line point.
    pub start_point: [i32; 3],
    /// 0x54: the grid heading (4096 = a turn).
    pub grid_heading: i32,
    /// 0x58: 16 grid slots; (0, 0, 0) = unused.
    pub grid: Vec<[i32; 3]>,
    /// 0x118: 33 trackside instance groups (group i < 32 drawn by bit i of a visible section's mask, 32 always).
    pub instance_groups: Vec<Vec<Instance>>,
    /// Section table +0: the track length.
    pub track_length: i32,
    /// The texture table.
    pub textures: Vec<TexEntry>,
    /// Per object kind, its levels (raw distance word, model index).
    pub objects: Vec<Vec<[u32; 2]>>,
    /// The AI lines.
    pub ai: Ai,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tro {
    pub head: Head,
    /// The track sections in file order.
    pub sections: Vec<Section>,
    /// The object models.
    pub models: Vec<Mesh>,
}

/// A trackside object instance (28 bytes).
#[derive(Clone, Debug, PartialEq)]
pub struct Instance {
    /// rx, ry, rz (4096 = a turn).
    pub rot: [i16; 3],
    /// Index into the object LOD table.
    pub object: i16,
    /// sx, sy, sz, sc (4096 = 1; sc divides the LOD distance).
    pub scale: [i16; 4],
    pub pos: [i32; 3],
}

/// A texture-table entry: two levels (level 1 a half-size copy).
#[derive(Clone, Debug, PartialEq)]
pub struct TexEntry {
    pub clut: u16,
    pub tpage: u16,
    pub uv: [[u8; 2]; 4],
    pub area: u16,
    pub w3hi: u16,
    pub l1_clut: u16,
    pub l1_tpage: u16,
    pub l1_uv: [[u8; 2]; 4],
    pub w7: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    /// +0 / +2: previous and next section.
    pub prev: u16,
    pub next: u16,
    pub p4: u32,
    pub p8: u32,
    /// +0xC: instance groups to draw when this section is visible.
    pub mask: u32,
    /// +0x10: track distance at the start plane.
    pub dist: i32,
    pub fa: i16,
    pub fb: i16,
    /// +0x18: start-plane point; +0x24 its normal (4.12).
    pub plane_point: [i32; 3],
    pub plane_normal: [i16; 3],
    pub pad2a: i16,
    /// +0x2C: bounding radius about the center.
    pub radius: i32,
    /// +0x30: center; its high bits (& 0xFFC00000) are the vertices' origin.
    pub center: [i32; 3],
    pub lateral: [i16; 4],
    pub box_hi: [i32; 10],
    pub box_lo: [i32; 10],
    /// The high-detail mesh (main view).
    pub hi: Mesh,
    /// The low-detail mesh (rear-view mirror).
    pub lo: Mesh,
    /// Walls: vertex a, vertex b of the high mesh, normal x, normal z.
    pub walls: Vec<[i32; 4]>,
    pub grid: Grid,
    /// The visibility list: (section, level 0-3).
    pub vis: Vec<[u16; 2]>,
}

/// The 4x4 collision grid over a section.
#[derive(Clone, Debug, PartialEq)]
pub struct Grid {
    pub origin: [i16; 2],
    pub shift: [i16; 2],
    /// 16 cells, each a list of faces of the high mesh as (list 0-7, index).
    pub cells: Vec<Vec<[u16; 2]>>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Mesh {
    /// Track: (x, y, height) in 1024-unit steps from the section origin; models: (x, y, z).
    pub vertices: Vec<[i16; 3]>,
    /// The face lists in [`LIST_NAMES`] order.
    pub lists: [Vec<Face>; 8],
    pub billboards: Vec<Billboard>,
    pub glows: Vec<Glow>,
    /// Models only: bounding box min and max.
    pub bbox: Option<[[i16; 4]; 2]>,
    /// Models only: vertex scale shift.
    pub shift: Option<i16>,
}

impl Mesh {
    pub fn list(&self, i: usize) -> &Vec<Face> {
        &self.lists[i]
    }
}

/// A face. Track: w0 = i0 | i1<<9 | i2<<18 | sort<<27 | b29<<29 | quad<<30 | cull<<31, w1 = i3 | tex<<9 |
/// shade<<23 | zone<<25 | b27<<27 | surf<<28. Models: w0 = i0 | i1<<10 | i2<<20 | far<<30 | cull<<31, UVs inline.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Face {
    pub v: Vec<u16>,
    /// Color words 0xCCBBGGRR.
    pub c: Vec<u32>,
    pub tex: Option<u16>,
    pub surf: u8,
    pub shade: u8,
    pub zone: u8,
    pub b27: u8,
    pub sort: u8,
    pub b29: u8,
    pub cull: bool,
    pub far: bool,
    /// Track: w0 bit 30, the quad flag the collision code tests (it can differ from the list's kind).
    pub quad_bit: bool,
    /// A triangle's w1 index bits (the fourth index word GT2 keeps but never reads as a corner); 0 for a quad.
    pub i3x: u16,
    pub clut: Option<u16>,
    pub tpage: Option<u16>,
    pub uv: Option<Vec<[u8; 2]>>,
}

/// A billboard: a vertical textured quad turned to the camera's yaw.
#[derive(Clone, Debug, PartialEq)]
pub struct Billboard {
    pub x: i16,
    pub y: i16,
    pub z: i32,
    pub zhi: u16,
    /// Track: the texture-table index.
    pub tex: Option<u16>,
    pub w: i16,
    pub h: i16,
    pub c: u32,
    /// Models: the three UV words.
    pub uvw: Option<[u32; 3]>,
}

/// A lamp glow.
#[derive(Clone, Debug, PartialEq)]
pub struct Glow {
    pub x: i16,
    pub y: i16,
    pub z: i16,
    pub size: i16,
    pub w2: u32,
    pub w3: u32,
    pub c: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ai {
    /// Lines by kind 0..6 (6 main racing line, 1 and 2 passing, 3 pit entry, 4 pit lane, 5 side selector).
    pub lines: Vec<Option<Vec<AiNode>>>,
}

/// An AI line node (0x28 bytes); x, z in physics units (tro / 16), z = -tro z.
#[derive(Clone, Debug, PartialEq)]
pub struct AiNode {
    pub ty: i32,
    pub x: i32,
    pub z: i32,
    pub radius: i32,
    pub angle: i32,
}

fn ptr(r: &Rd, o: usize) -> Result<usize, Error> {
    let p = r.u32(o)? as usize;
    if p > r.0.len() {
        return Err(Error(format!("tro: pointer at {o:#x} = {p:#x} outside the file")));
    }
    Ok(p)
}

fn expect(what: &str, got: usize, want: usize) -> Result<(), Error> {
    if got != want {
        return Err(Error(format!(
            "tro: {what} at {got:#x}, the canonical layout puts it at {want:#x}"
        )));
    }
    Ok(())
}

fn uv(w: u32) -> [u8; 2] {
    [w as u8, (w >> 8) as u8]
}

/// File offset of each face list's first record.
type ListPos = [usize; 8];

fn parse_mesh(r: &Rd, h: usize, track: bool) -> Result<(Mesh, usize, ListPos), Error> {
    let hs = if track { TRACK_MESH_HDR } else { MODEL_MESH_HDR };
    let words = if track { TRACK_WORDS } else { MODEL_WORDS };
    let ib = if track { 9 } else { 10 };
    let mask = (1u32 << ib) - 1;
    expect("mesh vertices", ptr(r, h)?, h + hs)?;
    let nv = r.u32(h + 0x2C)? as usize;
    let mut m = Mesh::default();
    let mut o = h + hs;
    for _ in 0..nv {
        m.vertices.push([r.i16(o)?, r.i16(o + 2)?, r.i16(o + 4)?]);
        o += 8;
    }
    let mut pos = [0; 8];
    for li in 0..8 {
        expect(LIST_NAMES[li], ptr(r, h + 4 + 4 * li)?, o)?;
        pos[li] = o;
        let n = r.u16(h + 0x30 + 2 * li)? as usize;
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            let w = (0..words[li])
                .map(|k| r.u32(o + 4 * k))
                .collect::<Result<Vec<_>, _>>()?;
            out.push(decode_face(&w, li, track, mask, ib));
            o += 4 * words[li];
        }
        m.lists[li] = out;
    }
    expect("mesh billboards", ptr(r, h + 0x24)?, o)?;
    for _ in 0..r.u16(h + 0x40)? {
        let model = !track;
        m.billboards.push(Billboard {
            x: r.i16(o)?,
            y: r.i16(o + 2)?,
            z: i32::from(r.i16(o + 4)?),
            zhi: if model { r.u16(o + 6)? } else { 0 },
            tex: if model { None } else { Some(r.u16(o + 6)?) },
            w: r.i16(o + 8)?,
            h: r.i16(o + 10)?,
            c: r.u32(o + 12)?,
            uvw: if model {
                Some([r.u32(o + 16)?, r.u32(o + 20)?, r.u32(o + 24)?])
            } else {
                None
            },
        });
        o += if model { 28 } else { 16 };
    }
    expect("mesh glows", ptr(r, h + 0x28)?, o)?;
    for _ in 0..r.u16(h + 0x42)? {
        m.glows.push(Glow {
            x: r.i16(o)?,
            y: r.i16(o + 2)?,
            z: r.i16(o + 4)?,
            size: r.i16(o + 6)?,
            w2: r.u32(o + 8)?,
            w3: r.u32(o + 12)?,
            c: r.u32(o + 16)?,
        });
        o += 20;
    }
    if !track {
        let b = |k: usize| -> Result<[i16; 4], Error> {
            Ok([r.i16(h + k)?, r.i16(h + k + 2)?, r.i16(h + k + 4)?, r.i16(h + k + 6)?])
        };
        m.bbox = Some([b(0x44)?, b(0x4C)?]);
        m.shift = Some(r.i16(h + 0x54)?);
    }
    Ok((m, o, pos))
}

/// One face record's words as a [`Face`].
pub fn decode_face(w: &[u32], li: usize, track: bool, mask: u32, ib: u32) -> Face {
    let quad = is_quad(li);
    let (w0, w1) = (w[0], w[1]);
    let mut f = Face {
        v: vec![
            (w0 & mask) as u16,
            ((w0 >> ib) & mask) as u16,
            ((w0 >> (2 * ib)) & mask) as u16,
        ],
        cull: w0 >> 31 != 0,
        ..Face::default()
    };
    if quad {
        f.v.push((w1 & mask) as u16);
    } else {
        f.i3x = (w1 & mask) as u16;
    }
    if track {
        f.quad_bit = (w0 >> 30) & 1 != 0;
        f.sort = ((w0 >> 27) & 3) as u8;
        f.b29 = ((w0 >> 29) & 1) as u8;
        let tex = ((w1 >> 9) & 0x3FFF) as u16;
        if is_textured(li) || tex != 0 {
            f.tex = Some(tex);
        }
        f.shade = ((w1 >> 23) & 3) as u8;
        f.zone = ((w1 >> 25) & 3) as u8;
        f.b27 = ((w1 >> 27) & 1) as u8;
        f.surf = (w1 >> 28) as u8;
        f.c = w[2..].to_vec();
    } else {
        f.far = (w0 >> 30) & 1 != 0;
        if is_textured(li) {
            // FT: col, uvA, uvB, uvC. GT3: c0, uvA, uvB, uvC, c1, c2. GT4: c0, uvA, uvB, uvC, c1, c2, c3.
            let (a, b, c) = (w[3], w[4], w[5]);
            f.clut = Some((a >> 16) as u16);
            f.tpage = Some((b >> 16) as u16);
            let mut uvs = vec![uv(a), uv(b), uv(c)];
            if quad {
                uvs.push(uv(c >> 16));
            }
            f.uv = Some(uvs);
            f.c = std::iter::once(w[2]).chain(w[6..].iter().copied()).collect();
        } else {
            f.c = w[2..].to_vec();
        }
    }
    f
}

fn parse_tex(r: &Rd, o: usize) -> Result<TexEntry, Error> {
    let w = (0..8).map(|k| r.u32(o + 4 * k)).collect::<Result<Vec<_>, _>>()?;
    Ok(TexEntry {
        clut: (w[0] >> 16) as u16,
        tpage: (w[1] >> 16) as u16,
        uv: [uv(w[0]), uv(w[1]), uv(w[2]), uv(w[2] >> 16)],
        area: w[3] as u16,
        w3hi: (w[3] >> 16) as u16,
        l1_clut: (w[4] >> 16) as u16,
        l1_tpage: (w[5] >> 16) as u16,
        l1_uv: [uv(w[4]), uv(w[5]), uv(w[6]), uv(w[6] >> 16)],
        w7: w[7],
    })
}

fn face_ref(m: &Mesh, pos: &ListPos, f: usize) -> Option<[u16; 2]> {
    (0..8).find_map(|li| {
        let size = 4 * TRACK_WORDS[li];
        let start = pos[li];
        let n = m.list(li).len();
        (f >= start && f < start + n * size && (f - start).is_multiple_of(size))
            .then(|| [li as u16, ((f - start) / size) as u16])
    })
}

fn parse_section(r: &Rd, s: usize, nsec: usize) -> Result<(Section, usize), Error> {
    let a3 = |o: usize| -> Result<[i32; 3], Error> { Ok([r.i32(s + o)?, r.i32(s + o + 4)?, r.i32(s + o + 8)?]) };
    let a10 = |o: usize| -> Result<[i32; 10], Error> {
        let mut v = [0; 10];
        for (k, x) in v.iter_mut().enumerate() {
            *x = r.i32(s + o + 4 * k)?;
        }
        Ok(v)
    };
    let (hi, end_hi, pos) = parse_mesh(r, s + SECTION_LEN, true)?;
    expect("low mesh", ptr(r, s + 0x94)?, end_hi)?;
    let (lo, end_lo, _) = parse_mesh(r, end_hi, true)?;
    expect("walls", ptr(r, s + 0x98)?, end_lo)?;
    let mut o = end_lo;
    let nw = r.u32(o)? as usize;
    o += 4;
    let mut walls = Vec::with_capacity(nw);
    for _ in 0..nw {
        walls.push([
            i32::from(r.u16(o)?),
            i32::from(r.u16(o + 2)?),
            i32::from(r.i16(o + 4)?),
            i32::from(r.i16(o + 6)?),
        ]);
        o += 8;
    }
    expect("collision grid", ptr(r, s + 0x9C)?, o)?;
    let g = o;
    o += 0x68;
    let mut cells = Vec::with_capacity(16);
    for k in 0..16 {
        expect("grid cell list", ptr(r, g + 0x28 + 4 * k)?, o)?;
        let n = r.u16(g + 8 + 2 * k)? as usize;
        let mut v = Vec::with_capacity(n);
        for _ in 0..n {
            let f = ptr(r, o)?;
            v.push(face_ref(&hi, &pos, f).ok_or_else(|| {
                Error(format!(
                    "tro: grid face pointer {f:#x} is not a face of the section's high mesh"
                ))
            })?);
            o += 4;
        }
        cells.push(v);
    }
    expect("visibility list", ptr(r, s + 0xA0)?, o)?;
    let nv = r.u16(o)? as usize;
    let mut vis = Vec::with_capacity(nv);
    for k in 0..nv {
        let e = r.u16(o + 2 + 2 * k)?;
        if (e & 0x3FFF) as usize >= nsec {
            return Err(Error(format!(
                "tro: visibility entry {e:#x} names a section past {nsec}"
            )));
        }
        vis.push([e & 0x3FFF, e >> 14]);
    }
    o += 2 + 2 * nv;
    while o % 4 != 0 {
        if r.u8(o)? != 0 {
            return Err(Error("tro: non-zero pad after a visibility list".into()));
        }
        o += 1;
    }
    let sec = Section {
        prev: r.u16(s)?,
        next: r.u16(s + 2)?,
        p4: r.u32(s + 4)?,
        p8: r.u32(s + 8)?,
        mask: r.u32(s + 0xC)?,
        dist: r.i32(s + 0x10)?,
        fa: r.i16(s + 0x14)?,
        fb: r.i16(s + 0x16)?,
        plane_point: a3(0x18)?,
        plane_normal: [r.i16(s + 0x24)?, r.i16(s + 0x26)?, r.i16(s + 0x28)?],
        pad2a: r.i16(s + 0x2A)?,
        radius: r.i32(s + 0x2C)?,
        center: a3(0x30)?,
        lateral: [r.i16(s + 0x3C)?, r.i16(s + 0x3E)?, r.i16(s + 0x40)?, r.i16(s + 0x42)?],
        box_hi: a10(0x44)?,
        box_lo: a10(0x6C)?,
        hi,
        lo,
        walls,
        grid: Grid {
            origin: [r.i16(g)?, r.i16(g + 2)?],
            shift: [r.i16(g + 4)?, r.i16(g + 6)?],
            cells,
        },
        vis,
    };
    Ok((sec, o))
}

impl Tro {
    /// Reads a `.tro` (inflated).
    pub fn parse(d: &[u8]) -> Result<Tro, Error> {
        let r = &Rd(d);
        if d.len() < HEADER_LEN || &d[..9] != b"@(#)GT-PS" {
            return Err(Error("tro: no @(#)GT-PS tag".into()));
        }
        let p_sec = ptr(r, 0x10)?;
        let p_obj = ptr(r, 0x14)?;
        let p_mdl = ptr(r, 0x18)?;
        let p_cam = ptr(r, 0x1C)?;
        let p_ai = ptr(r, 0x20)?;
        let mut splits = [0i32; 8];
        for (i, s) in splits.iter_mut().enumerate() {
            *s = r.i32(0x28 + 4 * i)?;
        }
        let grid = (0..16)
            .map(|i| Ok([r.i32(0x58 + 12 * i)?, r.i32(0x5C + 12 * i)?, r.i32(0x60 + 12 * i)?]))
            .collect::<Result<Vec<_>, Error>>()?;

        let mut o = HEADER_LEN;
        let mut instance_groups = Vec::with_capacity(GROUPS);
        for g in 0..GROUPS {
            expect(&format!("instance group {g}"), ptr(r, 0x118 + 4 * g)?, o)?;
            let n = r.u32(o)? as usize;
            o += 4;
            let mut v = Vec::with_capacity(n);
            for _ in 0..n {
                v.push(Instance {
                    rot: [r.i16(o)?, r.i16(o + 2)?, r.i16(o + 4)?],
                    object: r.i16(o + 6)?,
                    scale: [r.i16(o + 8)?, r.i16(o + 10)?, r.i16(o + 12)?, r.i16(o + 14)?],
                    pos: [r.i32(o + 16)?, r.i32(o + 20)?, r.i32(o + 24)?],
                });
                o += 28;
            }
            instance_groups.push(v);
        }

        expect("section table", p_sec, o)?;
        let track_length = r.i32(o)?;
        let nsec = r.u16(o + 4)? as usize;
        let ntex = r.u16(o + 6)? as usize;
        let p_tex = ptr(r, o + 8)?;
        o += 0xC + 4 * nsec;
        let mut sections = Vec::with_capacity(nsec);
        for i in 0..nsec {
            expect(&format!("section {i}"), ptr(r, p_sec + 0xC + 4 * i)?, o)?;
            let (s, end) = parse_section(r, o, nsec)?;
            sections.push(s);
            o = end;
        }

        expect("texture table", p_tex, o)?;
        let textures = (0..ntex)
            .map(|i| parse_tex(r, o + 32 * i))
            .collect::<Result<Vec<_>, _>>()?;
        o += 32 * ntex;

        expect("object table", p_obj, o)?;
        let nobj = r.u32(o)? as usize;
        o += 4 + 4 * nobj;
        let mut lod_ptrs = Vec::new();
        for i in 0..nobj {
            expect(&format!("object {i} levels"), ptr(r, p_obj + 4 + 4 * i)?, o)?;
            let k = r.u32(o)? as usize;
            let lv = (0..k)
                .map(|j| Ok((r.u32(o + 4 + 8 * j)?, ptr(r, o + 8 + 8 * j)?)))
                .collect::<Result<Vec<_>, Error>>()?;
            lod_ptrs.push(lv);
            o += 4 + 8 * k;
        }

        expect("model list", p_mdl, o)?;
        let nm = r.u32(o)? as usize;
        o += 4 + 4 * nm;
        let mut models = Vec::with_capacity(nm);
        let mut at = HashMap::new();
        for i in 0..nm {
            expect(&format!("model {i}"), ptr(r, p_mdl + 4 + 4 * i)?, o)?;
            at.insert(o, i as u32);
            let (m, end, _) = parse_mesh(r, o, false)?;
            models.push(m);
            o = end;
        }
        let objects = lod_ptrs
            .into_iter()
            .map(|lv| {
                lv.into_iter()
                    .map(|(dist, p)| {
                        at.get(&p)
                            .map(|&i| [dist, i])
                            .ok_or_else(|| Error(format!("tro: LOD model pointer {p:#x} is not a model")))
                    })
                    .collect::<Result<Vec<_>, _>>()
            })
            .collect::<Result<Vec<_>, _>>()?;

        // The camera table and records run to the AI lines.
        expect("camera table", p_cam, o)?;
        if p_ai < o {
            return Err(Error("tro: AI lines before the cameras".into()));
        }
        let o = p_ai;
        let size = r.i32(o)?;
        expect("AI block size", size as usize, d.len() - o)?;
        let mut q = o + 0x28;
        let mut lines = vec![None; 7];
        for (k, line) in lines.iter_mut().enumerate() {
            let off = r.u32(o + 8 + 4 * k)? as usize;
            if off == 0 {
                continue;
            }
            expect(&format!("AI line {k}"), o + off, q)?;
            let n = r.i32(q)? as usize;
            q += 4;
            let mut v = Vec::with_capacity(n);
            for _ in 0..n {
                v.push(AiNode {
                    ty: r.i32(q)?,
                    x: r.i32(q + 4)?,
                    z: r.i32(q + 8)?,
                    radius: r.i32(q + 0x18)?,
                    angle: r.i32(q + 0x24)?,
                });
                q += 0x28;
            }
            *line = Some(v);
        }

        let head = Head {
            split_count: r.i32(0x24)?,
            splits,
            start_point: [r.i32(0x48)?, r.i32(0x4C)?, r.i32(0x50)?],
            grid_heading: r.i32(0x54)?,
            grid,
            instance_groups,
            track_length,
            textures,
            objects,
            ai: Ai { lines },
        };
        Ok(Tro { head, sections, models })
    }
}

/// A section vertex in world space (vertex units: 1/64 m): the center's high bits plus the vertex, the stored
/// (x, y, height) as (x, height, y).
pub fn world(s: &Section, v: &[i16; 3]) -> [i32; 3] {
    let h = |c: i32| (c & !0x3F_FFFF) >> 10;
    [
        h(s.center[0]) + i32::from(v[0]),
        h(s.center[1]) + i32::from(v[2]),
        h(s.center[2]) + i32::from(v[1]),
    ]
}
