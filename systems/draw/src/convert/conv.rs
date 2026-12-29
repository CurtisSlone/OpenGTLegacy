//! The converter both loaders share: one mesh instance in, one draw item out. In: a renderer, the item's look, its
//! `TexSet` and, per instance, its materials table, mesh and placement. Out: renderer meshes, materials and
//! textures, and the item appended to a [`Drawable`] with its passes, sprite turn and braking variant. Meshes are
//! cached by (space, mesh, variant); the spaces are the `SPACE_` constants. Materials are built in the child
//! module `material`.

use std::collections::HashMap;

use engine_render::{
    AlphaMode, BlendMode, Cull, DrawItem, Filter, Image, Layer, Mat4, MaterialDesc, MaterialId, MeshData, MeshId,
    Range, Renderer, TextureId, Vertex, VertexColorMode, Wrap,
};
use ovol::models::records::car::LitMaterial;
use ovol::models::records::draw::{MeshFacts, NativeState, SetFacts};
use ovol::models::records::material::{self as m, Material};
use ovol::models::records::mesh::{Colors, Indices, Mesh, Positions};
use ovol::models::records::model::{Instance, Placement};
use ovol::models::records::texture::TexSet;

use super::LookOverrides;
use crate::DrawError;
use crate::drawable::{Drawable, ItemState, ItemVariant, Pass, PassKind, Report, Sprite, SpriteTurn};
use crate::look::{Look, PassLook};
use crate::program::gt4 as gt4p;
use crate::wheels::Hub;

mod material;

/// Mesh cache spaces: a car's set, the course's shared meshes, the current cell's own, a resident group's own.
pub(super) const SPACE_BODY: u32 = 0;
pub(super) const SPACE_SHARED: u32 = 1;
pub(super) const SPACE_CELL: u32 = 2;
pub(super) const SPACE_GROUP: u32 = 3;
/// A course's ground pieces laid under the road ([`crate::underlay`]): one per instance.
pub(super) const SPACE_UNDER: u32 = u32::MAX - 1;
/// A car's body-set wheel parts drawn with its night set (their own meshes: the night set's indices are another
/// list's; past the courses' group spaces).
pub(super) const SPACE_BODY_WHEELS: u32 = u32::MAX;

/// The instance flag bit of a braking car (`Alt::when_flag`; the same bit in every title's records).
const BRAKING_FLAG: u32 = 1;

/// A built mesh: its id, its triangles, and the passes over it (each a mesh of its own).
#[derive(Clone, Debug)]
pub(super) struct Built {
    id: MeshId,
    tris: u64,
    passes: Vec<(MeshId, PassLook)>,
    /// Its braking variant (None: no range changes when the car brakes, or not built yet).
    braking: Option<MeshId>,
}

/// A built material: its id and the pass the look draws over its ranges.
#[derive(Clone, Debug)]
pub(super) struct BuiltMat {
    id: MaterialId,
    pass: Option<(MaterialId, PassLook)>,
}

/// Whether every range of `mesh` draws with an added blend (a lamp glow).
fn additive(mats: &[Material], mesh: &Mesh) -> bool {
    !mesh.ranges.is_empty()
        && mesh.ranges.iter().all(|r| {
            mats.get(r.material as usize).is_some_and(|m| {
                matches!(
                    m.alpha,
                    m::Alpha::Blend {
                        mode: m::Blend::Add | m::Blend::AddQuarter,
                        ..
                    }
                )
            })
        })
}

/// The soft lamp glow image, 256 x 256: GT2's glow profile (255 at the center falling to about 130 at the rim)
/// times a smooth roll-off from 0.4 of the radius to 0 at the rim. It replaces GT2's 64 x 64 disc, which has a
/// hard edge and 4-bit steps.
pub fn soft_glow_image() -> Image {
    const N: usize = 256;
    let mut rgba = Vec::with_capacity(N * N * 4);
    for y in 0..N {
        for x in 0..N {
            let (dx, dy) = (
                (x as f32 + 0.5) / N as f32 * 2.0 - 1.0,
                (y as f32 + 0.5) / N as f32 * 2.0 - 1.0,
            );
            let r = (dx * dx + dy * dy).sqrt();
            let orig = 1.0 - 0.48 * r.min(1.0);
            let t = ((r - 0.4) / 0.6).clamp(0.0, 1.0);
            let v = orig * (1.0 - t * t * (3.0 - 2.0 * t));
            let b = (v * 255.0).round() as u8;
            rgba.extend_from_slice(&[b, b, b, 255]);
        }
    }
    Image {
        width: N as u32,
        height: N as u32,
        rgba,
    }
}

/// The part of a GT2 car that shows its wheel's picture.
pub(super) const HUB_PART: &str = "hub";

/// The converter's state for one item: the renderer, the look, the caller's settings and the caches of what is
/// built.
pub(super) struct Conv<'r, 't> {
    /// The soft lamp glow's material (made at the first glow).
    soft_glow: Option<MaterialId>,
    pub(super) r: &'r mut dyn Renderer,
    /// The item's look: the title's own rules.
    look: &'static dyn Look,
    texset: Option<&'t TexSet>,
    /// The mesh set's lighting materials per paint (a car's `paint_lighting`), None: none.
    pub(super) paint_lighting: Option<&'t [Vec<LitMaterial>]>,
    /// Cars are lit by the frame's light; courses are drawn with their own colors (pre-lit).
    lit_frame: bool,
    two_sided: bool,
    /// The caller's changes to the look's rules (cars).
    pub(super) overrides: LookOverrides,
    /// The shop wheel laid over the hub's picture, and whether the part being placed is a hub.
    pub(super) hub: Option<Hub>,
    pub(super) on_hub: bool,
    /// The car's pictures with the wheel on, and the mask that goes with it.
    hub_textures: HashMap<(u32, u16), Option<TextureId>>,
    /// The state the materials being built are for (the braking variant's or the item's own).
    braking: bool,
    /// The drawn set's drawing facts and the car's state table (None: the plain path).
    pub(super) facts: Option<(&'t [NativeState], &'t SetFacts)>,
    textures: HashMap<(u32, u16), Option<TextureId>>,
    /// The every-texel light mask, once made ([`Conv::full_mask`]).
    full_mask: Option<TextureId>,
    /// A course look's light per material (empty: none; [`crate::course_shade::course_mats`]).
    pub(super) course_mats: Vec<Option<crate::course_shade::CourseMat>>,
    /// A course is being converted: its items are the ground (`DrawItem::ground`) and its flat blended ranges ground
    /// decals ([`flat`]).
    pub(super) ground: bool,
    /// Added ranges are weighted by their alpha (GT3's and GT4's courses: the GS adds `Cs x As`).
    pub(super) weighted_add: bool,
    pub(super) materials: HashMap<MatKey, Option<BuiltMat>>,
    pub(super) meshes: HashMap<(u32, u32, u32), Option<Built>>,
    pub(super) report: Report,
}

/// A built material's key: (index, variant, band, braking, the program's alpha key, the range's draw layer, a ground
/// decal's range).
pub(super) type MatKey = (u32, u32, u16, bool, u64, i8, bool);

impl<'r, 't> Conv<'r, 't> {
    pub(super) fn new(
        r: &'r mut dyn Renderer,
        look: &'static dyn Look,
        texset: Option<&'t TexSet>,
        lit: bool,
        two_sided: bool,
    ) -> Self {
        Conv {
            soft_glow: None,
            r,
            look,
            texset,
            paint_lighting: None,
            lit_frame: lit,
            two_sided,
            overrides: LookOverrides::default(),
            hub: None,
            on_hub: false,
            hub_textures: HashMap::new(),
            braking: false,
            facts: None,
            textures: HashMap::new(),
            full_mask: None,
            course_mats: Vec::new(),
            ground: false,
            weighted_add: false,
            materials: HashMap::new(),
            meshes: HashMap::new(),
            report: Report::default(),
        }
    }

    /// The soft lamp glow's material: the soft image added, GT2's doubled vertex colors (the glow's 3 x 3 Gouraud
    /// colors), no depth write.
    fn soft_glow(&mut self) -> Result<MaterialId, DrawError> {
        if let Some(m) = self.soft_glow {
            return Ok(m);
        }
        let tex = self.r.create_texture(&soft_glow_image(), false)?;
        let m = self.r.create_material(&MaterialDesc {
            texture: Some(tex),
            filter: Filter::Linear,
            wrap: [Wrap::Clamp; 2],
            alpha: AlphaMode::Blend {
                mode: BlendMode::Add,
                stp: false,
            },
            vertex_color: VertexColorMode::Double,
            cull: Cull::None,
            depth_write: Some(false),
            lit: false,
            ..MaterialDesc::default()
        })?;
        self.report.note("lamp glows drawn with the soft glow image");
        self.soft_glow = Some(m);
        Ok(m)
    }

    /// Places `inst`; its item's index in `out` (None when its mesh draws nothing). Its passes and its braking
    /// variant go with it into `out`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn place(
        &mut self,
        mats: &[Material],
        key: (u32, u32),
        mesh: &Mesh,
        inst: &Instance,
        variant: u32,
        layers: Option<&[i8]>,
        out: &mut Drawable,
    ) -> Result<Option<usize>, DrawError> {
        let ck = (key.0, key.1, variant);
        let got = match self.meshes.get(&ck) {
            Some(g) => g.clone(),
            None => {
                let mf = match self.facts {
                    Some((_, f)) if key.0 == SPACE_BODY => Some(
                        f.meshes
                            .get(key.1 as usize)
                            .ok_or_else(|| DrawError::Invalid(format!("mesh {}: no drawing facts", mesh.name)))?,
                    ),
                    _ => None,
                };
                let g = self.mesh(mats, mesh, mf, variant, layers)?;
                self.meshes.insert(ck, g.clone());
                g
            }
        };
        let Some(built) = got else { return Ok(None) };
        let t = transform(inst);
        let turn = match inst.placement {
            Placement::SpriteYaw => Some(SpriteTurn::Yaw),
            Placement::SpriteScreen => Some(SpriteTurn::Screen),
            _ => None,
        };
        let follow = match inst.placement {
            Placement::World | Placement::SpriteYaw | Placement::SpriteScreen => false,
            Placement::CameraCentred => true,
            p => {
                self.report.note(format!("placement {p:?}: drawn as World"));
                false
            }
        };
        if follow {
            out.follow_camera.push(out.items.len());
        } else {
            let (lo, hi) = mesh_bounds(mesh);
            if lo[0] <= hi[0] {
                for c in 0..8 {
                    let p = [
                        if c & 1 == 0 { lo[0] } else { hi[0] },
                        if c & 2 == 0 { lo[1] } else { hi[1] },
                        if c & 4 == 0 { lo[2] } else { hi[2] },
                    ];
                    let w = engine_render::mat4_transform_point(&t, p);
                    let b = out.bounds.get_or_insert((w, w));
                    for (a, v) in w.iter().enumerate() {
                        b.0[a] = b.0[a].min(*v);
                        b.1[a] = b.1[a].max(*v);
                    }
                }
            }
        }
        if inst.tint != [1.0; 4] {
            self.report.note("instance tint applied");
        }
        let item = out.items.len();
        // a lamp glow (a screen sprite drawn added) with the soft glow image
        let soft = if turn == Some(SpriteTurn::Screen) && additive(mats, mesh) {
            Some(self.soft_glow()?)
        } else {
            None
        };
        out.items.push(DrawItem {
            tint: inst.tint,
            layer: if follow { Layer::Sky } else { Layer::Scene },
            material: soft,
            ground: self.ground && !follow,
            ..DrawItem::new(built.id, t)
        });
        if let Some(turn) = turn {
            out.sprites.push(Sprite { item, turn });
        }
        out.triangles += built.tris;
        for (mesh, p) in built.passes {
            out.passes.push(Pass {
                item,
                kind: PassKind::Reflection,
                mesh,
                material: p.material,
                strength: p.strength,
            });
        }
        if let Some(mesh) = built.braking {
            out.variants.push(ItemVariant {
                item,
                state: ItemState::Braking,
                mesh,
            });
        }
        Ok(Some(item))
    }

    /// The mesh with its ranges' materials for `variant`, the passes over it and its braking variant; None when
    /// it draws nothing.
    fn mesh(
        &mut self,
        mats: &[Material],
        mesh: &Mesh,
        mf: Option<&MeshFacts>,
        variant: u32,
        layers: Option<&[i8]>,
    ) -> Result<Option<Built>, DrawError> {
        let (vertices, indices) = self.geometry(mesh)?;
        let (ranges, tris, passes) = self.ranges(mats, mesh, mf, variant, layers, indices.len())?;
        if mesh.ranges.is_empty() && !indices.is_empty() {
            self.report.note("mesh with indices and no draw ranges: not drawn");
        }
        if ranges.is_empty() {
            return Ok(None);
        }
        // the braking variant: built when a range's material changes while the car brakes (its alt texture, or a
        // look that draws other packets then)
        let changes = mesh.ranges.iter().any(|dr| {
            mats.get(dr.material as usize).is_some_and(|m| {
                m.when_braking.is_some() || m.alt.as_ref().is_some_and(|a| a.when_flag & BRAKING_FLAG != 0)
            })
        });
        let braking = if changes {
            self.braking = true;
            let r = self.ranges(mats, mesh, mf, variant, layers, indices.len());
            self.braking = false;
            let (bk, _, _) = r?;
            self.report.note("mesh braking variant (brake lamps) built");
            Some(self.r.create_mesh(&MeshData {
                vertices: vertices.clone(),
                indices: indices.clone(),
                ranges: bk,
            })?)
        } else {
            None
        };
        // each pass: the ranges it covers, one mesh per pass material
        let mut pass_meshes = Vec::new();
        for (pm, look, rs) in passes {
            let id = self.r.create_mesh(&MeshData {
                vertices: vertices.clone(),
                indices: indices.clone(),
                ranges: rs
                    .into_iter()
                    .map(|(first, count)| Range {
                        first,
                        count,
                        material: pm,
                    })
                    .collect(),
            })?;
            pass_meshes.push((id, look));
        }
        let id = self.r.create_mesh(&MeshData {
            vertices,
            indices,
            ranges,
        })?;
        Ok(Some(Built {
            id,
            tris,
            passes: pass_meshes,
            braking,
        }))
    }

    /// A mesh's vertices and indices for the renderer.
    pub(super) fn geometry(&mut self, mesh: &Mesh) -> Result<(Vec<Vertex>, Vec<u32>), DrawError> {
        let pos = positions(&mesh.positions);
        let n = pos.len();
        let normals = match &mesh.normals {
            Some(ns)
                if ns.len() == n
                    && ns
                        .iter()
                        .all(|v| (0.9..1.1).contains(&(v[0] * v[0] + v[1] * v[1] + v[2] * v[2]))) =>
            {
                Some(ns)
            }
            Some(_) => {
                self.report
                    .note("mesh normals not unit length (sort points or bad): face normals used");
                None
            }
            None => None,
        };
        let uvs = mesh.uvs.as_ref().filter(|u| u.len() == n);
        if mesh.uvs.as_ref().is_some_and(|u| u.len() != n) {
            self.report.note("mesh uvs count differs from positions: ignored");
        }
        let colors: Option<Vec<[u8; 4]>> = match &mesh.colors {
            Some(Colors::U8(c)) if c.len() == n => Some(c.clone()),
            Some(Colors::F32(c)) if c.len() == n => Some(
                c.iter()
                    .map(|v| std::array::from_fn(|k| (v[k].clamp(0.0, 1.0) * 255.0).round() as u8))
                    .collect(),
            ),
            Some(_) => {
                self.report.note("mesh colors count differs from positions: ignored");
                None
            }
            None => None,
        };
        let vertices: Vec<Vertex> = (0..n)
            .map(|k| Vertex {
                position: pos[k],
                normal: normals.map(|v| v[k]).unwrap_or([0.0; 3]),
                uv: uvs.map(|u| u[k]).unwrap_or([0.0; 2]),
                color: colors.as_ref().map(|c| c[k]).unwrap_or([255; 4]),
            })
            .collect();
        let indices: Vec<u32> = match &mesh.indices {
            Indices::U16(v) => v.iter().map(|&i| i as u32).collect(),
            Indices::U32(v) => v.clone(),
        };
        if let Some(i) = indices.iter().find(|&&i| i as usize >= n) {
            return Err(DrawError::Invalid(format!(
                "mesh {}: index {i} past its {n} vertices",
                mesh.name
            )));
        }
        Ok((vertices, indices))
    }

    /// The mesh's ranges with their materials in the current state, its triangles, and its passes: (the pass
    /// material, the look's pass, the ranges it covers).
    #[allow(clippy::type_complexity)]
    fn ranges(
        &mut self,
        mats: &[Material],
        mesh: &Mesh,
        mf: Option<&MeshFacts>,
        variant: u32,
        layers: Option<&[i8]>,
        n_indices: usize,
    ) -> Result<(Vec<Range>, u64, Vec<(MaterialId, PassLook, Vec<(u32, u32)>)>), DrawError> {
        let mut ranges = Vec::new();
        let mut tris = 0u64;
        let mut passes: Vec<(MaterialId, PassLook, Vec<(u32, u32)>)> = Vec::new();
        // (a course's corners, for its flat ranges)
        let corners = self.ground.then(|| (positions(&mesh.positions), indices_of(mesh)));
        for (k, dr) in mesh.ranges.iter().enumerate() {
            if dr.count % 3 != 0 || dr.first as u64 + dr.count as u64 > n_indices as u64 {
                return Err(DrawError::Invalid(format!(
                    "mesh {}: range {}+{} of {} indices",
                    mesh.name, dr.first, dr.count, n_indices
                )));
            }
            let mat = mats.get(dr.material as usize).ok_or_else(|| {
                DrawError::Invalid(format!(
                    "mesh {}: material {} past {}",
                    mesh.name,
                    dr.material,
                    mats.len()
                ))
            })?;
            // The program's alpha rule for the range, from its draws' facts
            let program = match (self.facts, mf) {
                (Some((states, f)), Some(mf)) => {
                    let (Some(rf), Some(matf)) = (mf.ranges.get(k), f.materials.get(dr.material as usize)) else {
                        return Err(DrawError::Invalid(format!(
                            "mesh {}: range {k} without facts",
                            mesh.name
                        )));
                    };
                    Some(
                        gt4p::range_alpha(states, matf, rf)
                            .map_err(|e| DrawError::Invalid(format!("mesh {} range {k}: {e}", mesh.name)))?,
                    )
                }
                _ => None,
            };
            // the range's own draw layer, added to its material's: the course draw facts (`Cell.draw` /
            // `Course.resident_draw`, the program's order within a plane; GT3 and GT4 courses)
            let range_layer = layers.and_then(|l| l.get(k)).copied().unwrap_or(0);
            if range_layer != 0 {
                self.report
                    .note("course draw order: a range a draw layer over its material's");
            }
            let decal = corners.as_ref().is_some_and(|(p, i)| flat(p, i, dr.first, dr.count));
            if let Some(m) = self.material(dr.material, mat, variant, dr.band, program, range_layer, decal)? {
                ranges.push(Range {
                    first: dr.first,
                    count: dr.count,
                    material: m.id,
                });
                tris += dr.count as u64 / 3;
                if let Some((pm, look)) = m.pass {
                    match passes.iter_mut().find(|p| p.0 == pm) {
                        Some(p) => p.2.push((dr.first, dr.count)),
                        None => passes.push((pm, look, vec![(dr.first, dr.count)])),
                    }
                }
            }
        }
        Ok((ranges, tris, passes))
    }
}

/// The share of a range's area that must face up or down for it to be flat ([`flat`]).
const FLAT_SHARE: f32 = 0.85;

/// Whether the faces of the range at `first`, `count` (indices) lie flat: their area-weighted |normal y| at least
/// [`FLAT_SHARE`]. A course's shadows and road paint lie on the ground; its fences, glass and trees stand up.
fn flat(pos: &[[f32; 3]], idx: &[u32], first: u32, count: u32) -> bool {
    let Some(tris) = idx.get(first as usize..(first as usize).saturating_add(count as usize)) else { return false };
    let (mut up, mut all) = (0.0f32, 0.0f32);
    for t in tris.chunks_exact(3) {
        let [Some(a), Some(b), Some(c)] = [0, 1, 2].map(|k| pos.get(t[k] as usize)) else { return false };
        let n = math_cross(sub3(*b, *a), sub3(*c, *a));
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        up += n[1].abs();
        all += len;
    }
    all > 0.0 && up >= FLAT_SHARE * all
}

fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn math_cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// A mesh's indices as u32.
fn indices_of(mesh: &Mesh) -> Vec<u32> {
    match &mesh.indices {
        Indices::U16(v) => v.iter().map(|&i| u32::from(i)).collect(),
        Indices::U32(v) => v.clone(),
    }
}

/// A mesh's positions as f32 triples (quantized ones scaled and offset).
pub(crate) fn positions(p: &Positions) -> Vec<[f32; 3]> {
    match p {
        Positions::F32(v) => v.clone(),
        Positions::Q16 { offset, scale, data } => data
            .iter()
            .map(|q| std::array::from_fn(|a| offset[a] + scale[a] * q[a] as f32))
            .collect(),
    }
}

/// The lowest and highest corner of a mesh's positions (lowest above highest: no positions).
pub(super) fn mesh_bounds(mesh: &Mesh) -> ([f32; 3], [f32; 3]) {
    let mut lo = [f32::MAX; 3];
    let mut hi = [f32::MIN; 3];
    for p in positions(&mesh.positions) {
        for a in 0..3 {
            lo[a] = lo[a].min(p[a]);
            hi[a] = hi[a].max(p[a]);
        }
    }
    (lo, hi)
}

/// `world = origin + linear * local` as a matrix.
pub(super) fn transform(i: &Instance) -> Mat4 {
    let l = &i.linear;
    [
        [l[0][0], l[0][1], l[0][2], 0.0],
        [l[1][0], l[1][1], l[1][2], 0.0],
        [l[2][0], l[2][1], l[2][2], 0.0],
        [i.origin[0] as f32, i.origin[1] as f32, i.origin[2] as f32, 1.0],
    ]
}
