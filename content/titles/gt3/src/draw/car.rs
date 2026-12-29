//! A GT3 car's drawing records from its disc files: the day model (`cars/day/<model>`) as the body, the eve model
//! (`cars/eve/<model>`, what GT3 loads on dusk and night courses) as the night set, their textures as one
//! [`TexSet`], the paints, the wheels (placed from the car database: [`Axle`]) and the lamps.
//!
//! The views ([`view`]) are read: per placed mesh its primitives in order,
//! materials made once per (material, paint textures, brake textures), textures once per view texture; then each
//! texture with its paint variants folded into one index image with a palette per paint where they share a bitmap,
//! else a palette of its own (GT3's car textures are indexed: at most 256 colors).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use ovol::format::Error;
use ovol::models::records::car::{CarLight, MeshSet, Paint, PaintLighting, Visual, Wheel};
use ovol::models::records::material::{Alpha, Alt, Blend, LightMask, Material, Sampler, VertexColor, Wrap};
use ovol::models::records::mesh::{Colors, DrawRange, Indices, Mesh, Positions};
use ovol::models::records::model::{Instance, LodSwitch, Placement};
use ovol::models::records::texture::{Pixels, TexRef, TexSet, Texture};

use super::files::CarFile;
use super::tags::gt3_tags;
use super::view::{self, AlphaMode, Axle, Hull, View};

/// A car's drawing records.
#[derive(Clone, Debug, PartialEq)]
pub struct CarDrawing {
    pub visual: Visual,
    pub textures: TexSet,
    /// The lighting materials per mesh set and paint (the body color of a paint).
    pub paint_lighting: Option<PaintLighting>,
}

/// Positions are 16-bit quantized when every one comes back within this (meters): half a millimeter.
pub const POSITION_TOLERANCE: f32 = 0.0005;

/// A loaded material.
#[derive(Clone, Debug)]
struct SMat {
    name: String,
    texture: Option<usize>,
    variants: Vec<usize>,
    smooth: bool,
    alpha: Alpha,
    depth_write: Option<bool>,
    alt: Option<(usize, Vec<usize>)>,
    wrap: [Wrap; 2],
    culled: bool,
}

/// A loaded mesh: its primitives' streams joined, a part per primitive (first index, count, material).
#[derive(Clone, Debug, Default)]
struct SMesh {
    name: String,
    positions: Vec<[f32; 3]>,
    colors: Option<Vec<[f32; 4]>>,
    uvs: Option<Vec<[f32; 2]>>,
    normals: Option<Vec<[f32; 3]>>,
    indices: Vec<u32>,
    parts: Vec<(u32, u32, usize)>,
}

/// A placed mesh.
#[derive(Clone, Debug)]
struct SInst {
    mesh: usize,
    name: String,
    extras: String,
    origin: [f64; 3],
    linear: [[f32; 3]; 3],
    /// The view node it came from.
    node: usize,
}

/// One loaded view.
#[derive(Default)]
struct Scene {
    /// Per texture: (view, picture).
    textures: Vec<(usize, usize)>,
    materials: Vec<SMat>,
    meshes: Vec<SMesh>,
    instances: Vec<SInst>,
}

type MatKey = (usize, Vec<Option<usize>>, Vec<Option<usize>>);

struct Loader<'a> {
    v: &'a View,
    vi: usize,
    out: Scene,
    images: HashMap<usize, usize>,
    materials: HashMap<MatKey, usize>,
}

impl Loader<'_> {
    fn texture(&mut self, t: usize) -> usize {
        if let Some(&s) = self.images.get(&t) {
            return s;
        }
        let p = self.v.textures.get(t).copied().unwrap_or(0);
        self.out.textures.push((self.vi, p));
        let s = self.out.textures.len() - 1;
        self.images.insert(t, s);
        s
    }

    fn material(&mut self, mi: usize, vt: Vec<Option<usize>>, va: Vec<Option<usize>>) -> usize {
        let key = (mi, vt, va);
        if let Some(&id) = self.materials.get(&key) {
            return id;
        }
        let (_, vt, va) = &key;
        let Some(m) = self.v.materials.get(mi).cloned() else {
            return 0;
        };
        let texture = m.texture.map(|t| self.texture(t));
        let mut alpha = match m.alpha {
            AlphaMode::Mask(c) => Alpha::Clip { cutoff: c },
            AlphaMode::Blend => Alpha::Blend {
                mode: Blend::Alpha,
                stp: false,
            },
            AlphaMode::Opaque => Alpha::Opaque,
        };
        if m.add {
            alpha = Alpha::Blend {
                mode: Blend::Add,
                stp: false,
            };
        }
        let mut variants: Vec<usize> = vt.iter().filter_map(|v| v.or(texture)).collect();
        if variants.len() != vt.len() {
            variants.clear();
        }
        let alt = m.alt.map(|a| {
            let t = self.texture(a);
            (t, va.iter().map(|x| x.unwrap_or(t)).collect())
        });
        self.out.materials.push(SMat {
            name: m.name,
            texture,
            variants,
            smooth: texture.is_some(),
            alpha,
            depth_write: m.depth_write,
            alt,
            wrap: m.wrap,
            culled: m.culled,
        });
        let id = self.out.materials.len() - 1;
        self.materials.insert(key, id);
        id
    }

    fn mesh(&mut self, gi: usize) -> Option<usize> {
        let me = self.v.meshes.get(gi)?;
        let mut d = SMesh {
            name: me.name.clone(),
            ..SMesh::default()
        };
        let (mut cols, mut uvs, mut nors) = (Vec::new(), Vec::new(), Vec::new());
        let (mut any_c, mut any_uv, mut any_n) = (false, false, false);
        let nvar = self.v.variants.len();
        for p in &me.prims {
            let nv = p.pos.len();
            let base = d.positions.len() as u32;
            d.positions.extend(&p.pos);
            if p.col.len() == nv {
                any_c = true;
                cols.extend(&p.col);
            } else {
                cols.extend(std::iter::repeat_n([1.0; 4], nv));
            }
            if p.uv.len() == nv {
                any_uv = true;
                uvs.extend(&p.uv);
            } else {
                uvs.extend(std::iter::repeat_n([0.0; 2], nv));
            }
            if p.nrm.len() == nv {
                any_n = true;
                nors.extend(&p.nrm);
            } else {
                nors.extend(std::iter::repeat_n([0.0, 1.0, 0.0], nv));
            }
            // the paints: the texture of the material each maps to, by material
            let (mut vt, mut va) = (Vec::new(), Vec::new());
            if !p.variants.is_empty() {
                vt = vec![None; nvar];
                va = vec![None; nvar];
                let mut by: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
                for &(c, k) in &p.variants {
                    by.entry(k).or_default().push(c);
                }
                for (k, cs) in by {
                    let m = self.v.materials.get(k).cloned();
                    let tex = m.as_ref().and_then(|m| m.texture).map(|t| self.texture(t));
                    let alt = m.as_ref().and_then(|m| m.alt).map(|t| self.texture(t));
                    for c in cs.into_iter().filter(|&c| c < nvar) {
                        vt[c] = tex;
                        va[c] = alt;
                    }
                }
            }
            if va.iter().all(Option::is_none) {
                va.clear();
            }
            let mat = self.material(p.material.unwrap_or(0), vt, va);
            d.parts.push((d.indices.len() as u32, p.idx.len() as u32, mat));
            d.indices.extend(p.idx.iter().map(|i| i + base));
        }
        if d.parts.is_empty() {
            return None;
        }
        d.colors = any_c.then_some(cols);
        d.uvs = any_uv.then_some(uvs);
        d.normals = any_n.then_some(nors);
        self.out.meshes.push(d);
        Some(self.out.meshes.len() - 1)
    }
}

/// A node's matrix from its translation (no rotation, unit scale).
fn trs(t: [f64; 3]) -> [f64; 16] {
    let rm = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let s = [1.0f64; 3];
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

/// A placed mesh's world matrix: the root, (the wheels' group, the wheel), the node.
fn world(at: Option<[f32; 3]>) -> [f64; 16] {
    let id = trs([0.0; 3]);
    let root = mat_mul(&id, &id);
    match at {
        None => mat_mul(&root, &id),
        Some(t) => {
            let w = mat_mul(&root, &id);
            let w = mat_mul(&w, &trs(t.map(f64::from)));
            mat_mul(&w, &id)
        }
    }
}

/// Loads view `v` (number `vi`).
fn load(v: &View, vi: usize) -> Scene {
    let mut l = Loader {
        v,
        vi,
        out: Scene::default(),
        images: HashMap::new(),
        materials: HashMap::new(),
    };
    let mut meshes: HashMap<usize, Option<usize>> = HashMap::new();
    for (k, n) in v.nodes.iter().enumerate() {
        let id = match meshes.get(&n.mesh) {
            Some(&id) => id,
            None => {
                let id = l.mesh(n.mesh);
                meshes.insert(n.mesh, id);
                id
            }
        };
        if let Some(mesh) = id {
            let m = world(n.at);
            l.out.instances.push(SInst {
                mesh,
                name: n.name.clone(),
                extras: n.extras.clone(),
                origin: [m[12], m[13], m[14]],
                linear: [
                    [m[0] as f32, m[1] as f32, m[2] as f32],
                    [m[4] as f32, m[5] as f32, m[6] as f32],
                    [m[8] as f32, m[9] as f32, m[10] as f32],
                ],
                node: k,
            });
        }
    }
    l.out
}

/// One image with its paint variants (or the brake textures) as one bitmap under several palettes: texels with the
/// same color in every view share an index, in first-appearance order. None past 256 indices.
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
        .map(|v| (0..n).map(|i| tuples.get(i).map_or([0; 4], |t| t[v])).collect())
        .collect();
    Some(Pixels::Palette {
        bits,
        indices,
        palettes,
    })
}

/// The views as one: each view's textures, materials and meshes after the previous view's.
struct Combined<'a> {
    views: &'a [View],
    scenes: Vec<Scene>,
    /// Per view: its first texture and material in the combined numbering.
    t0: Vec<usize>,
    m0: Vec<usize>,
}

impl Combined<'_> {
    fn rgba(&self, t: usize) -> Option<(u32, u32, &[u8])> {
        let mut k = t;
        for (s, v) in self.scenes.iter().zip(self.views) {
            if k < s.textures.len() {
                let p = v.pictures.get(s.textures[k].1)?;
                return Some((p.w, p.h, &p.rgba));
            }
            k -= s.textures.len();
        }
        None
    }

    fn materials(&self) -> Vec<SMat> {
        let mut out = Vec::new();
        for (v, s) in self.scenes.iter().enumerate() {
            let o = self.t0[v];
            out.extend(s.materials.iter().map(|m| {
                let mut m = m.clone();
                m.texture = m.texture.map(|x| x + o);
                m.variants = m.variants.iter().map(|x| x + o).collect();
                m.alt = m.alt.map(|(x, w)| (x + o, w.iter().map(|y| y + o).collect()));
                m
            }));
        }
        out
    }
}

/// The groups of textures a material uses as one bitmap under several palettes (its texture and its paint
/// variants; its brake texture and the brake's variants); a texture in several groups stays in the first.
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
        .map(|g| g.into_iter().filter(|t| seen.insert(*t)).collect::<Vec<_>>())
        .filter(|g| g.len() > 1)
        .collect()
}

/// The texture set and where each loaded texture went (texture, palette).
/// The textures and, per loaded texture, its (texture, palette).
type Placed = (Vec<Texture>, Vec<(u32, u16)>);

fn textures(c: &Combined, mats: &[SMat], n: usize) -> Result<Placed, Error> {
    let mut map: Vec<Option<(u32, u16)>> = vec![None; n];
    let mut out: Vec<Texture> = Vec::new();
    let dims = |t: usize| c.rgba(t).map(|(w, h, _)| (w, h));
    for g in variant_groups(mats) {
        let g: Vec<usize> = g
            .into_iter()
            .filter(|&t| map.get(t).is_some_and(Option::is_none))
            .collect();
        if g.len() < 2 || g.iter().any(|&t| dims(t) != dims(g[0])) {
            continue;
        }
        let Some((w, h)) = dims(g[0]) else { continue };
        let views: Vec<&[u8]> = g.iter().filter_map(|&t| c.rgba(t).map(|x| x.2)).collect();
        let px = |v: usize, x: u32, y: u32| -> [u8; 4] {
            let o = ((y * w + x) * 4) as usize;
            views
                .get(v)
                .and_then(|r| r.get(o..o + 4))
                .map_or([0; 4], |b| [b[0], b[1], b[2], b[3]])
        };
        if let Some(pixels) = fold(w, h, g.len(), px) {
            let ti = out.len() as u32;
            out.push(Texture {
                name: format!("fold of {}", g.len()),
                width: w,
                height: h,
                mips: true,
                pixels,
            });
            for (k, &t) in g.iter().enumerate() {
                map[t] = Some((ti, k as u16));
            }
        }
    }
    for (t, slot) in map.iter_mut().enumerate() {
        if slot.is_some() {
            continue;
        }
        let (w, h, rgba) = c.rgba(t).ok_or_else(|| Error(format!("texture {t}: no picture")))?;
        let px = |_: usize, x: u32, y: u32| -> [u8; 4] {
            let o = ((y * w + x) * 4) as usize;
            rgba.get(o..o + 4).map_or([0; 4], |b| [b[0], b[1], b[2], b[3]])
        };
        // (no GT3 car texture has more than 256 colors)
        let pixels = fold(w, h, 1, px).ok_or_else(|| Error(format!("texture {t}: more than 256 colors")))?;
        *slot = Some((out.len() as u32, 0));
        out.push(Texture {
            name: format!("texture {t}"),
            width: w,
            height: h,
            mips: true,
            pixels,
        });
    }
    Ok((out, map.into_iter().map(|m| m.unwrap_or((0, 0))).collect()))
}

fn material(m: &SMat, map: &[(u32, u16)]) -> Material {
    let t = |x: usize| {
        let (texture, palette) = map.get(x).copied().unwrap_or((0, 0));
        TexRef { texture, palette }
    };
    let (name, gs, self_lit, when_braking) = match gt3_tags(&m.name) {
        Some(g) => (g.base, g.gs, g.self_lit, g.when_braking),
        None => (m.name.clone(), None, false, None),
    };
    Material {
        name,
        base_color: [1.0; 4],
        texture: m.texture.map(t),
        variants: m.variants.iter().map(|&v| t(v)).collect(),
        paint_slot: (!m.variants.is_empty()).then_some(0),
        gloss: None,
        metal: None,
        clear_coat: None,
        sampler: if m.smooth { Sampler::Smooth } else { Sampler::Nearest },
        wrap: m.wrap,
        alpha: m.alpha,
        vertex_color: VertexColor::Modulate,
        // GT3 culls the back faces of nearly every car mesh: a part's back plate lies on the part's own corners
        double_sided: !m.culled,
        depth_write: m.depth_write,
        reflection: None,
        emissive: None,
        alt: m.alt.as_ref().map(|(x, v)| Alt {
            when_flag: 1,
            texture: Some(t(*x)),
            variants: v.iter().map(|&y| t(y)).collect(),
        }),
        light: Some(LightMask::default()),
        draw_layer: 0,
        layer_kind: None,
        ps1_sort: None,
        course: None,
        gs,
        self_lit,
        when_braking,
    }
}

/// 16-bit quantized when every position comes back within [`POSITION_TOLERANCE`], else floats.
pub(crate) fn positions(p: Vec<[f32; 3]>) -> Positions {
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

/// 8-bit when every channel is a multiple of 1/255 exactly, else floats.
pub(crate) fn colors(c: Vec<[f32; 4]>) -> Colors {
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

pub(crate) fn indices(i: Vec<u32>) -> Indices {
    if i.iter().all(|&x| x <= u32::from(u16::MAX)) {
        Indices::U16(i.iter().map(|&x| x as u16).collect())
    } else {
        Indices::U32(i)
    }
}

fn mesh(m: &SMesh, m0: usize) -> Mesh {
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
            .map(|p| DrawRange {
                first: p.0,
                count: p.1,
                material: (p.2 - m0) as u32,
                band: 0,
            })
            .collect(),
    }
}

/// The level of detail a part name belongs to (`lod1`).
fn lod_of(name: &str) -> Option<u8> {
    name.strip_prefix("lod")
        .and_then(|r| r.chars().next())
        .and_then(|c| c.to_digit(10))
        .map(|d| d as u8)
}

/// The car's records from its day view and, when the disc has an eve model, its dusk view; `lights` the lamps.
pub fn assemble(views: &[View], lights: &[(u8, [f32; 3])]) -> Result<CarDrawing, Error> {
    let scenes: Vec<Scene> = views.iter().enumerate().map(|(i, v)| load(v, i)).collect();
    let (mut t0, mut m0) = (Vec::new(), Vec::new());
    let (mut nt, mut nm) = (0, 0);
    for s in &scenes {
        t0.push(nt);
        m0.push(nm);
        nt += s.textures.len();
        nm += s.materials.len();
    }
    let c = Combined { views, scenes, t0, m0 };
    let all = c.materials();
    let (textures, map) = textures(&c, &all, nt)?;
    let mats: Vec<Material> = all.iter().map(|m| material(m, &map)).collect();
    let set = |v: usize| -> MeshSet {
        let s = &c.scenes[v];
        let lo = c.m0[v];
        let meshes = s
            .meshes
            .iter()
            .map(|me| {
                let mut me = me.clone();
                for p in &mut me.parts {
                    p.2 += lo;
                }
                mesh(&me, lo)
            })
            .collect();
        let parts = s
            .instances
            .iter()
            .map(|i| Instance {
                name: i.name.clone(),
                mesh: i.mesh as u32,
                origin: i.origin,
                linear: i.linear,
                variant: 0,
                tint: [1.0; 4],
                flags: 0,
                layer: 0,
                placement: Placement::World,
                lod: lod_of(&i.name),
                extras: i.extras.clone(),
            })
            .collect();
        MeshSet {
            meshes,
            materials: mats[lo..lo + s.materials.len()].to_vec(),
            parts,
        }
    };
    let body = set(0);
    let night = (views.len() > 1).then(|| set(1));
    let day = views.first().ok_or_else(|| Error("no day view".into()))?;
    let lods = (0..day.lods)
        .map(|_| LodSwitch {
            distance_m: None,
            rule: 1,
            raw: 0,
        })
        .collect();
    let wheels = day
        .wheels
        .iter()
        .map(|w| Wheel {
            place: w.place,
            centre: w.at,
            radius_m: Some(w.radius),
            parts: c.scenes[0]
                .instances
                .iter()
                .enumerate()
                .filter(|(_, i)| w.nodes.contains(&i.node))
                .map(|(k, _)| k as u32)
                .collect(),
        })
        .collect();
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
    Ok(CarDrawing {
        visual: Visual {
            lods,
            body,
            paints,
            wheels,
            lights: lights
                .iter()
                .map(|&(kind, position)| CarLight { kind, position })
                .collect(),
            night,
            placement: None,
        },
        textures: TexSet { textures },
        paint_lighting: Some(PaintLighting {
            body: day.lit.clone(),
            night: views.get(1).map(|v| v.lit.clone()).unwrap_or_default(),
        }),
    })
}

/// Builds a car's drawing records from its day file and, when nonempty, its eve file; `axles` from the car
/// database (None: no wheels); `ride` the stock ride height the body is seated at ([`view::seat`]; None: the body's
/// lowest point on the ground).
pub fn car(
    day: &[u8],
    eve: Option<&[u8]>,
    axles: Option<(Axle, Axle)>,
    ride: Option<f32>,
) -> Result<CarDrawing, Error> {
    car_with(day, eve, axles, ride, Hull::Out)
}

/// [`car`] with the light shadow left out of the body levels or kept in place ([`Hull`]).
pub fn car_with(
    day: &[u8],
    eve: Option<&[u8]>,
    axles: Option<(Axle, Axle)>,
    ride: Option<f32>,
    hull: Hull,
) -> Result<CarDrawing, Error> {
    if day.is_empty() {
        return Err(Error("the day file is empty (no model)".into()));
    }
    let cf = CarFile::parse(day).map_err(|e| Error(format!("day: {}", e.0)))?;
    let mut views = vec![view::build(&cf, view::DAY, axles, hull)?];
    if let Some(e) = eve.filter(|b| !b.is_empty()) {
        let ef = CarFile::parse(e).map_err(|x| Error(format!("eve: {}", x.0)))?;
        views.push(view::build(&ef, view::DUSK, None, hull)?);
    }
    let mut lights = view::lamps(&cf.lamps);
    if let Some(q) = ride {
        views.iter_mut().for_each(|v| view::seat(v, q));
        lights.iter_mut().for_each(|l| l.1[1] += q);
    }
    assemble(&views, &lights)
}

/// The visual as the converted reference (`ovol-v2-1203b`) holds it, for comparisons: its reflection passes untagged
/// and opaque (`gt3:plain:lit`, no GS mode, depth writes by the alpha mode).
pub fn with_legacy_reflection_passes(v: &Visual) -> Visual {
    use ovol::models::records::material::{GsBlend, GsMode};
    let mut v = v.clone();
    let fix = |s: &mut MeshSet| {
        for m in &mut s.materials {
            m.double_sided = true;
            let Some(gs) = &m.gs else { continue };
            if m.texture.is_some()
                || !gs.depth_masked
                || gs.mode
                    != Some(GsMode::Blend {
                        equation: GsBlend::DestAlphaAdd,
                    })
            {
                continue;
            }
            let rows = gs.env_rows;
            m.alpha = Alpha::Opaque;
            m.depth_write = None;
            m.gs = rows.map(|r| ovol::models::records::material::Gs {
                mode: None,
                depth_masked: false,
                color_only: false,
                glint: false,
                material: None,
                env_rows: Some(r),
            });
        }
    };
    fix(&mut v.body);
    if let Some(n) = &mut v.night {
        fix(n);
    }
    v
}
