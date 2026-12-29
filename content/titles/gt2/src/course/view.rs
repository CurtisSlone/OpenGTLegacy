//! A course's drawn view, built from the parsed `.tro` and loaded as the renderer's scene holds it.
//!
//! The view is the installed look's: the track sections' high-detail meshes with their bends curved ([`curve`]),
//! each changed section's original mesh beside it (`track_flat`), and the trackside objects at every LOD level
//! (`objects`, `objects_lod`). Faces are grouped by (texture page and palette, ordering-table bias, cull bit),
//! each group a primitive with GT2's sort points per vertex. The collision, low-detail meshes, AI lines and
//! markers legacy's view also held were hidden at load and are not built.
//!
//! The load order is legacy's glTF loader's: nodes in tree order (track, objects, objects_lod, track_flat), a mesh
//! where a node first places it, a material where a mesh first draws with it, a texture where a material first
//! uses it. The records' mesh, material and texture numbers follow it.

use std::collections::{BTreeMap, HashMap};

use ovol::models::records::material::{Alpha, Ps1Sort, SortRule};

use super::curve::{self, Corner, Curves};
use super::tro::{self, Face, Instance, Mesh, Section, Tro};

const M: f64 = 65536.0;

/// Model faces' sort codes (track faces use 0-3, billboards 255).
const MODEL_NEAR: u8 = 0x10;
const MODEL_FAR: u8 = 0x11;
const BILLBOARD: u8 = 255;

/// A primitive's group: (texture page and palette, sort code, cull bit).
type Key = (Option<(u16, u16)>, u8, bool);

#[derive(Default)]
struct Prim {
    pos: Vec<[f32; 3]>,
    col: Vec<[f32; 4]>,
    uv: Vec<[f32; 2]>,
    idx: Vec<u32>,
    sort: Vec<[f32; 3]>,
    sort2: Vec<[f32; 3]>,
}

impl Prim {
    fn vert(&mut self, p: [f32; 3], c: [f32; 4], uv: [f32; 2]) -> u32 {
        self.pos.push(p);
        self.col.push(c);
        self.uv.push(uv);
        (self.pos.len() - 1) as u32
    }
}

/// A built mesh: its primitives in group order.
struct BMesh {
    name: String,
    prims: Vec<(Key, Prim)>,
}

/// A placed mesh in the view's tree.
struct BNode {
    name: String,
    mesh: usize,
    /// The node's own matrix (column-major).
    matrix: [f64; 16],
    /// The node's extras as compact JSON (sorted keys), or empty.
    extras: String,
}

/// A loaded material (texture: a loaded texture number).
#[derive(Clone, Debug, PartialEq)]
pub struct LMat {
    pub name: String,
    pub texture: Option<usize>,
    pub alpha: Alpha,
    pub double_sided: bool,
    pub ps1_sort: Option<Ps1Sort>,
    /// Vertex colors the PS1's way (0x80 = neutral) rather than modulating.
    pub ps1_colors: bool,
    pub depth_write: Option<bool>,
}

/// A loaded mesh: the primitives' vertices one after the other, a part (first index, count, material) each.
#[derive(Clone, Debug, Default)]
pub struct LMesh {
    pub name: String,
    pub positions: Vec<[f32; 3]>,
    pub colors: Option<Vec<[f32; 4]>>,
    pub uvs: Option<Vec<[f32; 2]>>,
    /// GT2's sort points ride here.
    pub normals: Option<Vec<[f32; 3]>>,
    pub sort2: Option<Vec<[f32; 3]>>,
    pub indices: Vec<u32>,
    pub parts: Vec<(u32, u32, usize)>,
}

impl LMesh {
    /// The positions' box (zeros when empty).
    pub fn bounds(&self) -> ([f32; 3], [f32; 3]) {
        let mut mn = [f32::MAX; 3];
        let mut mx = [f32::MIN; 3];
        for p in &self.positions {
            for k in 0..3 {
                mn[k] = mn[k].min(p[k]);
                mx[k] = mx[k].max(p[k]);
            }
        }
        if self.positions.is_empty() {
            return ([0.0; 3], [0.0; 3]);
        }
        (mn, mx)
    }
}

/// A placed loaded mesh.
#[derive(Clone, Debug)]
pub struct LInst {
    pub mesh: usize,
    pub name: String,
    pub extras: String,
    /// World matrix (column-major).
    pub matrix: [f64; 16],
}

/// The loaded view: textures as (page, palette), materials, meshes, instances, all in load order.
#[derive(Clone, Debug, Default)]
pub struct Loaded {
    pub textures: Vec<(u16, u16)>,
    pub materials: Vec<LMat>,
    pub meshes: Vec<LMesh>,
    pub instances: Vec<LInst>,
}

/// `x` written as JSON and read back. The writer printed the shortest digits that read
/// back (ties between two such digit strings to the even one, as ryu does); the reader took those digits as one
/// integer and divided (or multiplied) it by a power of ten, which is not always correctly rounded (serde_json
/// without `float_roundtrip`). The node matrices and translations and the LOD extras went through that round trip.
pub fn json_f64(x: f64) -> f64 {
    if !x.is_finite() || x == 0.0 {
        return x;
    }
    let s = format!("{:e}", x.abs());
    let (mant, exp) = s.split_once('e').unwrap_or((&s, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    let digits: String = mant.chars().filter(char::is_ascii_digit).collect();
    let n = digits.len();
    let Ok(mut sig) = digits.parse::<u64>() else { return x };
    // the exact value's digits: exactly halfway between two n-digit strings, ryu takes the even one
    let exact = format!("{:.60e}", x.abs());
    let ed: String = exact
        .split_once('e')
        .map_or("", |p| p.0)
        .chars()
        .filter(char::is_ascii_digit)
        .collect();
    if ed.len() > n
        && ed[n..].starts_with('5')
        && ed[n + 1..].chars().all(|c| c == '0')
        && let Ok(lower) = ed[..n].parse::<u64>()
    {
        sig = if lower % 2 == 0 { lower } else { lower + 1 };
    }
    let e10 = exp - (n as i32 - 1);
    if !(-308..=308).contains(&e10) {
        return x;
    }
    let f = if e10 >= 0 {
        sig as f64 * pow10(e10)
    } else {
        sig as f64 / pow10(-e10)
    };
    if x.is_sign_negative() { -f } else { f }
}

/// 10^k, correctly rounded (k in 0..=308).
fn pow10(k: i32) -> f64 {
    format!("1e{k}").parse().unwrap_or(f64::INFINITY)
}

fn hi(v: i32) -> i32 {
    v & !0x3F_FFFF
}

/// A PS1 color word as a vertex color: textured faces modulate (0x80 = 1.0), untextured are absolute.
fn color(w: u32, textured: bool, raw: bool) -> [f32; 4] {
    if textured && raw {
        return [1.0; 4];
    }
    let d = if textured { 128.0 } else { 255.0 };
    let f = |s: u32| ((((w >> s) & 255) as f32) / d).min(1.0);
    [f(0), f(8), f(16), 1.0]
}

fn uvf(u: [u8; 2]) -> [f32; 2] {
    [(f32::from(u[0]) + 0.5) / 256.0, (f32::from(u[1]) + 0.5) / 256.0]
}

fn corner_colors(f: &Face, n: usize, textured: bool, raw: bool) -> Vec<[f32; 4]> {
    (0..n)
        .map(|k| color(f.c.get(k).or(f.c.first()).copied().unwrap_or(0x80_8080), textured, raw))
        .collect()
}

fn tris(n: usize) -> &'static [usize] {
    if n == 4 { &[0, 1, 2, 0, 2, 3] } else { &[0, 1, 2] }
}

fn vertex(m: &Mesh, k: u16) -> [i16; 3] {
    m.vertices.get(k as usize).copied().unwrap_or([0; 3])
}

/// A track mesh's primitives (positions relative to the section origin). `curved`: the section and the course's
/// curves, to cut its faces along the bends; None: as it is. Returns whether a face was cut.
fn track_mesh(t: &Tro, m: &Mesh, curved: Option<(&Section, &Curves)>) -> (Vec<(Key, Prim)>, bool) {
    let org = curved
        .map(|(s, _)| [0, 1, 2].map(|k| json_f64(f64::from(hi(s.center[k])) / M)))
        .unwrap_or([0.0; 3]);
    let tx = |v: &[i16; 3]| [f32::from(v[0]) / 64.0, f32::from(v[2]) / 64.0, f32::from(v[1]) / 64.0];
    let mut groups: BTreeMap<Key, Prim> = BTreeMap::new();
    let mut split = false;
    for li in 0..8 {
        let textured = tro::is_textured(li);
        for f in m.list(li) {
            let n = f.v.len();
            let code = f.c.first().map(|c| c >> 24).unwrap_or(0);
            let cols = corner_colors(f, n, textured, code & 1 != 0);
            let (key, uvs) = match f.tex.and_then(|i| t.head.textures.get(i as usize)).filter(|_| textured) {
                Some(e) => (Some((e.tpage, e.clut)), e.uv.to_vec()),
                None => (None, vec![[0, 0]; 4]),
            };
            let p = groups.entry((key, f.sort, f.cull)).or_default();
            let corner = |k: usize| tx(&vertex(m, f.v[k]));
            let pieces = curved.and_then(|(s, cv)| {
                let w: Vec<curve::WKey> = f.v.iter().map(|&k| tro::world(s, &vertex(m, k))).collect();
                if (0..n).any(|i| (i + 1..n).any(|j| w[i] == w[j])) {
                    return None;
                }
                let cuts: Vec<Vec<(f32, [f32; 3])>> = (0..n)
                    .map(|k| {
                        cv.cut(w[k], w[(k + 1) % n])
                            .unwrap_or_default()
                            .into_iter()
                            .map(|(s, p)| {
                                (
                                    s as f32,
                                    [(p[0] - org[0]) as f32, (p[1] - org[1]) as f32, (p[2] - org[2]) as f32],
                                )
                            })
                            .collect()
                    })
                    .collect();
                let cs: Vec<Corner> = (0..n)
                    .map(|k| Corner {
                        pos: corner(k),
                        col: cols[k],
                        uv: uvf(uvs[k]),
                    })
                    .collect();
                curve::split_face(&cs, &cuts).map(|(pcs, _)| (cs, pcs))
            });
            if let Some((cs, pcs)) = pieces {
                split = true;
                let pos: Vec<[f32; 3]> = cs.iter().map(|c| c.pos).collect();
                let sl = curve::sort_slots(&curve::parent_corners(&pos));
                for pc in &pcs {
                    for (k, v) in pc.iter().enumerate() {
                        let i = p.vert(v.pos, v.col, v.uv);
                        p.sort.push(sl[k].0);
                        p.sort2.push(sl[k].1);
                        p.idx.push(i);
                    }
                }
                continue;
            }
            for tri in tris(n).chunks(3) {
                let other = (0..n).find(|k| !tri.contains(k)).unwrap_or(0);
                for &k in tri {
                    let i = p.vert(corner(k), cols[k], uvf(uvs[k]));
                    p.sort.push(corner(other));
                    if curved.is_some() {
                        p.sort2.push(corner(other));
                    }
                    p.idx.push(i);
                }
            }
        }
    }
    // Billboards as two crossed vertical quads (the game turns one quad to the camera).
    for bb in &m.billboards {
        let Some(e) = bb.tex.and_then(|i| t.head.textures.get(i as usize)) else {
            continue;
        };
        let p = groups.entry((Some((e.tpage, e.clut)), BILLBOARD, false)).or_default();
        let c = color(bb.c, true, (bb.c >> 24) & 1 != 0);
        let (x, y, z, hw, h) = (
            f32::from(bb.x),
            f32::from(bb.y),
            bb.z as f32,
            f32::from(bb.w) / 2.0,
            f32::from(bb.h),
        );
        for (dx, dy) in [(hw, 0.0), (0.0, hw)] {
            let q = [
                [x - dx, y - dy, z + h],
                [x + dx, y + dy, z + h],
                [x - dx, y - dy, z],
                [x + dx, y + dy, z],
            ];
            for k in [0, 1, 3, 0, 3, 2] {
                let i = p.vert([q[k][0] / 64.0, q[k][2] / 64.0, q[k][1] / 64.0], c, uvf(e.uv[k]));
                p.idx.push(i);
            }
        }
    }
    (groups.into_iter().filter(|(_, p)| !p.idx.is_empty()).collect(), split)
}

fn model_mesh(m: &Mesh) -> Vec<(Key, Prim)> {
    let s = 2f32.powi(i32::from(m.shift.unwrap_or(22)) - 12) / M as f32;
    let tx = |v: &[i16; 3]| [f32::from(v[0]) * s, f32::from(v[1]) * s, f32::from(v[2]) * s];
    let mut groups: BTreeMap<Key, Prim> = BTreeMap::new();
    for li in 0..8 {
        let textured = tro::is_textured(li);
        for f in m.list(li) {
            let n = f.v.len();
            let code = f.c.first().map(|c| c >> 24).unwrap_or(0);
            let cols = corner_colors(f, n, textured, code & 1 != 0);
            let key = textured.then(|| (f.tpage.unwrap_or(0), f.clut.unwrap_or(0)));
            let uvs = f.uv.clone().unwrap_or_else(|| vec![[0, 0]; 4]);
            let p = groups
                .entry((key, if f.far { MODEL_FAR } else { MODEL_NEAR }, f.cull))
                .or_default();
            // wound the other way round from the track's
            let corner = |k: usize| tx(&vertex(m, f.v[k]));
            for t in tris(n).chunks(3) {
                let other = (0..n).find(|k| !t.contains(k)).unwrap_or(0);
                for k in [t[0], t[2], t[1]] {
                    let i = p.vert(corner(k), cols[k], uvf(uvs.get(k).copied().unwrap_or([0, 0])));
                    p.sort.push(corner(other));
                    p.idx.push(i);
                }
            }
        }
    }
    for bb in &m.billboards {
        let Some(w) = bb.uvw else { continue };
        let (clut, tpage) = ((w[0] >> 16) as u16, (w[1] >> 16) as u16);
        let uvs = [w[0] as u16, w[1] as u16, w[2] as u16, (w[2] >> 16) as u16].map(|x| [x as u8, (x >> 8) as u8]);
        let p = groups.entry((Some((tpage, clut)), BILLBOARD, false)).or_default();
        let c = color(bb.c, true, (bb.c >> 24) & 1 != 0);
        let (x, y, z, hw, h) = (
            f32::from(bb.x),
            f32::from(bb.y),
            bb.z as f32,
            f32::from(bb.w) / 2.0,
            f32::from(bb.h),
        );
        for (dx, dz) in [(hw, 0.0), (0.0, hw)] {
            let q = [
                [x - dx, y + h, z - dz],
                [x + dx, y + h, z + dz],
                [x - dx, y, z - dz],
                [x + dx, y, z + dz],
            ];
            for k in [0, 1, 3, 0, 3, 2] {
                let i = p.vert([q[k][0] * s, q[k][1] * s, q[k][2] * s], c, uvf(uvs[k]));
                p.idx.push(i);
            }
        }
    }
    groups.into_iter().filter(|(_, p)| !p.idx.is_empty()).collect()
}

/// The part of the x87's pi past `std::f64::consts::PI` (its 66-bit pi): the legacy converter's sine and cosine
/// reduced by it, so where the result is near zero (an angle on a multiple of a quarter turn) it came out
/// 1.2246064e-16 for sin(pi), not 1.2246468e-16.
const PI87_LO: f64 = 1.2246063538223773e-16;

/// `x.sin()` as the legacy converter's math library gave it (see [`PI87_LO`]).
pub fn sin87(x: f64) -> f64 {
    let k = (x / std::f64::consts::PI).round();
    let d = (-k).mul_add(std::f64::consts::PI, x);
    if k == 0.0 || d.abs() > 1e-6 {
        return x.sin();
    }
    let r = (d - k * PI87_LO).sin();
    if k.rem_euclid(2.0) == 0.0 { r } else { -r }
}

/// `x.cos()` as the legacy converter's math library gave it (see [`PI87_LO`]).
pub fn cos87(x: f64) -> f64 {
    let k = (x / std::f64::consts::PI - 0.5).round() + 0.5;
    let d = (-k).mul_add(std::f64::consts::PI, x);
    if d.abs() > 1e-6 {
        return x.cos();
    }
    let r = (d - k * PI87_LO).sin();
    if (k - 0.5).rem_euclid(2.0) == 0.0 { -r } else { r }
}

/// The instance matrix (ovl0 8001F784): Rot(a = -ry, b = rx, c = rz) * diag(sx, sy, -sz) / 4096.
pub fn instance_matrix(i: &Instance) -> [f64; 16] {
    let ang = |v: i16| f64::from(v) * std::f64::consts::TAU / 4096.0;
    let (a, bb, c) = (ang(-i.rot[1]), ang(i.rot[0]), ang(i.rot[2]));
    let (sa, ca, sb, cb, sc, cc) = (sin87(a), cos87(a), sin87(bb), cos87(bb), sin87(c), cos87(c));
    let r = [
        [ca * cc - sa * sb * sc, -ca * sc - sa * sb * cc, sa * cb],
        [cb * sc, cb * cc, sb],
        [-sa * cc - ca * sb * sc, sa * sc - ca * sb * cc, ca * cb],
    ];
    let s = [
        f64::from(i.scale[0]) / 4096.0,
        f64::from(i.scale[1]) / 4096.0,
        -f64::from(i.scale[2]) / 4096.0,
    ];
    let f = [1.0, 1.0, 1.0];
    let mut m = [0.0; 16];
    for row in 0..3 {
        for col in 0..3 {
            m[col * 4 + row] = f[row] * r[row][col] * s[col];
        }
    }
    m[12] = f64::from(i.pos[0]) / M;
    m[13] = f64::from(i.pos[1]) / M;
    m[14] = f64::from(i.pos[2]) / M;
    m[15] = 1.0;
    m
}

/// One LOD level of a trackside instance: its model while the instance's LOD distance is in `from <= d < to`
/// meters (the table's key is a squared limit in quarter meters; the instance's sc scales it). `beyond`: the
/// instance's farthest level, which no other instance at its position outreaches.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InstLod {
    pub level: usize,
    pub model: u32,
    pub from: f64,
    pub to: f64,
    pub beyond: bool,
    pub object: i16,
    pub sc: i16,
    pub pos: [i32; 3],
}

impl InstLod {
    /// The node extras `{"psx":{"lod":..}}` as compact JSON with sorted keys.
    fn extras(&self, t: &Tro) -> String {
        let keys: Vec<String> = t
            .head
            .objects
            .get(self.object as usize)
            .map_or_else(Vec::new, |lv| lv.iter().map(|&[k, _]| k.to_string()).collect());
        format!(
            "{{\"psx\":{{\"lod\":{{\"beyond\":{},\"from\":{:?},\"gt2\":{{\"keys\":[{}],\"pos\":[{},{},{}],\"sc\":{}}},\"level\":{},\"to\":{:?}}}}}}}",
            self.beyond,
            json_f64(self.from),
            keys.join(","),
            self.pos[0],
            self.pos[1],
            self.pos[2],
            self.sc,
            self.level,
            json_f64(self.to)
        )
    }
}

/// [`InstLod`] per instance group, per instance.
pub fn instance_lods(t: &Tro) -> Vec<Vec<Vec<InstLod>>> {
    let lim = |raw: u32, sc: i16| f64::from(raw).sqrt() / 4.0 * f64::from(sc) / 4096.0;
    let mut out: Vec<Vec<Vec<InstLod>>> = t
        .head
        .instance_groups
        .iter()
        .map(|insts| {
            insts
                .iter()
                .map(|inst| {
                    let Some(lv) = t.head.objects.get(inst.object as usize) else {
                        return Vec::new();
                    };
                    let mut from = 0.0f64;
                    let mut v = Vec::new();
                    for (level, &[raw, model]) in lv.iter().enumerate() {
                        let to = lim(raw, inst.scale[3]);
                        if to > from {
                            v.push(InstLod {
                                level,
                                model,
                                from,
                                to,
                                beyond: false,
                                object: inst.object,
                                sc: inst.scale[3],
                                pos: inst.pos,
                            });
                        }
                        from = from.max(to);
                    }
                    v
                })
                .collect()
        })
        .collect();
    let empty = |m: u32| {
        t.models
            .get(m as usize)
            .is_none_or(|x| x.vertices.is_empty() && x.billboards.is_empty())
    };
    let mut reach: BTreeMap<[i32; 3], f64> = BTreeMap::new();
    for (g, insts) in t.head.instance_groups.iter().enumerate() {
        for (k, inst) in insts.iter().enumerate() {
            if let Some(l) = out[g][k].iter().rfind(|l| !empty(l.model)) {
                let r = reach.entry(inst.pos).or_insert(0.0);
                *r = r.max(l.to);
            }
        }
    }
    for (g, insts) in t.head.instance_groups.iter().enumerate() {
        for (k, inst) in insts.iter().enumerate() {
            if let Some(l) = out[g][k].last_mut()
                && !empty(l.model)
                && reach.get(&inst.pos).is_some_and(|&r| l.to >= r)
            {
                l.beyond = true;
            }
        }
    }
    out
}

/// A node matrix from a translation (glTF TRS with no rotation or scale).
fn translation(t: [f64; 3]) -> [f64; 16] {
    let (x, y, z, w) = (0.0f64, 0.0f64, 0.0f64, 1.0f64);
    let rm = [
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y + z * w),
            2.0 * (x * z - y * w),
        ],
        [
            2.0 * (x * y - z * w),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z + x * w),
        ],
        [
            2.0 * (x * z + y * w),
            2.0 * (y * z - x * w),
            1.0 - 2.0 * (x * x + y * y),
        ],
    ];
    let mut o = [0.0; 16];
    for c in 0..3 {
        for row in 0..3 {
            o[c * 4 + row] = rm[c][row] * 1.0;
        }
    }
    o[12] = t[0];
    o[13] = t[1];
    o[14] = t[2];
    o[15] = 1.0;
    o
}

fn mat_mul(a: &[f64; 16], b: &[f64; 16]) -> [f64; 16] {
    let mut r = [0.0; 16];
    for c in 0..4 {
        for row in 0..4 {
            r[c * 4 + row] = (0..4).map(|k| a[k * 4 + row] * b[c * 4 + k]).sum();
        }
    }
    r
}

const IDENTITY: [f64; 16] = [
    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
];

/// The view's visible tree: per root in order (track, objects, objects_lod, track_flat), its children.
struct Built {
    meshes: Vec<BMesh>,
    roots: Vec<Vec<BNode>>,
}

fn build(t: &Tro) -> Built {
    let curves = Curves::of(t, &curve::Options::default());
    let origin = |s: &Section| [0, 1, 2].map(|k| json_f64(f64::from(hi(s.center[k])) / M));
    let mut meshes: Vec<BMesh> = Vec::new();
    let (mut track, mut flat) = (Vec::new(), Vec::new());
    for (i, s) in t.sections.iter().enumerate() {
        let (prims, split) = track_mesh(t, &s.hi, Some((s, &curves)));
        if prims.is_empty() {
            continue;
        }
        if split {
            let label = format!("section {i:03} flat");
            meshes.push(BMesh {
                name: label.clone(),
                prims: track_mesh(t, &s.hi, None).0,
            });
            flat.push(BNode {
                name: label,
                mesh: meshes.len() - 1,
                matrix: translation(origin(s)),
                extras: String::new(),
            });
        }
        let label = format!("section {i:03}");
        meshes.push(BMesh {
            name: label.clone(),
            prims,
        });
        track.push(BNode {
            name: label,
            mesh: meshes.len() - 1,
            matrix: translation(origin(s)),
            extras: String::new(),
        });
    }
    let lods = instance_lods(t);
    let mut model_mesh_idx: BTreeMap<usize, Option<usize>> = BTreeMap::new();
    let (mut objects, mut objects_lod) = (Vec::new(), Vec::new());
    for (g, insts) in t.head.instance_groups.iter().enumerate() {
        for (k, inst) in insts.iter().enumerate() {
            for l in &lods[g][k] {
                let model = l.model as usize;
                let mi = *model_mesh_idx.entry(model).or_insert_with(|| {
                    let prims = t.models.get(model).map(model_mesh).unwrap_or_default();
                    if prims.is_empty() {
                        None
                    } else {
                        meshes.push(BMesh {
                            name: format!("model {model:03}"),
                            prims,
                        });
                        Some(meshes.len() - 1)
                    }
                });
                let Some(mi) = mi else { continue };
                let name = match l.level {
                    0 => format!("group {g:02} instance {k:03} (object {}, model {model})", inst.object),
                    lv => format!(
                        "group {g:02} instance {k:03} level {lv} (object {}, model {model})",
                        inst.object
                    ),
                };
                let node = BNode {
                    name,
                    mesh: mi,
                    matrix: instance_matrix(inst).map(json_f64),
                    extras: l.extras(t),
                };
                if l.level == 0 {
                    objects.push(node);
                } else {
                    objects_lod.push(node);
                }
            }
        }
    }
    Built {
        meshes,
        roots: vec![track, objects, objects_lod, flat],
    }
}

/// GT2 sorts a face into its ordering table at its farthest corner plus 2 m per bias step; trackside model faces at
/// their nearest corner, or their farthest plus 12 m.
fn faces(sort: u8, cull: bool) -> Ps1Sort {
    let (rule, bias) = match sort {
        MODEL_NEAR => (SortRule::Nearest, 0.0),
        MODEL_FAR => (SortRule::Corners, 12.0),
        _ => (SortRule::Corners, (2.0 * f64::from(sort)) as f32),
    };
    Ps1Sort {
        back: None,
        rule,
        bias,
        front_ccw: true,
        cull,
        back_far: true,
    }
}

fn material(key: Key) -> LMat {
    let (tex, sort, cull) = key;
    let c = if cull { " cull" } else { "" };
    match tex {
        Some((tp, cl)) => {
            let base = format!("tpage {tp:#06x} clut {cl:#06x}");
            let (name, ps1_sort) = if sort == BILLBOARD {
                (format!("{base} billboard"), None)
            } else if (1..MODEL_NEAR).contains(&sort) {
                (format!("{base} sort {sort}{c}"), Some(faces(sort, cull)))
            } else {
                (format!("{base}{c}"), Some(faces(sort, cull)))
            };
            LMat {
                name,
                texture: None,
                alpha: Alpha::Clip { cutoff: 0.25 },
                double_sided: !cull,
                ps1_sort,
                ps1_colors: false,
                depth_write: None,
            }
        }
        None => LMat {
            name: format!("vertex colour sort {sort}{c}"),
            texture: None,
            alpha: Alpha::Opaque,
            double_sided: !cull,
            ps1_sort: (sort != BILLBOARD).then(|| faces(sort, cull)),
            ps1_colors: false,
            depth_write: None,
        },
    }
}

/// Loads the built view.
fn load(b: &Built) -> Loaded {
    let mut out = Loaded::default();
    let mut textures: HashMap<(u16, u16), usize> = HashMap::new();
    let mut materials: HashMap<Key, usize> = HashMap::new();
    let mut meshes: HashMap<usize, usize> = HashMap::new();
    let root = mat_mul(&IDENTITY, &translation([0.0; 3]));
    for nodes in &b.roots {
        for n in nodes {
            let id = match meshes.get(&n.mesh) {
                Some(&id) => id,
                None => {
                    let g = &b.meshes[n.mesh];
                    let mut d = LMesh {
                        name: g.name.clone(),
                        ..LMesh::default()
                    };
                    let (mut cols, mut uvs, mut nors, mut srt2) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
                    let (mut any_uv, mut any_n, mut any_s2) = (false, false, false);
                    for (key, p) in &g.prims {
                        let textured = key.0.is_some();
                        let nv = p.pos.len();
                        let base = d.positions.len() as u32;
                        d.positions.extend(&p.pos);
                        cols.extend(&p.col);
                        if textured {
                            any_uv = true;
                            uvs.extend(&p.uv);
                        } else {
                            uvs.extend(std::iter::repeat_n([0.0; 2], nv));
                        }
                        let n0 = nors.len();
                        if p.sort.is_empty() {
                            nors.extend(std::iter::repeat_n([0.0, 1.0, 0.0], nv));
                        } else {
                            any_n = true;
                            nors.extend(&p.sort);
                        }
                        if p.sort2.is_empty() {
                            srt2.extend_from_slice(&nors[n0..]);
                        } else {
                            any_s2 = true;
                            srt2.extend(&p.sort2);
                        }
                        let mat = *materials.entry(*key).or_insert_with(|| {
                            let mut m = material(*key);
                            if let Some(tc) = key.0 {
                                let next = textures.len();
                                let t = *textures.entry(tc).or_insert_with(|| {
                                    out.textures.push(tc);
                                    next
                                });
                                m.texture = Some(t);
                            }
                            out.materials.push(m);
                            out.materials.len() - 1
                        });
                        d.parts.push((d.indices.len() as u32, p.idx.len() as u32, mat));
                        d.indices.extend(p.idx.iter().map(|i| i + base));
                    }
                    d.colors = Some(cols);
                    d.uvs = any_uv.then_some(uvs);
                    d.normals = any_n.then_some(nors);
                    d.sort2 = any_s2.then_some(srt2);
                    out.meshes.push(d);
                    meshes.insert(n.mesh, out.meshes.len() - 1);
                    out.meshes.len() - 1
                }
            };
            out.instances.push(LInst {
                mesh: id,
                name: n.name.clone(),
                extras: n.extras.clone(),
                matrix: mat_mul(&root, &n.matrix),
            });
        }
    }
    out
}

/// A course's view, built and loaded.
pub fn view(t: &Tro) -> Loaded {
    load(&build(t))
}
