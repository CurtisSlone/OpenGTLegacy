//! Ground pieces GT1 and GT2 sort behind the road, laid under it.
//!
//! The PS1 titles have no depth buffer. Some of a course's trackside models are ground: hillsides and stand-ins of a
//! far stretch of road, seen from another part of the course. Their faces sort at the farthest corner plus 12 m
//! ([`Ps1Sort`]), so whatever road is near shows over them, even where they stand above it: GT1's Autumn Ring has such a
//! piece up to 0.9 m over its hairpins. With a depth buffer such a piece covers the road, and the cars sink into it.
//!
//! So such a piece is cut near the road into faces of at most [`CUT_M`] a side, and where one lies over the road the cars drive on, by
//! no more than [`REACH_M`], its corners go down until it is [`UNDER_M`] under it: the rest of the hillside stays where
//! it is. A corner moves by one amount in every face that has it: no cracks. Only drawing: the record and the physics
//! do not change.

use std::collections::HashMap;

use ovol::models::records::course::Physics;
use ovol::models::records::material::{Material, SortRule};
use ovol::models::records::mesh::{Colors, DrawRange, Indices, Mesh, Positions};
use ovol::models::records::model::{Instance, Placement};

use crate::roadcells::{Edge, Inside, RoadCells};

/// The bias of a face that sorts behind the road, meters.
const BEHIND_M: f32 = 12.0;
/// How far over the road a face covers it (lower: it meets the road, or is under it already).
const OVER_M: f32 = 0.03;
/// A piece goes under the road only when one of its faces covers it by no more than this: a car's wheels are in it.
const LOW_M: f32 = 1.5;
/// How far over the road a face of such a piece still is ground over it (higher: a bridge or a bank).
const REACH_M: f32 = 3.0;
/// How far under the road it goes.
const UNDER_M: f32 = 0.25;
/// Places looked at along a face's side: one each this many meters, at most [`MAX_SIDE`].
const STEP_M: f32 = 2.0;
const MAX_SIDE: usize = 24;
/// The longest side of a face that can go down alone.
const CUT_M: f32 = 2.5;
/// Times a piece is looked at again after it went down.
const PASSES: usize = 24;
/// The most corners a cut piece gets (the installed courses' have far fewer).
const MAX_CORNERS: usize = 60_000;
/// Size of a road lookup cell, meters.
const CELL_M: f32 = 16.0;
/// A road triangle over more cells than this along x or z is a bad record: it is left out of the lookup.
const MAX_SPAN: i32 = 64;
/// A point is over a road triangle only inside it, not on a strip along its edges.
const INSIDE: Inside = Inside { flat: 1e-6, edge: Edge::Over(1e-3) };

/// Whether a material's faces sort behind the road.
fn behind(m: &Material) -> bool {
    m.ps1_sort.as_ref().is_some_and(|s| s.rule == SortRule::Corners && s.bias >= BEHIND_M)
}

/// Whether a course has such faces.
pub(crate) fn any(materials: &[Material]) -> bool {
    materials.iter().any(behind)
}

/// The driven road's triangles by place.
pub(crate) struct Road {
    cells: RoadCells,
}

impl Road {
    /// The road of `p`, in meters. A triangle that names a point the record does not have is left out.
    pub(crate) fn new(p: &Physics) -> Road {
        let m = |v: [i32; 3]| v.map(|c| (f64::from(c) * p.unit_m) as f32);
        let tris = p.road_tris.iter().filter_map(|t| {
            let [Some(&a), Some(&b), Some(&c)] = t.map(|i| p.road_points.get(i as usize)) else { return None };
            Some([m(a), m(b), m(c)])
        });
        Road { cells: RoadCells::new(CELL_M, Some(MAX_SPAN), tris) }
    }

    /// How far `p` is over the highest road under it, when that is within reach (no road there, or it is over `p`: None).
    fn over(&self, p: [f32; 3]) -> Option<f32> {
        self.within(p, OVER_M..REACH_M)
    }

    /// Whether a side of a face passes the road: a face cut there can go down with a corner on it.
    fn passes(&self, a: [f32; 3], b: [f32; 3]) -> bool {
        let long = (a[0] - b[0]).hypot(a[2] - b[2]);
        let n = (long / STEP_M).ceil().clamp(1.0, 500.0) as usize;
        (0..=n).any(|i| {
            let t = i as f32 / n as f32;
            let p: [f32; 3] = std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t);
            (0..9).any(|k| {
                let (x, z) = ((k % 3) as f32 - 1.0, (k / 3) as f32 - 1.0);
                self.within([p[0] + x * CUT_M, p[1], p[2] + z * CUT_M], -CUT_M..REACH_M + CUT_M).is_some()
            })
        })
    }

    /// How far `p` is over the highest road for which that is in `reach`.
    fn within(&self, p: [f32; 3], reach: std::ops::Range<f32>) -> Option<f32> {
        let over = self.cells.over(p[0], p[2], INSIDE).map(|h| p[1] - h.y);
        over.filter(|h| reach.contains(h)).max_by(f32::total_cmp)
    }
}

/// `mesh` as `inst` places it with its ground pieces under the road (None: nothing of it lies over the road).
pub(crate) fn lay_under(road: &Road, materials: &[Material], mesh: &Mesh, inst: &Instance) -> Option<Mesh> {
    if inst.placement != Placement::World || !mesh.ranges.iter().any(|r| materials.get(r.material as usize).is_some_and(behind)) {
        return None;
    }
    let world = |p: [f32; 3]| -> [f32; 3] {
        std::array::from_fn(|a| inst.origin[a] as f32 + (0..3).map(|c| inst.linear[c][a] * p[c]).sum::<f32>())
    };
    let over = |pos: &[[f32; 3]], t: &[u32]| -> Option<f32> {
        let [a, b, c] = [0, 1, 2].map(|k| t.get(k).and_then(|&i| pos.get(i as usize)).copied());
        highest(road, [world(a?), world(b?), world(c?)])
    };
    let same = |p: [f32; 3]| p.map(f32::to_bits);
    let whole = crate::convert::conv::positions(&mesh.positions);
    let list = indices(&mesh.indices);
    let faces = |list: &[u32], ranges: &[DrawRange]| -> Vec<[u32; 3]> {
        let of = ranges.iter().filter(|r| materials.get(r.material as usize).is_some_and(behind));
        of.flat_map(|r| list.get(r.first as usize..(r.first + r.count) as usize).unwrap_or(&[]).chunks_exact(3))
            .map(|t| [t[0], t[1], t[2]])
            .collect()
    };
    if !faces(&list, &mesh.ranges).iter().any(|t| over(&whole, t).is_some_and(|h| h < LOW_M)) {
        return None;
    }
    let mut out = cut(road, mesh, whole, &list, |m| materials.get(m as usize).is_some_and(behind), world);
    let mut pos = crate::convert::conv::positions(&out.positions);
    let small = faces(&indices(&out.indices), &out.ranges);
    // straight down in the world: along the model's own axes (the placement turned round)
    let dir = one_meter_down(&inst.linear)?;
    // (a face that goes down brings its neighbors' shared corners with it, and those can then be over the road too)
    for _ in 0..PASSES {
        // how far each corner goes down
        let mut down: HashMap<[u32; 3], f32> = HashMap::new();
        for t in &small {
            let Some(h) = over(&pos, t) else { continue };
            for p in t.iter().filter_map(|&i| pos.get(i as usize)) {
                let d = down.entry(same(*p)).or_default();
                *d = d.max(h + UNDER_M);
            }
        }
        if down.is_empty() {
            break;
        }
        for p in &mut pos {
            if let Some(d) = down.get(&same(*p)) {
                *p = std::array::from_fn(|a| p[a] + dir[a] * d);
            }
        }
    }
    out.positions = Positions::F32(pos);
    Some(out)
}

fn indices(i: &Indices) -> Vec<u32> {
    match i {
        Indices::U16(v) => v.iter().map(|&i| u32::from(i)).collect(),
        Indices::U32(v) => v.clone(),
    }
}

/// `mesh` (its positions `pos`, its triangle list `list`) with the faces of the materials `which` names cut at the middle
/// of their longest side while one of their sides passes the road and is over [`CUT_M`] in the world, or the road is under
/// them. Such a side is cut the same way in every face that has it; away from the road a face may keep a side that its
/// neighbor cuts (no corner moves there, so nothing opens).
fn cut(
    road: &Road,
    mesh: &Mesh,
    mut pos: Vec<[f32; 3]>,
    list: &[u32],
    which: impl Fn(u32) -> bool,
    world: impl Fn([f32; 3]) -> [f32; 3],
) -> Mesh {
    fn mid<const N: usize>(v: &mut Vec<[f32; N]>, [a, b]: [usize; 2]) {
        let m = match (v.get(a), v.get(b)) {
            (Some(a), Some(b)) => std::array::from_fn(|k| (a[k] + b[k]) * 0.5),
            _ => [0.0; N],
        };
        v.push(m);
    }
    let mut m = mesh.clone();
    let mut out = Vec::with_capacity(list.len());
    let mut middles: HashMap<[u32; 2], u32> = HashMap::new();
    for r in &mut m.ranges {
        let part = list.get(r.first as usize..(r.first + r.count) as usize).unwrap_or(&[]);
        let first = out.len() as u32;
        if !which(r.material) {
            out.extend_from_slice(part);
        } else {
            let mut todo: Vec<[u32; 3]> = part.chunks_exact(3).rev().map(|t| [t[0], t[1], t[2]]).collect();
            while let Some(t) = todo.pop() {
                let w = t.map(|i| pos.get(i as usize).copied().map_or([0.0; 3], &world));
                // (a side of no finite length is never too long: a bad record is left as it is)
                let long = |k: usize| (0..3).map(|c| (w[k][c] - w[(k + 1) % 3][c]).powi(2)).sum::<f32>();
                let too = |k: &usize| long(*k).is_finite() && long(*k) > CUT_M * CUT_M;
                let go = (0..3).filter(too).any(|k| road.passes(w[k], w[(k + 1) % 3])) || highest(road, w).is_some();
                let side = (0..3).filter(too).max_by(|&a, &b| long(a).total_cmp(&long(b)));
                let Some(k) = side.filter(|_| go && pos.len() < MAX_CORNERS) else {
                    out.extend(t);
                    continue;
                };
                let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
                let n = *middles.entry([a.min(b), a.max(b)]).or_insert_with(|| {
                    let ab = [a as usize, b as usize];
                    mid(&mut pos, ab);
                    m.normals.iter_mut().for_each(|v| mid(v, ab));
                    m.uvs.iter_mut().for_each(|v| mid(v, ab));
                    m.extra.iter_mut().for_each(|(_, v)| mid(v, ab));
                    match &mut m.colors {
                        Some(Colors::F32(v)) => mid(v, ab),
                        Some(Colors::U8(v)) => {
                            let of = |i: usize| v.get(i).copied().unwrap_or([255; 4]);
                            let (a, b) = (of(ab[0]), of(ab[1]));
                            v.push(std::array::from_fn(|k| a[k].midpoint(b[k])));
                        }
                        None => {}
                    }
                    pos.len() as u32 - 1
                });
                todo.push([n, b, c]);
                todo.push([a, n, c]);
            }
        }
        (r.first, r.count) = (first, out.len() as u32 - first);
    }
    m.positions = Positions::F32(pos);
    m.indices = Indices::U32(out);
    m
}

/// The farthest a face that looks up is over the road under it (None: it looks away, or no road is under it in reach).
fn highest(road: &Road, [a, b, c]: [[f32; 3]; 3]) -> Option<f32> {
    let (u, v): ([f32; 3], [f32; 3]) = (std::array::from_fn(|k| b[k] - a[k]), std::array::from_fn(|k| c[k] - a[k]));
    let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
    let l = n.iter().map(|x| x * x).sum::<f32>().sqrt();
    if l < 1e-6 || n[1] / l < 0.5 {
        return None;
    }
    let long = u[0].hypot(u[2]).max(v[0].hypot(v[2])).max((u[0] - v[0]).hypot(u[2] - v[2]));
    let side = ((long / STEP_M).ceil() as usize).clamp(2, MAX_SIDE);
    // (inside the face, not on its sides: there it meets its neighbors, the road's own ground too)
    let part = move |k: usize| (k as f32 + 1.0 / 3.0) / side as f32;
    (0..side)
        .flat_map(|i| (0..side - i).map(move |j| (part(i), part(j))))
        .filter_map(|(i, j)| road.over(std::array::from_fn(|k| a[k] + i * u[k] + j * v[k])))
        .max_by(f32::total_cmp)
}

/// The model's direction that is one meter down in the world (None: the placement is flat).
fn one_meter_down(m: &[[f32; 3]; 3]) -> Option<[f32; 3]> {
    // solve m d = (0, -1, 0), the columns of m given (Cramer)
    let cross = |a: [f32; 3], b: [f32; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let det: f32 = (0..3).map(|k| m[0][k] * cross(m[1], m[2])[k]).sum();
    if det.abs() < 1e-9 {
        return None;
    }
    Some([cross(m[1], m[2])[1], cross(m[2], m[0])[1], cross(m[0], m[1])[1]].map(|c| -c / det))
}

#[cfg(test)]
mod tests;
