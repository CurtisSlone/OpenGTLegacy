//! The track's bends rounded for drawing (the installed look's `curves` detail): GT2's bends are chains of straight
//! segments; the road's seen edges that continue a chain are replaced by a centripetal Catmull-Rom curve through
//! their vertices and continuations, and the faces on them re-cut along it. Drawing only: the collision, walls and
//! physics stay GT2's. Every edge's points are computed once from the edge alone, so faces on either side cut it
//! at the same points. Deterministic: ordered maps, integer vertex keys.

use std::collections::{BTreeMap, BTreeSet};

use super::tro::{Tro, world};

/// A welded vertex: world (x, height, z) in vertex units (1/64 m).
pub type WKey = [i32; 3];

const UNIT: f64 = 64.0;

/// The pass's settings (the install used the defaults).
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// A chain continues through a vertex when its next edge turns by less than this (top view, degrees).
    pub max_turn_deg: f64,
    /// An edge is curved when one of its ends turns by more than this (degrees).
    pub min_turn_deg: f64,
    /// Edges shorter than this (top view, meters) are not curved and do not continue a chain.
    pub min_len: f64,
    /// The largest bulge of a curve off its edge (meters); also at most `max_share` of the edge length.
    pub max_offset: f64,
    pub max_share: f64,
    /// The curve's turn per slice (degrees).
    pub slice_deg: f64,
    /// Edges whose curve bulges less than this off the edge (meters) stay straight.
    pub min_offset: f64,
    pub max_slices: usize,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            max_turn_deg: 35.0,
            min_turn_deg: 0.75,
            min_len: 0.5,
            max_offset: 1.0,
            max_share: 0.15,
            slice_deg: 8.0,
            min_offset: 0.05,
            max_slices: 2,
        }
    }
}

/// What a face looks like: its list, page, palette and surface as one key, its texture entry and corner texels.
#[derive(Clone, Debug, Default)]
struct Look {
    key: u64,
    tex: Option<u16>,
    uv: Vec<[u8; 2]>,
}

/// The course's cut edges: per edge (lower key, higher key), its interior points as (fraction along the edge,
/// world point in meters).
#[derive(Default)]
pub struct Curves {
    cuts: Cuts,
}

/// Per edge (lower key, higher key): its interior points (fraction along the edge, world point in meters).
type Cuts = BTreeMap<(WKey, WKey), Vec<(f64, [f64; 3])>>;

fn m(k: WKey) -> [f64; 3] {
    [f64::from(k[0]) / UNIT, f64::from(k[1]) / UNIT, f64::from(k[2]) / UNIT]
}
fn xz(p: [f64; 3]) -> [f64; 2] {
    [p[0], p[2]]
}
fn sub2(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}
fn dot2(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn cross2(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn len2(a: [f64; 2]) -> f64 {
    dot2(a, a).sqrt()
}

/// A triangle's plane height at (x, z), whether (x, z) is inside it (top view), and how far outside.
fn tri_height(t: &[[f64; 3]; 3], p: [f64; 2]) -> Option<(f64, bool, f64)> {
    let (a, b, c) = (xz(t[0]), xz(t[1]), xz(t[2]));
    let d = cross2(sub2(b, a), sub2(c, a));
    if d.abs() < 1e-9 {
        return None;
    }
    let w1 = cross2(sub2(p, a), sub2(c, a)) / d;
    let w2 = cross2(sub2(b, a), sub2(p, a)) / d;
    let w0 = 1.0 - w1 - w2;
    let y = w0 * t[0][1] + w1 * t[1][1] + w2 * t[2][1];
    let e = -1e-9;
    let inside = w0 >= e && w1 >= e && w2 >= e;
    let out = (-w0).max(-w1).max(-w2).max(0.0);
    Some((y, inside, out))
}

/// A face's triangles as GT2 draws them (quads 0-1-2, 0-2-3).
fn face_tris(c: &[[f64; 3]]) -> Vec<[[f64; 3]; 3]> {
    if c.len() == 4 {
        vec![[c[0], c[1], c[2]], [c[0], c[2], c[3]]]
    } else {
        vec![[c[0], c[1], c[2]]]
    }
}

/// Is a face flat enough to give a height (not a wall)?
fn sampleable(c: &[[f64; 3]]) -> bool {
    face_tris(c).iter().all(|t| {
        let (u, v) = (
            [t[1][0] - t[0][0], t[1][1] - t[0][1], t[1][2] - t[0][2]],
            [t[2][0] - t[0][0], t[2][1] - t[0][1], t[2][2] - t[0][2]],
        );
        let n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        l > 1e-9 && n[1].abs() / l >= 0.5
    })
}

/// The surface's height at (x, z) among `faces`: the containing triangle nearest `near` in height, else the
/// nearest triangle's plane when the point is just outside it.
fn surface_height(faces: &[&[[f64; 3]]], p: [f64; 2], near: f64) -> Option<f64> {
    let mut best: Option<(f64, f64)> = None;
    let mut edge: Option<(f64, f64)> = None;
    for f in faces {
        if !sampleable(f) {
            continue;
        }
        for t in face_tris(f) {
            let Some((y, inside, out)) = tri_height(&t, p) else {
                continue;
            };
            if inside {
                let d = (y - near).abs();
                if best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, y));
                }
            } else if edge.is_none_or(|(bo, _)| out < bo) {
                edge = Some((out, y));
            }
        }
    }
    best.map(|b| b.1).or(edge.filter(|e| e.0 < 0.25).map(|e| e.1))
}

/// A centripetal Catmull-Rom point (top view) between p1 and p2 at u in [0, 1].
fn catmull(p0: [f64; 2], p1: [f64; 2], p2: [f64; 2], p3: [f64; 2], u: f64) -> [f64; 2] {
    let knot = |a: [f64; 2], b: [f64; 2]| len2(sub2(b, a)).max(1e-9).sqrt();
    let (t0, t1) = (0.0, knot(p0, p1));
    let t2 = t1 + knot(p1, p2);
    let t3 = t2 + knot(p2, p3);
    let t = t1 + u * (t2 - t1);
    let l = |a: [f64; 2], b: [f64; 2], ta: f64, tb: f64| {
        let (wa, wb) = ((tb - t) / (tb - ta), (t - ta) / (tb - ta));
        [a[0] * wa + b[0] * wb, a[1] * wa + b[1] * wb]
    };
    let a1 = l(p0, p1, t0, t1);
    let a2 = l(p1, p2, t1, t2);
    let a3 = l(p2, p3, t2, t3);
    let b1 = l(a1, a2, t0, t2);
    let b2 = l(a2, a3, t1, t3);
    l(b1, b2, t1, t2)
}

impl Curves {
    /// Rounds the bends of all the course's high-detail section meshes. The road is the faces a section's
    /// collision grid lists; only its seen edges are curved.
    pub fn of(t: &Tro, opt: &Options) -> Curves {
        let mut faces: Vec<Vec<WKey>> = Vec::new();
        let mut road: Vec<bool> = Vec::new();
        let mut look: Vec<Look> = Vec::new();
        for s in &t.sections {
            let coll: BTreeSet<(u16, u16)> = s.grid.cells.iter().flatten().map(|&[li, fi]| (li, fi)).collect();
            for li in 0..8 {
                for (fi, f) in s.hi.list(li).iter().enumerate() {
                    let Some(c) =
                        f.v.iter()
                            .map(|&k| s.hi.vertices.get(k as usize).map(|v| world(s, v)))
                            .collect::<Option<Vec<WKey>>>()
                    else {
                        continue;
                    };
                    let set: BTreeSet<WKey> = c.iter().copied().collect();
                    if set.len() == c.len() && c.len() >= 3 {
                        faces.push(c);
                        road.push(coll.contains(&(li as u16, fi as u16)));
                        let e = f.tex.and_then(|i| t.head.textures.get(i as usize));
                        let key = (li as u64) << 48
                            | e.map_or(0xFFFF_FFFF, |e| u64::from(e.tpage) << 16 | u64::from(e.clut)) << 8
                            | u64::from(f.surf);
                        let uv = (0..f.v.len()).map(|k| e.map_or([0, 0], |e| e.uv[k])).collect();
                        look.push(Look { key, tex: f.tex, uv });
                    }
                }
            }
        }
        Self::of_faces(&faces, &road, &look, opt)
    }

    fn of_faces(faces: &[Vec<WKey>], road: &[bool], look: &[Look], opt: &Options) -> Curves {
        let mut vid: BTreeMap<WKey, u32> = BTreeMap::new();
        let mut keys: Vec<WKey> = Vec::new();
        for f in faces {
            for &k in f {
                vid.entry(k).or_insert_with(|| {
                    keys.push(k);
                    (keys.len() - 1) as u32
                });
            }
        }
        let pts: Vec<[f64; 3]> = keys.iter().map(|&k| m(k)).collect();
        let fpoly: Vec<Vec<[f64; 3]>> = faces.iter().map(|f| f.iter().map(|&k| m(k)).collect()).collect();
        let mut vfaces: Vec<Vec<u32>> = vec![Vec::new(); keys.len()];
        let mut edges: BTreeSet<(u32, u32)> = BTreeSet::new();
        let mut road_edges: BTreeSet<(u32, u32)> = BTreeSet::new();
        let mut efaces: BTreeMap<(u32, u32), Vec<u32>> = BTreeMap::new();
        for (fi, f) in faces.iter().enumerate() {
            let ids: Vec<u32> = f.iter().map(|k| vid[k]).collect();
            for (j, &a) in ids.iter().enumerate() {
                vfaces[a as usize].push(fi as u32);
                let b = ids[(j + 1) % ids.len()];
                edges.insert((a.min(b), a.max(b)));
                efaces.entry((a.min(b), a.max(b))).or_default().push(fi as u32);
                if road[fi] {
                    road_edges.insert((a.min(b), a.max(b)));
                }
            }
        }
        let ok = |a: u32, b: u32| {
            if !road_edges.contains(&(a.min(b), a.max(b))) {
                return false;
            }
            let (pa, pb) = (pts[a as usize], pts[b as usize]);
            let l = len2(sub2(xz(pb), xz(pa)));
            l >= opt.min_len && (pb[1] - pa[1]).abs() <= 0.7 * l
        };
        // T-junctions: another vertex on an edge (within 2 units of the segment, strictly inside it).
        let cell = 8.0;
        let ck = |p: [f64; 3]| ((p[0] / cell).floor() as i64, (p[2] / cell).floor() as i64);
        let mut grid: BTreeMap<(i64, i64), Vec<u32>> = BTreeMap::new();
        for (i, &p) in pts.iter().enumerate() {
            grid.entry(ck(p)).or_default().push(i as u32);
        }
        let mut frozen: BTreeSet<(u32, u32)> = BTreeSet::new();
        for &(a, b) in &edges {
            let (pa, pb) = (pts[a as usize], pts[b as usize]);
            let (c0, c1) = (
                ck([pa[0].min(pb[0]), 0.0, pa[2].min(pb[2])]),
                ck([pa[0].max(pb[0]), 0.0, pa[2].max(pb[2])]),
            );
            let d = [pb[0] - pa[0], pb[1] - pa[1], pb[2] - pa[2]];
            let dd = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
            if dd < 1e-12 {
                continue;
            }
            for gx in c0.0..=c1.0 {
                for gz in c0.1..=c1.1 {
                    for &v in grid.get(&(gx, gz)).map(|v| &v[..]).unwrap_or(&[]) {
                        if v == a || v == b {
                            continue;
                        }
                        let p = pts[v as usize];
                        let w = [p[0] - pa[0], p[1] - pa[1], p[2] - pa[2]];
                        let s = (w[0] * d[0] + w[1] * d[1] + w[2] * d[2]) / dd;
                        if !(0.0..=1.0).contains(&s) {
                            continue;
                        }
                        let q = [w[0] - s * d[0], w[1] - s * d[1], w[2] - s * d[2]];
                        if (q[0] * q[0] + q[1] * q[1] + q[2] * q[2]).sqrt() < 2.0 / UNIT {
                            frozen.insert((a, b));
                            for (x, y) in [(a, v), (v, b)] {
                                frozen.insert((x.min(y), x.max(y)));
                            }
                        }
                    }
                }
            }
        }
        let mut nb: Vec<Vec<u32>> = vec![Vec::new(); keys.len()];
        for &(a, b) in &edges {
            if ok(a, b) {
                nb[a as usize].push(b);
                nb[b as usize].push(a);
            }
        }
        // The best continuation at v of the edge arriving from w: (next vertex, turn in radians).
        let best = |w: u32, v: u32| -> Option<(u32, f64)> {
            let din = sub2(xz(pts[v as usize]), xz(pts[w as usize]));
            let mut r: Option<(u32, f64)> = None;
            for &u in &nb[v as usize] {
                if u == w {
                    continue;
                }
                let dout = sub2(xz(pts[u as usize]), xz(pts[v as usize]));
                let turn = cross2(din, dout).atan2(dot2(din, dout)).abs();
                if r.is_none_or(|(ru, rt)| turn < rt - 1e-12 || ((turn - rt).abs() <= 1e-12 && u < ru)) {
                    r = Some((u, turn));
                }
            }
            r.filter(|&(_, t)| t <= opt.max_turn_deg.to_radians())
        };
        let cont = |w: u32, v: u32| -> Option<(u32, f64)> {
            let (u, t) = best(w, v)?;
            (best(u, v)?.0 == w).then_some((u, t))
        };
        // An edge is seen on the mesh's boundary or between faces that look different.
        let seen = |a: u32, b: u32| -> bool {
            let fs = &efaces[&(a.min(b), a.max(b))];
            if fs.len() != 2 {
                return true;
            }
            let (f0, f1) = (fs[0] as usize, fs[1] as usize);
            if look[f0].key != look[f1].key {
                return true;
            }
            if look[f0].tex == look[f1].tex {
                return false;
            }
            let uv = |f: usize, v: u32| {
                faces[f]
                    .iter()
                    .position(|&k| k == keys[v as usize])
                    .map(|i| look[f].uv[i])
            };
            uv(f0, a) != uv(f1, a) || uv(f0, b) != uv(f1, b)
        };
        let mut cuts: Cuts = BTreeMap::new();
        for &(a, b) in &edges {
            if !ok(a, b) || frozen.contains(&(a, b)) || !seen(a, b) {
                continue;
            }
            let (a, b) = if keys[a as usize] <= keys[b as usize] {
                (a, b)
            } else {
                (b, a)
            };
            let (ca, cb) = (cont(b, a), cont(a, b));
            let turn = ca.map_or(0.0, |c| c.1).max(cb.map_or(0.0, |c| c.1));
            if turn < opt.min_turn_deg.to_radians() {
                continue;
            }
            let (p1, p2) = (xz(pts[a as usize]), xz(pts[b as usize]));
            let p0 = ca.map_or([2.0 * p1[0] - p2[0], 2.0 * p1[1] - p2[1]], |c| xz(pts[c.0 as usize]));
            let p3 = cb.map_or([2.0 * p2[0] - p1[0], 2.0 * p2[1] - p1[1]], |c| xz(pts[c.0 as usize]));
            let d = sub2(p2, p1);
            let l = len2(d);
            let side = |q: [f64; 2]| cross2(d, sub2(q, p1)) / l;
            let along = |q: [f64; 2]| dot2(d, sub2(q, p1)) / (l * l);
            let mut dev: f64 = 0.0;
            for k in 1..32 {
                dev = dev.max(side(catmull(p0, p1, p2, p3, f64::from(k) / 32.0)).abs());
            }
            let cap = opt.max_offset.min(opt.max_share * l);
            let scale = if dev > cap { cap / dev } else { 1.0 };
            if dev * scale < opt.min_offset {
                continue;
            }
            let mean = (ca.map_or(0.0, |c| c.1) + cb.map_or(0.0, |c| c.1)) / 2.0;
            let n = ((mean.to_degrees() / opt.slice_deg).ceil() as usize).clamp(2, opt.max_slices);
            let mut around: BTreeSet<u32> = BTreeSet::new();
            around.extend(vfaces[a as usize].iter().filter(|&&f| road[f as usize]));
            around.extend(vfaces[b as usize].iter().filter(|&&f| road[f as usize]));
            let polys: Vec<&[[f64; 3]]> = around.iter().map(|&f| &fpoly[f as usize][..]).collect();
            let (ya, yb) = (pts[a as usize][1], pts[b as usize][1]);
            let mut cut = Vec::new();
            let mut last = 0.0;
            let mut good = true;
            for k in 1..n {
                let q = catmull(p0, p1, p2, p3, k as f64 / n as f64);
                let s = along(q);
                let off = side(q) * scale;
                let nrm = [-d[1] / l, d[0] / l];
                let r = [p1[0] + d[0] * s + nrm[0] * off, p1[1] + d[1] * s + nrm[1] * off];
                if s <= last + 1e-6 || s >= 1.0 - 1e-6 {
                    good = false;
                    break;
                }
                last = s;
                let lin = ya + (yb - ya) * s;
                let y = surface_height(&polys, r, lin).unwrap_or(lin);
                cut.push((s, [r[0], y, r[1]]));
            }
            if !good || cut.is_empty() {
                continue;
            }
            cuts.insert((keys[a as usize], keys[b as usize]), cut);
        }
        // No piece may turn over: a face whose pieces would gets none of its edges cut, until none does.
        loop {
            let mut drop: BTreeSet<(WKey, WKey)> = BTreeSet::new();
            for f in faces {
                let n = f.len();
                let ek = |k: usize| {
                    if f[k] <= f[(k + 1) % n] {
                        (f[k], f[(k + 1) % n])
                    } else {
                        (f[(k + 1) % n], f[k])
                    }
                };
                if !(0..n).any(|k| cuts.contains_key(&ek(k))) {
                    continue;
                }
                let o = m(f[0]);
                let loc = |p: [f64; 3]| [(p[0] - o[0]) as f32, (p[1] - o[1]) as f32, (p[2] - o[2]) as f32];
                let cs: Vec<Corner> = f
                    .iter()
                    .map(|&k| Corner {
                        pos: loc(m(k)),
                        ..Default::default()
                    })
                    .collect();
                let cl: Vec<Vec<(f32, [f32; 3])>> = (0..n)
                    .map(|k| {
                        let c = cuts.get(&ek(k)).cloned().unwrap_or_default();
                        let c: Vec<(f64, [f64; 3])> = if f[k] <= f[(k + 1) % n] {
                            c
                        } else {
                            c.into_iter().rev().map(|(s, p)| (1.0 - s, p)).collect()
                        };
                        c.into_iter().map(|(s, p)| (s as f32, loc(p))).collect()
                    })
                    .collect();
                if let Some((pcs, _)) = split_face(&cs, &cl)
                    && pcs.iter().any(|t| turned(&cs, t))
                {
                    drop.extend((0..n).map(ek));
                }
            }
            let before = cuts.len();
            cuts.retain(|k, _| !drop.contains(k));
            if cuts.len() == before {
                break;
            }
        }
        Curves { cuts }
    }

    /// The cut of edge a -> b as (fraction from a, world point), in that direction; None: not cut.
    pub fn cut(&self, a: WKey, b: WKey) -> Option<Vec<(f64, [f64; 3])>> {
        if a <= b {
            self.cuts.get(&(a, b)).cloned()
        } else {
            self.cuts
                .get(&(b, a))
                .map(|c| c.iter().rev().map(|&(s, p)| (1.0 - s, p)).collect())
        }
    }
}

/// One corner of a face to split: position, color, UV.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Corner {
    pub pos: [f32; 3],
    pub col: [f32; 4],
    pub uv: [f32; 2],
}

fn lerp_corner(a: &Corner, b: &Corner, t: f32, pos: [f32; 3]) -> Corner {
    let l = |x: f32, y: f32| x + (y - x) * t;
    Corner {
        pos,
        col: [
            l(a.col[0], b.col[0]),
            l(a.col[1], b.col[1]),
            l(a.col[2], b.col[2]),
            l(a.col[3], b.col[3]),
        ],
        uv: [l(a.uv[0], b.uv[0]), l(a.uv[1], b.uv[1])],
    }
}

/// Re-triangulates a face (3 or 4 corners in cycle order) whose edges are cut (`cuts[k]`: edge k's interior points
/// as (fraction from corner k, position)). None when no edge is cut; else the pieces and whether they are a
/// center fan.
pub fn split_face(c: &[Corner], cuts: &[Vec<(f32, [f32; 3])>]) -> Option<(Vec<[Corner; 3]>, bool)> {
    let n = c.len();
    if cuts.iter().all(|e| e.is_empty()) {
        return None;
    }
    let chain = |k: usize| -> Vec<(f32, Corner)> {
        let (a, b) = (&c[k], &c[(k + 1) % n]);
        let mut v = vec![(0.0, *a)];
        v.extend(cuts[k].iter().map(|&(t, p)| (t, lerp_corner(a, b, t, p))));
        v.push((1.0, *b));
        v
    };
    let mut out = Vec::new();
    let cut: Vec<bool> = cuts.iter().map(|e| !e.is_empty()).collect();
    if n == 4 && twist(c) > TWIST {
        // A twisted quad keeps GT2's fold along 0-2: each of its triangles fanned from the corner opposite its cut
        // edge, when no piece turns over.
        let tri_fan = |t: [usize; 3]| -> Option<Vec<[Corner; 3]>> {
            let mut v = Vec::new();
            let (k01, k12) = (t[0], t[1]);
            match (cut[k01], cut[k12]) {
                (true, true) => return None,
                (false, false) => v.push([c[t[0]], c[t[1]], c[t[2]]]),
                (true, false) => {
                    for w in chain(k01).windows(2) {
                        v.push([w[0].1, w[1].1, c[t[2]]]);
                    }
                }
                (false, true) => {
                    for w in chain(k12).windows(2) {
                        v.push([w[0].1, w[1].1, c[t[0]]]);
                    }
                }
            }
            Some(v)
        };
        if let (Some(mut a), Some(b)) = (tri_fan([0, 1, 2]), tri_fan([2, 3, 0])) {
            a.extend(b);
            let area = |p: &[Corner; 3]| {
                (p[1].pos[0] - p[0].pos[0]) * (p[2].pos[2] - p[0].pos[2])
                    - (p[1].pos[2] - p[0].pos[2]) * (p[2].pos[0] - p[0].pos[0])
            };
            let sign = area(&[c[0], c[1], c[2]]);
            if a.iter().all(|p| area(p) * sign > 0.0) {
                return Some((a, false));
            }
        }
    }
    if n == 4
        && let Some(r) = (0..4).find(|&r| cut[r] && !cut[(r + 1) % 4] && !cut[(r + 3) % 4])
    {
        // a ladder between edge r and edge r+2 reversed
        let bot = chain(r);
        let top: Vec<(f32, Corner)> = chain((r + 2) % 4)
            .into_iter()
            .rev()
            .map(|(t, q)| (1.0 - t, q))
            .collect();
        let (mut i, mut j) = (0, 0);
        while i + 1 < bot.len() || j + 1 < top.len() {
            if i + 1 < bot.len() && (j + 1 >= top.len() || bot[i + 1].0 <= top[j + 1].0) {
                out.push([bot[i].1, bot[i + 1].1, top[j].1]);
                i += 1;
            } else {
                out.push([bot[i].1, top[j + 1].1, top[j].1]);
                j += 1;
            }
        }
        return Some((out, false));
    }
    if n == 3 && cut.iter().filter(|&&x| x).count() == 1 {
        let k = (0..3).find(|&k| cut[k]).unwrap_or(0);
        let ch = chain(k);
        let o = c[(k + 2) % 3];
        for w in ch.windows(2) {
            out.push([w[0].1, w[1].1, o]);
        }
        return Some((out, false));
    }
    // a fan around the center
    let mut ring: Vec<Corner> = Vec::new();
    for k in 0..n {
        let ch = chain(k);
        ring.extend(ch[..ch.len() - 1].iter().map(|x| x.1));
    }
    let f = 1.0 / n as f32;
    let mut ctr = Corner::default();
    for q in c {
        for i in 0..3 {
            ctr.pos[i] += q.pos[i] * f;
        }
        for i in 0..4 {
            ctr.col[i] += q.col[i] * f;
        }
        for i in 0..2 {
            ctr.uv[i] += q.uv[i] * f;
        }
    }
    for i in 0..ring.len() {
        out.push([ring[i], ring[(i + 1) % ring.len()], ctr]);
    }
    Some((out, true))
}

/// The face's top-view winding (twice its signed area).
fn winding(c: &[Corner]) -> f32 {
    let n = c.len();
    (0..n)
        .map(|k| c[k].pos[0] * c[(k + 1) % n].pos[2] - c[(k + 1) % n].pos[0] * c[k].pos[2])
        .sum()
}

/// Does piece `t` of face `c` turn over (top view; slivers under 1 cm2 aside)?
fn turned(c: &[Corner], t: &[Corner; 3]) -> bool {
    let a = (t[1].pos[0] - t[0].pos[0]) * (t[2].pos[2] - t[0].pos[2])
        - (t[1].pos[2] - t[0].pos[2]) * (t[2].pos[0] - t[0].pos[0]);
    a * winding(c) < 0.0 && a.abs() > 2e-4
}

/// A quad's twist: corner 3's distance (meters) from the plane of corners 0, 1, 2.
fn twist(c: &[Corner]) -> f32 {
    let d = |a: [f32; 3], b: [f32; 3]| [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let (u, v, w) = (d(c[0].pos, c[1].pos), d(c[0].pos, c[2].pos), d(c[0].pos, c[3].pos));
    let n = [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ];
    let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if l < 1e-9 {
        0.0
    } else {
        (n[0] * w[0] + n[1] * w[1] + n[2] * w[2]).abs() / l
    }
}

/// Quads twisted by more than this (meters) keep their fold.
const TWIST: f32 = 0.03;

/// The parent face's corners as the four sort points a piece carries (a triangle repeats its first).
pub fn parent_corners(c: &[[f32; 3]]) -> [[f32; 3]; 4] {
    [c[0], c[1], c[2], if c.len() == 4 { c[3] } else { c[0] }]
}

/// The (sort, sort2) points of a piece's three vertices: the parent's four corners spread so the two differ at
/// every vertex.
pub fn sort_slots(c: &[[f32; 3]; 4]) -> [([f32; 3], [f32; 3]); 3] {
    [(c[0], c[1]), (c[2], c[3]), (c[0], c[2])]
}
