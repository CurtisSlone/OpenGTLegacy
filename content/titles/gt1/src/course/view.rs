//! A GT1 course's drawing straight from its course file and TIM bundle, in meters and OVol's world frame (every
//! position's z negated, [`super::to_ovol`]; see the module's "Frame"):
//!
//! * each section's high mesh, one mesh placed at the section's origin (`section NNN`), positions (x, height, -y) /
//!   256 m from it; the billboards as two crossed vertical quads (the game turns one quad to the camera);
//! * each trackside instance's level-0 model (`object G.K`: group, index), placed as GT1 places it (GTMAIN
//!   `8002F254`: position + Rot(ry, rx, rz) diag(sx, sy, sz) v) seen through the z mirror: the model's points z
//!   negated, the position z negated and the matrix [`linear`]; model units 2^(shift - 12) / 65536 m;
//! * faces grouped by (texture and palette, ordering-table bias, cull bit), a material each. Track faces keep the
//!   file's corner order, models too (turned the other way round, as GT2's view of the same data, they
//!   show their backs to the track); with z negated both show their stored front (the road's top seen from
//!   above, counterclockwise on the screen: `front_ccw`), so the cull bit culls only back faces.
//!
//! Vertex colors: a textured face's color word as raw / 255 under [`VertexColor::Ps1`] (0x80 neutral), or white
//! when its GPU code says raw texture; an untextured face's color absolute. Not drawn: the low meshes (rear-view
//! mirror), the glows, the instances' farther LOD levels, the level-1 (half-size) textures.

use std::collections::BTreeMap;

use ovol::models::records::material::{Alpha, Material, Ps1Sort, Sampler, SortRule, VertexColor, Wrap};
use ovol::models::records::mesh::{DrawRange, Mesh};
use ovol::models::records::model::{Instance, Placement};
use ovol::models::records::texture::{TexRef, Texture};

use super::gtps::{self, CourseFile, Face};
use super::physics::{STEPS, UNITS};
use super::tex::Textures;
use super::to_ovol;
use crate::draw::car::{colors, indices, positions};

/// Model faces' sort codes (track faces use 0-3, billboards 255).
const MODEL_NEAR: u8 = 0x10;
const MODEL_FAR: u8 = 0x11;
const BILLBOARD: u8 = 255;

/// A material's key: (texture and palette, sort code, cull bit).
type Key = (Option<(u32, u16)>, u8, bool);

#[derive(Default)]
struct Prim {
    pos: Vec<[f32; 3]>,
    col: Vec<[f32; 4]>,
    uv: Vec<[f32; 2]>,
    idx: Vec<u32>,
}

impl Prim {
    fn vert(&mut self, p: [f32; 3], c: [f32; 4], uv: [f32; 2]) -> u32 {
        self.pos.push(p);
        self.col.push(c);
        self.uv.push(uv);
        (self.pos.len() - 1) as u32
    }
}

/// A placed mesh before the cells: the mesh, where it is, and the section it belongs to (None: the nearest).
pub struct Placed {
    pub instance: Instance,
    pub mesh: usize,
    pub section: Option<usize>,
    /// A trackside object's group (the sections say which they draw).
    pub group: Option<usize>,
}

/// The built view.
pub struct View {
    pub meshes: Vec<Mesh>,
    pub placed: Vec<Placed>,
    pub materials: Vec<Material>,
    pub textures: Vec<Texture>,
    /// Faces whose texels lie in no single TIM (drawn untextured).
    pub texture_misses: usize,
    /// Textures only billboards draw from.
    pub billboard_only: Vec<u32>,
}

struct Builder<'a> {
    tex: Textures<'a>,
    keys: BTreeMap<Key, usize>,
    materials: Vec<Material>,
}

/// A color word as a vertex color: textured faces raw / 255 (white when raw texture), untextured absolute.
fn color(w: u32, textured: bool) -> [f32; 4] {
    if textured && (w >> 24) & 1 != 0 {
        return [1.0; 4];
    }
    let f = |s: u32| ((w >> s) & 255) as f32 / 255.0;
    [f(0), f(8), f(16), 1.0]
}

fn corner_colors(f: &Face, n: usize, textured: bool) -> Vec<[f32; 4]> {
    let first = f.c.first().copied().unwrap_or(0x80_8080);
    // the GPU code (top byte of the first word) says raw texture for every corner
    let raw = first & 0x0100_0000;
    (0..n)
        .map(|k| color((f.c.get(k).copied().unwrap_or(first) & 0x00FF_FFFF) | raw, textured))
        .collect()
}

fn tris(n: usize) -> &'static [usize] {
    if n == 4 { &[0, 1, 2, 0, 2, 3] } else { &[0, 1, 2] }
}

fn sort_of(sort: u8, cull: bool) -> Ps1Sort {
    let (rule, bias) = match sort {
        MODEL_NEAR => (SortRule::Nearest, 0.0),
        MODEL_FAR => (SortRule::Corners, 12.0),
        _ => (SortRule::Corners, 2.0 * f32::from(sort)),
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

impl Builder<'_> {
    /// The material of a key, made at its first use.
    fn material(&mut self, key: Key) -> u32 {
        let next = self.materials.len();
        let k = *self.keys.entry(key).or_insert(next);
        if k == next {
            let (t, sort, cull) = key;
            let c = if cull { " cull" } else { "" };
            self.materials.push(Material {
                name: match t {
                    Some((t, p)) => format!("texture {t} palette {p} sort {sort}{c}"),
                    None => format!("vertex color sort {sort}{c}"),
                },
                base_color: [1.0; 4],
                texture: t.map(|(texture, palette)| TexRef { texture, palette }),
                variants: Vec::new(),
                paint_slot: None,
                gloss: None,
                metal: None,
                clear_coat: None,
                sampler: Sampler::Nearest,
                wrap: [Wrap::Clamp; 2],
                alpha: if t.is_some() {
                    Alpha::Clip { cutoff: 0.25 }
                } else {
                    Alpha::Opaque
                },
                vertex_color: if t.is_some() {
                    VertexColor::Ps1
                } else {
                    VertexColor::Modulate
                },
                double_sided: !cull,
                depth_write: None,
                reflection: None,
                emissive: None,
                alt: None,
                light: None,
                draw_layer: 0,
                layer_kind: None,
                ps1_sort: (sort != BILLBOARD).then(|| sort_of(sort, cull)),
                course: None,
                gs: None,
                self_lit: false,
                when_braking: None,
            });
        }
        k as u32
    }

    /// A face's texture: (key part, corner UVs), or untextured.
    fn texture(
        &mut self,
        tpage: u16,
        clut: u16,
        uv: &[[u8; 2]],
        n: usize,
        billboard: bool,
    ) -> (Option<(u32, u16)>, Vec<[f32; 2]>) {
        match self.tex.place(tpage, clut, &uv[..n.min(uv.len())], billboard) {
            Some((r, uvs)) => (Some((r.texture, r.palette)), uvs),
            None => (None, vec![[0.0; 2]; n]),
        }
    }

    /// The groups as one mesh: each group's vertices after the last, a draw range each.
    fn mesh(&mut self, name: String, groups: BTreeMap<Key, Prim>) -> Mesh {
        let (mut pos, mut col, mut uv, mut idx, mut ranges) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let mut any_uv = false;
        for (key, p) in groups.into_iter().filter(|(_, p)| !p.idx.is_empty()) {
            let base = pos.len() as u32;
            any_uv |= key.0.is_some();
            ranges.push(DrawRange {
                first: idx.len() as u32,
                count: p.idx.len() as u32,
                material: self.material(key),
                band: 0,
            });
            idx.extend(p.idx.iter().map(|i| i + base));
            pos.extend(p.pos);
            col.extend(p.col);
            uv.extend(p.uv);
        }
        Mesh {
            name,
            positions: positions(pos),
            normals: None,
            uvs: any_uv.then_some(uv),
            colors: Some(colors(col)),
            extra: Vec::new(),
            indices: indices(idx),
            ranges,
        }
    }

    /// A section's high mesh, positions in meters from the section origin.
    fn track(&mut self, c: &CourseFile, m: &gtps::Mesh) -> BTreeMap<Key, Prim> {
        // stored (x, y, height): OVol (x, height, -y)
        let tx = |v: &[i16; 3]| to_ovol([v[0], v[2], v[1]].map(i32::from)).map(|x| x as f32 / STEPS as f32);
        let vertex = |k: u16| m.vertices.get(usize::from(k)).copied().unwrap_or([0; 3]);
        let mut groups: BTreeMap<Key, Prim> = BTreeMap::new();
        for (li, list) in m.lists.iter().enumerate() {
            let textured = gtps::is_textured(li);
            for f in list {
                let n = f.v.len();
                let cols = corner_colors(f, n, textured);
                let (t, uvs) = match f.tex.and_then(|i| c.textures.get(usize::from(i))).filter(|_| textured) {
                    Some(e) => self.texture(e.tpage, e.clut, &e.uv, n, false),
                    None => (None, vec![[0.0; 2]; n]),
                };
                let p = groups.entry((t, f.sort, f.cull)).or_default();
                let base: Vec<u32> = (0..n).map(|k| p.vert(tx(&vertex(f.v[k])), cols[k], uvs[k])).collect();
                p.idx.extend(tris(n).iter().map(|&k| base[k]));
            }
        }
        for bb in &m.billboards {
            let Some(e) = bb.tex.and_then(|i| c.textures.get(usize::from(i))) else {
                continue;
            };
            let (t, uvs) = self.texture(e.tpage, e.clut, &e.uv, 4, true);
            let p = groups.entry((t, BILLBOARD, false)).or_default();
            let col = color(bb.c, true);
            let (x, y, z, hw, h) = (
                f32::from(bb.x),
                f32::from(bb.y),
                f32::from(bb.z),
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
                    let s = STEPS as f32;
                    let i = p.vert([q[k][0] / s, q[k][2] / s, (0.0 - q[k][1]) / s], col, uvs[k]);
                    p.idx.push(i);
                }
            }
        }
        groups
    }

    /// A model, positions in meters (model axes, z negated).
    fn model(&mut self, m: &gtps::Mesh) -> BTreeMap<Key, Prim> {
        let s = 2f32.powi(i32::from(m.shift.unwrap_or(22)) - 12) / UNITS as f32;
        let tx = |v: &[i16; 3]| to_ovol(v.map(i32::from)).map(|x| x as f32 * s);
        let vertex = |k: u16| m.vertices.get(usize::from(k)).copied().unwrap_or([0; 3]);
        let mut groups: BTreeMap<Key, Prim> = BTreeMap::new();
        for (li, list) in m.lists.iter().enumerate() {
            let textured = gtps::is_textured(li);
            for f in list {
                let n = f.v.len();
                let cols = corner_colors(f, n, textured);
                let (t, uvs) = match (textured, f.tpage, f.clut, &f.uv) {
                    (true, Some(tp), Some(cl), Some(uv)) => self.texture(tp, cl, uv, n, false),
                    _ => (None, vec![[0.0; 2]; n]),
                };
                let p = groups
                    .entry((t, if f.far { MODEL_FAR } else { MODEL_NEAR }, f.cull))
                    .or_default();
                let base: Vec<u32> = (0..n).map(|k| p.vert(tx(&vertex(f.v[k])), cols[k], uvs[k])).collect();
                // the file's corner order, as the track's: with z negated the stored front faces the road (turned
                // the other way round, every board, stand and building showed its back to the track)
                p.idx.extend(tris(n).iter().map(|&k| base[k]));
            }
        }
        for bb in &m.billboards {
            let Some(w) = bb.uvw else { continue };
            let (clut, tpage) = ((w[0] >> 16) as u16, (w[1] >> 16) as u16);
            let uv4 = [w[0] as u16, w[1] as u16, w[2] as u16, (w[2] >> 16) as u16].map(|x| [x as u8, (x >> 8) as u8]);
            let (t, uvs) = self.texture(tpage, clut, &uv4, 4, true);
            let p = groups.entry((t, BILLBOARD, false)).or_default();
            let col = color(bb.c, true);
            let (x, y, z, hw, h) = (
                f32::from(bb.x),
                f32::from(bb.y),
                f32::from(bb.z),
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
                    let i = p.vert([q[k][0] * s, q[k][1] * s, (0.0 - q[k][2]) * s], col, uvs[k]);
                    p.idx.push(i);
                }
            }
        }
        groups
    }
}

/// GT1's instance placement (GTMAIN `8002F254`: Rot(ry, rx, rz) diag(sx, sy, sz) / 4096) seen through the z mirror
/// M = diag(1, 1, -1) that takes GT1's frame to OVol's: Rot(-ry, -rx, rz) diag(sx, sy, sz), GT2's matrix form
/// (Rot(a = -ry, b = rx, c = rz), ovl0 `8001F784`), applied to the model's points z negated (M v). Returns the
/// columns.
pub fn linear(rot: [i16; 3], scale: [i16; 4]) -> [[f32; 3]; 3] {
    let ang = |v: i16| f64::from(v) * std::f64::consts::TAU / 4096.0;
    let (a, b, c) = (ang(-rot[1]), ang(-rot[0]), ang(rot[2]));
    let (sa, ca, sb, cb, sc, cc) = (a.sin(), a.cos(), b.sin(), b.cos(), c.sin(), c.cos());
    let r = [
        [ca * cc - sa * sb * sc, -ca * sc - sa * sb * cc, sa * cb],
        [cb * sc, cb * cc, sb],
        [-sa * cc - ca * sb * sc, sa * sc - ca * sb * cc, ca * cb],
    ];
    let s = [0, 1, 2].map(|k| f64::from(scale[k]) / 4096.0);
    std::array::from_fn(|col| std::array::from_fn(|row| (r[row][col] * s[col]) as f32))
}

fn instance(name: String, mesh: u32, origin: [f64; 3], linear: [[f32; 3]; 3]) -> Instance {
    Instance {
        name,
        mesh,
        origin,
        linear,
        variant: 0,
        tint: [1.0; 4],
        flags: 0,
        layer: 0,
        placement: Placement::World,
        lod: None,
        extras: String::new(),
    }
}

const IDENTITY: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// Builds the view of a course file from its TIM bundle.
pub fn view(c: &CourseFile, tims: &[super::tex::Tim], vram: &super::tex::Vram) -> View {
    let mut b = Builder {
        tex: Textures::new(tims, vram),
        keys: BTreeMap::new(),
        materials: Vec::new(),
    };
    let (mut meshes, mut placed) = (Vec::new(), Vec::new());
    for (si, s) in c.sections.iter().enumerate() {
        let g = b.track(c, &s.hi);
        if g.values().all(|p| p.idx.is_empty()) {
            continue;
        }
        let name = format!("section {si:03}");
        meshes.push(b.mesh(name.clone(), g));
        let o = to_ovol(s.origin()).map(|x| f64::from(x) / UNITS);
        placed.push(Placed {
            instance: instance(name, (meshes.len() - 1) as u32, o, IDENTITY),
            mesh: meshes.len() - 1,
            section: Some(si),
            group: None,
        });
    }
    let mut model_mesh: BTreeMap<u32, Option<usize>> = BTreeMap::new();
    for (gi, group) in c.instance_groups.iter().enumerate() {
        for (ii, inst) in group.iter().enumerate() {
            let Some(&[_, model]) = usize::try_from(inst.object)
                .ok()
                .and_then(|o| c.objects.get(o))
                .and_then(|l| l.first())
            else {
                continue;
            };
            let mesh = *model_mesh.entry(model).or_insert_with(|| {
                let m = c.models.get(model as usize)?;
                let g = b.model(m);
                if g.values().all(|p| p.idx.is_empty()) {
                    return None;
                }
                meshes.push(b.mesh(format!("model {model}"), g));
                Some(meshes.len() - 1)
            });
            let Some(mesh) = mesh else { continue };
            let o = to_ovol(inst.pos).map(|x| f64::from(x) / UNITS);
            placed.push(Placed {
                instance: instance(
                    format!("object {gi}.{ii}"),
                    mesh as u32,
                    o,
                    linear(inst.rot, inst.scale),
                ),
                mesh,
                section: None,
                group: Some(gi),
            });
        }
    }
    let textures = b.tex.textures();
    View {
        meshes,
        placed,
        materials: b.materials,
        billboard_only: (0..textures.len() as u32)
            .filter(|t| !b.tex.by_faces.contains(t))
            .collect(),
        textures,
        texture_misses: b.tex.misses,
    }
}
