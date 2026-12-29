//! A GT1 course's sky dome from BG.DAT: entry `2n + 1` the `@(#)GT-SKY` model,
//! entry `2n` its TIM bundle, `n` the course record's sky byte (`byte 0 & 0x7F`; GTMAIN `8002ADA4` -> `8001C688`).
//!
//! * The model: a 0x38-byte header (0x10 / 0x14 the backdrop fills, 0x24 the vertex count, 0x28 u16[8] face counts
//!   per list F3 F4 G3 G4 FT3 FT4 GT3 GT4), 8-byte vertices (x, y, z, 0), two byte-identical face sets (one per
//!   frame buffer; the first is read), a face being w0, w1 and one GPU packet, then u32 n and n 16-byte TIM names.
//! * Indices: v0 = w0 bits 0-11, v1 = bits 12-23, bit 24 the ordering-table choice; v2 = w1 bits 0-11, quads v3 =
//!   bits 12-23 (GPU slots 0, 1, 2, 3; quads drawn 0-1-2 and 1-3-2).
//! * Textured packets as the resolver `8001C498` / `8001C170` makes them: the CLUT field (+0x0E) names a TIM of
//!   the list, which gives the CLUT and the page and depth; the tpage field keeps only the blend bits; u and v are
//!   inside the TIM (the resolver adds its place in the page).
//! * Draw order (`8001A79C`): faces with w0 bit 24 clear, then those with it set (the textured faces: clouds over
//!   the gradient), each in reverse file order (the ordering table's links), as GT2's `.bso` draw.
//! * Positions: camera-centered, GT2's `.bso` units (1/64 m; Polyphony's `gv_sky` is GT1 sky 6 with x negated),
//!   in OVol's world frame by [`super::to_ovol`] (z negated), the group's one instance [`Placement::CameraCentred`].
//!
//! Materials: two-sided, no depth write, no PS1 sort (the dome draws first, behind everything); semi-transparent
//! faces (code bit 1) blend by the tpage's blend bits (the clouds subtract); textured faces raw (code bit 0) take a
//! neutral color.

use std::collections::BTreeMap;

use ovol::format::Error;
use ovol::models::records::course::Group;
use ovol::models::records::material::{Alpha, Blend, Material, Sampler, VertexColor, Wrap};
use ovol::models::records::mesh::{DrawRange, Mesh};
use ovol::models::records::model::{Instance, Placement};
use ovol::models::records::texture::{TexRef, Texture};

use super::gtps::Rd;
use super::tex::{self, Textures};
use super::to_ovol;
use crate::draw::car::{colors, indices, positions};

/// GT2's `.bso` vertex unit: 64 a meter.
const SKY_UNIT: f32 = 64.0;
/// Packet words per list (tag included): F3 F4 G3 G4 FT3 FT4 GT3 GT4.
const WORDS: [usize; 8] = [5, 6, 7, 9, 8, 10, 10, 13];
const HEADER: usize = 0x38;

/// The parsed `@(#)GT-SKY` model.
pub struct SkyModel {
    /// The fills above and below the horizon (GPU fill words' r, g, b).
    pub fills: ([u8; 3], [u8; 3]),
    pub vertices: Vec<[i16; 3]>,
    /// (list 0..7, w0, w1, the packet words) in file order, the first face set.
    pub faces: Vec<(usize, u32, u32, Vec<u32>)>,
    /// The TIM names the textured faces' CLUT field indexes.
    pub names: Vec<String>,
}

impl SkyModel {
    pub fn parse(d: &[u8]) -> Result<SkyModel, Error> {
        if d.get(..10) != Some(b"@(#)GT-SKY") {
            return Err(Error("not a @(#)GT-SKY file".into()));
        }
        let r = Rd(d);
        let rgb = |o: usize| -> Result<[u8; 3], Error> { Ok([r.u8(o)?, r.u8(o + 1)?, r.u8(o + 2)?]) };
        let fills = (rgb(0x10)?, rgb(0x14)?);
        let nv = r.u32(0x24)? as usize;
        if nv.saturating_mul(8) > d.len() {
            return Err(Error(format!("GT-SKY: {nv} vertices")));
        }
        let vertices = (0..nv)
            .map(|i| {
                let o = HEADER + 8 * i;
                Ok([r.i16(o)?, r.i16(o + 2)?, r.i16(o + 4)?])
            })
            .collect::<Result<Vec<_>, Error>>()?;
        let counts = (0..8)
            .map(|li| r.u16(0x28 + 2 * li).map(usize::from))
            .collect::<Result<Vec<_>, Error>>()?;
        let set_len: usize = counts.iter().zip(WORDS).map(|(n, w)| n * (8 + 4 * w)).sum();
        let mut o = HEADER + 8 * nv;
        let mut faces = Vec::new();
        for (li, (&n, w)) in counts.iter().zip(WORDS).enumerate() {
            for _ in 0..n {
                let (w0, w1) = (r.u32(o)?, r.u32(o + 4)?);
                let p = (0..w).map(|k| r.u32(o + 8 + 4 * k)).collect::<Result<Vec<_>, _>>()?;
                faces.push((li, w0, w1, p));
                o += 8 + 4 * w;
            }
        }
        // the second face set (the other frame buffer's copy)
        let second = d
            .get(o..o + set_len)
            .ok_or_else(|| Error("GT-SKY: second face set past the end".into()))?;
        if second != &d[HEADER + 8 * nv..o] {
            return Err(Error("GT-SKY: the two face sets differ".into()));
        }
        o += set_len;
        let nn = r.u32(o)? as usize;
        let names = (0..nn)
            .map(|k| {
                let b = d
                    .get(o + 4 + 16 * k..o + 20 + 16 * k)
                    .ok_or_else(|| Error("GT-SKY: name past the end".into()))?;
                Ok(b.iter().take_while(|&&c| c != 0).map(|&c| char::from(c)).collect())
            })
            .collect::<Result<Vec<String>, Error>>()?;
        if o + 4 + 16 * nn != d.len() {
            return Err(Error(format!(
                "GT-SKY: names end at {:#x}, the file at {:#x}",
                o + 4 + 16 * nn,
                d.len()
            )));
        }
        Ok(SkyModel {
            fills,
            vertices,
            faces,
            names,
        })
    }
}

/// Per list: the packet word of each GPU slot's color and of its UV.
fn slots(li: usize) -> ([Option<usize>; 4], [Option<usize>; 4]) {
    match li {
        0 | 1 => ([Some(1); 4], [None; 4]),
        2 => ([Some(1), Some(3), Some(5), None], [None; 4]),
        3 => ([Some(1), Some(3), Some(5), Some(7)], [None; 4]),
        4 => ([Some(1); 4], [Some(3), Some(5), Some(7), None]),
        5 => ([Some(1); 4], [Some(3), Some(5), Some(7), Some(9)]),
        6 => ([Some(1), Some(4), Some(7), None], [Some(3), Some(6), Some(9), None]),
        _ => (
            [Some(1), Some(4), Some(7), Some(10)],
            [Some(3), Some(6), Some(9), Some(12)],
        ),
    }
}

/// The built sky: the resident group (its draw ranges numbering materials from `first_material`), its materials and
/// textures (texture numbers from `first_texture`).
pub struct Sky {
    pub group: Group,
    pub materials: Vec<Material>,
    pub textures: Vec<Texture>,
    /// Textured faces whose TIM is not in the bundle (drawn untextured).
    pub misses: usize,
}

/// (texture and palette, semi-transparent, blend bits, raw).
type Key = (Option<(u32, u16)>, bool, u16, bool);

fn blend(bits: u16) -> (Blend, &'static str) {
    match bits & 3 {
        0 => (Blend::Average, "average"),
        1 => (Blend::Add, "add"),
        2 => (Blend::Subtract, "subtract"),
        _ => (Blend::AddQuarter, "add quarter"),
    }
}

fn material(key: Key, first_texture: u32) -> Material {
    let (t, semi, bits, raw) = key;
    let (mode, mode_name) = blend(bits);
    let mut name = match t {
        Some((t, p)) => format!("sky texture {} palette {p}", t + first_texture),
        None => "sky vertex color".to_string(),
    };
    if semi {
        name += &format!(" {mode_name}");
    }
    if raw {
        name += " raw";
    }
    Material {
        name,
        base_color: [1.0; 4],
        texture: t.map(|(texture, palette)| TexRef {
            texture: texture + first_texture,
            palette,
        }),
        variants: Vec::new(),
        paint_slot: None,
        gloss: None,
        metal: None,
        clear_coat: None,
        sampler: Sampler::Nearest,
        wrap: [Wrap::Clamp; 2],
        alpha: if semi {
            Alpha::Blend { mode, stp: t.is_some() }
        } else if t.is_some() {
            Alpha::Clip { cutoff: 0.25 }
        } else {
            Alpha::Opaque
        },
        vertex_color: if t.is_some() {
            VertexColor::Ps1
        } else {
            VertexColor::Modulate
        },
        double_sided: true,
        depth_write: Some(false),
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

/// Builds sky `n` from its model and TIM bundle (BG.DAT entries `2n + 1`, `2n`).
pub fn build(n: u8, model: &SkyModel, bundle: &[u8], first_material: u32, first_texture: u32) -> Result<Sky, Error> {
    let (tims, vram) = tex::bundle(bundle)?;
    let by_name: BTreeMap<&str, usize> = tims.iter().enumerate().map(|(k, t)| (t.name.as_str(), k)).collect();
    let mut texs = Textures::new(&tims, &vram);
    let mut misses = 0;
    // the game's draw order: w0 bit 24 clear, then set, each in reverse file order
    let mut order: Vec<usize> = (0..model.faces.len())
        .rev()
        .filter(|&i| model.faces[i].1 & 1 << 24 == 0)
        .collect();
    order.extend(
        (0..model.faces.len())
            .rev()
            .filter(|&i| model.faces[i].1 & 1 << 24 != 0),
    );
    let (mut pos, mut col, mut uv, mut idx) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut keys: Vec<Key> = Vec::new();
    let mut ranges: Vec<DrawRange> = Vec::new();
    let mut any_uv = false;
    for fi in order {
        let (li, w0, w1, p) = &model.faces[fi];
        let li = *li;
        let quad = li % 2 == 1;
        let textured = li >= 4;
        let word = |k: usize| p.get(k).copied().unwrap_or(0);
        let code = word(1) >> 24;
        let (semi, raw) = (code & 2 != 0, textured && code & 1 != 0);
        let (cw, uw) = slots(li);
        let n = if quad { 4 } else { 3 };
        let vi = [w0 & 0xFFF, (w0 >> 12) & 0xFFF, w1 & 0xFFF, (w1 >> 12) & 0xFFF];
        let corner_uv: Vec<[u8; 2]> = (0..n)
            .map(|s| uw[s].map(|k| [word(k) as u8, (word(k) >> 8) as u8]).unwrap_or([0, 0]))
            .collect();
        let blend_bits = if textured {
            (word(uw[1].unwrap_or(0)) >> 21) as u16 & 3
        } else {
            0
        };
        // the resolver: the TIM the CLUT field names gives the CLUT, page and depth; u, v move by its place
        let (t, uvs) = if textured {
            let tim = model
                .names
                .get((word(3) >> 16) as usize)
                .and_then(|nm| by_name.get(nm.as_str()))
                .map(|&k| &tims[k]);
            match tim {
                Some(tim) => {
                    let depth: u16 = match tim.bits {
                        4 => 0,
                        8 => 1,
                        _ => 2,
                    };
                    let [x, y, ..] = tim.rect;
                    let tpage = (x / 64) | (y / 256) << 4 | depth << 7;
                    let tpw = 16 / u16::from(tim.bits);
                    let (du, dv) = ((x % 64) * tpw, y % 256);
                    let clut = tim.clut.map(|c| (c[0] / 16) | (c[1] & 511) << 6).unwrap_or(0);
                    let page_uv: Vec<[u8; 2]> = corner_uv
                        .iter()
                        .map(|c| [c[0].wrapping_add(du as u8), c[1].wrapping_add(dv as u8)])
                        .collect();
                    match texs.place(tpage, clut, &page_uv, false) {
                        Some((r, uvs)) => (Some((r.texture, r.palette)), uvs),
                        None => {
                            misses += 1;
                            (None, vec![[0.0; 2]; n])
                        }
                    }
                }
                None => {
                    misses += 1;
                    (None, vec![[0.0; 2]; n])
                }
            }
        } else {
            (None, vec![[0.0; 2]; n])
        };
        let key: Key = (t, semi, if semi { blend_bits } else { 0 }, raw);
        let mat = match keys.iter().position(|k| *k == key) {
            Some(m) => m,
            None => {
                keys.push(key);
                keys.len() - 1
            }
        } as u32;
        any_uv |= t.is_some();
        let base = pos.len() as u32;
        for s in 0..n {
            let v = model.vertices.get(vi[s] as usize).copied().unwrap_or([0; 3]);
            pos.push(to_ovol(v.map(i32::from)).map(|c| c as f32 / SKY_UNIT));
            col.push(if raw {
                [128.0 / 255.0, 128.0 / 255.0, 128.0 / 255.0, 1.0]
            } else {
                let w = cw[s].map(word).unwrap_or(0x80_8080);
                let f = |sh: u32| ((w >> sh) & 255) as f32 / 255.0;
                [f(0), f(8), f(16), 1.0]
            });
            uv.push(uvs[s]);
        }
        let tri: &[u32] = if quad { &[0, 1, 2, 1, 3, 2] } else { &[0, 1, 2] };
        // runs of one material, in draw order
        match ranges.last_mut() {
            Some(r) if r.material == first_material + mat => r.count += tri.len() as u32,
            _ => ranges.push(DrawRange {
                first: idx.len() as u32,
                count: tri.len() as u32,
                material: first_material + mat,
                band: 0,
            }),
        }
        idx.extend(tri.iter().map(|k| base + k));
    }
    let mesh = Mesh {
        name: format!("sky {n}"),
        positions: positions(pos),
        normals: None,
        uvs: any_uv.then_some(uv),
        colors: Some(colors(col)),
        extra: Vec::new(),
        indices: indices(idx),
        ranges,
    };
    let instance = Instance {
        name: format!("sky {n}"),
        mesh: 0,
        origin: [0.0; 3],
        linear: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        variant: 0,
        tint: [1.0; 4],
        flags: 0,
        layer: 0,
        placement: Placement::CameraCentred,
        lod: None,
        extras: String::new(),
    };
    Ok(Sky {
        group: Group {
            name: "sky".into(),
            meshes: vec![mesh],
            instances: vec![instance],
        },
        materials: keys.into_iter().map(|k| material(k, first_texture)).collect(),
        textures: texs.textures(),
        misses,
    })
}
