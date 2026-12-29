//! A GT2 car's drawing records from its disc files: the day model (`carobj/<code>.cdo` / `.cdp`) as the body, the
//! night model (`.cno` / `.cnp`) as the night set, and their textures as one [`TexSet`]. Each paint atlas is folded
//! with its brake and light-mask atlases into one index image with a palette per (atlas, band) ([`fold`]); a
//! textured face's UVs move into the folded image and its band into the draw range.

use std::collections::{BTreeSet, HashMap};

use ovol::format::Error;
use title_disc::disc::DiscFiles;
use ovol::models::records::car::{MeshSet, Paint, Visual, Wheel};
use ovol::models::records::material::{Material, Sampler, VertexColor, Wrap};
use ovol::models::records::mesh::{Colors, DrawRange, Indices, Mesh, Positions};
use ovol::models::records::model::{Instance, LodSwitch, Placement};
use ovol::models::records::origin::Input;
use ovol::models::records::texture::{Pixels, TexRef, TexSet, Texture};

use super::scene::{self, SMat, SMesh, Scene};
use super::tim::{self, Tim};
pub use super::view::WheelRule;
use super::view::{self, Atlas, Inputs, View};
use super::wheel::{self, Templates};
use crate::gz;

/// A car's drawing records.
#[derive(Clone, Debug, PartialEq)]
pub struct CarDrawing {
    pub visual: Visual,
    pub textures: TexSet,
}

/// What every car is built with: the executable's wheel templates and the reflection maps (`crstim.arc` elements
/// 3 day, 5 night).
pub struct Shared {
    pub templates: Templates,
    pub day: Tim,
    pub night: Tim,
    /// The two files read: the executable and `crstim.arc` (by name; the disc parts hold their SHA-256).
    pub inputs: [Input; 2],
    /// Where and how the wheels are laid (the installer: GT2's garage).
    pub wheels: WheelRule,
}

impl Shared {
    /// Reads them from the disc.
    pub fn read(disc: &dyn DiscFiles) -> Result<Shared, Error> {
        let (exe_name, exe, build) = crate::program::read(disc)?;
        let templates = wheel::templates_of(&exe, build)?;
        let arc = disc
            .file("crstim.arc")
            .ok_or_else(|| Error("crstim.arc: not in this image".into()))?;
        let mut tims = tim::gt_arc(&arc)?;
        if tims.len() < 6 {
            return Err(Error("crstim.arc: fewer than 6 images".into()));
        }
        let night = tims.swap_remove(5);
        let day = tims.swap_remove(3);
        let inputs = [
            Input {
                name: exe_name,
                sha: None,
            },
            Input {
                name: "crstim.arc".into(),
                sha: None,
            },
        ];
        Ok(Shared {
            templates,
            day,
            night,
            inputs,
            wheels: WheelRule::Garage,
        })
    }
}

/// The car codes on the disc: every `carobj/<code>.cdo.gz` with its `.cdp.gz`.
pub fn codes(disc: &dyn DiscFiles) -> Vec<String> {
    let paths: BTreeSet<String> = disc.paths().into_iter().collect();
    paths
        .iter()
        .filter_map(|p| p.strip_prefix("carobj/")?.strip_suffix(".cdo.gz"))
        .filter(|c| paths.contains(&format!("carobj/{c}.cdp.gz")))
        .map(str::to_string)
        .collect()
}

fn member(disc: &dyn DiscFiles, path: &str) -> Result<Option<Vec<u8>>, Error> {
    disc.file(path)
        .map(|d| gz::maybe_gunzip(d).map_err(|e| Error(format!("{path}: {}", e.0))))
        .transpose()
}

/// The per-car draw-layer rules apply.
pub const LAYER_RULES: bool = true;

/// Builds car `code`'s drawing records.
pub fn car(disc: &dyn DiscFiles, shared: &Shared, code: &str) -> Result<CarDrawing, Error> {
    let bad = |e: Error| Error(format!("car {code}: {}", e.0));
    let read = |ext: &str| member(disc, &format!("carobj/{code}.{ext}.gz")).map_err(bad);
    let (Some(cdo), Some(cdp)) = (read("cdo")?, read("cdp")?) else {
        return Err(Error(format!("car {code}: no .cdo / .cdp")));
    };
    let mut views = Vec::new();
    let day = view::build(
        &super::cdo::parse(&cdo).map_err(bad)?,
        &super::cdp::parse(&cdp).map_err(bad)?,
        &Inputs {
            templates: &shared.templates,
            reflection: &shared.day,
            code,
            night: false,
            rules: LAYER_RULES,
            wheels: shared.wheels,
        },
    )
    .map_err(bad)?;
    views.push(day);
    if let (Some(cno), Some(cnp)) = (read("cno")?, read("cnp")?) {
        let night = view::build(
            &super::cdo::parse(&cno).map_err(bad)?,
            &super::cdp::parse(&cnp).map_err(bad)?,
            &Inputs {
                templates: &shared.templates,
                reflection: &shared.night,
                code,
                night: true,
                rules: LAYER_RULES,
                wheels: shared.wheels,
            },
        )
        .map_err(bad)?;
        views.push(night);
    }
    Ok(assemble(&views))
}

/// Where a scene texture went: the output texture, its first palette, and the atlas when it was folded by bands.
#[derive(Clone, Copy, Debug)]
struct TexMap {
    texture: u32,
    palette: u16,
    atlas: Option<Atlas>,
}

const CELL: (u32, u32) = (256, 224);
const STRIP: u32 = 2;

fn folded(_a: &Atlas) -> (u32, u32) {
    (CELL.0, CELL.1 + STRIP)
}

/// An atlas UV as (band, UV in the folded image).
fn remap(a: &Atlas, uv: [f32; 2]) -> (u32, [f32; 2]) {
    let (w, h) = a.size();
    let (fw, fh) = folded(a);
    let (cols, rows) = (a.cols as u32, a.rows as u32);
    let (u, v) = (uv[0] * w as f32, uv[1] * h as f32);
    let top = (CELL.1 * rows) as f32;
    if v >= top {
        return (
            0,
            [u.min(fw as f32) / fw as f32, (CELL.1 as f32 + (v - top)) / fh as f32],
        );
    }
    let c = ((u / CELL.0 as f32).floor() as u32).min(cols - 1);
    let r = ((v / CELL.1 as f32).floor() as u32).min(rows - 1);
    (
        r * cols + c,
        [
            (u - (c * CELL.0) as f32) / fw as f32,
            (v - (r * CELL.1) as f32) / fh as f32,
        ],
    )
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
        .map(|v| (0..n).map(|i| tuples.get(i).map_or([0; 4], |t| t[v])).collect())
        .collect();
    Some(Pixels::Palette {
        bits,
        indices,
        palettes,
    })
}

/// One texture on its own: a palette when it has at most 256 colors, else RGBA8 (GT2's look must not move).
pub(crate) fn single(name: &str, w: u32, h: u32, rgba: &[u8]) -> Texture {
    let pixels = fold(w, h, 1, |_, x, y| {
        let o = ((y * w + x) * 4) as usize;
        [rgba[o], rgba[o + 1], rgba[o + 2], rgba[o + 3]]
    })
    .unwrap_or_else(|| Pixels::Rgba8(rgba.to_vec()));
    Texture {
        name: name.to_string(),
        width: w,
        height: h,
        mips: true,
        pixels,
    }
}

/// The groups of textures a material uses as one bitmap under several palettes (its texture and its paint
/// variants; its alt texture and the alt's variants); a texture in several groups stays in the first.
fn variant_groups(sc: &Scene) -> Vec<Vec<usize>> {
    let mut out = Vec::new();
    for m in &sc.materials {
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

fn textures(sc: &Scene, atlases: &[(usize, Atlas)]) -> (Vec<Texture>, Vec<TexMap>) {
    let n = sc.textures.len();
    let dims = |t: usize| (sc.textures[t].width, sc.textures[t].height);
    let mut map: Vec<Option<TexMap>> = vec![None; n];
    let mut out: Vec<Texture> = Vec::new();
    let mut layouts: Vec<Atlas> = Vec::new();
    for &(_, a) in atlases {
        if !layouts.contains(&a) {
            layouts.push(a);
        }
    }
    for a in layouts {
        let list: Vec<usize> = atlases
            .iter()
            .filter(|(t, b)| *b == a && dims(*t) == a.size())
            .map(|(t, _)| *t)
            .collect();
        if list.is_empty() {
            continue;
        }
        let (fw, fh) = folded(&a);
        let (w, _) = a.size();
        let bands = a.bands as u32;
        let (cols, rows) = (a.cols as u32, a.rows as u32);
        let px = |view: usize, x: u32, y: u32| -> [u8; 4] {
            let t = &sc.textures[list[view / bands as usize]];
            let band = (view % bands as usize) as u32;
            let (sx, sy) = if y < CELL.1 {
                ((band % cols) * CELL.0 + x, (band / cols) * CELL.1 + y)
            } else {
                (x, rows * CELL.1 + (y - CELL.1))
            };
            let o = ((sy * w + sx) * 4) as usize;
            [t.rgba[o], t.rgba[o + 1], t.rgba[o + 2], t.rgba[o + 3]]
        };
        if let Some(pixels) = fold(fw, fh, list.len() * bands as usize, px) {
            let ti = out.len() as u32;
            out.push(Texture {
                name: format!("atlas of {} (folded)", list.len()),
                width: fw,
                height: fh,
                mips: true,
                pixels,
            });
            for (k, &t) in list.iter().enumerate() {
                map[t] = Some(TexMap {
                    texture: ti,
                    palette: (k as u32 * bands) as u16,
                    atlas: Some(a),
                });
            }
        }
    }
    for g in variant_groups(sc) {
        let g: Vec<usize> = g.into_iter().filter(|&t| map[t].is_none()).collect();
        if g.len() < 2 || g.iter().any(|&t| dims(t) != dims(g[0])) {
            continue;
        }
        let (w, h) = dims(g[0]);
        let px = |v: usize, x: u32, y: u32| -> [u8; 4] {
            let o = ((y * w + x) * 4) as usize;
            let r = &sc.textures[g[v]].rgba;
            [r[o], r[o + 1], r[o + 2], r[o + 3]]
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
                map[t] = Some(TexMap {
                    texture: ti,
                    palette: k as u16,
                    atlas: None,
                });
            }
        }
    }
    for (t, slot) in map.iter_mut().enumerate() {
        if slot.is_some() {
            continue;
        }
        let d = &sc.textures[t];
        *slot = Some(TexMap {
            texture: out.len() as u32,
            palette: 0,
            atlas: None,
        });
        out.push(single(&format!("texture {t}"), d.width, d.height, &d.rgba));
    }
    (
        out,
        map.into_iter()
            .map(|m| {
                m.unwrap_or(TexMap {
                    texture: 0,
                    palette: 0,
                    atlas: None,
                })
            })
            .collect(),
    )
}

fn material(m: &SMat, map: &[TexMap]) -> Material {
    let t = |x: usize| TexRef {
        texture: map[x].texture,
        palette: map[x].palette,
    };
    Material {
        name: m.name.clone(),
        base_color: [1.0; 4],
        texture: m.texture.map(t),
        variants: m.variants.iter().map(|&v| t(v)).collect(),
        paint_slot: (!m.variants.is_empty()).then_some(0),
        gloss: None,
        metal: None,
        clear_coat: None,
        sampler: if m.smooth { Sampler::Smooth } else { Sampler::Nearest },
        wrap: [Wrap::Clamp; 2],
        alpha: m.alpha,
        vertex_color: VertexColor::Modulate,
        double_sided: m.double_sided,
        depth_write: None,
        reflection: m.reflection.map(|(x, s)| (t(x), s)),
        emissive: None,
        alt: m.alt.as_ref().map(|(x, v)| ovol::models::records::material::Alt {
            when_flag: 1,
            texture: Some(t(*x)),
            variants: v.iter().map(|&y| t(y)).collect(),
        }),
        light: m
            .light
            .as_ref()
            .map(|l| ovol::models::records::material::LightMask {
                texture: Some(t(l.texture)),
                variants: l.variants.iter().map(|&y| t(y)).collect(),
                alt: l.alt.map(t),
                alt_variants: l.alt_variants.iter().map(|&y| t(y)).collect(),
            }),
        draw_layer: m.draw_layer,
        layer_kind: m.layer_kind,
        ps1_sort: m.ps1_sort,
        course: None,
        gs: None,
        self_lit: false,
        when_braking: None,
    }
}

/// 16-bit quantized when every position comes back exactly, else floats.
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
        .all(|(v, q)| (0..3).all(|k| (mn[k] + scale[k] * f32::from(q[k]) - v[k]).abs() <= 0.0));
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

/// A scene mesh as a record mesh. The triangles of atlas materials get their UVs moved into the folded image and
/// their band in the draw range (split where the band changes; vertices shared with other materials duplicated).
fn mesh(m: &SMesh, m0: usize, atlas_of: &dyn Fn(usize) -> Option<Atlas>) -> Mesh {
    let any_atlas = m.uvs.is_some() && m.parts.iter().any(|p| atlas_of(p.2).is_some());
    if !any_atlas {
        return Mesh {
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
        };
    }
    let uv = m.uvs.as_deref().unwrap_or(&[]);
    let mut remapped: HashMap<(u32, bool), u32> = HashMap::new();
    let mut order: Vec<(u32, Option<Atlas>)> = Vec::new();
    let mut new_idx: Vec<u32> = Vec::with_capacity(m.indices.len());
    let mut ranges: Vec<DrawRange> = Vec::new();
    for p in &m.parts {
        let a = atlas_of(p.2);
        let mat = (p.2 - m0) as u32;
        let tris = &m.indices[p.0 as usize..(p.0 + p.1) as usize];
        let part_start = new_idx.len() as u32;
        for t in tris.chunks_exact(3) {
            let band = a.map_or(0, |a| remap(&a, uv[t[0] as usize]).0) as u16;
            match ranges.last_mut() {
                Some(r) if r.first >= part_start && r.band == band => r.count += 3,
                _ => ranges.push(DrawRange {
                    first: new_idx.len() as u32,
                    count: 3,
                    material: mat,
                    band,
                }),
            }
            for &i in t {
                let id = *remapped.entry((i, a.is_some())).or_insert_with(|| {
                    order.push((i, a));
                    order.len() as u32 - 1
                });
                new_idx.push(id);
            }
        }
    }
    let pick3 = |s: &Vec<[f32; 3]>| order.iter().map(|&(i, _)| s[i as usize]).collect::<Vec<_>>();
    let new_uv: Vec<[f32; 2]> = order
        .iter()
        .map(|&(i, a)| a.map_or(uv[i as usize], |a| remap(&a, uv[i as usize]).1))
        .collect();
    Mesh {
        name: m.name.clone(),
        positions: positions(pick3(&m.positions)),
        normals: m.normals.as_ref().map(pick3),
        uvs: Some(new_uv),
        colors: m
            .colors
            .as_ref()
            .map(|c| colors(order.iter().map(|&(i, _)| c[i as usize]).collect())),
        extra: Vec::new(),
        indices: indices(new_idx),
        ranges,
    }
}

/// A node's matrix (column-major) from its translation and scale.
fn trs(t: [f64; 3], s: [f64; 3]) -> [f64; 16] {
    // the rotation is the identity; its zero terms keep their sign through the scale
    let rm = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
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

/// A placed mesh's world matrix: the root, the node's group, the wheel (its translation), the part (mirrored on
/// the left), composed in f64 as the view's node tree.
fn node_world(n: &view::VNode) -> [f64; 16] {
    let id = trs([0.0; 3], [1.0; 3]);
    let mut m = mat_mul(&id, &id); // the root
    if n.wheel {
        m = mat_mul(&m, &id); // `wheels`
        m = mat_mul(&m, &trs(n.origin, [1.0; 3]));
        let s = if n.mirrored { [-1.0, 1.0, 1.0] } else { [1.0; 3] };
        mat_mul(&m, &trs([0.0; 3], s))
    } else {
        mat_mul(&m, &id)
    }
}

/// The level of detail a part name belongs to (`lod1`, `lod1 tread`).
fn lod_of(name: &str) -> Option<u8> {
    name.strip_prefix("lod")
        .and_then(|r| r.chars().next())
        .and_then(|c| c.to_digit(10))
        .map(|d| d as u8)
}

/// The views (day, then night) as one visual and texture set.
fn assemble(views: &[View]) -> CarDrawing {
    let scenes: Vec<Scene> = views.iter().map(scene::load).collect();
    // the combined scene's numbering: each view's textures, materials and meshes after the previous view's
    let mut t0 = Vec::new();
    let mut all = Scene::default();
    for s in &scenes {
        t0.push(all.textures.len());
        all.textures.extend(s.textures.iter().cloned());
    }
    let mut atlases = Vec::new();
    for (v, s) in scenes.iter().enumerate() {
        let a = views[v].atlas;
        for (k, t) in s.textures.iter().enumerate() {
            if (t.width, t.height) == a.size() {
                atlases.push((t0[v] + k, a));
            }
        }
    }
    let mut m0 = Vec::new();
    for (v, s) in scenes.iter().enumerate() {
        m0.push(all.materials.len());
        all.materials.extend(s.materials.iter().map(|m| {
            let mut m = m.clone();
            let o = t0[v];
            m.texture = m.texture.map(|x| x + o);
            m.variants = m.variants.iter().map(|x| x + o).collect();
            m.reflection = m.reflection.map(|(x, s)| (x + o, s));
            m.alt = m.alt.map(|(x, w)| (x + o, w.iter().map(|y| y + o).collect()));
            if let Some(l) = &mut m.light {
                l.texture += o;
                l.alt = l.alt.map(|y| y + o);
                l.variants = l.variants.iter().map(|y| y + o).collect();
                l.alt_variants = l.alt_variants.iter().map(|y| y + o).collect();
            }
            m
        }));
    }
    let (textures, map) = textures(&all, &atlases);
    let mats: Vec<Material> = all.materials.iter().map(|m| material(m, &map)).collect();
    let atlas_mat: Vec<Option<Atlas>> = all
        .materials
        .iter()
        .map(|m| m.texture.and_then(|t| map[t].atlas))
        .collect();
    let set = |v: usize| -> MeshSet {
        let s = &scenes[v];
        let lo = m0[v];
        let hi = lo + s.materials.len();
        let meshes = s
            .meshes
            .iter()
            .map(|me| {
                let mut me = me.clone();
                for p in &mut me.parts {
                    p.2 += lo;
                }
                mesh(&me, lo, &|k| atlas_mat[k])
            })
            .collect();
        let parts = s
            .instances
            .iter()
            .map(|i| {
                let n = &views[v].nodes[i.node];
                let m = node_world(n);
                Instance {
                    name: n.name.clone(),
                    mesh: i.mesh as u32,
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
                    extras: n.extras.clone(),
                }
            })
            .collect();
        MeshSet {
            meshes,
            materials: mats[lo..hi].to_vec(),
            parts,
        }
    };
    let body = set(0);
    let night = (views.len() > 1).then(|| set(1));
    let day = &views[0];
    let lods = day
        .lods
        .iter()
        .map(|&raw| LodSwitch {
            distance_m: None,
            rule: 1,
            raw,
        })
        .collect();
    let inst_of_node: HashMap<usize, u32> = scenes[0]
        .instances
        .iter()
        .enumerate()
        .map(|(k, i)| (i.node, k as u32))
        .collect();
    let wheels = day
        .wheels
        .iter()
        .map(|(place, c, nodes)| Wheel {
            place: *place,
            centre: c.map(|x| x as f32),
            radius_m: None,
            parts: nodes.iter().filter_map(|n| inst_of_node.get(n).copied()).collect(),
        })
        .collect();
    // the paint names of the first view that has several
    let names = views.iter().map(|v| &v.variants).find(|v| !v.is_empty());
    let paints = match names {
        None => vec![Paint {
            name: "paint 0".into(),
            code: String::new(),
            variant: 0,
        }],
        Some(names) => names
            .iter()
            .enumerate()
            .map(|(p, n)| Paint {
                name: n.clone(),
                code: String::new(),
                variant: p as u32 + 1,
            })
            .collect(),
    };
    CarDrawing {
        visual: Visual {
            lods,
            body,
            paints,
            wheels,
            lights: Vec::new(),
            night,
            placement: None,
        },
        textures: TexSet { textures },
    }
}
