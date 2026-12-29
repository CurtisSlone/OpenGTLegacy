//! A car's views as the drawing records hold them. The order of textures, materials, meshes and placed meshes is
//! the order legacy's glTF loader gave (gt2r-scene `gltf.rs`) and its car adapter kept (gt2-ovol
//! `shared::car_from_views`, `scene::textures`): a texture where a material first uses it, a material per (view
//! material, paint textures) where a mesh first draws with it, one mesh per view mesh, the placed meshes in node
//! order; the day view first, then the lamps-lit view as the night set over the same textures.

use std::collections::{BTreeSet, HashMap};

use ovol::models::records::car::{MeshSet, Paint, Wheel};
use ovol::models::records::draw::{
    GsState as Native, MaterialFacts, MeshFacts, NativeState, PartFacts, RangeFacts, SetFacts, StateRun,
};
use ovol::models::records::material::{Alpha, Alt, Gs, LightMask, Material, Sampler, VertexColor, Wrap};
use ovol::models::records::mesh::{Colors, DrawRange, Indices, Mesh, Positions};
use ovol::models::records::model::{Instance, LodSwitch, Placement};
use ovol::models::records::texture::{Pixels, TexRef, Texture};

use super::view::{Run, View};

/// Positions are 16-bit quantized when every one comes back within this (meters).
pub const POSITION_TOLERANCE: f32 = 0.0005;

/// A scene material (references are scene texture numbers).
#[derive(Clone, Debug)]
pub(crate) struct SMat {
    pub name: String,
    pub texture: Option<usize>,
    pub variants: Vec<usize>,
    pub smooth: bool,
    pub alpha: Alpha,
    pub alt: Option<(usize, Vec<usize>)>,
    pub base_color: [f32; 4],
    pub double_sided: bool,
    pub depth_write: Option<bool>,
    pub draw_layer: i8,
    /// Its drawing facts.
    pub facts: MaterialFacts,
    /// Its `MDLS` lighting material (0-based; CARLIGHT2).
    pub lit_material: Option<u8>,
    /// Its texture's wrap per axis.
    pub wrap: [Wrap; 2],
}

/// A scene mesh: the primitives' vertices one after the other, a part per primitive.
#[derive(Clone, Debug, Default)]
pub(crate) struct SMesh {
    pub name: String,
    pub positions: Vec<[f32; 3]>,
    pub colors: Option<Vec<[f32; 4]>>,
    pub uvs: Option<Vec<[f32; 2]>>,
    pub normals: Option<Vec<[f32; 3]>>,
    pub indices: Vec<u32>,
    /// (first index, index count, material).
    pub parts: Vec<(u32, u32, usize)>,
    /// Per part, the batches drawn.
    pub runs: Vec<Vec<Run>>,
    /// Per part, its triangles' course draw order keys (the course draw facts; empty: none).
    pub orders: Vec<Vec<u64>>,
}

/// A node as the loader walked it: its name, world matrix (column-major), parent, mesh and extras.
#[derive(Clone, Debug)]
pub(crate) struct SNode {
    pub name: String,
    pub matrix: [f64; 16],
    pub parent: Option<usize>,
    pub radius_m: Option<f32>,
    /// What its mesh is in the game's drawing.
    pub part: Option<PartFacts>,
}

/// One view as a scene.
#[derive(Default)]
pub(crate) struct Scene {
    /// Per texture: (width, height, RGBA).
    pub textures: Vec<(u32, u32, Vec<u8>)>,
    pub materials: Vec<SMat>,
    pub meshes: Vec<SMesh>,
    /// (mesh, node, extras).
    pub instances: Vec<(usize, usize, String)>,
    pub nodes: Vec<SNode>,
}

type MatKey = (usize, Vec<Option<usize>>, Vec<Option<usize>>);

struct Loader<'a> {
    v: &'a View,
    out: Scene,
    images: HashMap<usize, usize>,
    materials: HashMap<MatKey, usize>,
    meshes: HashMap<usize, Option<usize>>,
}

fn trs(t: Option<[f64; 3]>, s: Option<[f64; 3]>) -> [f64; 16] {
    let t = t.unwrap_or([0.0; 3]);
    let s = s.unwrap_or([1.0; 3]);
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

fn mat_mul(a: &[f64; 16], b: &[f64; 16]) -> [f64; 16] {
    let mut r = [0.0; 16];
    for c in 0..4 {
        for row in 0..4 {
            r[c * 4 + row] = (0..4).map(|k| a[k * 4 + row] * b[c * 4 + k]).sum();
        }
    }
    r
}

impl Loader<'_> {
    fn texture(&mut self, image: usize) -> usize {
        if let Some(&t) = self.images.get(&image) {
            return t;
        }
        let f = self.v.images.get(image).and_then(|&f| self.v.files.get(f));
        self.out
            .textures
            .push(f.map_or((0, 0, Vec::new()), |f| (f.pic.w, f.pic.h, f.pic.rgba.clone())));
        let t = self.out.textures.len() - 1;
        self.images.insert(image, t);
        t
    }

    fn base(&mut self, m: usize) -> Option<usize> {
        self.v.materials.get(m)?.texture.map(|i| self.texture(i))
    }

    fn alt(&mut self, m: usize) -> Option<usize> {
        self.v.materials.get(m)?.alt.map(|i| self.texture(i))
    }

    fn material(&mut self, mi: usize, variants: Vec<Option<usize>>, alts: Vec<Option<usize>>) -> usize {
        let key = (mi, variants.clone(), alts.clone());
        if let Some(&id) = self.materials.get(&key) {
            return id;
        }
        let vm = self.v.materials.get(mi).cloned();
        let texture = self.base(mi);
        let mut m = SMat {
            name: vm.as_ref().map(|m| m.name.clone()).unwrap_or_default(),
            texture,
            variants: Vec::new(),
            smooth: texture.is_some(),
            alpha: vm.as_ref().map_or(Alpha::Opaque, |m| m.alpha),
            alt: None,
            base_color: vm.as_ref().map_or([1.0; 4], |m| m.base_color),
            double_sided: vm.as_ref().is_some_and(|m| m.double_sided),
            depth_write: vm.as_ref().and_then(|m| m.depth_write),
            draw_layer: vm.as_ref().map_or(0, |m| m.draw_layer),
            facts: MaterialFacts {
                when: vm.as_ref().and_then(|m| m.when),
                texels: vm.as_ref().and_then(|m| m.texels),
            },
            lit_material: vm.as_ref().and_then(|m| m.lit_material()),
            wrap: vm.as_ref().map_or([Wrap::Clamp; 2], |m| m.wrap),
        };
        m.variants = variants.iter().filter_map(|v| v.or(texture)).collect();
        if m.variants.len() != variants.len() {
            m.variants.clear();
        }
        if let Some(t) = self.alt(mi) {
            let mut v: Vec<usize> = alts.iter().filter_map(|a| a.or(Some(t))).collect();
            if v.len() != alts.len() {
                v.clear();
            }
            m.alt = Some((t, v));
        }
        self.out.materials.push(m);
        let id = self.out.materials.len() - 1;
        self.materials.insert(key, id);
        id
    }

    fn mesh(&mut self, gi: usize) -> Option<usize> {
        if let Some(&m) = self.meshes.get(&gi) {
            return m;
        }
        let g = self.v.meshes.get(gi)?;
        let mut d = SMesh {
            name: g.name.clone(),
            ..SMesh::default()
        };
        let (mut cols, mut uvs, mut nors) = (Vec::new(), Vec::new(), Vec::new());
        let (mut any_c, mut any_n) = (false, false);
        let nvar = self.v.variants.len();
        for p in &g.prims {
            let nv = p.pos.len();
            let base = d.positions.len() as u32;
            d.positions.extend(&p.pos);
            if p.col.len() == nv {
                any_c = true;
                cols.extend(&p.col);
            } else {
                cols.extend(std::iter::repeat_n([1.0; 4], nv));
            }
            uvs.extend(&p.uv);
            if p.nrm.len() == nv {
                any_n = true;
                nors.extend(&p.nrm);
            } else {
                nors.extend(std::iter::repeat_n([0.0, 1.0, 0.0], nv));
            }
            let (mut vt, mut va) = (Vec::new(), Vec::new());
            if !p.variants.is_empty() {
                vt = vec![None; nvar];
                va = vec![None; nvar];
                // one mapping per material, in material order
                let mats: BTreeSet<usize> = p.variants.iter().map(|x| x.1).collect();
                for mi in mats {
                    let tex = self.base(mi);
                    let alt = self.alt(mi);
                    for &(v, _) in p.variants.iter().filter(|x| x.1 == mi) {
                        if v < nvar {
                            vt[v] = tex;
                            va[v] = alt;
                        }
                    }
                }
            }
            if va.iter().all(Option::is_none) {
                va.clear();
            }
            let mat = self.material(p.material, vt, va);
            d.parts.push((d.indices.len() as u32, p.idx.len() as u32, mat));
            d.runs.push(p.runs.clone());
            d.orders.push(p.order.clone());
            d.indices.extend(p.idx.iter().map(|i| i + base));
        }
        let id = if d.parts.is_empty() {
            None
        } else {
            d.colors = any_c.then_some(cols);
            d.uvs = Some(uvs);
            d.normals = any_n.then_some(nors);
            self.out.meshes.push(d);
            Some(self.out.meshes.len() - 1)
        };
        self.meshes.insert(gi, id);
        id
    }

    fn node(&mut self, ni: usize, parent: &[f64; 16], parent_node: Option<usize>, depth: usize) {
        let Some(n) = self.v.nodes.get(ni) else { return };
        if depth > 64 {
            return;
        }
        let m = mat_mul(parent, &trs(n.translation, n.scale));
        let me = self.out.nodes.len();
        if let Some(gi) = n.mesh
            && let Some(id) = self.mesh(gi)
        {
            self.out.instances.push((id, me, n.extras.clone()));
        }
        self.out.nodes.push(SNode {
            name: n.name.clone(),
            matrix: m,
            parent: parent_node,
            radius_m: n.radius_m,
            part: n.part.clone(),
        });
        for &c in &n.children {
            self.node(c, &m, Some(me), depth + 1);
        }
    }
}

const IDENTITY: [f64; 16] = [
    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
];

pub(crate) fn load(v: &View) -> Scene {
    let mut l = Loader {
        v,
        out: Scene::default(),
        images: HashMap::new(),
        materials: HashMap::new(),
        meshes: HashMap::new(),
    };
    l.node(v.root, &IDENTITY, None, 0);
    l.out
}

/// Where a scene texture went: the output texture and its first palette.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TexMap {
    texture: u32,
    palette: u16,
}

/// Folds `views` same-size images (`px(view, x, y)`) into one index image and a palette per view: texels with the
/// same color in every view share an index, in first-appearance order (row-major). None past 256 indices.
pub fn fold(width: u32, height: u32, views: usize, px: impl Fn(usize, u32, u32) -> [u8; 4]) -> Option<Pixels> {
    let mut map: HashMap<Vec<[u8; 4]>, u8> = HashMap::new();
    let mut tuples: Vec<Vec<[u8; 4]>> = Vec::new();
    let mut idx = Vec::with_capacity((width * height) as usize);
    let mut t = Vec::with_capacity(views);
    for y in 0..height {
        for x in 0..width {
            t.clear();
            t.extend((0..views).map(|v| px(v, x, y)));
            let i = match map.get(&t) {
                Some(&i) => i,
                None => {
                    if tuples.len() == 256 {
                        return None;
                    }
                    let i = tuples.len() as u8;
                    map.insert(t.clone(), i);
                    tuples.push(t.clone());
                    i
                }
            };
            idx.push(i);
        }
    }
    let bits: u8 = if tuples.len() <= 16 { 4 } else { 8 };
    let stride = (width as usize * usize::from(bits)).div_ceil(8);
    let mut indices = vec![0u8; stride * height as usize];
    for y in 0..height as usize {
        for x in 0..width as usize {
            let i = idx[y * width as usize + x];
            if bits == 8 {
                indices[y * stride + x] = i;
            } else {
                indices[y * stride + x / 2] |= i << ((x & 1) * 4);
            }
        }
    }
    let n = tuples.len().max(1);
    let palettes = (0..views)
        .map(|v| {
            (0..n)
                .map(|i| tuples.get(i).and_then(|t| t.get(v)).copied().unwrap_or([0; 4]))
                .collect()
        })
        .collect();
    Some(Pixels::Palette {
        bits,
        indices,
        palettes,
    })
}

fn px(rgba: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    let o = ((y * w + x) * 4) as usize;
    rgba.get(o..o + 4).map_or([0; 4], |p| [p[0], p[1], p[2], p[3]])
}

/// One texture on its own: a palette when it has at most 256 colors, else BC4 when it is one channel (gray,
/// opaque), else BC7 ([`super::bc`]).
fn single(name: &str, w: u32, h: u32, rgba: &[u8]) -> Texture {
    let pixels = match fold(w, h, 1, |_, x, y| px(rgba, w, x, y)) {
        Some(p) => p,
        None => {
            let gray = rgba
                .chunks_exact(4)
                .all(|p| p[0] == p[1] && p[1] == p[2] && p[3] == 255);
            super::bc::pixels(w, h, rgba, gray)
        }
    };
    Texture {
        name: name.into(),
        width: w,
        height: h,
        mips: true,
        pixels,
    }
}

/// The groups of textures a material uses as one bitmap under several palettes (its texture and its paint
/// variants; its alt texture and the alt's variants); a texture in several groups stays in the first.
fn variant_groups(mats: &[SMat]) -> Vec<Vec<usize>> {
    let mut out = Vec::new();
    for m in mats {
        if let Some(t) = m.texture
            && !m.variants.is_empty()
        {
            out.push(std::iter::once(t).chain(m.variants.iter().copied()).collect::<Vec<_>>());
        }
        if let Some((t, v)) = &m.alt
            && !v.is_empty()
        {
            out.push(std::iter::once(*t).chain(v.iter().copied()).collect());
        }
    }
    let mut seen = BTreeSet::new();
    out.into_iter()
        .map(|g: Vec<usize>| g.into_iter().filter(|t| seen.insert(*t)).collect::<Vec<_>>())
        .filter(|g| g.len() > 1)
        .collect()
}

/// Textures out, with each scene texture's place: the variant groups folded where they fit one palette image,
/// the rest one by one.
pub(crate) fn textures(tex: &[(u32, u32, Vec<u8>)], mats: &[SMat]) -> (Vec<Texture>, Vec<TexMap>) {
    let n = tex.len();
    let mut map: Vec<Option<TexMap>> = vec![None; n];
    let mut out: Vec<Texture> = Vec::new();
    for g in variant_groups(mats) {
        let g: Vec<usize> = g.into_iter().filter(|&t| map[t].is_none()).collect();
        if g.len() < 2 || g.iter().any(|&t| (tex[t].0, tex[t].1) != (tex[g[0]].0, tex[g[0]].1)) {
            continue;
        }
        let (w, h) = (tex[g[0]].0, tex[g[0]].1);
        if let Some(pixels) = fold(w, h, g.len(), |v, x, y| px(&tex[g[v]].2, w, x, y)) {
            let ti = out.len() as u32;
            out.push(Texture {
                name: format!("fold of {}", g.len()),
                width: w,
                height: h,
                mips: true,
                pixels,
            });
            for (k, &t) in g.iter().enumerate() {
                map[t] = Some(TexMap {
                    texture: ti,
                    palette: k as u16,
                });
            }
        }
    }
    for t in 0..n {
        if map[t].is_some() {
            continue;
        }
        let (w, h, rgba) = &tex[t];
        map[t] = Some(TexMap {
            texture: out.len() as u32,
            palette: 0,
        });
        out.push(single(&format!("texture {t}"), *w, *h, rgba));
    }
    (
        out,
        map.into_iter()
            .map(|m| m.unwrap_or(TexMap { texture: 0, palette: 0 }))
            .collect(),
    )
}

fn tref(map: &[TexMap], t: usize) -> TexRef {
    let m = map[t];
    TexRef {
        texture: m.texture,
        palette: m.palette,
    }
}

/// A scene material as the records hold it; `car`: a car's (its light mask set, every texel lit).
pub(crate) fn material(m: &SMat, map: &[TexMap], car: bool) -> Material {
    Material {
        name: m.name.clone(),
        base_color: m.base_color,
        texture: m.texture.map(|t| tref(map, t)),
        variants: m.variants.iter().map(|&t| tref(map, t)).collect(),
        paint_slot: (!m.variants.is_empty()).then_some(0),
        gloss: None,
        metal: None,
        clear_coat: None,
        sampler: if m.smooth { Sampler::Smooth } else { Sampler::Nearest },
        wrap: m.wrap,
        alpha: m.alpha,
        vertex_color: VertexColor::Modulate,
        double_sided: m.double_sided,
        depth_write: m.depth_write,
        reflection: None,
        emissive: None,
        alt: m.alt.as_ref().map(|(t, v)| Alt {
            when_flag: super::view::BRAKE_FLAG,
            texture: Some(tref(map, *t)),
            variants: v.iter().map(|&x| tref(map, x)).collect(),
        }),
        light: car.then(LightMask::default),
        draw_layer: m.draw_layer,
        layer_kind: None,
        ps1_sort: None,
        course: None,
        // the lighting material in the car's `paint_lighting` table (CARLIGHT2; GT4's other GS states stay in the
        // name)
        gs: m.lit_material.map(|k| Gs {
            mode: None,
            depth_masked: false,
            color_only: false,
            glint: false,
            material: Some(k),
            env_rows: None,
        }),
        self_lit: false,
        when_braking: None,
    }
}

/// 16-bit quantized when every position comes back within [`POSITION_TOLERANCE`], else floats.
fn positions(p: Vec<[f32; 3]>) -> Positions {
    if p.is_empty() {
        return Positions::F32(p);
    }
    let mut mn = [f32::MAX; 3];
    let mut mx = [f32::MIN; 3];
    for v in &p {
        for k in 0..3 {
            mn[k] = mn[k].min(v[k]);
            mx[k] = mx[k].max(v[k]);
        }
    }
    if mn.iter().chain(mx.iter()).any(|x| !x.is_finite()) {
        return Positions::F32(p);
    }
    let scale: [f32; 3] = std::array::from_fn(|k| if mx[k] > mn[k] { (mx[k] - mn[k]) / 65535.0 } else { 1.0 });
    let data: Vec<[u16; 3]> = p
        .iter()
        .map(|v| std::array::from_fn(|k| ((v[k] - mn[k]) / scale[k]).round().clamp(0.0, 65535.0) as u16))
        .collect();
    let ok = p
        .iter()
        .zip(&data)
        .all(|(v, q)| (0..3).all(|k| (mn[k] + scale[k] * f32::from(q[k]) - v[k]).abs() <= POSITION_TOLERANCE));
    if ok {
        Positions::Q16 {
            offset: mn,
            scale,
            data,
        }
    } else {
        Positions::F32(p)
    }
}

/// 8-bit when every channel is a multiple of 1/255, else floats.
fn colors(c: Vec<[f32; 4]>) -> Colors {
    let q: Vec<[u8; 4]> = c
        .iter()
        .map(|v| std::array::from_fn(|k| (v[k] * 255.0).round().clamp(0.0, 255.0) as u8))
        .collect();
    if c.iter()
        .zip(&q)
        .all(|(v, q)| (0..4).all(|k| f32::from(q[k]) / 255.0 == v[k]))
    {
        Colors::U8(q)
    } else {
        Colors::F32(c)
    }
}

/// 16-bit when every index fits.
fn indices(i: Vec<u32>) -> Indices {
    if i.iter().all(|&x| x <= u32::from(u16::MAX)) {
        Indices::U16(i.iter().map(|&x| x as u16).collect())
    } else {
        Indices::U32(i)
    }
}

pub(crate) fn mesh(m: &SMesh) -> Mesh {
    Mesh {
        name: m.name.clone(),
        positions: positions(m.positions.clone()),
        normals: m.normals.clone(),
        uvs: m.uvs.clone(),
        colors: m.colors.clone().map(colors),
        extra: Vec::new(),
        indices: indices(m.indices.clone()),
        ranges: m
            .parts
            .iter()
            .map(|&(first, count, mat)| DrawRange {
                first,
                count,
                material: mat as u32,
                band: 0,
            })
            .collect(),
    }
}

fn lod_of(name: &str) -> Option<u8> {
    name.strip_prefix("lod")
        .and_then(|r| r.chars().next())
        .and_then(|c| c.to_digit(10))
        .map(|d| d as u8)
}

/// The assembled drawing: LOD switches, the body set, the paints, the wheels, the night set and the textures; and
/// the sets' drawing facts (their `extra` sets empty: [`assemble_extra`] fills them).
pub struct Assembled {
    pub lods: Vec<LodSwitch>,
    pub body: MeshSet,
    pub paints: Vec<Paint>,
    pub wheels: Vec<Wheel>,
    pub night: Option<MeshSet>,
    pub textures: Vec<Texture>,
    pub body_facts: SetFacts,
    pub night_facts: Option<SetFacts>,
}

/// The native states of a car, each once, in the order first met.
#[derive(Default)]
pub struct StateTable {
    pub states: Vec<NativeState>,
    index: HashMap<Native, u32>,
}

impl StateTable {
    fn of(&mut self, g: Native) -> u32 {
        if let Some(&k) = self.index.get(&g) {
            return k;
        }
        let k = self.states.len() as u32;
        self.states.push(NativeState::Gs(g));
        self.index.insert(g, k);
        k
    }
}

/// A scene's part and mesh facts (materials given), states through `table`.
fn scene_facts(s: &Scene, materials: Vec<MaterialFacts>, table: &mut StateTable) -> SetFacts {
    SetFacts {
        cases: Vec::new(),
        materials,
        parts: s
            .instances
            .iter()
            .map(|(_, ni, _)| {
                s.nodes[*ni].part.clone().unwrap_or(PartFacts {
                    role: ovol::models::records::draw::PartRole::Other(0),
                    source: None,
                    cases: Vec::new(),
                })
            })
            .collect(),
        meshes: s
            .meshes
            .iter()
            .map(|m| MeshFacts {
                ranges: m
                    .runs
                    .iter()
                    .map(|rs| RangeFacts {
                        runs: rs
                            .iter()
                            .map(|r| StateRun {
                                triangles: r.tris,
                                state: table.of(r.state),
                                model: r.at.model,
                                draw: r.at.draw,
                                batch: r.at.batch,
                                texels: r.part,
                            })
                            .collect(),
                    })
                    .collect(),
                face_keys: None,
            })
            .collect(),
        ..SetFacts::default()
    }
}

/// The left-out passes of the day view (and the night view) as `extra` sets on the assembled sets' facts, their
/// textures after `first_texture` shared ones (returned, to append to the car's texture set).
pub fn assemble_extra(
    day: &View,
    night: Option<&View>,
    first_texture: usize,
    body: &mut SetFacts,
    night_facts: Option<&mut SetFacts>,
    table: &mut StateTable,
) -> Vec<Texture> {
    let mut scenes = vec![load(day)];
    if let Some(n) = night {
        scenes.push(load(n));
    }
    let mut tex = Vec::new();
    let mut mats: Vec<SMat> = Vec::new();
    let mut spans = Vec::new();
    for s in &scenes {
        let (t0, m0) = (tex.len(), mats.len());
        tex.extend(s.textures.iter().cloned());
        for m in &s.materials {
            let mut m = m.clone();
            m.texture = m.texture.map(|t| t + t0);
            m.variants = m.variants.iter().map(|t| t + t0).collect();
            m.alt = m.alt.map(|(t, v)| (t + t0, v.iter().map(|x| x + t0).collect()));
            mats.push(m);
        }
        spans.push(m0);
    }
    let (mut textures, map) = textures(&tex, &mats);
    for t in &mut textures {
        t.name = format!("left out {}", t.name);
    }
    let shift = |r: &mut TexRef| r.texture += first_texture as u32;
    let all: Vec<Material> = mats
        .iter()
        .map(|m| {
            let mut x = material(m, &map, true);
            if let Some(t) = x.texture.as_mut() {
                shift(t);
            }
            x.variants.iter_mut().for_each(shift);
            if let Some(a) = x.alt.as_mut() {
                if let Some(t) = a.texture.as_mut() {
                    shift(t);
                }
                a.variants.iter_mut().for_each(shift);
            }
            x
        })
        .collect();
    let mut sets = vec![Some(body)];
    sets.push(night_facts);
    for (k, s) in scenes.iter().enumerate() {
        let Some(f) = sets.get_mut(k).and_then(|x| x.as_deref_mut()) else {
            continue;
        };
        let m0 = spans[k];
        let mend = spans.get(k + 1).copied().unwrap_or(all.len());
        let facts = scene_facts(s, mats[m0..mend].iter().map(|m| m.facts.clone()).collect(), table);
        f.extra = mesh_set(s, &all[m0..mend]);
        f.extra_materials = facts.materials;
        f.extra_parts = facts.parts;
        f.extra_meshes = facts.meshes;
    }
    textures
}

/// A scene as a mesh set with the given materials.
fn mesh_set(s: &Scene, materials: &[Material]) -> MeshSet {
    MeshSet {
        meshes: s.meshes.iter().map(mesh).collect(),
        materials: materials.to_vec(),
        parts: s
            .instances
            .iter()
            .map(|(mi, ni, extras)| {
                let n = &s.nodes[*ni];
                let m = &n.matrix;
                Instance {
                    name: n.name.clone(),
                    mesh: *mi as u32,
                    origin: [m[12], m[13], m[14]],
                    linear: [
                        [m[0] as f32, m[1] as f32, m[2] as f32],
                        [m[4] as f32, m[5] as f32, m[6] as f32],
                        [m[8] as f32, m[9] as f32, m[10] as f32],
                    ],
                    variant: 0,
                    tint: [1.0; 4],
                    flags: 0,
                    layer: 0,
                    placement: Placement::World,
                    lod: lod_of(&n.name),
                    extras: extras.clone(),
                }
            })
            .collect(),
    }
}

/// The day view and the optional lamps-lit view as one drawing.
pub fn assemble(day: &View, night: Option<&View>, table: &mut StateTable) -> Assembled {
    let mut scenes = vec![load(day)];
    if let Some(n) = night {
        scenes.push(load(n));
    }
    // the scenes combined: textures, materials and meshes one after the other
    let mut tex = Vec::new();
    let mut mats: Vec<SMat> = Vec::new();
    let mut spans = Vec::new();
    for s in &scenes {
        let (t0, m0) = (tex.len(), mats.len());
        tex.extend(s.textures.iter().cloned());
        for m in &s.materials {
            let mut m = m.clone();
            m.texture = m.texture.map(|t| t + t0);
            m.variants = m.variants.iter().map(|t| t + t0).collect();
            m.alt = m.alt.map(|(t, v)| (t + t0, v.iter().map(|x| x + t0).collect()));
            mats.push(m);
        }
        spans.push(m0);
    }
    let (textures, map) = textures(&tex, &mats);
    let all: Vec<Material> = mats.iter().map(|m| material(m, &map, true)).collect();
    let span = |k: usize| (spans[k], spans.get(k + 1).copied().unwrap_or(all.len()));
    let set = |k: usize| -> MeshSet {
        let (m0, mend) = span(k);
        mesh_set(&scenes[k], &all[m0..mend])
    };
    let body = set(0);
    let night_set = (scenes.len() > 1).then(|| set(1));
    let mut facts = |k: usize| {
        let (m0, mend) = span(k);
        scene_facts(
            &scenes[k],
            mats[m0..mend].iter().map(|m| m.facts.clone()).collect(),
            table,
        )
    };
    let body_facts = facts(0);
    let night_facts = (scenes.len() > 1).then(|| facts(1));
    let d = &scenes[0];
    let lods = (0..8)
        .take_while(|k| d.nodes.iter().any(|n| n.name == format!("lod{k}")))
        .map(|_| LodSwitch {
            distance_m: None,
            rule: 1,
            raw: 0,
        })
        .collect();
    let mut wheels = Vec::new();
    // A wheel's parts: the instances whose node walks up to the wheel's node (rim, tire and the brake parts, all
    // its instances).
    for (wi, n) in d.nodes.iter().enumerate().filter(|(_, n)| n.name.starts_with("wheel_")) {
        let place: u8 = n.name[6..].split('_').next().and_then(|s| s.parse().ok()).unwrap_or(0);
        let under = |mut k: usize| loop {
            if k == wi {
                return true;
            }
            match d.nodes[k].parent {
                Some(p) => k = p,
                None => return false,
            }
        };
        let parts: Vec<u32> = d
            .instances
            .iter()
            .enumerate()
            .filter(|(_, x)| under(x.1))
            .map(|(i, _)| i as u32)
            .collect();
        let m = &n.matrix;
        wheels.push(Wheel {
            place,
            centre: [m[12] as f32, m[13] as f32, m[14] as f32],
            radius_m: n.radius_m,
            parts,
        });
    }
    let paints = day
        .variants
        .iter()
        .enumerate()
        .map(|(p, v)| Paint {
            name: v.clone(),
            code: String::new(),
            variant: p as u32 + 1,
        })
        .collect();
    Assembled {
        lods,
        body,
        paints,
        wheels,
        night: night_set,
        textures,
        body_facts,
        night_facts,
    }
}
