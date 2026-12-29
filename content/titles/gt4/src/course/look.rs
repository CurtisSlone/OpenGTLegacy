//! The course look (`Course.look` and the extra resident groups): what GT4's race
//! renderer draws from the course file beyond the course model and the sky
//! (the block layouts are GT3 Revisited's course.md, checked
//! on GT4's files there). Facts only, read from the course file's sections:
//!
//! * `Vls0` 0x08 (main) and 0x0C (mirror): the visibility grids ([`vis_grid`]);
//! * `GTFX` 0x74 with Env0's lamp types +0xC60: the lamp glows, when Env0 flag bit 21 is set ([`glows`]);
//! * `BLBd` 0x78: the billboards, when Env0 +0xF30 bit 0 is set, as a view of upright quads ([`billboards`]);
//! * `MDLS` 0x58 (the backdrop) and 0x44 (the set drawn after the cars): views like the sky's ([`set_view`]).

use ovol::format::Error;
use ovol::models::records::course::{Glow, GlowKind, VisGrid};
use ovol::models::records::material::{Alpha, Blend};

use crate::draw::gs;
use crate::draw::mdls::{Set, f32at, tex1, u16at, u32at};
use crate::draw::view::{File, Prim, VMat, VMesh, VNode, View};

/// The main view's visibility grid.
pub const SLOT_LIST_MAIN: usize = 0x08 / 4;
/// The rear-view mirror's visibility grid.
pub const SLOT_LIST_MIRROR: usize = 0x0C / 4;
/// The set GT4 draws after the cars (`RacePS2Base::render_after`; three photo stages).
pub const SLOT_AFTER_CARS: usize = 0x44 / 4;
/// The backdrop (drawn first, depth cleared after it).
pub const SLOT_BACKDROP: usize = 0x58 / 4;
/// The lamp glows.
pub const SLOT_GTFX: usize = 0x74 / 4;
/// The billboards.
pub const SLOT_BLBD: usize = 0x78 / 4;

/// Env0 flag bit 21: the `GTFX` lamp glows are drawn.
const ENV_GLOWS: u32 = 1 << 21;
/// The most entries a list of these blocks plausibly holds.
const MAX: usize = 1 << 20;

fn tag(b: &[u8], t: &[u8; 4]) -> bool {
    b.get(..4) == Some(t.as_slice())
}

/// A `Vls0` grid (GT4 `VisionList::getVoronoi`): +0x10 u16 nx, +0x12 u16 nz, +0x14 the offset of nx x nz cell
/// offsets (z rows), +0x18 / +0x1C the grid's corner x / z, +0x20 / +0x24 its size, +0x28 / +0x2C 1 / size. A cell is
/// a zero-ended list of point offsets; a point is {u32 offset of a model list, f32 x, y, z}; a model list is u16 n,
/// then n u16 model numbers. Offsets from the block's tag. None: not a `Vls0` block or an empty grid.
pub fn vis_grid(b: &[u8]) -> Result<Option<VisGrid>, Error> {
    if !tag(b, b"Vls0") {
        return Ok(None);
    }
    let (nx, nz) = (u16at(b, 0x10)?, u16at(b, 0x12)?);
    let n = usize::from(nx) * usize::from(nz);
    if n == 0 {
        return Ok(None);
    }
    let cells_at = u32at(b, 0x14)? as usize;
    let mut g = VisGrid {
        cells_xz: [nx, nz],
        origin: [f32at(b, 0x18)?, f32at(b, 0x1C)?],
        extent: [f32at(b, 0x20)?, f32at(b, 0x24)?],
        inverse: [f32at(b, 0x28)?, f32at(b, 0x2C)?],
        ..VisGrid::default()
    };
    let mut point_of: std::collections::HashMap<usize, u32> = std::collections::HashMap::new();
    let mut list_of: std::collections::HashMap<usize, u32> = std::collections::HashMap::new();
    for c in 0..n {
        let mut o = u32at(b, cells_at + 4 * c)? as usize;
        let mut cell = Vec::new();
        loop {
            let p = u32at(b, o)? as usize;
            if p == 0 {
                break;
            }
            if cell.len() >= MAX {
                return Err(Error(format!("Vls0 cell {c}: no end")));
            }
            o += 4;
            let pi = match point_of.get(&p) {
                Some(&i) => i,
                None => {
                    let lo = u32at(b, p)? as usize;
                    let li = match list_of.get(&lo) {
                        Some(&i) => i,
                        None => {
                            let k = usize::from(u16at(b, lo)?);
                            let l = (0..k)
                                .map(|j| u16at(b, lo + 2 + 2 * j))
                                .collect::<Result<Vec<_>, _>>()?;
                            g.lists.push(l);
                            let i = g.lists.len() as u32 - 1;
                            list_of.insert(lo, i);
                            i
                        }
                    };
                    g.points
                        .push((li, [f32at(b, p + 4)?, f32at(b, p + 8)?, f32at(b, p + 12)?]));
                    let i = g.points.len() as u32 - 1;
                    point_of.insert(p, i);
                    i
                }
            };
            cell.push(pi);
        }
        g.cells.push(cell);
    }
    Ok(Some(g))
}

/// The lamp glows: `GTFX` (+0x10 u32 has a table, +0x14 its offset: u32 list count, then list offsets, 0 empty; list
/// i holds course model i's lamps: u32 n, then n 32-byte lamps {u32 kind, f32 x 3 place, f32 x 3 facing, f32 blink
/// phase}) with Env0's eight lamp kinds (+0xC60 + 0x40 k: color, intensity, glow, halo, halo gain, exponent,
/// attenuation x 3, farthest distance, occlusion, blink period). Empty when Env0 flag bit 21 is clear (GT4 draws
/// none) or the block holds none.
pub fn glows(gtfx: &[u8], env: &[u8]) -> Result<(Vec<Glow>, Vec<GlowKind>), Error> {
    if !tag(gtfx, b"GTFX") || !tag(env, b"Env0") || u32at(env, 0x10)? & ENV_GLOWS == 0 || u32at(gtfx, 0x10)? == 0 {
        return Ok((Vec::new(), Vec::new()));
    }
    let t = u32at(gtfx, 0x14)? as usize;
    let n = u32at(gtfx, t)? as usize;
    if n > MAX {
        return Err(Error(format!("GTFX: {n} lists")));
    }
    let mut out = Vec::new();
    for i in 0..n {
        let o = u32at(gtfx, t + 4 + 4 * i)? as usize;
        if o == 0 {
            continue;
        }
        let k = u32at(gtfx, o)? as usize;
        if k > MAX {
            return Err(Error(format!("GTFX list {i}: {k} lamps")));
        }
        let model = u16::try_from(i).map_err(|_| Error(format!("GTFX list {i}: model past u16")))?;
        for j in 0..k {
            let p = o + 4 + 32 * j;
            let v = |q: usize| -> Result<[f32; 3], Error> {
                Ok([f32at(gtfx, q)?, f32at(gtfx, q + 4)?, f32at(gtfx, q + 8)?])
            };
            let kind = u32at(gtfx, p)?;
            out.push(Glow {
                kind: u8::try_from(kind)
                    .ok()
                    .filter(|&x| x < 8)
                    .ok_or_else(|| Error(format!("GTFX list {i} lamp {j}: kind {kind}")))?,
                model,
                at: v(p + 4)?,
                facing: v(p + 16)?,
                phase: f32at(gtfx, p + 28)?,
            });
        }
    }
    if out.is_empty() {
        return Ok((out, Vec::new()));
    }
    let kinds = (0..8)
        .map(|k| {
            let o = 0xC60 + 0x40 * k;
            let f = |x: usize| f32at(env, o + x);
            Ok(GlowKind {
                color: [f(0)?, f(4)?, f(8)?],
                intensity: f(0xC)?,
                glow: f(0x10)?,
                halo: f(0x14)?,
                halo_gain: f(0x18)?,
                exponent: f(0x1C)?,
                attenuation: [f(0x20)?, f(0x24)?, f(0x28)?],
                max_m: f(0x2C)?,
                occlusion: f(0x30)?,
                blink_s: f(0x34)?,
            })
        })
        .collect::<Result<Vec<_>, Error>>()?;
    Ok((out, kinds))
}

/// The billboards' view (`BLBd`, drawn when Env0 +0xF30 bit 0 is set; GT4 `BillboardSet__render`): +0x10 u32 list
/// count, +0x14 u32 type count, +0x18 the list offsets (list i: course model i's billboards), +0x1C an embedded
/// `Tex1`, +0x24 the types {f32 half width, f32 height, offset of 4 UVs, offset of 4 RGBA} (corners left top, left
/// bottom, right top, right bottom), +0x28 a texture-set table (0 on every GT4 file). A list: u32 n, then n 16-byte
/// {u16 type, u16 texture (1-based in the `Tex1`), f32 x, y, z: the bottom center}.
///
/// One mesh per (type, texture): an upright quad from its bottom center, the corners' colors (0x80 = 1.0, under the
/// GS scale in the base color), added (`#A`), two-sided; one node per billboard at its place, named `m<model>.bb<k>`
/// with extras `{"gt4_model":<model>}`. None: no billboards drawn.
pub fn billboards(b: &[u8], env: &[u8]) -> Result<Option<View>, Error> {
    if !tag(b, b"BLBd") || !tag(env, b"Env0") {
        return Ok(None);
    }
    let main = env.len() >= 0xF34 && u32at(env, 0xF30)? & 1 != 0;
    let (nl, nt) = (u32at(b, 0x10)? as usize, u32at(b, 0x14)? as usize);
    if !main || nl == 0 || nt == 0 {
        return Ok(None);
    }
    if nl > MAX || nt > MAX || u32at(b, 0x28)? != 0 {
        return Err(Error(format!(
            "BLBd: {nl} lists, {nt} types, set table {:#x}",
            u32at(b, 0x28)?
        )));
    }
    let (lists_at, tex_at, types_at) = (
        u32at(b, 0x18)? as usize,
        u32at(b, 0x1C)? as usize,
        u32at(b, 0x24)? as usize,
    );
    struct Ty {
        hw: f32,
        h: f32,
        uv: [[f32; 2]; 4],
        rgba: [[u8; 4]; 4],
    }
    let mut types = Vec::with_capacity(nt);
    for t in 0..nt {
        let o = types_at + 16 * t;
        let (uv, c) = (u32at(b, o + 8)? as usize, u32at(b, o + 12)? as usize);
        let mut ty = Ty {
            hw: f32at(b, o)?,
            h: f32at(b, o + 4)?,
            uv: [[0.0; 2]; 4],
            rgba: [[0; 4]; 4],
        };
        for k in 0..4 {
            ty.uv[k] = [f32at(b, uv + 8 * k)?, f32at(b, uv + 8 * k + 4)?];
            let px = b
                .get(c + 4 * k..c + 4 * k + 4)
                .ok_or_else(|| Error(format!("BLBd type {t}: colors past the block")))?;
            ty.rgba[k] = [px[0], px[1], px[2], px[3]];
        }
        types.push(ty);
    }
    let set = tex1(b, tex_at)?;
    let gsm = set.gs(b);
    let mut v = View::default();
    let mut tex_of: std::collections::BTreeMap<u16, Option<usize>> = std::collections::BTreeMap::new();
    let mut mesh_of: std::collections::BTreeMap<(u16, u16), usize> = std::collections::BTreeMap::new();
    let mut kids = Vec::new();
    for i in 0..nl {
        let o = u32at(b, lists_at + 4 * i)? as usize;
        if o == 0 {
            continue;
        }
        let n = u32at(b, o)? as usize;
        if n > MAX {
            return Err(Error(format!("BLBd list {i}: {n} billboards")));
        }
        for k in 0..n {
            let e = o + 4 + 16 * k;
            let (kind, texture) = (u16at(b, e)?, u16at(b, e + 2)?);
            let ty = types
                .get(usize::from(kind))
                .filter(|_| kind & 0x8000 == 0)
                .ok_or_else(|| Error(format!("BLBd list {i}: type {kind:#x}")))?;
            let at = [f32at(b, e + 4)?, f32at(b, e + 8)?, f32at(b, e + 12)?];
            let mat = *tex_of.entry(texture).or_insert_with(|| {
                let pic = usize::from(texture)
                    .checked_sub(1)
                    .and_then(|t| set.entries.get(t))
                    .map(|&e| gs::picture(&gsm, e));
                let img = pic.map(|pic| {
                    v.files.push(File {
                        name: format!("bb_t{texture:03}"),
                        pic,
                    });
                    v.images.push(v.files.len() - 1);
                    v.images.len() - 1
                });
                let mut m = VMat::new(
                    format!("gt4:billboard:t{texture:03}#A"),
                    img,
                    None,
                    Alpha::Blend {
                        mode: Blend::Add,
                        stp: false,
                    },
                );
                m.base_color = [GS_SCALE, GS_SCALE, GS_SCALE, 1.0];
                m.double_sided = true;
                m.wrap = usize::from(texture).checked_sub(1).map_or(m.wrap, |t| set.wrap(t));
                v.materials.push(m);
                Some(v.materials.len() - 1)
            });
            let Some(mat) = mat else { continue };
            let mi = *mesh_of.entry((kind, texture)).or_insert_with(|| {
                let (w, h) = (ty.hw, ty.h);
                let p = Prim {
                    pos: vec![[-w, h, 0.0], [-w, 0.0, 0.0], [w, h, 0.0], [w, 0.0, 0.0]],
                    col: ty
                        .rgba
                        .iter()
                        .map(|c| {
                            let f = |x: u8| f32::from(x) / 255.0;
                            [f(c[0]), f(c[1]), f(c[2]), (f32::from(c[3]) / 128.0).min(1.0)]
                        })
                        .collect(),
                    uv: ty.uv.to_vec(),
                    idx: vec![0, 1, 2, 2, 1, 3],
                    material: mat,
                    ..Prim::default()
                };
                v.meshes.push(VMesh {
                    name: format!("billboard{kind}.t{texture:03}"),
                    prims: vec![p],
                });
                v.meshes.len() - 1
            });
            v.nodes.push(VNode {
                name: format!("m{i}.bb{k}"),
                mesh: Some(mi),
                translation: Some(at.map(f64::from)),
                extras: format!("{{\"gt4_model\":{i}}}"),
                ..VNode::default()
            });
            kids.push(v.nodes.len() - 1);
        }
    }
    if kids.is_empty() {
        return Ok(None);
    }
    v.nodes.push(VNode {
        name: "billboards".into(),
        children: kids,
        ..VNode::default()
    });
    v.root = v.nodes.len() - 1;
    Ok(Some(v))
}

/// The GS color scale in a material's base color (0x80 = 1.0).
const GS_SCALE: f32 = 255.0 / 128.0;

/// A model set slot (`MDLS`: the backdrop 0x58, the after-cars set 0x44) as a view like the sky's (every model, two
/// sided), its nodes `<prefix><model>` with extras `{"gt4_model":<model>}`.
pub fn set_view(bytes: &[u8], name: &str, prefix: &str) -> Result<View, Error> {
    let set = Set::course(bytes.to_vec()).map_err(|e| Error(format!("{name}: {}", e.0)))?;
    crate::draw::view::mdls_view(&set, name, prefix, true).map_err(|e| Error(format!("{name}: {}", e.0)))
}

#[cfg(test)]
mod tests;
