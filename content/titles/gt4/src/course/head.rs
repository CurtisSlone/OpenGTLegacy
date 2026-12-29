//! A course's drawing records from its loaded views:
//! the course head, its cells and its texture set.
//!
//! * The views loaded as the earlier port's glTF loader did ([`crate::draw::scene::load`]) and put one after the other
//!   (course model, then sky): textures, materials and meshes appended.
//! * Each placed mesh by its node: the sky's nodes go to the resident group `sky`, drawn camera-centered; the walls
//!   node is not drawn; every other one goes to the cell of its place along the route ([`CELL_M`] of route a cell;
//!   the place is the route point nearest the center of its world bounds).
//! * A mesh placed in more than one cell is shared (the head holds it); the others live in their cell, in the order
//!   their cell first places them.
//! * Levels: near (to [`NEAR_M`]) and far (to [`FAR_M`]); a node named `#lod=FROM,TO` is level 1 when FROM > 0,
//!   else 0; others every level.

use std::collections::{BTreeMap, BTreeSet};

use ovol::format::Error;

use ovol::models::records::course::{Cell, CellDrawFacts, CellInfo, Course, Group, MaterialLight};
use ovol::models::records::material::Material;
use ovol::models::records::mesh::Mesh;
use ovol::models::records::model::{Instance, LodSwitch, Names, Placement, SHARED};
use ovol::models::records::texture::TexSet;

use super::physics::Section;
use super::view::{FAR_M, NEAR_M};
use crate::draw::scene::{self, Scene};
use crate::draw::view::View;

/// The drawing cells' length along the route (meters).
pub const CELL_M: f64 = 250.0;

/// The drawing records of a course.
pub struct Drawing {
    pub course: Course,
    pub cells: Vec<Cell>,
    pub textures: TexSet,
    /// Per material of the head: how the course's light and fog reach it.
    pub light: Vec<MaterialLight>,
    /// What the course order did ([`course_order`]).
    pub order_note: String,
}

/// The route as points with their distance from the start: where a placed mesh is along the course.
struct Route {
    length_m: f64,
    points: Vec<([f32; 3], f64)>,
}

impl Route {
    fn dist_of(&self, p: [f64; 3]) -> f64 {
        let d2 = |q: &[f32; 3]| (f64::from(q[0]) - p[0]).powi(2) + (f64::from(q[2]) - p[2]).powi(2);
        self.points
            .iter()
            .min_by(|a, b| d2(&a.0).total_cmp(&d2(&b.0)))
            .map_or(0.0, |x| x.1)
    }
    fn cells(&self) -> usize {
        ((self.length_m / CELL_M).ceil() as usize).max(1)
    }
    fn cell_of(&self, p: [f64; 3]) -> usize {
        ((self.dist_of(p).rem_euclid(self.length_m.max(1.0)) / CELL_M) as usize).min(self.cells() - 1)
    }
}

/// What a placed mesh is to the course.
enum Role {
    Cell,
    Resident(&'static str),
    Skip,
}

/// A placed mesh of the combined scenes: (scene, instance).
type Placed = (usize, usize);

fn lod_of(node: &str) -> Option<u8> {
    let (_, range) = node.split_once("#lod=")?;
    let from: f32 = range.split(',').next()?.parse().ok()?;
    Some(u8::from(from > 0.0))
}

fn bounds(p: &[[f32; 3]]) -> ([f32; 3], [f32; 3]) {
    let mut b = ([f32::MAX; 3], [f32::MIN; 3]);
    for v in p {
        for (a, x) in v.iter().enumerate() {
            b.0[a] = b.0[a].min(*x);
            b.1[a] = b.1[a].max(*x);
        }
    }
    b
}

/// The course head of `id` (route `length_m` long, `sections` its route), its cells and textures from its views:
/// the course model and, when the course has one, the sky; then `extra`, each a resident group of its own by its
/// label (`backdrop`, `after-cars`, `billboards`: the course look, [`super::look`]). Every material's light in
/// [`Drawing::light`]: the sky's and the backdrop's [`MaterialLight::Sky`], the rest [`MaterialLight::Prelit`].
pub fn build(
    id: &str,
    length_m: f64,
    sections: &[Section],
    course: &View,
    sky: Option<&View>,
    extra: &[(&'static str, &View)],
) -> Result<Drawing, Error> {
    let mut scenes: Vec<(&'static str, Scene)> = vec![("course", scene::load(course))];
    if let Some(s) = sky {
        scenes.push(("sky", scene::load(s)));
    }
    for (label, v) in extra {
        scenes.push((*label, scene::load(v)));
    }
    // the scenes one after the other: textures, materials and meshes
    let (mut tex, mut mats) = (Vec::new(), Vec::new());
    let mut mesh_base = Vec::new();
    let mut mat_base = Vec::new();
    let mut nmesh = 0usize;
    for (_, s) in &scenes {
        let t0 = tex.len();
        mat_base.push(mats.len());
        mesh_base.push(nmesh);
        nmesh += s.meshes.len();
        tex.extend(s.textures.iter().cloned());
        for m in &s.materials {
            let mut m = m.clone();
            m.texture = m.texture.map(|t| t + t0);
            m.variants = m.variants.iter().map(|t| t + t0).collect();
            m.alt = m.alt.map(|(t, v)| (t + t0, v.iter().map(|x| x + t0).collect()));
            mats.push(m);
        }
    }
    let (textures, map) = scene::textures(&tex, &mats);
    let materials: Vec<Material> = mats.iter().map(|m| scene::material(m, &map, false)).collect();
    let mut light = vec![MaterialLight::Prelit; mats.len()];
    for (k, (label, _)) in scenes.iter().enumerate() {
        if matches!(*label, "sky" | "backdrop") {
            let end = mat_base.get(k + 1).copied().unwrap_or(mats.len());
            for l in &mut light[mat_base[k]..end] {
                *l = MaterialLight::Sky;
            }
        }
    }
    let route = Route {
        length_m,
        points: sections.iter().map(|s| (s.point, s.dist_m)).collect(),
    };
    let ncells = route.cells();
    let world_box = |(k, i): Placed| -> ([f32; 3], [f32; 3]) {
        let s = &scenes[k].1;
        let (mi, ni, _) = &s.instances[i];
        let (mn, mx) = bounds(&s.meshes[*mi].positions);
        let t = &s.nodes[*ni].matrix;
        let mut b = ([f32::MAX; 3], [f32::MIN; 3]);
        for corner in 0..8 {
            let p = [
                if corner & 1 == 0 { mn[0] } else { mx[0] },
                if corner & 2 == 0 { mn[1] } else { mx[1] },
                if corner & 4 == 0 { mn[2] } else { mx[2] },
            ];
            for a in 0..3 {
                let w = t[12 + a] as f32 + t[a] as f32 * p[0] + t[4 + a] as f32 * p[1] + t[8 + a] as f32 * p[2];
                b.0[a] = b.0[a].min(w);
                b.1[a] = b.1[a].max(w);
            }
        }
        b
    };
    let global = |(k, i): Placed| mesh_base[k] + scenes[k].1.instances[i].0;
    let mut cell_inst: Vec<(Placed, usize)> = Vec::new();
    // the resident groups in the scenes' order (the sky first: the backdrop layer draws in item order)
    let mut groups: Vec<(&'static str, Vec<Placed>)> = Vec::new();
    for (k, (label, s)) in scenes.iter().enumerate() {
        for (i, (mi, ni, _)) in s.instances.iter().enumerate() {
            if s.meshes[*mi].indices.is_empty() {
                continue;
            }
            let node = &s.nodes[*ni].name;
            let role = if *label != "course" {
                Role::Resident(label)
            } else if node.starts_with("ow_wall") || node == "walls" {
                Role::Skip
            } else {
                Role::Cell
            };
            match role {
                Role::Cell => {
                    let b = world_box((k, i));
                    let c = std::array::from_fn(|a| (f64::from(b.0[a]) + f64::from(b.1[a])) / 2.0);
                    cell_inst.push(((k, i), route.cell_of(c)));
                }
                Role::Resident(g) => match groups.iter_mut().find(|(n, _)| *n == g) {
                    Some((_, v)) => v.push((k, i)),
                    None => groups.push((g, vec![(k, i)])),
                },
                Role::Skip => {}
            }
        }
    }
    let mut mesh_cells: BTreeMap<usize, (Placed, BTreeSet<usize>)> = BTreeMap::new();
    for &(pl, cell) in &cell_inst {
        mesh_cells
            .entry(global(pl))
            .or_insert((pl, BTreeSet::new()))
            .1
            .insert(cell);
    }
    // Course draw facts: the course model's faces in the cells layered by GT4's draw order
    let one_cell = |g: usize| mesh_cells.get(&g).is_some_and(|x| x.1.len() == 1);
    let (splits, order_note) = course_order(&scenes, &mesh_base, mat_base[0], &materials, &cell_inst, &one_cell)?;
    // a scene mesh as a record mesh, its materials numbered in the combined list (a layered mesh regrouped), and its
    // ranges' layers
    let conv = |k: usize, m: usize| -> (Mesh, Vec<i8>) {
        let sm = &scenes[k].1.meshes[m];
        let (mut out, layers) = match splits.get(&(mesh_base[k] + m)) {
            Some((idx, parts, layers)) => {
                let mut c = sm.clone();
                c.indices.clone_from(idx);
                c.parts.clone_from(parts);
                (scene::mesh(&c), layers.clone())
            }
            None => (scene::mesh(sm), Vec::new()),
        };
        for r in &mut out.ranges {
            r.material += mat_base[k] as u32;
        }
        (out, layers)
    };
    let mut shared = Vec::new();
    let mut shared_id: BTreeMap<usize, u32> = BTreeMap::new();
    for (&g, ((k, i), cells)) in &mesh_cells {
        if cells.len() > 1 {
            shared_id.insert(g, shared.len() as u32);
            shared.push(conv(*k, scenes[*k].1.instances[*i].0).0);
        }
    }
    let instance = |(k, i): Placed, mesh: u32, placement: Placement| -> Instance {
        let s = &scenes[k].1;
        let (_, ni, extras) = &s.instances[i];
        let n = &s.nodes[*ni];
        let m = &n.matrix;
        Instance {
            name: n.name.clone(),
            mesh,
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
            placement,
            lod: lod_of(&n.name),
            extras: extras.clone(),
        }
    };
    let mut cells: Vec<Cell> = (0..ncells)
        .map(|k| Cell {
            index: k as u32,
            meshes: Vec::new(),
            instances: Vec::new(),
            draw: None,
        })
        .collect();
    let mut cell_mesh: Vec<BTreeMap<usize, u32>> = vec![BTreeMap::new(); ncells];
    let mut infos: Vec<CellInfo> = (0..ncells)
        .map(|k| CellInfo {
            from_m: (k as f64 * CELL_M) as f32,
            to_m: ((k + 1) as f64 * CELL_M).min(length_m) as f32,
            bounds: ([f32::MAX; 3], [f32::MIN; 3]),
            triangles: 0,
        })
        .collect();
    for &(pl, cell) in &cell_inst {
        let g = global(pl);
        let mi = scenes[pl.0].1.instances[pl.1].0;
        let id = match shared_id.get(&g) {
            Some(&s) => s | SHARED,
            None => *cell_mesh[cell].entry(g).or_insert_with(|| {
                let (mesh, layers) = conv(pl.0, mi);
                cells[cell].meshes.push(mesh);
                if !layers.is_empty() {
                    let n = cells[cell].meshes.len();
                    let d = cells[cell].draw.get_or_insert_with(CellDrawFacts::default);
                    d.meshes.resize(n - 1, Vec::new());
                    d.meshes.push(layers);
                }
                cells[cell].meshes.len() as u32 - 1
            }),
        };
        cells[cell].instances.push(instance(pl, id, Placement::World));
        let b = world_box(pl);
        let info = &mut infos[cell];
        info.triangles += (scenes[pl.0].1.meshes[mi].indices.len() / 3) as u32;
        for a in 0..3 {
            info.bounds.0[a] = info.bounds.0[a].min(b.0[a]);
            info.bounds.1[a] = info.bounds.1[a].max(b.1[a]);
        }
    }
    let resident = groups
        .into_iter()
        .map(|(name, placed)| {
            let mut ids: BTreeMap<usize, u32> = BTreeMap::new();
            let mut meshes = Vec::new();
            let instances = placed
                .iter()
                .map(|&pl| {
                    let mi = scenes[pl.0].1.instances[pl.1].0;
                    let id = *ids.entry(global(pl)).or_insert_with(|| {
                        meshes.push(conv(pl.0, mi).0);
                        meshes.len() as u32 - 1
                    });
                    // the sky is a backdrop at the eye (GT4's sky models sit at the origin); billboards turn about y
                    // to face the camera
                    instance(
                        pl,
                        id,
                        match name {
                            "sky" => Placement::CameraCentred,
                            "billboards" => Placement::SpriteYaw,
                            _ => Placement::World,
                        },
                    )
                })
                .collect();
            Group {
                name: name.into(),
                meshes,
                instances,
            }
        })
        .collect();
    let course = Course {
        id: id.into(),
        names: Names::default(),
        length_m: (length_m != 0.0).then_some(length_m),
        cells: infos,
        materials,
        shared,
        resident,
        lods: vec![
            LodSwitch {
                distance_m: Some(NEAR_M),
                rule: 0,
                raw: 0,
            },
            LodSwitch {
                distance_m: Some(FAR_M),
                rule: 0,
                raw: 0,
            },
        ],
        scene: None,
        lighting: None,
        exposure: None,
        time: None,
        look: None,
        resident_draw: Vec::new(),
        sky_light: None,
    };
    Ok(Drawing {
        course,
        cells,
        textures: TexSet { textures },
        light,
        order_note,
    })
}

/// A layered mesh: its new triangle list, parts (first index, count, scene material) and each part's layer.
type Split = (Vec<u32>, Vec<(u32, u32, usize)>, Vec<i8>);

/// GT4's coplanar rule on the course model's faces in the cells (the course draw facts, [`title_disc::layers`]): GT4
/// draws the course model model by model, batch by batch, under a depth test that passes equal depth, so of two faces
/// on one plane the later drawn shows. Every placed course-model mesh's faces (world corners by their node, the far
/// copies too) with the view's order keys take part; a mesh in one cell is regrouped by its faces' rise (a mesh
/// placed twice takes each face's highest), a shared one keeps its order (it has no layers to hold; counted).
/// Returns the splits by global mesh and the note.
fn course_order(
    scenes: &[(&'static str, Scene)],
    mesh_base: &[usize],
    mat_base: usize,
    materials: &[Material],
    cell_inst: &[(Placed, usize)],
    one_cell: &dyn Fn(usize) -> bool,
) -> Result<(BTreeMap<usize, Split>, String), Error> {
    use title_disc::layers::{Face, assign, split};
    let mut faces = Vec::new();
    let mut owner: Vec<(usize, usize)> = Vec::new();
    for &((k, i), _) in cell_inst {
        if scenes[k].0 != "course" {
            continue;
        }
        let s = &scenes[k].1;
        let (mi, ni, _) = &s.instances[i];
        let m = &s.meshes[*mi];
        let t = &s.nodes[*ni].matrix;
        let world = |p: [f32; 3]| -> [f64; 3] {
            std::array::from_fn(|a| {
                t[12 + a] + t[a] * f64::from(p[0]) + t[4 + a] * f64::from(p[1]) + t[8 + a] * f64::from(p[2])
            })
        };
        for (pi, &(first, count, mat)) in m.parts.iter().enumerate() {
            let keys = m.orders.get(pi).map_or(&[][..], Vec::as_slice);
            if keys.len() * 3 != count as usize {
                return Err(Error(format!(
                    "{}: part {pi}: {} order keys for {} triangles",
                    m.name,
                    keys.len(),
                    count / 3
                )));
            }
            let base = materials.get(mat_base + mat).map_or(0, |x| x.draw_layer);
            for (j, &order) in keys.iter().enumerate() {
                let at = first as usize + 3 * j;
                let ix = m
                    .indices
                    .get(at..at + 3)
                    .ok_or_else(|| Error(format!("{}: part {pi} past its indices", m.name)))?;
                let v = |c: usize| -> Result<usize, Error> {
                    let x = ix[c] as usize;
                    (x < m.positions.len())
                        .then_some(x)
                        .ok_or_else(|| Error(format!("{}: index {x} past its vertices", m.name)))
                };
                let vs = [v(0)?, v(1)?, v(2)?];
                faces.push(Face {
                    corners: vs.map(|x| world(m.positions[x])),
                    order,
                    material: (mat_base + mat) as u32,
                    base,
                    uv: vs.map(|x| m.uvs.as_ref().and_then(|u| u.get(x).copied()).unwrap_or([0.0; 2])),
                    color: vs.map(|x| m.colors.as_ref().and_then(|c| c.get(x).copied()).unwrap_or([1.0; 4])),
                });
                owner.push((mesh_base[k] + mi, at / 3));
            }
        }
    }
    let a = assign(&faces);
    let mut rise: BTreeMap<usize, Vec<u8>> = BTreeMap::new();
    let mut shared_raised = 0usize;
    for (f, &(g, t)) in owner.iter().enumerate() {
        if a.rise[f] == 0 {
            continue;
        }
        if !one_cell(g) {
            shared_raised += 1;
            continue;
        }
        let k = mesh_base.partition_point(|&b| b <= g) - 1;
        let m = &scenes[k].1.meshes[g - mesh_base[k]];
        let r = rise.entry(g).or_insert_with(|| vec![0; m.indices.len() / 3]);
        r[t] = r[t].max(a.rise[f]);
    }
    let mut splits = BTreeMap::new();
    for (g, r) in rise {
        let k = mesh_base.partition_point(|&b| b <= g) - 1;
        let m = &scenes[k].1.meshes[g - mesh_base[k]];
        let mut idx = m.indices.clone();
        let parts: Vec<(u32, u32)> = m.parts.iter().map(|p| (p.0, p.1)).collect();
        let sp = split(&parts, &mut idx, &r).map_err(|e| Error(format!("{}: {e}", m.name)))?;
        splits.insert(
            g,
            (
                idx,
                sp.iter().map(|p| (p.first, p.count, m.parts[p.from].2)).collect(),
                sp.iter().map(|p| p.layer).collect(),
            ),
        );
    }
    let note = format!(
        "course order: {} faces, {} pairs ({} ties, {} of one picture left), {} faces raised in {} meshes ({shared_raised} in shared meshes kept), {} capped",
        faces.len(),
        a.pairs,
        a.ties,
        a.same_look,
        a.raised() - shared_raised,
        splits.len(),
        a.capped
    );
    Ok((splits, note))
}
