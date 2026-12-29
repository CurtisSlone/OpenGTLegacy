//! A GT1 course's view split into drawing cells along the route, as GT2's courses are: each placed mesh goes to the
//! cell of its section (a section mesh names its own; an object takes the section whose center is nearest),
//! [`CELL_M`] of route a cell. A mesh placed in more than one cell is shared (the course head holds it); the others
//! live in their cell.

use std::collections::{BTreeMap, BTreeSet};

use ovol::models::records::course::{Cell, CellInfo};
use ovol::models::records::mesh::{Mesh, Positions};
use ovol::models::records::model::SHARED;

use super::view::Placed;

/// The drawing cells' length along the route (meters).
pub const CELL_M: f64 = 250.0;

/// The route's cells: their head entries, the shared meshes, and the cells.
pub struct Route {
    pub length_m: f64,
    pub infos: Vec<CellInfo>,
    pub shared: Vec<Mesh>,
    pub cells: Vec<Cell>,
}

/// A mesh's position box (zeros when empty).
fn bounds(m: &Mesh) -> ([f32; 3], [f32; 3]) {
    let mut mn = [f32::MAX; 3];
    let mut mx = [f32::MIN; 3];
    let mut any = false;
    let mut add = |p: [f32; 3]| {
        any = true;
        for k in 0..3 {
            mn[k] = mn[k].min(p[k]);
            mx[k] = mx[k].max(p[k]);
        }
    };
    match &m.positions {
        Positions::F32(v) => v.iter().copied().for_each(&mut add),
        Positions::Q16 { offset, scale, data } => data
            .iter()
            .for_each(|q| add(std::array::from_fn(|k| offset[k] + scale[k] * f32::from(q[k])))),
    }
    if any { (mn, mx) } else { ([0.0; 3], [0.0; 3]) }
}

fn triangles(m: &Mesh) -> u32 {
    m.ranges.iter().map(|r| r.count / 3).sum()
}

/// Splits a view into the cells of a route `length_m` long, whose section `k` starts at `sec_m[k]` and has its center at
/// `sec_c[k]`.
pub fn split(length_m: f64, sec_m: &[f64], sec_c: &[[f64; 3]], meshes: Vec<Mesh>, placed: Vec<Placed>) -> Route {
    let ncells = ((length_m / CELL_M).ceil() as usize).max(1);
    let cell_of_section = |s: usize| {
        let d = sec_m.get(s).copied().unwrap_or(0.0);
        ((d.rem_euclid(length_m.max(1.0)) / CELL_M) as usize).min(ncells - 1)
    };
    let inst_cell: Vec<usize> = placed
        .iter()
        .map(|p| cell_of_section(p.section.unwrap_or_else(|| nearest(sec_c, p.instance.origin))))
        .collect();
    let mut mesh_cells: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
    for (k, p) in placed.iter().enumerate() {
        mesh_cells.entry(p.mesh).or_default().insert(inst_cell[k]);
    }
    let boxes: Vec<_> = meshes.iter().map(bounds).collect();
    let tri_n: Vec<u32> = meshes.iter().map(triangles).collect();
    let mut meshes: Vec<Option<Mesh>> = meshes.into_iter().map(Some).collect();
    let mut shared = Vec::new();
    let mut shared_id: BTreeMap<usize, u32> = BTreeMap::new();
    for (&m, cells) in &mesh_cells {
        if cells.len() > 1
            && let Some(mesh) = meshes[m].take()
        {
            shared_id.insert(m, shared.len() as u32);
            shared.push(mesh);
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
    for (k, p) in placed.into_iter().enumerate() {
        let cell = inst_cell[k];
        let id = match shared_id.get(&p.mesh) {
            Some(&s) => s | SHARED,
            None => *cell_mesh[cell].entry(p.mesh).or_insert_with(|| {
                cells[cell]
                    .meshes
                    .push(meshes[p.mesh].take().unwrap_or_else(|| empty(p.mesh)));
                cells[cell].meshes.len() as u32 - 1
            }),
        };
        let mut inst = p.instance;
        inst.mesh = id;
        let (mn, mx) = boxes[p.mesh];
        let info = &mut infos[cell];
        info.triangles += tri_n[p.mesh];
        for corner in 0..8 {
            let q = [
                if corner & 1 == 0 { mn[0] } else { mx[0] },
                if corner & 2 == 0 { mn[1] } else { mx[1] },
                if corner & 4 == 0 { mn[2] } else { mx[2] },
            ];
            for a in 0..3 {
                let w = inst.origin[a] as f32
                    + inst.linear[0][a] * q[0]
                    + inst.linear[1][a] * q[1]
                    + inst.linear[2][a] * q[2];
                info.bounds.0[a] = info.bounds.0[a].min(w);
                info.bounds.1[a] = info.bounds.1[a].max(w);
            }
        }
        cells[cell].instances.push(inst);
    }
    // a cell with nothing drawn keeps zero bounds
    for i in &mut infos {
        if i.triangles == 0 && i.bounds.0[0] > i.bounds.1[0] {
            i.bounds = ([0.0; 3], [0.0; 3]);
        }
    }
    Route {
        length_m,
        infos,
        shared,
        cells,
    }
}

/// The section whose center is nearest to `o`.
pub fn nearest(sec_c: &[[f64; 3]], o: [f64; 3]) -> usize {
    let d2 = |c: &[f64; 3]| (0..3).map(|k| (c[k] - o[k]).powi(2)).sum::<f64>();
    (0..sec_c.len()).min_by(|&a, &b| d2(&sec_c[a]).total_cmp(&d2(&sec_c[b]))).unwrap_or(0)
}

/// Never reached: a mesh is taken once, into the shared list or its one cell.
fn empty(k: usize) -> Mesh {
    Mesh {
        name: format!("mesh {k}"),
        positions: Positions::F32(Vec::new()),
        normals: None,
        uvs: None,
        colors: None,
        extra: Vec::new(),
        indices: ovol::models::records::mesh::Indices::U16(Vec::new()),
        ranges: Vec::new(),
    }
}
