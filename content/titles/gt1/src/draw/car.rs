//! A GT1 car's drawing records from its CAR.DAT (or CARCADE.DAT) pairs, ported from the legacy `gt1-ovol` car
//! adapter at version 5 (GT1's own wheels, each wheel part carrying its wheel's frame) and the v1 to v2 car
//! conversion, so the records come out as the converted OVol holds them.
//!
//! * **Frame.** GT1 is +z front; OVol's car frame is z negated. Points are mirrored in z, faces keep their index
//!   order.
//! * **Texture.** One 256 x 256 4-bit bitmap under every paint's 16 sub-palettes: palette `p * 16 + s` = paint p,
//!   sub-palette s; a face's draw range carries its sub-palette as its band. The lit-lamp pair's palettes follow the
//!   day's in the same texture when its bitmap is the same, else it gets a texture of its own.
//! * **Meshes.** One mesh per LOD (meters), vertices keyed by (point, UV, color) in first-use order, triangles
//!   grouped by (material, band): material 0 textured, 1 flat colored.
//! * **Wheels.** GT1 draws its wheels from code (GTMAIN `8007144C`): one 16-sided model scaled by the file's tire
//!   sizes, textured from the car's own texture, centered half the tire's width inboard of the file's wheel point.

use std::collections::{BTreeMap, HashMap};

use ovol::format::Error;
use ovol::models::records::car::{MeshSet, Paint, Visual, Wheel};
use ovol::models::records::material::{Alpha, Material, Sampler, VertexColor, Wrap};
use ovol::models::records::mesh::{Colors, DrawRange, Indices, Mesh, Positions};
use ovol::models::records::model::{Instance, LodSwitch, Placement};
use ovol::models::records::texture::{Pixels, TexRef, TexSet, Texture};

use super::model::{Ctex, Model};

/// Positions are 16-bit quantized when every one comes back within this (meters), the legacy adapter's rule.
pub const POSITION_TOLERANCE: f32 = 0.0005;

/// A car's drawing records.
#[derive(Clone, Debug, PartialEq)]
pub struct CarDrawing {
    /// The drawn car.
    pub visual: Visual,
    /// Its textures.
    pub textures: TexSet,
    /// The tire sizes the model file gives (width, radius per axle, meters): the spec values the drawing knows.
    pub tires: [[f64; 2]; 2],
}

/// One pair's two files (CTEX, GT-CAR) as bytes, with the name of the CTEX file (`CAR.DAT#140`).
pub struct PairFiles<'a> {
    /// The CTEX file's name as the records name it.
    pub texture_name: String,
    /// The CTEX file.
    pub texture: &'a [u8],
    /// The GT-CAR file.
    pub model: &'a [u8],
}

/// A PS1 BGR555 color as RGBA8 (0 = clear).
pub fn rgba(c: u16) -> [u8; 4] {
    let e = |v: u16| ((v & 31) << 3 | (v & 31) >> 2) as u8;
    [e(c), e(c >> 5), e(c >> 10), if c == 0 { 0 } else { 255 }]
}

fn sub_palettes(t: &Ctex) -> Vec<Vec<[u8; 4]>> {
    t.paints
        .iter()
        .flat_map(|p| p.chunks(16).map(|s| s.iter().map(|&c| rgba(c)).collect::<Vec<_>>()))
        .collect()
}

const IDENTITY: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// 16-bit quantized when every position comes back within [`POSITION_TOLERANCE`], else floats.
pub fn positions(p: Vec<[f32; 3]>) -> Positions {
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
pub fn colors(c: Vec<[f32; 4]>) -> Colors {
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
pub fn indices(i: Vec<u32>) -> Indices {
    if i.iter().all(|&x| x <= u32::from(u16::MAX)) {
        Indices::U16(i.iter().map(|&x| x as u16).collect())
    } else {
        Indices::U32(i)
    }
}

/// A material with the legacy content model's defaults (white, nearest, clamped, opaque, vertex colors modulate).
fn material(name: &str) -> Material {
    Material {
        name: name.into(),
        base_color: [1.0; 4],
        texture: None,
        variants: Vec::new(),
        paint_slot: None,
        gloss: None,
        metal: None,
        clear_coat: None,
        sampler: Sampler::Nearest,
        wrap: [Wrap::Clamp; 2],
        alpha: Alpha::Opaque,
        vertex_color: VertexColor::Modulate,
        double_sided: false,
        depth_write: None,
        reflection: None,
        emissive: None,
        alt: None,
        light: None,
        draw_layer: 0,
        layer_kind: None,
        ps1_sort: None,
        course: None,
        gs: None,
        self_lit: false,
        when_braking: None,
    }
}

/// Whether any of the texture's palette colors is clear (the textured materials then cut at alpha 0.5).
fn has_clear(texture: &Texture) -> bool {
    matches!(&texture.pixels, Pixels::Palette { palettes, .. } if palettes.iter().any(|p| p.iter().any(|c| c[3] == 0)))
}

/// A textured material over the paint variants (16 palettes apart).
fn textured(name: &str, t: TexRef, paints: usize, texture: &Texture, double_sided: bool) -> Material {
    Material {
        texture: Some(t),
        variants: (0..paints)
            .map(|p| TexRef {
                texture: t.texture,
                palette: t.palette + 16 * p as u16,
            })
            .collect(),
        paint_slot: Some(0),
        alpha: if has_clear(texture) {
            Alpha::Clip { cutoff: 0.5 }
        } else {
            Alpha::Opaque
        },
        vertex_color: VertexColor::Ignore,
        double_sided,
        ..material(name)
    }
}

fn instance(name: &str, mesh: u32, origin: [f64; 3], linear: [[f32; 3]; 3], lod: Option<u8>) -> Instance {
    Instance {
        name: name.into(),
        mesh,
        origin,
        linear,
        variant: 0,
        tint: [1.0; 4],
        flags: 0,
        layer: 0,
        placement: Placement::World,
        lod,
        extras: String::new(),
    }
}

/// One mesh per LOD (z mirrored, meters), triangles grouped by (material, band).
fn mesh_set(m: &Model, t: TexRef, paints: usize, texture: &Texture) -> Result<MeshSet, Error> {
    let mut meshes = Vec::new();
    let mut parts = Vec::new();
    for (li, l) in m.lods.iter().enumerate() {
        let unit = 2f64.powi(i32::from(l.scale) - 16) / 4096.0;
        let mut key: HashMap<(u16, [u8; 2], u32), u32> = HashMap::new();
        let (mut pos, mut uvs, mut cols) = (Vec::new(), Vec::new(), Vec::new());
        let mut groups: BTreeMap<(u32, u16), Vec<u32>> = BTreeMap::new();
        for (kind, faces) in l.faces.iter().enumerate() {
            let is_textured = kind >= 4;
            for f in faces {
                let band = f.tex.as_ref().map_or(0, super::model::FaceTex::band);
                let mut c = Vec::with_capacity(4);
                for (k, &vi) in f.v.iter().enumerate() {
                    let v = l
                        .vertices
                        .get(usize::from(vi))
                        .ok_or_else(|| Error(format!("LOD {li}: vertex {vi} of {}", l.vertices.len())))?;
                    let uv = f.tex.as_ref().map_or([0, 0], |x| x.uv[k]);
                    let col = if is_textured {
                        0
                    } else {
                        f.colors.get(k).or(f.colors.first()).copied().unwrap_or(0) & 0xFF_FFFF
                    };
                    let i = *key.entry((vi, uv, col)).or_insert_with(|| {
                        pos.push([
                            (f64::from(v[0]) * unit) as f32,
                            (f64::from(v[1]) * unit) as f32,
                            (-f64::from(v[2]) * unit) as f32,
                        ]);
                        uvs.push([(f32::from(uv[0]) + 0.5) / 256.0, (f32::from(uv[1]) + 0.5) / 256.0]);
                        cols.push([
                            (col & 255) as f32 / 255.0,
                            ((col >> 8) & 255) as f32 / 255.0,
                            ((col >> 16) & 255) as f32 / 255.0,
                            1.0,
                        ]);
                        pos.len() as u32 - 1
                    });
                    c.push(i);
                }
                let g = groups
                    .entry((if is_textured { 0 } else { 1 }, if is_textured { band } else { 0 }))
                    .or_default();
                g.extend([c[0], c[1], c[2]]);
                if let Some(&d) = c.get(3) {
                    g.extend([c[0], c[2], d]);
                }
            }
        }
        let mut idx = Vec::new();
        let mut ranges = Vec::new();
        for ((material, band), tris) in groups {
            ranges.push(DrawRange {
                first: idx.len() as u32,
                count: tris.len() as u32,
                material,
                band,
            });
            idx.extend(tris);
        }
        let any_flat = ranges.iter().any(|r| r.material == 1);
        parts.push(instance(
            &format!("lod{li}"),
            meshes.len() as u32,
            [0.0; 3],
            IDENTITY,
            Some(li as u8),
        ));
        meshes.push(Mesh {
            name: format!("lod{li}"),
            positions: positions(pos),
            normals: None,
            uvs: Some(uvs),
            colors: any_flat.then(|| colors(cols)),
            extra: Vec::new(),
            indices: indices(idx),
            ranges,
        });
    }
    let materials = vec![
        textured("body textured", t, paints, texture, false),
        Material {
            vertex_color: VertexColor::Modulate,
            ..material("body flat")
        },
    ];
    Ok(MeshSet {
        meshes,
        materials,
        parts,
    })
}

/// GT1's wheel model, LOD 0 (GTMAIN: the wheel draw `8007144C` -> `8006D2A4`, model table `800974B4`, LOD 0 at
/// `800970D0`): a 16-sided prism, its outer face textured with the wheel picture (these texels, center
/// [`FACE_CENTER`]), the tread the strip u 0..15, v 35 / 32 by turns, the inner face texel [`INNER`].
const FACE_UV: [[u8; 2]; 16] = [
    [5, 56],
    [7, 48],
    [12, 42],
    [18, 37],
    [26, 35],
    [34, 37],
    [40, 42],
    [45, 48],
    [47, 56],
    [45, 64],
    [40, 70],
    [34, 75],
    [26, 77],
    [18, 75],
    [12, 70],
    [7, 64],
];
const FACE_CENTER: [u8; 2] = [26, 56];
const INNER: [u8; 2] = [0, 32];

/// The frame a wheel part is drawn in against the body: left wheels (x < 0) turned half a turn about y, right
/// wheels mirrored in z.
fn wheel_frame(x: f32) -> [[f32; 3]; 3] {
    if x < 0.0 {
        [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]]
    } else {
        [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]]
    }
}

/// A wheel: its center (meters, OVol frame), radius and width.
type WheelSize = ([f32; 3], f32, f32);

/// GT1's own wheels: one mesh per wheel in the right wheel's frame (right wheels' meshes laid mirrored in z), both
/// sides drawn, textured like the body. Returns each wheel's part index.
fn add_wheels(set: &mut MeshSet, wheels: &[WheelSize], t: TexRef, paints: usize, texture: &Texture) -> Vec<u32> {
    let mat = set.materials.len() as u32;
    set.materials.push(textured("wheel textured", t, paints, texture, true));
    let uv = |q: [u8; 2]| [(f32::from(q[0]) + 0.5) / 256.0, (f32::from(q[1]) + 0.5) / 256.0];
    let corner_r = 1.0 / (std::f32::consts::PI / 16.0).cos();
    let mut out = Vec::new();
    for (w, &(c, r, width)) in wheels.iter().enumerate() {
        let (r, hw) = (r.max(0.05), (width / 2.0).max(0.02));
        let zs = if c[0] > 0.0 { -1.0 } else { 1.0 };
        let at = |tx: f32, ty: f32, tz: f32| -> [f32; 3] { [-tz * hw * 2.0, ty * r, zs * -tx * r] };
        let ring = |k: usize| -> (f32, f32) {
            let a = k as f32 * std::f32::consts::TAU / 16.0;
            (corner_r * a.cos(), -corner_r * a.sin())
        };
        let (mut pos, mut uvs, mut idx) = (Vec::new(), Vec::new(), Vec::new());
        // the outer face (z -0.5): a fan from the center
        pos.push(at(0.0, 0.0, -0.5));
        uvs.push(uv(FACE_CENTER));
        let first = pos.len() as u32;
        for (k, &q) in FACE_UV.iter().enumerate() {
            let (x, y) = ring(k);
            pos.push(at(x, y, -0.5));
            uvs.push(uv(q));
        }
        for k in 0..16u32 {
            idx.extend([0, first + k, first + (k + 1) % 16]);
        }
        // the inner face (z +0.5): one texel
        let first = pos.len() as u32;
        for k in 0..16 {
            let (x, y) = ring(k);
            pos.push(at(x, y, 0.5));
            uvs.push(uv(INNER));
        }
        for k in 1..15u32 {
            idx.extend([first, first + k + 1, first + k]);
        }
        // the tread: 16 quads, u 0 at the inner edge and 15 at the outer, v 35 on even corners and 32 on odd
        let first = pos.len() as u32;
        for k in 0..16 {
            let (x, y) = ring(k);
            let v = if k % 2 == 0 { 35 } else { 32 };
            pos.push(at(x, y, 0.5));
            uvs.push(uv([0, v]));
            pos.push(at(x, y, -0.5));
            uvs.push(uv([15, v]));
        }
        for k in 0..16u32 {
            let (a, b) = (first + 2 * k, first + 2 * ((k + 1) % 16));
            idx.extend([a, a + 1, b + 1, a, b + 1, b]);
        }
        let count = idx.len() as u32;
        let mesh = set.meshes.len() as u32;
        set.meshes.push(Mesh {
            name: format!("gt1 wheel {w}"),
            positions: positions(pos),
            normals: None,
            uvs: Some(uvs),
            colors: None,
            extra: Vec::new(),
            indices: indices(idx),
            ranges: vec![DrawRange {
                first: 0,
                count,
                material: mat,
                band: 0,
            }],
        });
        set.parts
            .push(instance("tyre", mesh, c.map(f64::from), wheel_frame(c[0]), None));
        out.push(set.parts.len() as u32 - 1);
    }
    out
}

fn texture(name: String, indices: Vec<u8>, palettes: Vec<Vec<[u8; 4]>>) -> Texture {
    Texture {
        name,
        width: 256,
        height: 256,
        mips: false,
        pixels: Pixels::Palette {
            bits: 4,
            indices,
            palettes,
        },
    }
}

/// Builds a car's drawing records from its day pair and, when it has one, its lit-lamp pair.
pub fn drawing(day: &PairFiles, night: Option<&PairFiles>) -> Result<CarDrawing, Error> {
    let tex = Ctex::parse(day.texture).map_err(|e| Error(format!("{}: {}", day.texture_name, e.0)))?;
    let model = Model::parse(day.model).map_err(|e| Error(format!("{} model: {}", day.texture_name, e.0)))?;
    let n = tex.paints.len();
    let mut palettes = sub_palettes(&tex);
    let mut textures = Vec::new();
    let mut night_parts = None;
    if let Some(np) = night {
        let ntex = Ctex::parse(np.texture).map_err(|e| Error(format!("{}: {}", np.texture_name, e.0)))?;
        let nmodel = Model::parse(np.model).map_err(|e| Error(format!("{} model: {}", np.texture_name, e.0)))?;
        let npals = sub_palettes(&ntex);
        let tref = if ntex.bitmap == tex.bitmap {
            let first = palettes.len() as u16;
            palettes.extend(npals);
            TexRef {
                texture: 0,
                palette: first,
            }
        } else {
            textures.push(texture(
                format!("{} bitmap", np.texture_name),
                ntex.bitmap.clone(),
                npals,
            ));
            TexRef { texture: 1, palette: 0 }
        };
        night_parts = Some((nmodel, ntex.paints.len(), tref));
    }
    textures.insert(
        0,
        texture(format!("{} bitmap", day.texture_name), tex.bitmap.clone(), palettes),
    );
    let unit = 1.0 / 4096.0;
    // the file's wheel point is the tire's outer face: the wheel is centered half its width inboard of it
    let tyre: Vec<WheelSize> = (0..4)
        .map(|w| {
            let c = model.wheels[w];
            let ax = if w < 2 { 0 } else { 2 };
            let width = i32::from(model.wheel_sizes[ax]);
            let x = if c[0] < 0 {
                i32::from(c[0]) + width / 2
            } else {
                i32::from(c[0]) - width / 2
            };
            (
                [x as f32 * unit, f32::from(c[1]) * unit, -f32::from(c[2]) * unit],
                f32::from(model.wheel_sizes[ax + 1]) * unit,
                width as f32 * unit,
            )
        })
        .collect();
    let day_ref = TexRef { texture: 0, palette: 0 };
    let mut body = mesh_set(&model, day_ref, n, &textures[0])?;
    let tyre_parts = add_wheels(&mut body, &tyre, day_ref, n, &textures[0]);
    let night_set = match &night_parts {
        Some((m, np, t)) => {
            let tx = textures
                .get(t.texture as usize)
                .ok_or_else(|| Error(format!("{}: no night texture", day.texture_name)))?;
            let mut s = mesh_set(m, *t, *np, tx)?;
            add_wheels(&mut s, &tyre, *t, *np, tx);
            Some(s)
        }
        None => None,
    };
    let wheels = tyre
        .iter()
        .zip(&tyre_parts)
        .enumerate()
        .map(|(w, (t, &p))| Wheel {
            place: w as u8,
            centre: t.0,
            radius_m: Some(t.1),
            parts: vec![p],
        })
        .collect();
    let lods = model
        .lod_table
        .iter()
        .map(|e| LodSwitch {
            distance_m: None,
            rule: 1,
            raw: i64::from(e[1]),
        })
        .collect();
    let paints = (0..n)
        .map(|p| Paint {
            name: format!("paint {p}"),
            code: tex.codes.chars().nth(p).map(String::from).unwrap_or_default(),
            variant: p as u32 + 1,
        })
        .collect();
    let s = model.wheel_sizes.map(|x| f64::from(x) / 4096.0);
    Ok(CarDrawing {
        visual: Visual {
            lods,
            body,
            paints,
            wheels,
            lights: Vec::new(),
            night: night_set,
            placement: None,
        },
        textures: TexSet { textures },
        tires: [[s[0], s[1]], [s[2], s[3]]],
    })
}
