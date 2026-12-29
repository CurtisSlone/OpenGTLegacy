//! A course's always-drawn groups and its scene facts: the sky (its `/bgsobj` `.bso` dome through its `.bsp`
//! pages, camera-centered, in the game's draw order), the sprites (track and model billboards turned to the
//! camera, lamp glows with the `crstim.arc` flare), and the `.crsinfo` row's flags, car light rows and sky.
//!
//! Each group is built as the earlier port's scene files held it and loaded in the earlier port's loader order (a mesh
//! where a node first places it, a material where a mesh first draws with it, a texture where a material first uses
//! it).

use std::collections::{BTreeMap, HashMap};

use ovol::format::Error;
use title_disc::disc::DiscFiles;
use ovol::models::records::material::{Alpha, Blend};
use ovol::models::records::model::Placement;
use ovol::models::records::origin::Input;

use super::tex::{Image, Vram};
use super::tro::{Section, Tro};
use super::view::{LInst, LMat, LMesh, instance_lods, json_f64};
use crate::draw::cdo::Rd;
use crate::draw::tim;

const M: f64 = 65536.0;
/// Track vertex units per meter.
const TRACK_UNIT: f64 = 64.0;

// ---------------------------------------------------------------------------------------------------------------
// A group as built and as loaded

#[derive(Default)]
struct GPrim {
    pos: Vec<[f32; 3]>,
    col: Vec<[f32; 4]>,
    uv: Vec<[f32; 2]>,
    idx: Vec<u32>,
}

impl GPrim {
    fn vert(&mut self, p: [f32; 3], c: [f32; 4], uv: [f32; 2]) -> u32 {
        self.pos.push(p);
        self.col.push(c);
        self.uv.push(uv);
        (self.pos.len() - 1) as u32
    }
}

struct GNode {
    name: String,
    mesh: Option<usize>,
    local: [f64; 16],
    extras: String,
    placement: Placement,
    children: Vec<GNode>,
}

/// A group's parts as written: images (by URI), materials (texture: an image number), meshes (prims with their
/// material numbers), the node tree.
#[derive(Default)]
struct Built {
    images: Vec<Image>,
    materials: Vec<LMat>,
    meshes: Vec<(String, Vec<(GPrim, usize)>)>,
    roots: Vec<GNode>,
}

impl Built {
    fn image(&mut self, name: &str, make: impl FnOnce() -> (u32, u32, Vec<u8>)) -> usize {
        if let Some(i) = self.images.iter().position(|i| i.name == name) {
            return i;
        }
        let (width, height, rgba) = make();
        self.images.push(Image {
            name: name.to_string(),
            width,
            height,
            rgba,
        });
        self.images.len() - 1
    }
}

/// A loaded group: images, materials (texture: an image number), meshes, instances with their placement, in load
/// order.
#[derive(Default)]
pub struct Loaded {
    pub images: Vec<Image>,
    pub materials: Vec<LMat>,
    pub meshes: Vec<LMesh>,
    pub instances: Vec<(LInst, Placement)>,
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

/// A node matrix from a translation and a scale (no rotation).
fn trs(t: [f64; 3], s: [f64; 3]) -> [f64; 16] {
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
            o[c * 4 + row] = rm[c][row] * s[c];
        }
    }
    o[12] = t[0];
    o[13] = t[1];
    o[14] = t[2];
    o[15] = 1.0;
    o
}

const IDENTITY: [f64; 16] = [
    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
];

/// A node with no transform.
fn plain(name: &str, children: Vec<GNode>) -> GNode {
    GNode {
        name: name.to_string(),
        mesh: None,
        local: trs([0.0; 3], [1.0; 3]),
        extras: String::new(),
        placement: Placement::World,
        children,
    }
}

struct Loader<'a> {
    b: &'a Built,
    out: Loaded,
    images: HashMap<usize, usize>,
    materials: HashMap<usize, usize>,
    meshes: HashMap<usize, usize>,
}

impl Loader<'_> {
    fn material(&mut self, mi: usize) -> usize {
        if let Some(&m) = self.materials.get(&mi) {
            return m;
        }
        let mut m = self.b.materials[mi].clone();
        if let Some(ti) = m.texture {
            let next = self.out.images.len();
            let t = *self.images.entry(ti).or_insert(next);
            if t == next {
                let i = &self.b.images[ti];
                self.out.images.push(Image {
                    name: i.name.clone(),
                    width: i.width,
                    height: i.height,
                    rgba: i.rgba.clone(),
                });
            }
            m.texture = Some(t);
        }
        self.out.materials.push(m);
        let id = self.out.materials.len() - 1;
        self.materials.insert(mi, id);
        id
    }

    fn mesh(&mut self, gi: usize) -> usize {
        if let Some(&m) = self.meshes.get(&gi) {
            return m;
        }
        let (name, prims) = &self.b.meshes[gi];
        let mut d = LMesh {
            name: name.clone(),
            ..LMesh::default()
        };
        let (mut cols, mut uvs) = (Vec::new(), Vec::new());
        let (mut any_c, mut any_uv) = (false, false);
        for (p, mi) in prims {
            let nv = p.pos.len();
            let base = d.positions.len() as u32;
            d.positions.extend(&p.pos);
            if p.col.is_empty() {
                cols.extend(std::iter::repeat_n([1.0; 4], nv));
            } else {
                any_c = true;
                cols.extend(&p.col);
            }
            if p.uv.is_empty() {
                uvs.extend(std::iter::repeat_n([0.0; 2], nv));
            } else {
                any_uv = true;
                uvs.extend(&p.uv);
            }
            let mat = self.material(*mi);
            d.parts.push((d.indices.len() as u32, p.idx.len() as u32, mat));
            d.indices.extend(p.idx.iter().map(|i| i + base));
        }
        d.colors = any_c.then_some(cols);
        d.uvs = any_uv.then_some(uvs);
        self.out.meshes.push(d);
        let id = self.out.meshes.len() - 1;
        self.meshes.insert(gi, id);
        id
    }

    fn node(&mut self, n: &GNode, parent: &[f64; 16]) {
        let m = mat_mul(parent, &n.local);
        if let Some(gi) = n.mesh {
            let id = self.mesh(gi);
            self.out.instances.push((
                LInst {
                    mesh: id,
                    name: n.name.clone(),
                    extras: n.extras.clone(),
                    matrix: m,
                },
                n.placement,
            ));
        }
        for c in &n.children {
            self.node(c, &m);
        }
    }
}

fn load(b: &Built) -> Loaded {
    let mut l = Loader {
        b,
        out: Loaded::default(),
        images: HashMap::new(),
        materials: HashMap::new(),
        meshes: HashMap::new(),
    };
    for r in &b.roots {
        l.node(r, &IDENTITY);
    }
    l.out
}

/// A PS1 color word's RGB as raw / 255 (the PS1 vertex-color rule doubles it: 0x80 = neutral).
fn raw_rgb(w: u32) -> [f32; 4] {
    let f = |s: u32| ((w >> s) & 255) as f32 / 255.0;
    [f(0), f(8), f(16), 1.0]
}

/// The PS1 semi-transparency mode of a tpage word (bits 5-6).
fn blend(tpage: u16) -> Blend {
    match (tpage >> 5) & 3 {
        0 => Blend::Average,
        1 => Blend::Add,
        2 => Blend::Subtract,
        _ => Blend::AddQuarter,
    }
}

/// A PS1 material: textured faces cut texel 0x0000 and keep STP texels opaque unless semi-transparent.
fn psx_material(name: &str, texture: Option<usize>, tpage: u16, semi: bool, depth_write: Option<bool>) -> LMat {
    let alpha = if semi {
        Alpha::Blend {
            mode: blend(tpage),
            stp: texture.is_some(),
        }
    } else if texture.is_some() {
        Alpha::Clip { cutoff: 0.25 }
    } else {
        Alpha::Opaque
    };
    LMat {
        name: name.to_string(),
        texture,
        alpha,
        double_sided: true,
        ps1_sort: None,
        ps1_colors: texture.is_some(),
        depth_write,
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The sky

/// A `/bgsobj` `.bso`.
pub struct Bso {
    /// GPU words (code 0x28): A fills above the horizon, B below.
    pub color_a: u32,
    pub color_b: u32,
    pub vertices: Vec<[i16; 4]>,
    /// (list 0..7 = F3 F4 G3 G4 FT3 FT4 GT3 GT4, w0, w1, the first packet copy).
    pub faces: Vec<(usize, u32, u32, Vec<u32>)>,
}

/// Packet words per list (tag included).
const BSO_WORDS: [usize; 8] = [5, 6, 7, 9, 8, 10, 10, 13];

impl Bso {
    pub fn parse(d: &[u8]) -> Result<Bso, Error> {
        let r = Rd(d);
        if d.get(..4) != Some(b"BG\0\0".as_slice()) {
            return Err(Error("bso: no BG tag".into()));
        }
        let nv = r.u32(12)? as usize;
        let vertices = (0..nv)
            .map(|i| {
                Ok([
                    r.i16(32 + 8 * i)?,
                    r.i16(34 + 8 * i)?,
                    r.i16(36 + 8 * i)?,
                    r.i16(38 + 8 * i)?,
                ])
            })
            .collect::<Result<Vec<_>, Error>>()?;
        let mut o = 32 + 8 * nv;
        let mut faces = Vec::new();
        for (li, &w) in BSO_WORDS.iter().enumerate() {
            for _ in 0..r.u16(16 + 2 * li)? {
                let (w0, w1) = (r.u32(o)?, r.u32(o + 4)?);
                let p = (0..w).map(|k| r.u32(o + 8 + 4 * k)).collect::<Result<Vec<_>, _>>()?;
                faces.push((li, w0, w1, p));
                o += 8 + 8 * w;
            }
        }
        if o != d.len() {
            return Err(Error(format!("bso: faces end at {o:#x}, the file at {:#x}", d.len())));
        }
        Ok(Bso {
            color_a: r.u32(4)?,
            color_b: r.u32(8)?,
            vertices,
            faces,
        })
    }
}

/// Per list: the packet word of each vertex slot's color and of its UV, in GPU slot order.
fn slots(li: usize) -> (Vec<Option<usize>>, Vec<Option<usize>>) {
    match li {
        0 | 1 => (vec![Some(1); 4], vec![None; 4]),
        2 => (vec![Some(1), Some(3), Some(5)], vec![None; 3]),
        3 => (vec![Some(1), Some(3), Some(5), Some(7)], vec![None; 4]),
        4 => (vec![Some(1); 3], vec![Some(3), Some(5), Some(7)]),
        5 => (vec![Some(1); 4], vec![Some(3), Some(5), Some(7), Some(9)]),
        6 => (vec![Some(1), Some(4), Some(7)], vec![Some(3), Some(6), Some(9)]),
        _ => (
            vec![Some(1), Some(4), Some(7), Some(10)],
            vec![Some(3), Some(6), Some(9), Some(12)],
        ),
    }
}

/// One face of the sky in the game's draw order: GPU slots 0..n (quads: 0-1-2 and 1-2-3).
#[derive(Clone, Debug)]
pub struct SkyFace {
    /// The face's place in the `.bso`.
    pub index: usize,
    pub quad: bool,
    pub textured: bool,
    pub semi: bool,
    pub raw: bool,
    pub tpage: u16,
    pub clut: u16,
    /// Positions per slot: camera-centered world directions, 1/64 m.
    pub pos: Vec<[f32; 3]>,
    pub uv: Vec<[u8; 2]>,
    pub color: Vec<u32>,
}

/// The sky's faces in the game's draw order (OT[1] faces before OT[0] faces, each slot in reverse file order).
pub fn sky_faces(bso: &Bso) -> Vec<SkyFace> {
    let mut order: Vec<usize> = (0..bso.faces.len())
        .rev()
        .filter(|&i| (bso.faces[i].1 as i32) >= 0)
        .collect();
    order.extend((0..bso.faces.len()).rev().filter(|&i| (bso.faces[i].1 as i32) < 0));
    order
        .into_iter()
        .map(|fi| {
            let (li, w0, w1, p) = &bso.faces[fi];
            let quad = matches!(li, 1 | 3 | 5 | 7);
            let textured = *li >= 4;
            let code = p.get(1).copied().unwrap_or(0) >> 24;
            let (cw, uw) = slots(*li);
            // GPU slots 0, 1, 2, 3 hold the vertices v0, v1, v3, v2
            let vi = [
                w0 & 0xFFF,
                (w0 >> 12) & 0xFFF,
                if quad { w1 & 0xFFF } else { (w1 >> 12) & 0xFFF },
                (w1 >> 12) & 0xFFF,
            ];
            let word = |k: usize| p.get(k).copied().unwrap_or(0);
            let (clut, tpage) = if textured {
                ((word(3) >> 16) as u16, (word(uw[1].unwrap_or(0)) >> 16) as u16)
            } else {
                (0, 0)
            };
            let n = if quad { 4 } else { 3 };
            let mut f = SkyFace {
                index: fi,
                quad,
                textured,
                semi: code & 2 != 0,
                raw: textured && code & 1 != 0,
                tpage,
                clut,
                pos: Vec::new(),
                uv: Vec::new(),
                color: Vec::new(),
            };
            for s in 0..n {
                let v = bso.vertices.get(vi[s] as usize).copied().unwrap_or([0; 4]);
                f.pos.push([
                    -(f64::from(v[0]) / TRACK_UNIT) as f32,
                    (f64::from(v[1]) / TRACK_UNIT) as f32,
                    -(f64::from(v[2]) / TRACK_UNIT) as f32,
                ]);
                f.color.push(cw[s].map(word).unwrap_or(0x80_8080));
                f.uv.push(
                    uw[s]
                        .map(|k| [(word(k) & 255) as u8, ((word(k) >> 8) & 255) as u8])
                        .unwrap_or([0, 0]),
                );
            }
            f
        })
        .collect()
}

fn blend_name(tpage: u16) -> &'static str {
    match (tpage >> 5) & 3 {
        0 => "average",
        1 => "add",
        2 => "subtract",
        _ => "add_quarter",
    }
}

/// `0x` and eight upper-case hex digits.
fn hx(v: u32) -> String {
    format!("0x{v:08X}")
}

/// The sky as one camera-centered mesh, faces in the game's draw order as runs of one material.
fn sky(bso: &Bso, vram: &Vram, name: &str) -> Built {
    let mut b = Built::default();
    type MatKey = (Option<(u16, u16)>, bool, u16, bool);
    let mut mats: BTreeMap<MatKey, usize> = BTreeMap::new();
    let mut prims: Vec<(GPrim, usize)> = Vec::new();
    let mut run: Option<(usize, GPrim)> = None;
    for f in sky_faces(bso) {
        let (textured, semi, raw, tpage, clut) = (f.textured, f.semi, f.raw, f.tpage, f.clut);
        let key = (
            textured.then_some((tpage & 0x1FF, clut)),
            semi,
            if semi { (tpage >> 5) & 3 } else { 0 },
            raw,
        );
        let mat = *mats.entry(key).or_insert_with(|| {
            let tex = textured.then(|| {
                b.image(&format!("textures/sky_tp{tpage:04x}_c{clut:04x}.png"), || {
                    (256, 256, vram.page(tpage, clut))
                })
            });
            let semi_name = if semi {
                format!(" {}", blend_name(tpage))
            } else {
                String::new()
            };
            let label = match key.0 {
                Some((t, c)) => format!(
                    "sky tpage {t:#06x} clut {c:#06x}{semi_name}{}",
                    if raw { " raw" } else { "" }
                ),
                None => format!("sky untextured{semi_name}"),
            };
            b.materials.push(psx_material(&label, tex, tpage, semi, Some(false)));
            b.materials.len() - 1
        });
        if run.as_ref().is_some_and(|(m, _)| *m != mat)
            && let Some((m, pr)) = run.take()
        {
            prims.push((pr, m));
        }
        let pr = &mut run.get_or_insert_with(|| (mat, GPrim::default())).1;
        let mut ids = Vec::new();
        for s in 0..f.pos.len() {
            let col = if raw {
                [128.0 / 255.0, 128.0 / 255.0, 128.0 / 255.0, 1.0]
            } else {
                raw_rgb(f.color[s])
            };
            let uv = [
                (f32::from(f.uv[s][0]) + 0.5) / 256.0,
                (f32::from(f.uv[s][1]) + 0.5) / 256.0,
            ];
            ids.push(pr.vert(f.pos[s], col, if textured { uv } else { [0.0; 2] }));
        }
        pr.idx.extend([ids[0], ids[1], ids[2]]);
        if f.quad {
            pr.idx.extend([ids[1], ids[3], ids[2]]);
        }
    }
    if let Some((m, pr)) = run.take() {
        prims.push((pr, m));
    }
    b.meshes.push((format!("sky {name}"), prims));
    let fill = |w: u32| {
        format!(
            "{{\"gpu_word\":\"{}\",\"rgb\":[{},{},{}]}}",
            hx(w),
            w & 255,
            (w >> 8) & 255,
            (w >> 16) & 255
        )
    };
    let extras = format!(
        "{{\"psx\":{{\"camera_centred\":true,\"draw\":\"first, in primitive order, no depth write\",\"horizon_fill\":{{\"above\":{},\"below\":{},\"note\":\"{}\"}}}}}}",
        fill(bso.color_a),
        fill(bso.color_b),
        "ovl0 80019648: before the mesh, two flat fills split at the horizon line (the plane through the eye normal to world +y): .bso +4 above, +8 below; screen-space, behind everything"
    );
    b.roots.push(GNode {
        name: format!("sky {name}"),
        mesh: Some(0),
        local: trs([0.0; 3], [1.0; 3]),
        extras,
        placement: Placement::CameraCentred,
        children: Vec::new(),
    });
    b
}

// ---------------------------------------------------------------------------------------------------------------
// Sprites

/// The glow's corner colors: the center color / 2, the edge midpoints a further / 4, the corners a further / 8.
fn glow_colors(c: u32) -> [u32; 3] {
    let c1 = (c & 0xFE_FEFE) >> 1;
    let c2 = (c1 & 0xFC_FCFC) >> 2;
    let c3 = (c2 & 0xF8_F8F8) >> 3;
    [c1, c2, c3]
}

/// One glow as a 3 x 3-vertex quad in the sprite plane, side `side`: the flare mirrored vertically and turned by
/// 22.5 degrees.
fn glow_prim(color: u32, side: f32) -> GPrim {
    let [c1, c2, c3] = glow_colors(color);
    let (s, c) = (std::f32::consts::FRAC_PI_8.sin(), std::f32::consts::FRAC_PI_8.cos());
    let mut p = GPrim::default();
    for j in -1i32..=1 {
        for i in -1i32..=1 {
            let (u, v) = (i as f32, j as f32);
            let pos = [(u * c + v * s) * side / 2.0, (-u * s + v * c) * side / 2.0, 0.0];
            let w = match i.abs() + j.abs() {
                0 => c1,
                1 => c2,
                _ => c3,
            };
            let uv = [
                ((i + 1) as f32 * 31.5 + 0.5) / 64.0,
                ((j + 1) as f32 * 31.5 + 0.5) / 64.0,
            ];
            p.vert(pos, raw_rgb(w), uv);
        }
    }
    for j in 0..2u32 {
        for i in 0..2u32 {
            let a = j * 3 + i;
            p.idx.extend([a, a + 3, a + 1, a + 1, a + 3, a + 4]);
        }
    }
    p
}

fn translation(t: [f64; 3]) -> [f64; 16] {
    trs(t.map(json_f64), [1.0; 3])
}

/// The sprites: track billboards per section, model billboards per instance and LOD level, glows per section.
fn sprites(t: &Tro, vram: &Vram, flare: Option<&tim::Tim>) -> Built {
    let mut b = Built::default();
    let mut mats: BTreeMap<(u16, u16), usize> = BTreeMap::new();
    let mut tex_mat = |b: &mut Built, tpage: u16, clut: u16| -> usize {
        *mats.entry((tpage, clut)).or_insert_with(|| {
            let tx = b.image(&format!("textures/tp{tpage:04x}_c{clut:04x}.png"), || {
                (256, 256, vram.page(tpage, clut))
            });
            b.materials.push(psx_material(
                &format!("billboard tpage {tpage:#06x} clut {clut:#06x}"),
                Some(tx),
                tpage,
                false,
                None,
            ));
            b.materials.len() - 1
        })
    };
    let origin = |s: &Section| [0, 1, 2].map(|k| f64::from(s.center[k] & !0x3F_FFFF) / M);
    let quad = |uvs: [[u8; 2]; 4], col: [f32; 4]| -> GPrim {
        let mut p = GPrim::default();
        let q = [[-0.5, 1.0, 0.0], [0.5, 1.0, 0.0], [-0.5, 0.0, 0.0], [0.5, 0.0, 0.0]];
        for k in 0..4 {
            p.vert(
                q[k],
                col,
                [
                    (f32::from(uvs[k][0]) + 0.5) / 256.0,
                    (f32::from(uvs[k][1]) + 0.5) / 256.0,
                ],
            );
        }
        p.idx.extend([0, 2, 1, 1, 2, 3]);
        p
    };
    type QuadKey = (u16, u16, [[u8; 2]; 4], u32);
    let mut meshes: BTreeMap<QuadKey, usize> = BTreeMap::new();
    let mut bb_mesh = |b: &mut Built, tpage: u16, clut: u16, uvs: [[u8; 2]; 4], c: u32| -> usize {
        *meshes.entry((tpage, clut, uvs, c)).or_insert_with(|| {
            let m = tex_mat(b, tpage, clut);
            let col = if (c >> 24) & 1 != 0 {
                [128.0 / 255.0, 128.0 / 255.0, 128.0 / 255.0, 1.0]
            } else {
                raw_rgb(c)
            };
            b.meshes.push((
                format!("billboard tpage {tpage:#06x} clut {clut:#06x}"),
                vec![(quad(uvs, col), m)],
            ));
            b.meshes.len() - 1
        })
    };
    let sprite = |name: String, mesh: usize, t: [f64; 3], s: [f64; 3], extras: String, placement: Placement| GNode {
        name,
        mesh: Some(mesh),
        local: trs(t.map(json_f64), s.map(json_f64)),
        extras,
        placement,
        children: Vec::new(),
    };
    let mut track = Vec::new();
    for (si, s) in t.sections.iter().enumerate() {
        let mut kids = Vec::new();
        for (bi, bb) in s.hi.billboards.iter().enumerate() {
            let Some(e) = bb.tex.and_then(|i| t.head.textures.get(i as usize)) else {
                continue;
            };
            let mesh = bb_mesh(&mut b, e.tpage, e.clut, e.uv, bb.c);
            kids.push(sprite(
                format!("billboard {si:03}.{bi:02}"),
                mesh,
                [
                    f64::from(bb.x) / TRACK_UNIT,
                    f64::from(bb.z) / TRACK_UNIT,
                    f64::from(bb.y) / TRACK_UNIT,
                ],
                [f64::from(bb.w) / TRACK_UNIT, f64::from(bb.h) / TRACK_UNIT, 1.0],
                "{\"psx\":{\"levels\":\"0-2\",\"sprite\":\"yaw\"}}".into(),
                Placement::SpriteYaw,
            ));
        }
        if !kids.is_empty() {
            let mut n = plain(&format!("section {si:03} billboards"), kids);
            n.local = translation(origin(s));
            track.push(n);
        }
    }
    let lods = instance_lods(t);
    let mut models = Vec::new();
    for (g, insts) in t.head.instance_groups.iter().enumerate() {
        for (k, inst) in insts.iter().enumerate() {
            for l in &lods[g][k] {
                let Some(m) = t.models.get(l.model as usize) else {
                    continue;
                };
                if m.billboards.is_empty() {
                    continue;
                }
                let s = 2f64.powi(i32::from(m.shift.unwrap_or(22)) - 12) / M;
                let mut kids = Vec::new();
                for (bi, bb) in m.billboards.iter().enumerate() {
                    let Some(w) = bb.uvw else { continue };
                    let (clut, tpage) = ((w[0] >> 16) as u16, (w[1] >> 16) as u16);
                    let uvs =
                        [w[0] as u16, w[1] as u16, w[2] as u16, (w[2] >> 16) as u16].map(|x| [x as u8, (x >> 8) as u8]);
                    let mesh = bb_mesh(&mut b, tpage, clut, uvs, bb.c);
                    let name = match l.level {
                        0 => format!("model billboard {g:02}.{k:03}.{bi:02}"),
                        lv => format!("model billboard {g:02}.{k:03}.{bi:02} level {lv}"),
                    };
                    kids.push(sprite(
                        name,
                        mesh,
                        [f64::from(bb.x) * s, f64::from(bb.y) * s, f64::from(bb.z) * s],
                        [f64::from(bb.w) * s, f64::from(bb.h) * s, 1.0],
                        "{\"psx\":{\"axis\":\"parent +y\",\"sprite\":\"yaw\"}}".into(),
                        Placement::SpriteYaw,
                    ));
                }
                if !kids.is_empty() {
                    let name = match l.level {
                        0 => format!("group {g:02} instance {k:03} billboards"),
                        lv => format!("group {g:02} instance {k:03} level {lv} billboards"),
                    };
                    let mut n = plain(&name, kids);
                    n.local = super::view::instance_matrix(inst).map(json_f64);
                    models.push(n);
                }
            }
        }
    }
    let mut glows = Vec::new();
    if let Some(fl) = flare {
        let tx = b.image("textures/flare.png", || (fl.width, fl.height, fl.rgba()));
        b.materials.push(psx_material(
            "glow (crstim.arc 0, clut 0x7F57 tpage 0x29)",
            Some(tx),
            0x29,
            true,
            Some(false),
        ));
        let mat = b.materials.len() - 1;
        let mut gmesh: BTreeMap<u32, usize> = BTreeMap::new();
        for (si, s) in t.sections.iter().enumerate() {
            let mut kids = Vec::new();
            for (gi, gw) in s.hi.glows.iter().enumerate() {
                let c = gw.c & 0xFF_FFFF;
                let mesh = *gmesh.entry(c).or_insert_with(|| {
                    b.meshes.push((format!("glow {c:06x}"), vec![(glow_prim(c, 1.0), mat)]));
                    b.meshes.len() - 1
                });
                let side = 2.0 * f64::from(gw.size) / TRACK_UNIT;
                kids.push(sprite(
                    format!("glow {si:03}.{gi:02}"),
                    mesh,
                    [
                        f64::from(gw.x) / TRACK_UNIT,
                        f64::from(gw.z) / TRACK_UNIT,
                        f64::from(gw.y) / TRACK_UNIT,
                    ],
                    [side, side, side],
                    format!(
                        "{{\"psx\":{{\"levels\":\"0-3\",\"size\":{},\"sprite\":\"screen\"}}}}",
                        gw.size
                    ),
                    Placement::SpriteScreen,
                ));
            }
            if !kids.is_empty() {
                let mut n = plain(&format!("section {si:03} glows"), kids);
                n.local = translation(origin(s));
                glows.push(n);
            }
        }
    }
    b.roots = vec![
        plain("billboards", track),
        plain("model_billboards", models),
        plain("glows", glows),
    ];
    b
}

// ---------------------------------------------------------------------------------------------------------------
// The course's scene inputs

/// A course's `.crsinfo` row (found by the stem hash) and the whole table.
pub struct CrsRow {
    pub index: usize,
    /// The table's path on the disc.
    pub path: String,
    pub table: Vec<u8>,
}

impl CrsRow {
    /// The row of course `stem` in the disc's `.crsinfo`.
    pub fn of(disc: &dyn DiscFiles, stem: &str) -> Result<CrsRow, Error> {
        let path = disc
            .paths()
            .into_iter()
            .find(|q| q.ends_with(".crsinfo"))
            .ok_or_else(|| Error(".crsinfo: not in this image".into()))?;
        let table = disc.file(&path).ok_or_else(|| Error(format!("{path}: not readable")))?;
        let r = Rd(&table);
        let n = usize::from(r.u16(6)?);
        let h = crate::rows::crs_hash(stem);
        let index = (0..n)
            .find(|&k| r.u32(8 + 24 * k + 4).ok() == Some(h))
            .ok_or_else(|| Error(format!("{stem}: not in .crsinfo")))?;
        // the earlier port kept the row number as a byte
        Ok(CrsRow {
            index: usize::from(index as u8),
            path,
            table,
        })
    }

    fn u16(&self, o: usize) -> Result<u16, Error> {
        Rd(&self.table).u16(8 + 24 * self.index + o)
    }

    pub fn flags(&self) -> Result<u16, Error> {
        self.u16(8)
    }

    /// The sky's number among the `/bgsobj` skies.
    pub fn sky(&self) -> Result<u16, Error> {
        self.u16(0xA)
    }

    /// The car light rows in palette-variant order (+0x0C, +0x14, +0x10): (BGR555 color, 4.12 factor).
    pub fn light_rows(&self) -> Result<[(u16, u16); 3], Error> {
        let row = |o: usize| Ok((self.u16(o)?, self.u16(o + 2)?));
        Ok([row(0xC)?, row(0x14)?, row(0x10)?])
    }
}

/// The sky stems in `/bgsobj` name order (the order the `.crsinfo` sky number counts in).
pub fn skies(disc: &dyn DiscFiles) -> Vec<String> {
    let mut v: Vec<String> = disc
        .paths()
        .into_iter()
        .filter_map(|p| {
            let n = p.strip_prefix("bgsobj/")?;
            n.strip_suffix(".bso.gz")
                .or_else(|| n.strip_suffix(".bso"))
                .map(str::to_string)
        })
        .collect();
    v.sort();
    v.dedup();
    v
}

fn member(disc: &dyn DiscFiles, stem: &str) -> Option<Vec<u8>> {
    disc.file(&format!("{stem}.gz"))
        .or_else(|| disc.file(stem))
        .and_then(|d| crate::gz::maybe_gunzip(d).ok())
}

/// A course's sky: its number, its name and the parsed dome with its pages.
pub struct SkyIn {
    pub index: u16,
    pub name: String,
    pub bso: Bso,
    pub vram: Vram,
    /// The two files read (`bgsobj/<name>.bso` and `.bsp`, named inflated; no SHA-256).
    pub inputs: [Input; 2],
}

/// The sky of `.crsinfo` row `row` (None: its number names no sky on the disc).
pub fn sky_of(disc: &dyn DiscFiles, row: &CrsRow) -> Result<Option<SkyIn>, Error> {
    let index = row.sky()?;
    let Some(name) = skies(disc).get(usize::from(index)).cloned() else {
        return Ok(None);
    };
    let (Some(bso), Some(bsp)) = (
        member(disc, &format!("bgsobj/{name}.bso")),
        member(disc, &format!("bgsobj/{name}.bsp")),
    ) else {
        return Ok(None);
    };
    let inputs = [
        Input {
            name: format!("bgsobj/{name}.bso"),
            sha: None,
        },
        Input {
            name: format!("bgsobj/{name}.bsp"),
            sha: None,
        },
    ];
    let bso = Bso::parse(&bso).map_err(|e| Error(format!("{name}.bso: {}", e.0)))?;
    let vram = Vram::of_trp(&bsp).map_err(|e| Error(format!("{name}.bsp: {}", e.0)))?;
    Ok(Some(SkyIn {
        index,
        name,
        bso,
        vram,
        inputs,
    }))
}

/// The loaded sky group.
pub fn sky_group(s: &SkyIn) -> Loaded {
    load(&sky(&s.bso, &s.vram, &s.name))
}

/// The loaded sprites group (`flare`: `crstim.arc` element 0, for the glows).
pub fn sprites_group(t: &Tro, vram: &Vram, flare: Option<&tim::Tim>) -> Loaded {
    load(&sprites(t, vram, flare))
}

/// The loaded parallax group: a camera-centered node and mesh per layer, a tile a primitive, each tile its own
/// image and alpha-blended material (no depth write), vertex colors neutral.
pub fn parallax_group(p: &super::parallax::Parallax) -> Loaded {
    let mut b = Built::default();
    for band in &p.bands {
        let mut prims = Vec::new();
        for t in &band.tiles {
            let tex = b.image(&t.image, || (t.width, t.height, t.rgba.clone()));
            let mut m = psx_material(&t.material, Some(tex), 0, false, Some(false));
            m.alpha = Alpha::Blend {
                mode: Blend::Alpha,
                stp: false,
            };
            b.materials.push(m);
            let pr = GPrim {
                pos: t.positions.clone(),
                col: vec![raw_rgb(0x80_8080); t.positions.len()],
                uv: t.uvs.clone(),
                idx: t.indices.clone(),
            };
            prims.push((pr, b.materials.len() - 1));
        }
        b.meshes.push((format!("parallax {}", band.name), prims));
        let (dist, shift) = super::parallax::depth_of(&band.name);
        b.roots.push(GNode {
            name: format!("parallax {}", band.name),
            mesh: Some(b.meshes.len() - 1),
            local: trs([0.0; 3], [1.0; 3]),
            extras: format!(
                "{{\"psx\":{{\"camera_centred\":true,\"parallax\":{{\"distance_radii\":{dist:?},\"layer\":\"{}\",\"max_shift_deg\":[{:?},{:?}]}}}}}}",
                band.name, shift[0], shift[1]
            ),
            placement: Placement::CameraCentred,
            children: Vec::new(),
        });
    }
    load(&b)
}
