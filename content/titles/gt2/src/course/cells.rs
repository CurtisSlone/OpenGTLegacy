//! A course's view split into drawing cells along the route: each view instance goes to the cell of its section
//! (a track node names its section; an object takes the section whose center is nearest), [`CELL_M`] of route a
//! cell. A mesh placed in more than one cell is shared (the course head holds it); the others live in their cell.

use std::collections::{BTreeMap, BTreeSet};

use ovol::models::records::course::{Cell, CellInfo};
use ovol::models::records::mesh::{DrawRange, Mesh};
use ovol::models::records::model::{Instance, Placement, SHARED};

use super::physics::UNITS;
use super::tro::Tro;
use super::view::{LInst, LMesh, Loaded};
use crate::draw::car::{colors, indices, positions};

/// The drawing cells' length along the route (meters).
pub const CELL_M: f64 = 250.0;

/// A loaded mesh as a record mesh (material numbers as loaded; the second sort points as the `sort2` stream).
pub fn mesh(m: &LMesh) -> Mesh {
    Mesh {
        name: m.name.clone(),
        positions: positions(m.positions.clone()),
        normals: m.normals.clone(),
        uvs: m.uvs.clone(),
        colors: m.colors.clone().map(colors),
        extra: m.sort2.clone().map(|s| ("sort2".to_string(), s)).into_iter().collect(),
        indices: indices(m.indices.clone()),
        ranges: m
            .parts
            .iter()
            .map(|p| DrawRange {
                first: p.0,
                count: p.1,
                material: p.2 as u32,
                band: 0,
            })
            .collect(),
    }
}

/// A placed mesh as a record instance.
pub fn instance(i: &LInst, mesh: u32) -> Instance {
    let m = &i.matrix;
    Instance {
        name: i.name.clone(),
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
        placement: Placement::World,
        lod: None,
        extras: i.extras.clone(),
    }
}

/// The route's cells: their head entries, the shared meshes, and the cells.
pub struct Route {
    pub length_m: f64,
    pub infos: Vec<CellInfo>,
    pub shared: Vec<Mesh>,
    pub cells: Vec<Cell>,
}

/// Splits the view `v` of course `t` into cells.
pub fn split(t: &Tro, v: &Loaded) -> Route {
    let length_m = f64::from(t.head.track_length) / UNITS;
    let ncells = ((length_m / CELL_M).ceil() as usize).max(1);
    let sec_m: Vec<f64> = t.sections.iter().map(|s| f64::from(s.dist) / UNITS).collect();
    let sec_c: Vec<[f64; 3]> = t
        .sections
        .iter()
        .map(|s| s.center.map(|x| f64::from(x) / UNITS))
        .collect();
    let cell_of_section = |s: usize| ((sec_m[s].rem_euclid(length_m.max(1.0)) / CELL_M) as usize).min(ncells - 1);
    let section_of = |name: &str, origin: [f64; 3]| -> usize {
        if let Some(n) = name
            .strip_prefix("section ")
            .and_then(|r| r.get(..3))
            .and_then(|d| d.parse::<usize>().ok())
            && n < sec_c.len()
        {
            return n;
        }
        let d2 = |c: &[f64; 3]| (0..3).map(|k| (c[k] - origin[k]).powi(2)).sum::<f64>();
        (0..sec_c.len())
            .min_by(|&a, &b| d2(&sec_c[a]).total_cmp(&d2(&sec_c[b])))
            .unwrap_or(0)
    };
    let inst_cell: Vec<usize> = v
        .instances
        .iter()
        .map(|i| cell_of_section(section_of(&i.name, [i.matrix[12], i.matrix[13], i.matrix[14]])))
        .collect();
    let mut mesh_cells: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
    for (k, i) in v.instances.iter().enumerate() {
        mesh_cells.entry(i.mesh).or_default().insert(inst_cell[k]);
    }
    let mut shared = Vec::new();
    let mut shared_id: BTreeMap<usize, u32> = BTreeMap::new();
    for (&m, cells) in &mesh_cells {
        if cells.len() > 1 {
            shared_id.insert(m, shared.len() as u32);
            shared.push(mesh(&v.meshes[m]));
        }
    }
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
    for (k, i) in v.instances.iter().enumerate() {
        let cell = inst_cell[k];
        let id = match shared_id.get(&i.mesh) {
            Some(&s) => s | SHARED,
            None => *cell_mesh[cell].entry(i.mesh).or_insert_with(|| {
                cells[cell].meshes.push(mesh(&v.meshes[i.mesh]));
                cells[cell].meshes.len() as u32 - 1
            }),
        };
        let inst = instance(i, id);
        let md = &v.meshes[i.mesh];
        let (mn, mx) = md.bounds();
        let info = &mut infos[cell];
        info.triangles += (md.indices.len() / 3) as u32;
        for corner in 0..8 {
            let p = [
                if corner & 1 == 0 { mn[0] } else { mx[0] },
                if corner & 2 == 0 { mn[1] } else { mx[1] },
                if corner & 4 == 0 { mn[2] } else { mx[2] },
            ];
            for a in 0..3 {
                let w = inst.origin[a] as f32
                    + inst.linear[0][a] * p[0]
                    + inst.linear[1][a] * p[1]
                    + inst.linear[2][a] * p[2];
                info.bounds.0[a] = info.bounds.0[a].min(w);
                info.bounds.1[a] = info.bounds.1[a].max(w);
            }
        }
        cells[cell].instances.push(inst);
    }
    Route {
        length_m,
        infos,
        shared,
        cells,
    }
}
