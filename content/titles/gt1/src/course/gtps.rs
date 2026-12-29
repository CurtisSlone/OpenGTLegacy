//! GT1's course model file (`@(#)GT-PS`, COURSE.DAT entry `2k + 1`), read whole in GT1's own layout and units
//! (the format is the ancestor of GT2's `.tro`). The file holds no pointers (GTMAIN
//! `80024B14` fills them at load), so the reader walks it in file order:
//!
//! header (0x194: 0x1C split count, 0x20 splits, 0x40 start point, 0x4C grid heading, 0x50 grid, 0x110 group slots)
//! | 33 instance groups | section table | sections (0xA4 head, high mesh, low mesh, walls, collision grid,
//! visibility list, pad to 4) | texture table (32 bytes an entry, the area word first) | u32 count of 16-byte
//! records (none on the disc) | object LOD table (model indices) | models (each ends with u32 count of 16-byte
//! records) | camera table and records (stepped over) | AI lines to the end of the file.
//!
//! Units: course positions are 1/65536 m; a track vertex is 1/256 m steps from its section's center with the low 20
//! bits cleared, stored (x, y, height); AI nodes are course units / 16. Positions are as stored, in GT1's frame
//! (the mirror image of the course read as right-handed); the builders take them to OVol's frame (`to_ovol`).

use ovol::format::Error;

/// The header's length: the instance groups start here.
pub const GROUPS_AT: usize = 0x194;
/// Instance groups (group i < 32 drawn by bit i of a visible section's mask, group 32 always).
pub const GROUPS: usize = 33;
/// A section's head.
pub const SECTION_LEN: usize = 0xA4;
/// A track mesh's head.
pub const TRACK_MESH_HDR: usize = 0x44;
/// A model's head.
pub const MODEL_MESH_HDR: usize = 0x58;
/// Words per face record, track meshes (9-bit indices, UVs through the texture table; GTMAIN table `8008F764`).
pub const TRACK_WORDS: [usize; 8] = [3, 3, 5, 6, 3, 3, 5, 6];
/// Words per face record, models (10-bit indices, UVs inline; GTMAIN table `800911B4`).
pub const MODEL_WORDS: [usize; 8] = [3, 3, 5, 6, 6, 6, 8, 9];

/// A face list (f3, f4, g3, g4, ft3, ft4, gt3, gt4) of quads.
pub fn is_quad(list: usize) -> bool {
    list % 2 == 1
}

/// A face list of textured faces.
pub fn is_textured(list: usize) -> bool {
    list >= 4
}

/// A bounds-checked little-endian reader.
pub struct Rd<'a>(pub &'a [u8]);

impl Rd<'_> {
    fn get<const N: usize>(&self, o: usize) -> Result<[u8; N], Error> {
        self.0
            .get(o..o + N)
            .and_then(|b| b.try_into().ok())
            .ok_or_else(|| Error(format!("GT-PS: {N} bytes at {o:#x} past the end ({:#x})", self.0.len())))
    }
    pub fn u8(&self, o: usize) -> Result<u8, Error> {
        self.get::<1>(o).map(|b| b[0])
    }
    pub fn u16(&self, o: usize) -> Result<u16, Error> {
        self.get(o).map(u16::from_le_bytes)
    }
    pub fn i16(&self, o: usize) -> Result<i16, Error> {
        self.get(o).map(i16::from_le_bytes)
    }
    pub fn u32(&self, o: usize) -> Result<u32, Error> {
        self.get(o).map(u32::from_le_bytes)
    }
    pub fn i32(&self, o: usize) -> Result<i32, Error> {
        self.get(o).map(i32::from_le_bytes)
    }
    fn a3(&self, o: usize) -> Result<[i32; 3], Error> {
        Ok([self.i32(o)?, self.i32(o + 4)?, self.i32(o + 8)?])
    }
}

/// A count read from the file, refused when it is larger than the file could hold.
fn count(r: &Rd, n: usize, each: usize, what: &str) -> Result<usize, Error> {
    if n.saturating_mul(each) > r.0.len() {
        return Err(Error(format!("GT-PS: {n} {what} do not fit the file")));
    }
    Ok(n)
}

/// A trackside instance (28 bytes).
#[derive(Clone, Debug, PartialEq)]
pub struct Instance {
    /// rx, ry, rz (4096 = a turn).
    pub rot: [i16; 3],
    /// Index into the object LOD table.
    pub object: i16,
    /// sx, sy, sz, sc (4096 = 1; sc divides the LOD distance).
    pub scale: [i16; 4],
    /// Course units.
    pub pos: [i32; 3],
}

/// A texture-table entry's level 0 (level 1, the half-size copy, is not read).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TexEntry {
    /// Word 0: the area word.
    pub area: u16,
    /// The GPU CLUT word.
    pub clut: u16,
    /// The GPU texture page word.
    pub tpage: u16,
    /// The four corners' (u, v) in the page.
    pub uv: [[u8; 2]; 4],
}

/// A face. Track: w0 = i0 | i1 << 9 | i2 << 18 | sort << 27 | b29 << 29 | quad << 30 | cull << 31, w1 = i3 |
/// tex << 9 | shade << 23 | zone << 25 | no depth cue << 27 | surface << 28. Models: w0 = i0 | i1 << 10 | i2 << 20 |
/// far << 30 | cull << 31, UVs inline.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Face {
    /// Vertex indices (3 or 4).
    pub v: Vec<u16>,
    /// Color words 0xCCBBGGRR (the first carries the GPU code in its top byte).
    pub c: Vec<u32>,
    /// Track: the texture-table entry.
    pub tex: Option<u16>,
    /// Track: the surface code.
    pub surf: u8,
    /// Track: the shade class (w1 bits 23..24: the car light row the face gives).
    pub shade: u8,
    /// Track: the zone bits.
    pub zone: u8,
    /// Track: the ordering-table bias.
    pub sort: u8,
    /// The face is culled when seen from behind.
    pub cull: bool,
    /// Models: sorted at the far corner.
    pub far: bool,
    /// Models: the GPU CLUT and page words and the corners' (u, v).
    pub clut: Option<u16>,
    pub tpage: Option<u16>,
    pub uv: Option<Vec<[u8; 2]>>,
}

/// A billboard: a vertical textured quad the game turns to the camera.
#[derive(Clone, Debug, PartialEq)]
pub struct Billboard {
    pub x: i16,
    pub y: i16,
    pub z: i16,
    /// Track: the texture-table entry.
    pub tex: Option<u16>,
    pub w: i16,
    pub h: i16,
    pub c: u32,
    /// Models: the three UV words (CLUT and page in the top halves of the first two).
    pub uvw: Option<[u32; 3]>,
}

/// A track mesh or a model.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    /// Track: (x, y, height) in 1/256 m steps from the section origin; models: (x, y, z) in model units.
    pub vertices: Vec<[i16; 3]>,
    /// The eight face lists.
    pub lists: [Vec<Face>; 8],
    pub billboards: Vec<Billboard>,
    /// The glows (x, y, z, size; not drawn by this reader's users).
    pub glows: usize,
    /// Models: the vertex scale shift (a unit is 2^(shift - 12) / 65536 m).
    pub shift: Option<i16>,
}

/// A track section.
#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub prev: u16,
    pub next: u16,
    /// Instance groups drawn while this section is visible.
    pub mask: u32,
    /// The route distance at the start plane, course units.
    pub dist: i32,
    pub plane_point: [i32; 3],
    /// 4.12.
    pub plane_normal: [i16; 3],
    pub radius: i32,
    /// Its center; `center & 0xFFF00000` is the vertices' origin.
    pub center: [i32; 3],
    pub hi: Mesh,
    pub lo: Mesh,
    /// Walls: vertex a, vertex b of the high mesh, normal x, normal z.
    pub walls: Vec<[i32; 4]>,
    /// The collision grid's 16 cells: faces of the high mesh as (list, index).
    pub grid: Vec<Vec<[u16; 2]>>,
}

impl Section {
    /// The vertices' origin, course units (the center with its low 20 bits cleared).
    pub fn origin(&self) -> [i32; 3] {
        self.center.map(|c| c & !0xF_FFFF)
    }

    /// A high- or low-mesh vertex in world 1/256 m steps: the origin plus the vertex, stored (x, y, height) as
    /// (x, height, y).
    pub fn world(&self, v: &[i16; 3]) -> [i32; 3] {
        let o = self.origin().map(|c| c >> 8);
        [o[0] + i32::from(v[0]), o[1] + i32::from(v[2]), o[2] + i32::from(v[1])]
    }
}

/// An AI node (0x28 bytes; x, z in course units / 16).
#[derive(Clone, Debug, PartialEq)]
pub struct AiNode {
    pub ty: i32,
    pub x: i32,
    pub z: i32,
    pub radius: i32,
    pub angle: i32,
}

/// The course file.
#[derive(Clone, Debug, PartialEq)]
pub struct CourseFile {
    pub split_count: i32,
    pub splits: [i32; 8],
    pub start_point: [i32; 3],
    pub grid_heading: i32,
    /// 16 grid slots; (0, 0, 0) unused.
    pub grid: Vec<[i32; 3]>,
    pub instance_groups: Vec<Vec<Instance>>,
    /// The route length, course units.
    pub track_length: i32,
    pub sections: Vec<Section>,
    pub textures: Vec<TexEntry>,
    /// Per object kind, its levels (raw distance key, model index).
    pub objects: Vec<Vec<[u32; 2]>>,
    pub models: Vec<Mesh>,
    /// The AI lines by kind 0..6 (None: the file has no such line).
    pub ai_lines: Vec<Option<Vec<AiNode>>>,
}

fn uv(w: u32) -> [u8; 2] {
    [w as u8, (w >> 8) as u8]
}

/// One face record's words.
fn face(w: &[u32], li: usize, track: bool) -> Face {
    let ib = if track { 9 } else { 10 };
    let mask = (1u32 << ib) - 1;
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
    if is_quad(li) {
        f.v.push((w1 & mask) as u16);
    }
    if track {
        f.sort = ((w0 >> 27) & 3) as u8;
        let tex = ((w1 >> 9) & 0x3FFF) as u16;
        if is_textured(li) || tex != 0 {
            f.tex = Some(tex);
        }
        f.shade = ((w1 >> 23) & 3) as u8;
        f.zone = ((w1 >> 25) & 3) as u8;
        f.surf = (w1 >> 28) as u8;
        f.c = w[2..].to_vec();
    } else {
        f.far = (w0 >> 30) & 1 != 0;
        if is_textured(li) {
            let (a, b, c) = (w[3], w[4], w[5]);
            f.clut = Some((a >> 16) as u16);
            f.tpage = Some((b >> 16) as u16);
            let mut uvs = vec![uv(a), uv(b), uv(c)];
            if is_quad(li) {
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

/// A track mesh or a model at `h`; returns it and where it ends.
fn mesh(r: &Rd, h: usize, track: bool) -> Result<(Mesh, usize), Error> {
    let (hs, words) = if track {
        (TRACK_MESH_HDR, TRACK_WORDS)
    } else {
        (MODEL_MESH_HDR, MODEL_WORDS)
    };
    let nv = if track {
        r.u32(h + 0x2C)? as usize
    } else {
        usize::from(r.u16(h + 0x2C)?)
    };
    let nv = count(r, nv, 8, "vertices")?;
    let mut m = Mesh::default();
    let mut o = h + hs;
    for _ in 0..nv {
        m.vertices.push([r.i16(o)?, r.i16(o + 2)?, r.i16(o + 4)?]);
        o += 8;
    }
    for (li, &nw) in words.iter().enumerate() {
        let n = usize::from(r.u16(h + 0x30 + 2 * li)?);
        let mut v = Vec::with_capacity(n);
        for _ in 0..n {
            let w = (0..nw).map(|k| r.u32(o + 4 * k)).collect::<Result<Vec<_>, _>>()?;
            v.push(face(&w, li, track));
            o += 4 * nw;
        }
        m.lists[li] = v;
    }
    for _ in 0..r.u16(h + 0x40)? {
        m.billboards.push(Billboard {
            x: r.i16(o)?,
            y: r.i16(o + 2)?,
            z: r.i16(o + 4)?,
            tex: track.then(|| r.u16(o + 6)).transpose()?,
            w: r.i16(o + 8)?,
            h: r.i16(o + 10)?,
            c: r.u32(o + 12)?,
            uvw: if track {
                None
            } else {
                Some([r.u32(o + 16)?, r.u32(o + 20)?, r.u32(o + 24)?])
            },
        });
        o += if track { 16 } else { 28 };
    }
    m.glows = usize::from(r.u16(h + 0x42)?);
    o += 20 * m.glows;
    if !track {
        m.shift = Some(r.i16(h + 0x54)?);
        // GT1 models end with a u32 count of 16-byte records (GTMAIN 8002F87C skips them; none on the disc)
        let n = count(r, r.u32(o)? as usize, 16, "model trailer records")?;
        o += 4 + 16 * n;
    }
    r.u8(o.saturating_sub(1))?;
    Ok((m, o))
}

/// A section at `s`; returns it and where the next starts.
fn section(r: &Rd, s: usize) -> Result<(Section, usize), Error> {
    let (hi, e) = mesh(r, s + SECTION_LEN, true)?;
    let (lo, e) = mesh(r, e, true)?;
    let mut o = e;
    let nw = count(r, r.u32(o)? as usize, 8, "walls")?;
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
    let g = o;
    o += 0x68;
    let mut grid = Vec::with_capacity(16);
    for k in 0..16 {
        let n = usize::from(r.u16(g + 8 + 2 * k)?);
        let mut cell = Vec::with_capacity(n);
        for _ in 0..n {
            // (list << 16 | index), resolved to face pointers at load (GTMAIN 80024610)
            let w = r.u32(o)?;
            cell.push([((w >> 16) & 7) as u16, (w & 0xFFFF) as u16]);
            o += 4;
        }
        grid.push(cell);
    }
    let nvis = usize::from(r.u16(o)?);
    o = (o + 2 + 2 * nvis + 3) & !3;
    let sec = Section {
        prev: r.u16(s)?,
        next: r.u16(s + 2)?,
        mask: r.u32(s + 0xC)?,
        dist: r.i32(s + 0x10)?,
        plane_point: r.a3(s + 0x18)?,
        plane_normal: [r.i16(s + 0x24)?, r.i16(s + 0x26)?, r.i16(s + 0x28)?],
        radius: r.i32(s + 0x2C)?,
        center: r.a3(s + 0x30)?,
        hi,
        lo,
        walls,
        grid,
    };
    Ok((sec, o))
}

/// A camera record's length (GTMAIN 80024A20, 800249CC): head 0x10 plus a body by kind.
fn camera_len(r: &Rd, o: usize) -> Result<usize, Error> {
    let path = |p: usize| -> Result<usize, Error> {
        let (k, n) = (r.u16(p)?, usize::from(r.u16(p + 2)?));
        Ok(4 + n * if k == 0 { 16 } else { 56 })
    };
    Ok(match r.u16(o)? & 0xF {
        0 => 0x18 + path(o + 0x18)?,
        1 => 0x28,
        2 => 0x14,
        3 => 0x1C + path(o + 0x1C)?,
        t => return Err(Error(format!("GT-PS: camera kind {t} at {o:#x}"))),
    })
}

impl CourseFile {
    /// Reads a course model file (inflated).
    pub fn parse(d: &[u8]) -> Result<CourseFile, Error> {
        if d.len() < GROUPS_AT || d.get(..9) != Some(b"@(#)GT-PS") {
            return Err(Error("not a @(#)GT-PS file".into()));
        }
        let r = &Rd(d);
        let mut o = GROUPS_AT;
        let mut instance_groups = Vec::with_capacity(GROUPS);
        for _ in 0..GROUPS {
            let n = count(r, r.u32(o)? as usize, 28, "instances")?;
            o += 4;
            let mut v = Vec::with_capacity(n);
            for _ in 0..n {
                v.push(Instance {
                    rot: [r.i16(o)?, r.i16(o + 2)?, r.i16(o + 4)?],
                    object: r.i16(o + 6)?,
                    scale: [r.i16(o + 8)?, r.i16(o + 10)?, r.i16(o + 12)?, r.i16(o + 14)?],
                    pos: r.a3(o + 16)?,
                });
                o += 28;
            }
            instance_groups.push(v);
        }
        let track_length = r.i32(o)?;
        let nsec = count(r, usize::from(r.u16(o + 4)?), SECTION_LEN, "sections")?;
        let ntex = count(r, usize::from(r.u16(o + 6)?), 32, "texture entries")?;
        o += 0xC + 4 * nsec;
        let mut sections = Vec::with_capacity(nsec);
        for i in 0..nsec {
            let (s, e) = section(r, o).map_err(|e| Error(format!("section {i}: {}", e.0)))?;
            sections.push(s);
            o = e;
        }
        let textures = (0..ntex)
            .map(|k| {
                let b = o + 32 * k;
                let (w0, w1, w2, w3) = (r.u32(b)?, r.u32(b + 4)?, r.u32(b + 8)?, r.u32(b + 12)?);
                Ok(TexEntry {
                    area: w0 as u16,
                    clut: (w1 >> 16) as u16,
                    tpage: (w2 >> 16) as u16,
                    uv: [uv(w1), uv(w2), uv(w3), uv(w3 >> 16)],
                })
            })
            .collect::<Result<Vec<_>, Error>>()?;
        o += 32 * ntex;
        let n16 = count(r, r.u32(o)? as usize, 16, "records after the textures")?;
        o += 4 + 16 * n16;
        let nobj = count(r, r.u32(o)? as usize, 4, "object kinds")?;
        o += 4 + 4 * nobj;
        let mut objects = Vec::with_capacity(nobj);
        for _ in 0..nobj {
            let k = count(r, usize::from(r.u16(o)?), 8, "object levels")?;
            objects.push(
                (0..k)
                    .map(|j| Ok([r.u32(o + 4 + 8 * j)?, r.u32(o + 8 + 8 * j)?]))
                    .collect::<Result<_, Error>>()?,
            );
            o += 4 + 8 * k;
        }
        let nm = count(r, r.u32(o)? as usize, MODEL_MESH_HDR, "models")?;
        o += 4 + 4 * nm;
        let mut models = Vec::with_capacity(nm);
        for i in 0..nm {
            let (m, e) = mesh(r, o, false).map_err(|e| Error(format!("model {i}: {}", e.0)))?;
            models.push(m);
            o = e;
        }
        let ncam = count(r, usize::from(r.u16(o)?), 0x14, "cameras")?;
        o += 4 + 4 * ncam;
        for _ in 0..ncam {
            o += camera_len(r, o)?;
        }
        // the AI lines: i32 size, the sentinel, 7 line offsets from the block's start
        let size = r.i32(o)?;
        if usize::try_from(size).ok() != d.len().checked_sub(o) {
            return Err(Error(format!(
                "GT-PS: AI block of {size} bytes at {o:#x} in {:#x}",
                d.len()
            )));
        }
        let mut ai_lines = vec![None; 7];
        for (k, line) in ai_lines.iter_mut().enumerate() {
            let off = r.u32(o + 8 + 4 * k)? as usize;
            if off == 0 {
                continue;
            }
            let n = count(r, r.u32(o + off)? as usize, 0x28, "AI nodes")?;
            let q = o + off + 4;
            *line = Some(
                (0..n)
                    .map(|j| {
                        let p = q + 0x28 * j;
                        Ok(AiNode {
                            ty: r.i32(p)?,
                            x: r.i32(p + 4)?,
                            z: r.i32(p + 8)?,
                            radius: r.i32(p + 0x18)?,
                            angle: r.i32(p + 0x24)?,
                        })
                    })
                    .collect::<Result<Vec<_>, Error>>()?,
            );
        }
        let mut splits = [0; 8];
        for (i, s) in splits.iter_mut().enumerate() {
            *s = r.i32(0x20 + 4 * i)?;
        }
        Ok(CourseFile {
            split_count: r.i32(0x1C)?,
            splits,
            start_point: r.a3(0x40)?,
            grid_heading: r.i32(0x4C)?,
            grid: (0..16).map(|i| r.a3(0x50 + 12 * i)).collect::<Result<_, _>>()?,
            instance_groups,
            track_length,
            sections,
            textures,
            objects,
            models,
            ai_lines,
        })
    }
}
