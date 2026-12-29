//! Coplanar draw layers: the installers' rule for a course's draw order within a plane (the course draw facts,
//! [`CellDrawFacts`](ovol::models::records::course::CellDrawFacts)).
//!
//! GT3 and GT4 draw their course models in a fixed order under a depth test that passes equal depth (the PS2 GS:
//! TEST.ZTST GEQUAL on a 24-bit Z): stripes, lettering and patches lie on (or within a Z step of) another face and
//! the face drawn later shows. A float depth buffer sees sub-millimeter differences that change with the camera, so
//! the two faces fight. The record keeps the source's answer as layers: in draw order a face stands one layer over
//! the highest earlier face it covers.
//!
//! The rule: two faces are in conflict when every corner of each lies within [`PLANE_TOL`] of the other's plane,
//! their normals are within [`MAX_ANGLE_DEG`] and face the same way, and their outlines overlap seen along the
//! normal by more than [`MIN_OVERLAP`]; a pair of one material showing the same picture where they overlap (texture
//! coordinates within 1/512, colors within 2/255) is left alone. The later face (by the title's order key, then
//! input order) goes one over the highest layer of the earlier faces it covers, never under its material's own
//! layer and at most [`MAX_RISE`] over it. Faces are found by a 3D spatial hash of their boxes (cells of 4 m to
//! 16 km, each face at the finest level its box spans a few cells of); each pair is tested once. Deterministic.

use std::collections::{BTreeMap, HashMap};

/// The plane tolerance (meters): corners within 5 mm of the other face's plane (the coplanar overlays a 24-bit Z
/// merges).
pub const PLANE_TOL: f64 = 0.005;
/// Normals within this angle (degrees).
pub const MAX_ANGLE_DEG: f64 = 3.0;
/// Outlines overlapping by less than this (meters, on some separating direction) only touch.
pub const MIN_OVERLAP: f64 = 0.002;
/// The most a face rises over its material's layer.
pub const MAX_RISE: u8 = 14;
/// The renderer's highest layer.
const MAX_LAYER: i32 = 16;
/// Faces smaller than this (square meters) take no part.
const MIN_AREA: f64 = 1e-6;
/// The hash's finest cell (meters) and its levels (each 16 times the one before).
const CELL: f64 = 4.0;
const LEVELS: usize = 4;

type V3 = [f64; 3];

/// One face as the rule reads it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Face {
    /// World corners, meters.
    pub corners: [V3; 3],
    /// The title's draw order key (lower drawn first).
    pub order: u64,
    /// Its material (for the same-picture test).
    pub material: u32,
    /// Its material's own draw layer.
    pub base: i8,
    /// Its corners' texture coordinates and colors (the same-picture test).
    pub uv: [[f32; 2]; 3],
    pub color: [[f32; 4]; 3],
}

/// What [`assign`] found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Assigned {
    /// Per face (input order), its rise over its material's layer (0..=[`MAX_RISE`]).
    pub rise: Vec<u8>,
    /// Same-facing coplanar overlapping pairs the order settled.
    pub pairs: usize,
    /// ... of them with the same order key (input order decided).
    pub ties: usize,
    /// One material's pairs showing the same picture (not layered).
    pub same_look: usize,
    /// Faces that wanted more than [`MAX_RISE`].
    pub capped: usize,
}

impl Assigned {
    /// Faces raised.
    pub fn raised(&self) -> usize {
        self.rise.iter().filter(|&&r| r > 0).count()
    }
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

struct Plane {
    n: V3,
    d: f64,
    lo: V3,
    hi: V3,
}

fn plane(t: &[V3; 3]) -> Option<Plane> {
    if t.iter().flatten().any(|x| !x.is_finite()) {
        return None;
    }
    let c = cross(sub(t[1], t[0]), sub(t[2], t[0]));
    let l = dot(c, c).sqrt();
    if l / 2.0 < MIN_AREA {
        return None;
    }
    let n = [c[0] / l, c[1] / l, c[2] / l];
    let mut lo = [f64::MAX; 3];
    let mut hi = [f64::MIN; 3];
    for p in t {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k] - PLANE_TOL);
            hi[k] = hi[k].max(p[k] + PLANE_TOL);
        }
    }
    Some(Plane {
        n,
        d: dot(n, t[0]),
        lo,
        hi,
    })
}

/// The layers of `faces` by their order keys ([`Face::order`]): see the module.
pub fn assign(faces: &[Face]) -> Assigned {
    let cos = MAX_ANGLE_DEG.to_radians().cos();
    let planes: Vec<Option<Plane>> = faces.iter().map(|f| plane(&f.corners)).collect();
    let size = |l: usize| CELL * 16f64.powi(l as i32);
    let cell = |x: f64, l: usize| (x / size(l)).floor() as i64;
    let level = |f: &Plane| {
        (0..LEVELS)
            .find(|&l| (0..3).all(|k| f.hi[k] - f.lo[k] <= 4.0 * size(l)))
            .unwrap_or(LEVELS - 1)
    };
    let mut grid: HashMap<(usize, i64, i64, i64), Vec<u32>> = HashMap::new();
    for (i, f) in planes.iter().enumerate() {
        let Some(f) = f else { continue };
        let l = level(f);
        for x in cell(f.lo[0], l)..=cell(f.hi[0], l) {
            for y in cell(f.lo[1], l)..=cell(f.hi[1], l) {
                for z in cell(f.lo[2], l)..=cell(f.hi[2], l) {
                    grid.entry((l, x, y, z)).or_default().push(i as u32);
                }
            }
        }
    }
    let mut a = Assigned {
        rise: vec![0; faces.len()],
        ..Assigned::default()
    };
    // per face, the earlier faces it covers
    let mut under: Vec<Vec<u32>> = vec![Vec::new(); faces.len()];
    for (i, fi) in planes.iter().enumerate() {
        let Some(fi) = fi else { continue };
        let li = level(fi);
        for l in li..LEVELS {
            for x in cell(fi.lo[0], l)..=cell(fi.hi[0], l) {
                for y in cell(fi.lo[1], l)..=cell(fi.hi[1], l) {
                    for z in cell(fi.lo[2], l)..=cell(fi.hi[2], l) {
                        let Some(v) = grid.get(&(l, x, y, z)) else { continue };
                        for &j in v {
                            let j = j as usize;
                            if l == li && j <= i {
                                continue;
                            }
                            let Some(fj) = planes[j].as_ref() else { continue };
                            if (0..3).any(|k| fi.lo[k] > fj.hi[k] || fj.lo[k] > fi.hi[k]) {
                                continue;
                            }
                            // the cell of the larger low corner: each pair once
                            let lo = [fi.lo[0].max(fj.lo[0]), fi.lo[1].max(fj.lo[1]), fi.lo[2].max(fj.lo[2])];
                            if (cell(lo[0], l), cell(lo[1], l), cell(lo[2], l)) != (x, y, z) {
                                continue;
                            }
                            let c = dot(fi.n, fj.n);
                            // opposite-facing faces on one plane (a board's two sides) are not layered
                            if c < cos {
                                continue;
                            }
                            let (ti, tj) = (&faces[i].corners, &faces[j].corners);
                            if tj.iter().any(|p| (dot(fi.n, *p) - fi.d).abs() > PLANE_TOL)
                                || ti.iter().any(|p| (dot(fj.n, *p) - fj.d).abs() > PLANE_TOL)
                            {
                                continue;
                            }
                            if !overlap(fi.n, ti, tj) {
                                continue;
                            }
                            if faces[i].material == faces[j].material && same_look(&faces[i], &faces[j]) {
                                a.same_look += 1;
                                continue;
                            }
                            a.pairs += 1;
                            let (oi, oj) = (faces[i].order, faces[j].order);
                            if oi == oj {
                                a.ties += 1;
                            }
                            if (oi, i) < (oj, j) {
                                under[j].push(i as u32);
                            } else {
                                under[i].push(j as u32);
                            }
                        }
                    }
                }
            }
        }
    }
    // in draw order: one over the highest earlier face under it, never under the material's layer, at most
    // MAX_RISE over it (and the renderer's top)
    let base: Vec<i32> = faces.iter().map(|f| i32::from(f.base)).collect();
    let mut by_order: Vec<usize> = (0..faces.len()).collect();
    by_order.sort_by_key(|&i| (faces[i].order, i));
    let mut fin = base.clone();
    for &j in &by_order {
        if let Some(m) = under[j].iter().map(|&i| fin[i as usize]).max() {
            let want = (m + 1).max(base[j]);
            let cap = (base[j] + i32::from(MAX_RISE)).min(MAX_LAYER).max(base[j]);
            if want > cap {
                a.capped += 1;
            }
            fin[j] = want.min(cap);
        }
    }
    for k in 0..faces.len() {
        a.rise[k] = (fin[k] - base[k]).clamp(0, i32::from(MAX_RISE)) as u8;
    }
    a
}

/// The two outlines overlap (by more than [`MIN_OVERLAP`]) seen along normal `n`: no separating direction among
/// the six edge normals in the plane.
fn overlap(n: V3, a: &[V3; 3], b: &[V3; 3]) -> bool {
    let up = if n[1].abs() < 0.9 {
        [0.0, 1.0, 0.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let u = cross(up, n);
    let lu = dot(u, u).sqrt();
    let u = [u[0] / lu, u[1] / lu, u[2] / lu];
    let v = cross(n, u);
    let pa: [[f64; 2]; 3] = a.map(|p| [dot(p, u), dot(p, v)]);
    let pb: [[f64; 2]; 3] = b.map(|p| [dot(p, u), dot(p, v)]);
    for t in [&pa, &pb] {
        for e in 0..3 {
            let (p, q) = (t[e], t[(e + 1) % 3]);
            let ax = [q[1] - p[1], p[0] - q[0]];
            let l = (ax[0] * ax[0] + ax[1] * ax[1]).sqrt();
            if l < 1e-9 {
                continue;
            }
            let span = |s: &[[f64; 2]; 3]| {
                let d = s.map(|x| (x[0] * ax[0] + x[1] * ax[1]) / l);
                (d[0].min(d[1]).min(d[2]), d[0].max(d[1]).max(d[2]))
            };
            let (a0, a1) = span(&pa);
            let (b0, b1) = span(&pb);
            if a1.min(b1) - a0.max(b0) <= MIN_OVERLAP {
                return false;
            }
        }
    }
    true
}

/// Two faces of one material show the same picture where they overlap: at a point of the overlap (one face's center
/// inside the other, else a corner of one moved a hundredth toward its center, inside the other) their texture
/// coordinates agree within 1/512 (whole repeats aside) and their colors within 2/255.
fn same_look(fi: &Face, fj: &Face) -> bool {
    let centre = |t: &[V3; 3]| -> V3 { std::array::from_fn(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0) };
    let at = |f: &Face, w: [f64; 3]| -> ([f64; 2], [f64; 4]) {
        (
            std::array::from_fn(|k| (0..3).map(|v| w[v] * f64::from(f.uv[v][k])).sum()),
            std::array::from_fn(|k| (0..3).map(|v| w[v] * f64::from(f.color[v][k])).sum()),
        )
    };
    let mut points: Vec<V3> = vec![centre(&fj.corners), centre(&fi.corners)];
    for f in [fi, fj] {
        let c = centre(&f.corners);
        for p in f.corners {
            points.push(std::array::from_fn(|k| p[k] + (c[k] - p[k]) * 0.01));
        }
    }
    for p in points {
        let (Some(wi), Some(wj)) = (bary(&fi.corners, p), bary(&fj.corners, p)) else {
            continue;
        };
        let (ua, ca) = at(fi, wi);
        let (ub, cb) = at(fj, wj);
        let uv_same = (0..2).all(|k| {
            let d = ua[k] - ub[k];
            (d - d.round()).abs() < 1.0 / 512.0
        });
        return uv_same && (0..4).all(|k| (ca[k] - cb[k]).abs() < 2.0 / 255.0);
    }
    false
}

/// `p`'s barycentric weights in triangle `t` (projected on its plane), when inside (a small margin).
fn bary(t: &[V3; 3], p: V3) -> Option<[f64; 3]> {
    let (v0, v1, v2) = (sub(t[1], t[0]), sub(t[2], t[0]), sub(p, t[0]));
    let (d00, d01, d11, d20, d21) = (dot(v0, v0), dot(v0, v1), dot(v1, v1), dot(v2, v0), dot(v2, v1));
    let den = d00 * d11 - d01 * d01;
    if den.abs() < 1e-18 {
        return None;
    }
    let v = (d11 * d20 - d01 * d21) / den;
    let w = (d00 * d21 - d01 * d20) / den;
    let u = 1.0 - v - w;
    let e = -1e-6;
    (u >= e && v >= e && w >= e).then_some([u, v, w])
}

/// One part of a mesh after [`split`]: its first index, index count, the part it came from and its layer (rise).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SplitPart {
    pub first: u32,
    pub count: u32,
    pub from: usize,
    pub layer: i8,
}

/// Splits a mesh's parts (`parts`: first index and index count, in order) where their triangles take different
/// rises (`rise`: per triangle of `indices`, index order): within each part the triangles are regrouped by rise,
/// lowest first, each group a part of its own (the triangles' order within a group kept). `indices` is rewritten in
/// place. An error when a part is not whole triangles inside `indices` or `rise` does not hold a triangle each.
pub fn split(parts: &[(u32, u32)], indices: &mut [u32], rise: &[u8]) -> Result<Vec<SplitPart>, String> {
    if rise.len() * 3 != indices.len() {
        return Err(format!(
            "draw layers: {} rises for {} triangles",
            rise.len(),
            indices.len() / 3
        ));
    }
    let mut out = Vec::with_capacity(parts.len());
    for (k, &(first, count)) in parts.iter().enumerate() {
        let (f, c) = (first as usize, count as usize);
        if c % 3 != 0 || f % 3 != 0 || f + c > indices.len() {
            return Err(format!(
                "draw layers: part {k} ({first}+{count}) not whole triangles of {}",
                indices.len()
            ));
        }
        let mut by: BTreeMap<u8, Vec<usize>> = BTreeMap::new();
        for (t, &r) in rise.iter().enumerate().take((f + c) / 3).skip(f / 3) {
            by.entry(r).or_default().push(t);
        }
        if by.len() <= 1 {
            out.push(SplitPart {
                first,
                count,
                from: k,
                layer: by.keys().next().map_or(0, |&r| r as i8),
            });
            continue;
        }
        let old: Vec<u32> = indices[f..f + c].to_vec();
        let mut at = f;
        for (r, tris) in by {
            let start = at;
            for t in tris {
                let s = 3 * t - f;
                indices[at..at + 3].copy_from_slice(&old[s..s + 3]);
                at += 3;
            }
            out.push(SplitPart {
                first: start as u32,
                count: (at - start) as u32,
                from: k,
                layer: r as i8,
            });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
