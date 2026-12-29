//! Draw order on cars: the layer model.
//!
//! GT2 has no depth buffer. It draws a car in painter's order (resident 800616A8): each face goes into the
//! ordering-table slot of its depth plus its slot offset (word 4 bits 1-4, minus 8; a slot is 1/8 m). Lettering,
//! badges, lamp lenses and grilles are faces laid on the body with a smaller offset (drawn after it), black inner
//! panels carry a larger one (drawn before it), and a lens on the same corners as the body face under it wins by the
//! list order. Many such faces lie a little inside the surface they belong to.
//!
//! The renderer draws with a depth buffer and owns its draw order; GT2's offsets only seed it:
//!
//! * Every face gets a class: body (never moved), inner (drawn under the faces over it), decal or lamp (drawn over
//!   the faces under it; lamp = a decal with the brake flag), or plain (no layer treatment). Seeds: offset 0 body,
//!   negative decal (lamp with the brake flag), positive inner; [`RULES`] moves single faces of some disc cars.
//! * Two faces facing the same way that overlap along the mover's normal, the surface within [`REACH`], are in
//!   conflict when GT2 draws the farther one last. The face of the class farther from the body is the mover; its
//!   pieces over the anchor are laid onto the anchor's plane (clipped to the anchor's triangles, texture coordinates
//!   and colors interpolated, so the picture along the normal is unchanged); the rest stays.
//! * Every face gets a rank: 0 in no conflict, 1 + the anchor's for a face drawn over it, the anchor's - 1 for one
//!   drawn under. The renderer draws ranks as passes (`Material::draw_layer`).
//!
//! Deterministic: ordered maps and a fixed iteration order. This is legacy gt2-car `layers.rs` (view revision 4)
//! rewritten; the results are the same bit for bit (the converted OVol is the check).

use std::collections::{BTreeMap, BTreeSet};

use super::cdo::{Lod, corners};

/// A surface farther than this (meters, along the mover's normal) is another part of the car.
pub const REACH: f64 = 0.05;
/// A surface this far on the wrong side (meters) still counts as on it.
pub const TIE: f64 = 0.0002;
/// Two faces conflict only when their normals' cosine is at least this.
pub const MIN_FACING: f64 = 0.5;
/// Pieces smaller than this (square meters) are dropped.
const MIN_AREA: f64 = 1e-11;
/// The lowest and highest rank.
pub const MAX_RANK: i8 = 4;
/// The largest per-rule reach (meters).
const MAX_REACH: f64 = 0.5;

type V3 = [f64; 3];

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
fn f64s(p: [f32; 3]) -> V3 {
    [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])]
}

/// A face's class.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Class {
    Plain,
    Inner,
    Body,
    Decal,
    Lamp,
}

impl Class {
    /// -1 under the body, 0 the body, 1 over it.
    pub fn level(self) -> i8 {
        match self {
            Class::Inner => -1,
            Class::Body | Class::Plain => 0,
            Class::Decal | Class::Lamp => 1,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Class::Plain => "plain",
            Class::Inner => "inner",
            Class::Body => "body",
            Class::Decal => "decal",
            Class::Lamp => "lamp",
        }
    }
}

/// What GT2 stores about one face (numbered over the lists F3, F4, FT3, FT4 in order).
#[derive(Clone, Debug)]
pub struct FaceInfo {
    /// The slot offset (-8..7).
    pub offset: i8,
    /// Sorted by the farthest corner (else the nearest).
    pub far: bool,
    pub brake: bool,
    /// The GT2 vertex indices, sorted (twins share them).
    pub corners: Vec<u8>,
}

/// The faces of a LOD in GT2's numbering.
pub fn face_infos(l: &Lod) -> Vec<FaceInfo> {
    let mut out = Vec::new();
    for (li, list) in l.lists.iter().enumerate() {
        let n = corners(li);
        for f in list {
            let mut c: Vec<u8> = f.v[..n].to_vec();
            c.sort_unstable();
            out.push(FaceInfo {
                offset: ((f.order >> 1) & 15) as i8 - 8,
                far: f.order & 1 != 0,
                brake: f.flags & 4 != 0,
                corners: c,
            });
        }
    }
    out
}

fn seed(f: &FaceInfo) -> Class {
    match f.offset {
        0 => Class::Body,
        o if o < 0 => {
            if f.brake {
                Class::Lamp
            } else {
                Class::Decal
            }
        }
        _ => Class::Inner,
    }
}

/// One rule for a disc car where the seeds and the conflict rule differ visibly from GT2's order
/// (all LOD 0): (car, day model only, face, class, reach).
type Rule = (&'static str, bool, u32, Class, Option<f64>);

/// The per-car rules.
pub const RULES: &[Rule] = &[
    ("a222r", true, 225, Class::Inner, None),
    ("a222r", true, 226, Class::Inner, None),
    ("a2gcr", true, 152, Class::Inner, None),
    ("a2gcr", true, 153, Class::Inner, None),
    ("a2l7r", true, 152, Class::Inner, None),
    ("a2l7r", true, 153, Class::Inner, None),
    ("goasr", false, 49, Class::Decal, None),
    ("h2sin", false, 107, Class::Inner, None),
    ("h2sin", false, 106, Class::Inner, None),
    ("ia54r", false, 167, Class::Decal, None),
    ("ia54r", false, 101, Class::Decal, None),
    ("ia54r", false, 218, Class::Inner, None),
    ("ia54r", false, 219, Class::Inner, None),
    ("ia56r", false, 167, Class::Decal, None),
    ("ia56r", false, 101, Class::Decal, None),
    ("ia56r", false, 218, Class::Inner, None),
    ("ia56r", false, 219, Class::Inner, None),
    ("ildrr", false, 109, Class::Decal, None),
    ("ildrr", false, 110, Class::Decal, None),
    ("ildvr", false, 109, Class::Decal, None),
    ("ildvr", false, 110, Class::Decal, None),
    ("m2w6r", false, 163, Class::Inner, None),
    ("m2w6r", false, 217, Class::Decal, None),
    ("mmgor", false, 149, Class::Inner, None),
    ("n24zr", true, 175, Class::Inner, None),
    ("n24zr", true, 87, Class::Inner, None),
    ("n24zr", true, 88, Class::Inner, None),
    ("n2m4n", false, 162, Class::Inner, None),
    ("q2oen", false, 107, Class::Decal, None),
    ("q2s4n", false, 63, Class::Decal, None),
    ("q2sgn", false, 78, Class::Decal, None),
    ("q2stn", false, 63, Class::Decal, None),
    ("q2x4n", false, 65, Class::Decal, None),
    ("s2a6s", false, 206, Class::Decal, None),
    ("s2a6s", false, 207, Class::Decal, None),
    ("s2lgr", false, 129, Class::Inner, None),
    ("s2lgr", false, 187, Class::Inner, None),
    ("s2lwn", false, 73, Class::Decal, Some(0.09)),
    ("s2lwn", false, 127, Class::Decal, Some(0.09)),
    ("s2lwr", false, 88, Class::Decal, None),
    ("s2lwr", false, 142, Class::Decal, None),
    ("s2lwr", false, 65, Class::Inner, None),
    ("t29nr", false, 125, Class::Inner, None),
    ("t2g8r", false, 123, Class::Decal, None),
    ("t2g8r", false, 124, Class::Decal, None),
    ("t2g9r", false, 127, Class::Decal, None),
    ("t2g9r", false, 128, Class::Decal, None),
    ("t2h8r", false, 123, Class::Decal, None),
    ("t2h8r", false, 124, Class::Decal, None),
    ("t2h9r", false, 128, Class::Decal, None),
    ("t2h9r", false, 127, Class::Decal, None),
    ("t2prn", false, 143, Class::Inner, None),
    ("t2x3n", false, 161, Class::Inner, None),
];

/// The classes and reaches of a LOD's faces: the seeds and [`REACH`], then [`RULES`] when `rules` (car `code`,
/// `night`: the night model).
pub fn resolve(faces: &[FaceInfo], code: &str, night: bool, lod: usize, rules: bool) -> (Vec<Class>, Vec<f64>) {
    let mut c: Vec<Class> = faces.iter().map(seed).collect();
    let mut reach = vec![REACH; faces.len()];
    if !rules || lod != 0 {
        return (c, reach);
    }
    for &(car, day_only, face, class, r) in RULES {
        if car != code || (day_only && night) {
            continue;
        }
        if let Some(i) = usize::try_from(face).ok().filter(|&i| i < faces.len()) {
            c[i] = class;
            if let Some(x) = r {
                reach[i] = x.clamp(TIE, MAX_REACH);
            }
        }
    }
    (c, reach)
}

/// One corner.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vert {
    pub pos: [f32; 3],
    pub nor: [f32; 3],
    pub col: [f32; 4],
    pub uv: [f32; 2],
}

/// One triangle: its primitive (`part`), its GT2 face, corners, and (out) its rank.
#[derive(Clone, Debug)]
pub struct STri {
    pub part: u32,
    pub face: Option<u32>,
    pub c: [Vert; 3],
    pub rank: i8,
}

#[derive(Clone, Copy)]
struct G {
    p: [V3; 3],
    n: V3,
    lo: V3,
    hi: V3,
}

fn geom(t: &STri) -> Option<G> {
    let p = [f64s(t.c[0].pos), f64s(t.c[1].pos), f64s(t.c[2].pos)];
    let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
    let len = dot(n, n).sqrt();
    // also false for NaN
    if len.partial_cmp(&1e-12) != Some(std::cmp::Ordering::Greater) {
        return None;
    }
    let n = [n[0] / len, n[1] / len, n[2] / len];
    let mut lo = p[0];
    let mut hi = p[0];
    for q in &p[1..] {
        for k in 0..3 {
            lo[k] = lo[k].min(q[k]);
            hi[k] = hi[k].max(q[k]);
        }
    }
    Some(G { p, n, lo, hi })
}

type P2 = [f64; 2];

struct Frame {
    o: V3,
    u: V3,
    v: V3,
    n: V3,
}

impl Frame {
    fn of(g: &G) -> Frame {
        let e = sub(g.p[1], g.p[0]);
        let l = dot(e, e).sqrt();
        let u = [e[0] / l, e[1] / l, e[2] / l];
        let v = cross(g.n, u);
        Frame {
            o: g.p[0],
            u,
            v,
            n: g.n,
        }
    }
    fn to2(&self, p: V3) -> P2 {
        let d = sub(p, self.o);
        [dot(d, self.u), dot(d, self.v)]
    }
    fn to3(&self, q: P2) -> V3 {
        [0, 1, 2].map(|k| self.o[k] + q[0] * self.u[k] + q[1] * self.v[k])
    }
}

/// a x + b y + c >= 0.
type Half = [f64; 3];

fn clip(poly: &[P2], h: Half) -> Vec<P2> {
    let f = |p: P2| h[0] * p[0] + h[1] * p[1] + h[2];
    let mut out = Vec::with_capacity(poly.len() + 1);
    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[(i + 1) % poly.len()];
        let (fa, fb) = (f(a), f(b));
        if fa >= 0.0 {
            out.push(a);
        }
        if (fa >= 0.0) != (fb >= 0.0) {
            let t = fa / (fa - fb);
            out.push([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]);
        }
    }
    out
}

fn area(poly: &[P2]) -> f64 {
    let mut s = 0.0;
    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[(i + 1) % poly.len()];
        s += a[0] * b[1] - a[1] * b[0];
    }
    s * 0.5
}

/// The region of the mover's plane over an anchor triangle within the band `[lo, hi]` of the signed distance g
/// (meters along the mover's normal, + = the anchor in front): half-planes, and g as an affine function of (u, v).
fn region(fr: &Frame, a: &G, lo: f64, hi: f64) -> Option<(Vec<Half>, [f64; 3])> {
    let dn = dot(a.n, fr.n);
    if dn < MIN_FACING {
        return None;
    }
    let q: Vec<P2> = a.p.iter().map(|&p| fr.to2(p)).collect();
    let s = area(&q);
    if s.abs() < MIN_AREA {
        return None;
    }
    let sign = if s > 0.0 { 1.0 } else { -1.0 };
    let mut hs = Vec::with_capacity(5);
    for i in 0..3 {
        let (p, r) = (q[i], q[(i + 1) % 3]);
        let (dx, dy) = (r[0] - p[0], r[1] - p[1]);
        hs.push([-dy * sign, dx * sign, (dy * p[0] - dx * p[1]) * sign]);
    }
    let base = dot(a.n, sub(a.p[0], fr.o)) / dn;
    let gu = -dot(a.n, fr.u) / dn;
    let gv = -dot(a.n, fr.v) / dn;
    let g = [gu, gv, base];
    hs.push([gu, gv, base - lo]);
    hs.push([-gu, -gv, hi - base]);
    Some((hs, g))
}

fn inter(poly: &[P2], hs: &[Half]) -> Vec<P2> {
    let mut p = poly.to_vec();
    for &h in hs {
        if p.len() < 3 {
            return Vec::new();
        }
        p = clip(&p, h);
    }
    if p.len() < 3 { Vec::new() } else { p }
}

/// `poly` minus the intersection of `hs`: convex pieces.
fn minus(poly: &[P2], hs: &[Half]) -> Vec<Vec<P2>> {
    let mut out = Vec::new();
    let mut rest = poly.to_vec();
    for &h in hs {
        if rest.len() < 3 {
            break;
        }
        let outside = clip(&rest, [-h[0], -h[1], -h[2]]);
        if outside.len() >= 3 && area(&outside).abs() > MIN_AREA {
            out.push(outside);
        }
        rest = clip(&rest, h);
    }
    out
}

/// The relation GT2's data gives two overlapping faces: (over, under, geometric: two decals of one offset, ordered
/// by which lies in front).
fn relation(a: u32, b: u32, info: &[FaceInfo], cls: &[Class]) -> Option<(u32, u32, bool)> {
    let (ca, cb) = (cls[a as usize], cls[b as usize]);
    if ca == Class::Plain || cb == Class::Plain {
        return None;
    }
    let (la, lb) = (ca.level(), cb.level());
    if la != lb {
        return Some(if la > lb { (a, b, false) } else { (b, a, false) });
    }
    let (fa, fb) = (&info[a as usize], &info[b as usize]);
    if fa.corners == fb.corners {
        let over = |x: &FaceInfo, y: &FaceInfo, xi: u32, yi: u32| match (x.far, y.far) {
            (p, q) if p == q => x.offset < y.offset || (x.offset == y.offset && xi < yi),
            (false, true) => x.offset <= y.offset,
            _ => false,
        };
        return if over(fa, fb, a, b) {
            Some((a, b, false))
        } else if over(fb, fa, b, a) {
            Some((b, a, false))
        } else {
            None
        };
    }
    if la == 0 {
        return None;
    }
    if fa.offset != fb.offset {
        return Some(if fa.offset < fb.offset {
            (a, b, false)
        } else {
            (b, a, false)
        });
    }
    (la > 0).then_some((a, b, true))
}

fn mover(o: u32, u: u32, cls: &[Class]) -> (u32, u32, bool) {
    let (lo, lu) = (cls[o as usize].level(), cls[u as usize].level());
    let over_moves = if lo != lu { lo.abs() >= lu.abs() } else { lo >= 0 };
    if over_moves { (o, u, true) } else { (u, o, false) }
}

fn band(over_mover: bool, geometric: bool, reach: f64) -> (f64, f64) {
    if geometric {
        (-REACH, REACH)
    } else if over_mover {
        (-TIE, reach)
    } else {
        (-reach, TIE)
    }
}

fn pairs(g: &[Option<G>], soup: &[STri], reach: f64) -> Vec<(usize, usize, G, G)> {
    let mut ord: Vec<(usize, G)> = (0..soup.len())
        .filter(|&i| soup[i].face.is_some())
        .filter_map(|i| g[i].map(|x| (i, x)))
        .collect();
    ord.sort_by(|a, b| a.1.lo[0].total_cmp(&b.1.lo[0]).then(a.0.cmp(&b.0)));
    let mut out = Vec::new();
    for (k, &(i, gi)) in ord.iter().enumerate() {
        for &(j, gj) in &ord[k + 1..] {
            if gj.lo[0] > gi.hi[0] + reach {
                break;
            }
            if soup[i].face == soup[j].face || dot(gi.n, gj.n) < MIN_FACING {
                continue;
            }
            if (1..3).any(|a| gj.lo[a] > gi.hi[a] + reach || gi.lo[a] > gj.hi[a] + reach) {
                continue;
            }
            out.push((
                i.min(j),
                i.max(j),
                if i < j { gi } else { gj },
                if i < j { gj } else { gi },
            ));
        }
    }
    out
}

fn overlap(gm: &G, ga: &G, band: (f64, f64)) -> Option<(f64, f64)> {
    let fr = Frame::of(gm);
    let tri: Vec<P2> = gm.p.iter().map(|&p| fr.to2(p)).collect();
    let (hs, g) = region(&fr, ga, band.0, band.1)?;
    let r = inter(&tri, &hs);
    let s = area(&r);
    if s <= MIN_AREA {
        return None;
    }
    let c = r.iter().fold([0.0, 0.0], |c, p| [c[0] + p[0], c[1] + p[1]]);
    let c = [c[0] / r.len() as f64, c[1] / r.len() as f64];
    Some((s, g[0] * c[0] + g[1] * c[1] + g[2]))
}

/// Lays the movers onto their anchors and ranks every face. `soup`'s triangles keep their order; a mover's
/// triangle is replaced by its pieces in place. `info`, `cls` and `reach` are per GT2 face. Returns whether any
/// conflict was found (none: `soup` is untouched).
pub fn apply(soup: &mut Vec<STri>, info: &[FaceInfo], cls: &[Class], reach: &[f64]) -> bool {
    let reach_of = |f: u32| reach.get(f as usize).copied().unwrap_or(REACH);
    let wide = reach.iter().copied().fold(REACH, f64::max);
    let known = |f: Option<u32>| f.filter(|&f| (f as usize) < info.len() && (f as usize) < cls.len());
    let g: Vec<Option<G>> = soup
        .iter()
        .map(|t| if known(t.face).is_some() { geom(t) } else { None })
        .collect();
    // 1. conflicts (face level): (mover, anchor) -> (over mover, geometric)
    let mut edges: BTreeMap<(u32, u32), (bool, bool)> = BTreeMap::new();
    let mut geo: BTreeMap<(u32, u32), (f64, f64)> = BTreeMap::new();
    let mut stacked: BTreeSet<(u32, u32)> = BTreeSet::new();
    for (i, j, gi, gj) in pairs(&g, soup, wide) {
        let (Some(fi), Some(fj)) = (soup[i].face, soup[j].face) else {
            continue;
        };
        let Some((o, u, geometric)) = relation(fi, fj, info, cls) else {
            continue;
        };
        if geometric {
            let (a, ga, gb) = if fi < fj { (fi, &gi, &gj) } else { (fj, &gj, &gi) };
            let b = if a == fi { fj } else { fi };
            if let Some((s, gc)) = overlap(ga, gb, band(true, true, REACH)) {
                let e = geo.entry((a, b)).or_insert((0.0, 0.0));
                e.0 += gc * s;
                e.1 += s;
            }
            continue;
        }
        let (m, a, over_mover) = mover(o, u, cls);
        let (gm, ga) = if m == fi { (&gi, &gj) } else { (&gj, &gi) };
        if overlap(gm, ga, band(over_mover, false, reach_of(m))).is_some() {
            edges.insert((m, a), (over_mover, false));
        } else if over_mover && overlap(gm, ga, band(true, true, REACH)).is_some() {
            stacked.insert((m, a));
        }
    }
    let movers: BTreeSet<u32> = edges.keys().map(|k| k.0).collect();
    for (&(a, b), &(sg, s)) in &geo {
        if !(movers.contains(&a) && movers.contains(&b)) || s <= 0.0 {
            continue;
        }
        let mean = sg / s;
        let b_over = if mean > TIE {
            true
        } else if mean < -TIE {
            false
        } else {
            b < a
        };
        let (m, an) = if b_over { (b, a) } else { (a, b) };
        edges.insert((m, an), (true, true));
    }
    for &(o, u) in &stacked {
        if movers.contains(&o) && movers.contains(&u) && !edges.contains_key(&(u, o)) {
            edges.insert((o, u), (true, true));
        }
    }
    if edges.is_empty() {
        return false;
    }
    // 2. ranks
    let mut rank: BTreeMap<u32, i8> = BTreeMap::new();
    for _ in 0..(2 * MAX_RANK as usize + 2) {
        let mut changed = false;
        for (&(m, a), &(over, _)) in &edges {
            let ra = rank.get(&a).copied().unwrap_or(0);
            let cur = rank.get(&m).copied().unwrap_or(0);
            let want = if over {
                cur.max(ra + 1).max(1)
            } else {
                cur.min(ra - 1).min(-1)
            }
            .clamp(-MAX_RANK, MAX_RANK);
            if want != cur {
                rank.insert(m, want);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    // 3. geometry: under-movers first, then over-movers, each against its anchors' current triangles
    let mut anchors: BTreeMap<u32, Vec<(u32, bool, bool)>> = BTreeMap::new();
    for (&(m, a), &(over, geometric)) in &edges {
        anchors.entry(m).or_default().push((a, over, geometric));
    }
    let mut order: Vec<(i32, u32)> = anchors
        .keys()
        .map(|&m| {
            let r = i32::from(rank.get(&m).copied().unwrap_or(0));
            (if r < 0 { -r } else { 100 + r }, m)
        })
        .collect();
    order.sort();
    let mut by_face: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for (i, t) in soup.iter().enumerate() {
        if let Some(f) = known(t.face) {
            by_face.entry(f).or_default().push(i);
        }
    }
    let mut replaced: BTreeMap<usize, Vec<STri>> = BTreeMap::new();
    for &(_, m) in &order {
        let list = &anchors[&m];
        let mr = rank.get(&m).copied().unwrap_or(0);
        let mreach = reach_of(m);
        let mut cand: Vec<(i8, bool, bool, STri)> = Vec::new();
        for &(a, over, geometric) in list {
            let ar = rank.get(&a).copied().unwrap_or(0);
            for &ti in by_face.get(&a).map(Vec::as_slice).unwrap_or(&[]) {
                match replaced.get(&ti) {
                    Some(v) => cand.extend(v.iter().map(|t| (ar, over, geometric, t.clone()))),
                    None => cand.push((ar, over, geometric, soup[ti].clone())),
                }
            }
        }
        for &ti in by_face.get(&m).map(Vec::as_slice).unwrap_or(&[]) {
            let t = soup[ti].clone();
            let Some(gm) = geom(&t) else { continue };
            let fr = Frame::of(&gm);
            let tri2: Vec<P2> = gm.p.iter().map(|&p| fr.to2(p)).collect();
            let mut regions: Vec<(i8, f64, Vec<Half>, [f64; 3])> = Vec::new();
            for (ar, over, geometric, at) in &cand {
                let Some(ga) = geom(at) else { continue };
                let r = mreach.max(REACH);
                if (0..3).any(|k| ga.lo[k] > gm.hi[k] + r || gm.lo[k] > ga.hi[k] + r) {
                    continue;
                }
                let b = band(*over, *geometric, mreach);
                let Some((hs, gf)) = region(&fr, &ga, b.0, b.1) else {
                    continue;
                };
                let rg = inter(&tri2, &hs);
                if area(&rg) <= MIN_AREA {
                    continue;
                }
                let c = rg.iter().fold([0.0, 0.0], |c, p| [c[0] + p[0], c[1] + p[1]]);
                let gc = gf[0] * c[0] / rg.len() as f64 + gf[1] * c[1] / rg.len() as f64 + gf[2];
                let key = if *over { -(*ar) } else { *ar };
                regions.push((key, gc.abs(), hs, gf));
            }
            if regions.is_empty() {
                continue;
            }
            regions.sort_by(|x, y| x.0.cmp(&y.0).then(x.1.total_cmp(&y.1)));
            let mut free: Vec<Vec<P2>> = vec![tri2.clone()];
            let mut pieces: Vec<(Vec<P2>, Option<[f64; 3]>)> = Vec::new();
            for (_, _, hs, gf) in &regions {
                let mut next = Vec::new();
                for p in &free {
                    let r = inter(p, hs);
                    if area(&r) > MIN_AREA {
                        pieces.push((r, Some(*gf)));
                        next.extend(minus(p, hs));
                    } else {
                        next.push(p.clone());
                    }
                }
                free = next;
            }
            for p in free {
                pieces.push((p, None));
            }
            let bary = |q: P2| {
                let (a, b, c) = (tri2[0], tri2[1], tri2[2]);
                let d = (b[1] - c[1]) * (a[0] - c[0]) + (c[0] - b[0]) * (a[1] - c[1]);
                let w0 = ((b[1] - c[1]) * (q[0] - c[0]) + (c[0] - b[0]) * (q[1] - c[1])) / d;
                let w1 = ((c[1] - a[1]) * (q[0] - c[0]) + (a[0] - c[0]) * (q[1] - c[1])) / d;
                [w0, w1, 1.0 - w0 - w1]
            };
            let corner = |q: P2, gf: Option<[f64; 3]>| -> Vert {
                let w = bary(q);
                let x = fr.to3(q);
                let lift = gf.map(|g| g[0] * q[0] + g[1] * q[1] + g[2]).unwrap_or(0.0);
                let mix = |f: &dyn Fn(&Vert) -> f32| {
                    (w[0] * f64::from(f(&t.c[0])) + w[1] * f64::from(f(&t.c[1])) + w[2] * f64::from(f(&t.c[2]))) as f32
                };
                let mut v = Vert {
                    pos: [0, 1, 2].map(|k| (x[k] + lift * fr.n[k]) as f32),
                    nor: [0, 1, 2].map(|k| mix(&|c: &Vert| c.nor[k])),
                    col: [0, 1, 2, 3].map(|k| mix(&|c: &Vert| c.col[k])),
                    uv: [0, 1].map(|k| mix(&|c: &Vert| c.uv[k])),
                };
                let l = (v.nor[0] * v.nor[0] + v.nor[1] * v.nor[1] + v.nor[2] * v.nor[2]).sqrt();
                if l > 0.0 {
                    v.nor = v.nor.map(|x| x / l);
                }
                v
            };
            let mut out = Vec::new();
            for (p, gf) in pieces {
                if area(&p) <= MIN_AREA {
                    continue;
                }
                for k in 1..p.len() - 1 {
                    out.push(STri {
                        part: t.part,
                        face: t.face,
                        c: [corner(p[0], gf), corner(p[k], gf), corner(p[k + 1], gf)],
                        rank: mr,
                    });
                }
            }
            replaced.insert(ti, out);
        }
    }
    // 4. the soup: replaced triangles in place, ranks on every triangle of a ranked face
    let old = std::mem::take(soup);
    for (i, mut t) in old.into_iter().enumerate() {
        match replaced.remove(&i) {
            Some(v) => soup.extend(v),
            None => {
                t.rank = t.face.and_then(|f| rank.get(&f).copied()).unwrap_or(0);
                soup.push(t);
            }
        }
    }
    true
}
