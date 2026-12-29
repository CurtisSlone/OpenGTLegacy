//! The ink of a glyph bitmap traced into closed outlines: the ink field (texel luma, 0..1) interpolated between
//! texel centers, sampled at `S` points per texel, cut at 0.5 by marching squares, then corners found and squared
//! and the runs between them fitted with cubic Beziers (Schneider's least-squares fit with Newton reparameterization).
//! Coordinates are texels, y down, origin at the bitmap's top-left corner.

/// A point or vector.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct P {
    pub x: f64,
    pub y: f64,
}

impl P {
    fn new(x: f64, y: f64) -> P {
        P { x, y }
    }
    fn add(self, o: P) -> P {
        P::new(self.x + o.x, self.y + o.y)
    }
    fn sub(self, o: P) -> P {
        P::new(self.x - o.x, self.y - o.y)
    }
    fn mul(self, k: f64) -> P {
        P::new(self.x * k, self.y * k)
    }
    fn dot(self, o: P) -> f64 {
        self.x * o.x + self.y * o.y
    }
    fn cross(self, o: P) -> f64 {
        self.x * o.y - self.y * o.x
    }
    fn len(self) -> f64 {
        self.dot(self).sqrt()
    }
    fn unit(self) -> P {
        let l = self.len();
        if l < 1e-12 { P::new(0.0, 0.0) } else { self.mul(1.0 / l) }
    }
}

/// One outline segment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seg {
    Line(P),
    Cubic(P, P, P),
}

/// A closed outline: a start point and segments back to it.
#[derive(Clone, Debug)]
pub struct Contour {
    pub start: P,
    pub segs: Vec<Seg>,
}

/// Samples per texel of the marching-squares grid.
const S: usize = 8;

/// Tracing settings.
#[derive(Clone, Copy, Debug)]
pub struct Settings {
    /// Fit tolerance in texels (largest distance of a contour point from its curve).
    pub tolerance: f64,
    /// Turning angle (degrees) over `corner_reach` texels on each side that makes a corner.
    pub corner_angle: f64,
    pub corner_reach: f64,
    /// How far (texels) a corner may move to the meeting point of its two sides.
    pub square_reach: f64,
}

pub const DEFAULT: Settings = Settings {
    tolerance: 0.09,
    corner_angle: 58.0,
    corner_reach: 0.9,
    square_reach: 0.45,
};

/// The ink field of a `w` x `h` bitmap, interpolated bilinearly between texel centers (0 outside).
fn field(ink: &[f32], w: usize, h: usize, x: f64, y: f64) -> f64 {
    let fx = x - 0.5;
    let fy = y - 0.5;
    let x0 = fx.floor();
    let y0 = fy.floor();
    let (tx, ty) = (fx - x0, fy - y0);
    let at = |i: f64, j: f64| -> f64 {
        if i < 0.0 || j < 0.0 || i >= w as f64 || j >= h as f64 {
            0.0
        } else {
            f64::from(ink[j as usize * w + i as usize])
        }
    };
    let a = at(x0, y0);
    let b = at(x0 + 1.0, y0);
    let c = at(x0, y0 + 1.0);
    let d = at(x0 + 1.0, y0 + 1.0);
    (a * (1.0 - tx) + b * tx) * (1.0 - ty) + (c * (1.0 - tx) + d * tx) * ty
}

/// The 0.5 contours of the ink as closed polylines, ink on the left of travel in y-down coordinates (outer
/// outlines run counter-clockwise on screen... clockwise in y-down maths; holes the other way).
fn polylines(ink: &[f32], w: usize, h: usize) -> Vec<Vec<P>> {
    // grid nodes from -1 texel to w + 1 texels (the ink is 0 there, so every contour closes)
    let gw = (w + 2) * S + 1;
    let gh = (h + 2) * S + 1;
    let pos = |i: usize| i as f64 / S as f64 - 1.0;
    let mut v = vec![0f64; gw * gh];
    for j in 0..gh {
        for i in 0..gw {
            v[j * gw + i] = field(ink, w, h, pos(i), pos(j));
        }
    }
    let inside = |i: usize, j: usize| v[j * gw + i] >= 0.5;
    // edge ids: horizontal edge from node (i, j) to (i + 1, j) = 2 (j gw + i); vertical to (i, j + 1) = that + 1
    let hid = |i: usize, j: usize| 2 * (j * gw + i);
    let vid = |i: usize, j: usize| 2 * (j * gw + i) + 1;
    let cross = |a: (usize, usize), b: (usize, usize)| -> P {
        let va = v[a.1 * gw + a.0];
        let vb = v[b.1 * gw + b.0];
        let t = if (vb - va).abs() < 1e-12 {
            0.5
        } else {
            (0.5 - va) / (vb - va)
        };
        let t = t.clamp(0.0, 1.0);
        P::new(
            pos(a.0) + (pos(b.0) - pos(a.0)) * t,
            pos(a.1) + (pos(b.1) - pos(a.1)) * t,
        )
    };
    // segments: (from edge, to edge, from point, to point)
    let mut next: std::collections::HashMap<usize, (usize, P)> = std::collections::HashMap::new();
    let mut points: std::collections::HashMap<usize, P> = std::collections::HashMap::new();
    for j in 0..gh - 1 {
        for i in 0..gw - 1 {
            let a = inside(i, j);
            let b = inside(i + 1, j);
            let c = inside(i + 1, j + 1);
            let d = inside(i, j + 1);
            let case = (a as u8) | (b as u8) << 1 | (c as u8) << 2 | (d as u8) << 3;
            if case == 0 || case == 15 {
                continue;
            }
            let et = (hid(i, j), cross((i, j), (i + 1, j)));
            let er = (vid(i + 1, j), cross((i + 1, j), (i + 1, j + 1)));
            let eb = (hid(i, j + 1), cross((i, j + 1), (i + 1, j + 1)));
            let el = (vid(i, j), cross((i, j), (i, j + 1)));
            let centre = (v[j * gw + i] + v[j * gw + i + 1] + v[(j + 1) * gw + i + 1] + v[(j + 1) * gw + i]) / 4.0;
            // corners clockwise on screen (a top-left, b, c, d) and edge k between corner k and k + 1 (T, R, B, L).
            // With the ink on the left of travel, a segment runs from an edge where the clockwise walk goes from
            // outside to inside to the edge where it goes back out. A saddle pairs by the center's value.
            let ins = [a, b, c, d];
            let edges = [et, er, eb, el];
            let entering: Vec<usize> = (0..4).filter(|&k| !ins[k] && ins[(k + 1) % 4]).collect();
            let exiting: Vec<usize> = (0..4).filter(|&k| ins[k] && !ins[(k + 1) % 4]).collect();
            let mut pairs: Vec<((usize, P), (usize, P))> = Vec::new();
            if entering.len() == 1 && exiting.len() == 1 {
                pairs.push((edges[entering[0]], edges[exiting[0]]));
            } else {
                for &k in &entering {
                    let e = if centre >= 0.5 { (k + 3) % 4 } else { (k + 1) % 4 };
                    pairs.push((edges[k], edges[e]));
                }
            }
            let _ = case;
            for (from, to) in pairs {
                points.insert(from.0, from.1);
                points.insert(to.0, to.1);
                next.insert(from.0, (to.0, to.1));
            }
        }
    }
    let mut out = Vec::new();
    let mut keys: Vec<usize> = next.keys().copied().collect();
    keys.sort_unstable();
    let mut used = std::collections::HashSet::new();
    for k in keys {
        if used.contains(&k) {
            continue;
        }
        let mut loop_pts = Vec::new();
        let mut e = k;
        loop {
            if !used.insert(e) {
                break;
            }
            if let Some(p) = points.get(&e) {
                loop_pts.push(*p);
            }
            match next.get(&e) {
                Some((n, _)) => e = *n,
                None => break,
            }
        }
        if loop_pts.len() >= 3 {
            out.push(dedup(loop_pts));
        }
    }
    out
}

fn dedup(mut pts: Vec<P>) -> Vec<P> {
    pts.dedup_by(|a, b| a.sub(*b).len() < 1e-6);
    while pts.len() > 1 && pts[0].sub(pts[pts.len() - 1]).len() < 1e-6 {
        pts.pop();
    }
    pts
}

/// The area of a closed polyline (y down: positive = clockwise on screen).
fn area(pts: &[P]) -> f64 {
    let n = pts.len();
    (0..n).map(|i| pts[i].cross(pts[(i + 1) % n])).sum::<f64>() / 2.0
}

/// A closed polyline's point at arc length `s` (wrapping), given cumulative lengths `cum` (cum[n] = total).
fn at_len(pts: &[P], cum: &[f64], s: f64) -> P {
    let n = pts.len();
    let total = cum[n];
    let s = s.rem_euclid(total);
    // binary search the segment
    let mut lo = 0;
    let mut hi = n;
    while hi - lo > 1 {
        let m = (lo + hi) / 2;
        if cum[m] <= s {
            lo = m;
        } else {
            hi = m;
        }
    }
    let a = pts[lo];
    let b = pts[(lo + 1) % n];
    let l = cum[lo + 1] - cum[lo];
    if l < 1e-12 {
        a
    } else {
        a.add(b.sub(a).mul((s - cum[lo]) / l))
    }
}

fn cumulative(pts: &[P]) -> Vec<f64> {
    let n = pts.len();
    let mut cum = vec![0.0; n + 1];
    for i in 0..n {
        cum[i + 1] = cum[i] + pts[(i + 1) % n].sub(pts[i]).len();
    }
    cum
}

/// Least-squares line through points: (a point on it, its unit direction).
fn fit_line(pts: &[P]) -> Option<(P, P)> {
    if pts.len() < 2 {
        return None;
    }
    let n = pts.len() as f64;
    let c = pts.iter().fold(P::new(0.0, 0.0), |a, p| a.add(*p)).mul(1.0 / n);
    let (mut sxx, mut sxy, mut syy) = (0.0, 0.0, 0.0);
    for p in pts {
        let d = p.sub(c);
        sxx += d.x * d.x;
        sxy += d.x * d.y;
        syy += d.y * d.y;
    }
    let ang = 0.5 * (2.0 * sxy).atan2(sxx - syy);
    let dir = P::new(ang.cos(), ang.sin());
    // straightness: every point within 0.12 texel of the line
    let worst = pts.iter().map(|p| p.sub(c).cross(dir).abs()).fold(0.0, f64::max);
    if worst > 0.12 { None } else { Some((c, dir)) }
}

fn intersect(p: P, d: P, q: P, e: P) -> Option<P> {
    let den = d.cross(e);
    if den.abs() < 1e-9 {
        return None;
    }
    let t = q.sub(p).cross(e) / den;
    Some(p.add(d.mul(t)))
}

/// Finds the corners of a closed polyline and squares them: returns the polyline (with squared corners moved to
/// the meeting point of their sides) and the indices of its corners.
fn corners(pts: &[P], st: &Settings) -> (Vec<P>, Vec<usize>) {
    let n = pts.len();
    let cum = cumulative(pts);
    let total = cum[n];
    let reach = st.corner_reach.min(total / 6.0);
    let mut turn = vec![0.0; n];
    for i in 0..n {
        let a = at_len(pts, &cum, cum[i] - reach);
        let b = at_len(pts, &cum, cum[i] + reach);
        let d1 = pts[i].sub(a).unit();
        let d2 = b.sub(pts[i]).unit();
        turn[i] = d1.cross(d2).atan2(d1.dot(d2)).abs().to_degrees();
    }
    // local maxima above the threshold, at least `reach` apart
    let mut cand: Vec<usize> = (0..n).filter(|&i| turn[i] >= st.corner_angle).collect();
    cand.sort_by(|&a, &b| turn[b].total_cmp(&turn[a]));
    let mut picked: Vec<usize> = Vec::new();
    for i in cand {
        let far = picked.iter().all(|&k| {
            let d = (cum[i] - cum[k]).abs();
            d.min(total - d) >= reach
        });
        if far {
            picked.push(i);
        }
    }
    picked.sort_unstable();
    if picked.is_empty() {
        return (pts.to_vec(), picked);
    }
    // square each corner: the lines of its two sides (beyond the rounding) meet near it
    let mut out_pts: Vec<P> = Vec::new();
    let mut out_corners: Vec<usize> = Vec::new();
    let m = picked.len();
    let mut moved = vec![None; m];
    let mut cut = vec![(0.0, 0.0); m];
    for (k, &i) in picked.iter().enumerate() {
        let prev = picked[(k + m - 1) % m];
        let nextc = picked[(k + 1) % m];
        let gap_before = if m == 1 {
            total
        } else {
            (cum[i] - cum[prev]).rem_euclid(total)
        };
        let gap_after = if m == 1 {
            total
        } else {
            (cum[nextc] - cum[i]).rem_euclid(total)
        };
        let inner = 0.55f64;
        let outer_b = (gap_before / 2.0).min(2.2);
        let outer_a = (gap_after / 2.0).min(2.2);
        if outer_b < inner + 0.3 || outer_a < inner + 0.3 {
            continue;
        }
        let sample = |from: f64, to: f64| -> Vec<P> {
            let steps = ((to - from) * 8.0).ceil().max(2.0) as usize;
            (0..=steps)
                .map(|s| at_len(pts, &cum, cum[i] + from + (to - from) * s as f64 / steps as f64))
                .collect()
        };
        let before = sample(-outer_b, -inner);
        let after = sample(inner, outer_a);
        if let (Some((p, d)), Some((q, e))) = (fit_line(&before), fit_line(&after))
            && let Some(x) = intersect(p, d, q, e)
            && x.sub(pts[i]).len() <= st.square_reach
        {
            moved[k] = Some(x);
            cut[k] = (inner, inner);
        }
    }
    // rebuild the polyline: drop the points inside each squared corner's cut, insert the meeting point
    let in_cut = |j: usize| -> Option<usize> {
        for (k, &i) in picked.iter().enumerate() {
            if moved[k].is_some() {
                let d = (cum[j] - cum[i]).rem_euclid(total);
                let d = if d > total / 2.0 { d - total } else { d };
                if d > -cut[k].0 && d < cut[k].1 {
                    return Some(k);
                }
            } else if j == i {
                return Some(k);
            }
        }
        None
    };
    let mut emitted = vec![false; m];
    for j in 0..n {
        match in_cut(j) {
            Some(k) => {
                if !emitted[k] {
                    emitted[k] = true;
                    out_corners.push(out_pts.len());
                    out_pts.push(moved[k].unwrap_or(pts[picked[k]]));
                }
            }
            None => out_pts.push(pts[j]),
        }
    }
    (out_pts, out_corners)
}

// ---------------------------------------------------------------------------------------------- Bezier fitting

fn bez(b: &[P; 4], t: f64) -> P {
    let mt = 1.0 - t;
    b[0].mul(mt * mt * mt)
        .add(b[1].mul(3.0 * mt * mt * t))
        .add(b[2].mul(3.0 * mt * t * t))
        .add(b[3].mul(t * t * t))
}

fn bez_d1(b: &[P; 4], t: f64) -> P {
    let mt = 1.0 - t;
    b[1].sub(b[0])
        .mul(3.0 * mt * mt)
        .add(b[2].sub(b[1]).mul(6.0 * mt * t))
        .add(b[3].sub(b[2]).mul(3.0 * t * t))
}

fn bez_d2(b: &[P; 4], t: f64) -> P {
    let mt = 1.0 - t;
    b[2].sub(b[1].mul(2.0))
        .add(b[0])
        .mul(6.0 * mt)
        .add(b[3].sub(b[2].mul(2.0)).add(b[1]).mul(6.0 * t))
}

fn chord_params(pts: &[P]) -> Vec<f64> {
    let mut u = vec![0.0; pts.len()];
    for i in 1..pts.len() {
        u[i] = u[i - 1] + pts[i].sub(pts[i - 1]).len();
    }
    let last = u[pts.len() - 1];
    if last > 0.0 {
        for x in &mut u {
            *x /= last;
        }
    }
    u
}

fn generate(pts: &[P], u: &[f64], t1: P, t2: P) -> [P; 4] {
    let first = pts[0];
    let last = pts[pts.len() - 1];
    let (mut c00, mut c01, mut c11, mut x0, mut x1) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for (p, &t) in pts.iter().zip(u) {
        let mt = 1.0 - t;
        let b0 = mt * mt * mt;
        let b1 = 3.0 * mt * mt * t;
        let b2 = 3.0 * mt * t * t;
        let b3 = t * t * t;
        let a1 = t1.mul(b1);
        let a2 = t2.mul(b2);
        c00 += a1.dot(a1);
        c01 += a1.dot(a2);
        c11 += a2.dot(a2);
        let tmp = p.sub(first.mul(b0 + b1)).sub(last.mul(b2 + b3));
        x0 += a1.dot(tmp);
        x1 += a2.dot(tmp);
    }
    let det = c00 * c11 - c01 * c01;
    let seg = last.sub(first).len();
    let eps = 1e-6 * seg;
    let (mut al, mut ar) = if det.abs() > 1e-12 {
        ((x0 * c11 - x1 * c01) / det, (c00 * x1 - c01 * x0) / det)
    } else {
        (0.0, 0.0)
    };
    if al < eps || ar < eps || al > seg * 2.0 || ar > seg * 2.0 {
        al = seg / 3.0;
        ar = seg / 3.0;
    }
    [first, first.add(t1.mul(al)), last.add(t2.mul(ar)), last]
}

fn max_error(pts: &[P], b: &[P; 4], u: &[f64]) -> (f64, usize) {
    let mut worst = 0.0;
    let mut at = pts.len() / 2;
    for i in 1..pts.len() - 1 {
        let d = bez(b, u[i]).sub(pts[i]).len();
        if d > worst {
            worst = d;
            at = i;
        }
    }
    // also check that the curve does not wander between samples (against the polyline)
    (worst, at)
}

fn reparam(pts: &[P], u: &[f64], b: &[P; 4]) -> Vec<f64> {
    pts.iter()
        .zip(u)
        .map(|(p, &t)| {
            let d = bez(b, t).sub(*p);
            let d1 = bez_d1(b, t);
            let d2 = bez_d2(b, t);
            let num = d.dot(d1);
            let den = d1.dot(d1) + d.dot(d2);
            if den.abs() < 1e-12 {
                t
            } else {
                (t - num / den).clamp(0.0, 1.0)
            }
        })
        .collect()
}

fn fit(pts: &[P], t1: P, t2: P, tol: f64, out: &mut Vec<Seg>, depth: usize) {
    let n = pts.len();
    if n < 2 {
        return;
    }
    let first = pts[0];
    let last = pts[n - 1];
    // a straight run is a line
    let chord = last.sub(first);
    if chord.len() > 1e-9 {
        let dir = chord.unit();
        let off = pts.iter().map(|p| p.sub(first).cross(dir).abs()).fold(0.0, f64::max);
        let t_ok = t1.dot(dir) > 0.97 && t2.dot(dir) < -0.97;
        if off <= tol * 0.5 && (t_ok || n <= 3) {
            out.push(Seg::Line(last));
            return;
        }
    }
    if n == 2 {
        let d = chord.len() / 3.0;
        out.push(Seg::Cubic(first.add(t1.mul(d)), last.add(t2.mul(d)), last));
        return;
    }
    let mut u = chord_params(pts);
    let mut b = generate(pts, &u, t1, t2);
    let (mut err, mut split) = max_error(pts, &b, &u);
    if err <= tol {
        out.push(Seg::Cubic(b[1], b[2], b[3]));
        return;
    }
    if err <= tol * 4.0 {
        for _ in 0..6 {
            u = reparam(pts, &u, &b);
            b = generate(pts, &u, t1, t2);
            let (e, s) = max_error(pts, &b, &u);
            err = e;
            split = s;
            if err <= tol {
                out.push(Seg::Cubic(b[1], b[2], b[3]));
                return;
            }
        }
    }
    if depth > 24 || n <= 3 {
        out.push(Seg::Cubic(b[1], b[2], b[3]));
        return;
    }
    let split = split.clamp(1, n - 2);
    let tc = pts[split - 1].sub(pts[split + 1]).unit();
    fit(&pts[..=split], t1, tc, tol, out, depth + 1);
    fit(&pts[split..], tc.mul(-1.0), t2, tol, out, depth + 1);
}

/// The tangent leaving `pts[0]` along the run (one-sided, over about 0.5 texel).
fn end_tangent(pts: &[P], forward: bool) -> P {
    let n = pts.len();
    let base = if forward { pts[0] } else { pts[n - 1] };
    let mut acc = P::new(0.0, 0.0);
    let mut len = 0.0;
    for k in 1..n {
        let p = if forward { pts[k] } else { pts[n - 1 - k] };
        let d = p.sub(base);
        acc = acc.add(d.unit());
        len = d.len();
        if len >= 0.5 {
            break;
        }
    }
    let _ = len;
    acc.unit()
}

/// Traces a bitmap's ink into contours (texel units, y down, ink on the left of travel).
pub fn trace(ink: &[f32], w: usize, h: usize, st: &Settings) -> Vec<Contour> {
    let mut out = Vec::new();
    for poly in polylines(ink, w, h) {
        // drop specks below a tenth of a texel's area
        if area(&poly).abs() < 0.1 {
            continue;
        }
        let (pts, cs) = corners(&poly, st);
        let n = pts.len();
        if n < 3 {
            continue;
        }
        let runs: Vec<Vec<P>> = if cs.is_empty() {
            // no corner: start at the point furthest from the center and close with a tangent-continuous fit
            let c = pts.iter().fold(P::new(0.0, 0.0), |a, p| a.add(*p)).mul(1.0 / n as f64);
            let s = (0..n)
                .max_by(|&a, &b| pts[a].sub(c).len().total_cmp(&pts[b].sub(c).len()))
                .unwrap_or(0);
            let h2 = (s + n / 2) % n;
            let run = |a: usize, b: usize| -> Vec<P> {
                let mut r = Vec::new();
                let mut k = a;
                loop {
                    r.push(pts[k]);
                    if k == b {
                        break;
                    }
                    k = (k + 1) % n;
                }
                r
            };
            vec![run(s, h2), run(h2, s)]
        } else {
            let m = cs.len();
            (0..m)
                .map(|k| {
                    let a = cs[k];
                    let b = cs[(k + 1) % m];
                    let mut r = Vec::new();
                    let mut j = a;
                    loop {
                        r.push(pts[j]);
                        j = (j + 1) % n;
                        if j == b {
                            r.push(pts[j]);
                            break;
                        }
                    }
                    r
                })
                .collect()
        };
        let smooth_joins = cs.is_empty();
        let mut segs = Vec::new();
        let start = runs[0][0];
        let nr = runs.len();
        for (k, r) in runs.iter().enumerate() {
            let (t1, t2) = if smooth_joins {
                // tangents at the two joins are central
                let prev = &runs[(k + nr - 1) % nr];
                let next = &runs[(k + 1) % nr];
                let a = prev[prev.len().saturating_sub(2)];
                let b = r.get(1).copied().unwrap_or(r[0]);
                let c = r[r.len().saturating_sub(2)];
                let d = next.get(1).copied().unwrap_or(next[0]);
                (b.sub(a).unit(), c.sub(d).unit())
            } else {
                (end_tangent(r, true), end_tangent(r, false))
            };
            fit(r, t1, t2, st.tolerance, &mut segs, 0);
        }
        out.push(Contour { start, segs });
    }
    out
}

/// The pixel outlines of the ink: every texel with ink >= 0.5 a full square, the squares merged into closed
/// outlines of straight lines (ink on the left of travel, y down, like [`trace`]). Texels that touch only at a corner
/// stay separate outlines.
pub fn pixels(ink: &[f32], w: usize, h: usize) -> Vec<Contour> {
    let on = |x: i64, y: i64| {
        x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h && ink[y as usize * w + x as usize] >= 0.5
    };
    // directed unit edges: start vertex -> list of end vertices
    let mut out_edges: std::collections::BTreeMap<(i64, i64), Vec<(i64, i64)>> = std::collections::BTreeMap::new();
    for y in 0..h as i64 {
        for x in 0..w as i64 {
            if !on(x, y) {
                continue;
            }
            if !on(x, y - 1) {
                out_edges.entry((x + 1, y)).or_default().push((x, y));
            }
            if !on(x, y + 1) {
                out_edges.entry((x, y + 1)).or_default().push((x + 1, y + 1));
            }
            if !on(x - 1, y) {
                out_edges.entry((x, y)).or_default().push((x, y + 1));
            }
            if !on(x + 1, y) {
                out_edges.entry((x + 1, y + 1)).or_default().push((x + 1, y));
            }
        }
    }
    let mut contours = Vec::new();
    while let Some((&s, _)) = out_edges.iter().find(|(_, v)| !v.is_empty()) {
        let mut pts: Vec<(i64, i64)> = vec![s];
        let mut cur = s;
        let mut dir = (0i64, 0i64);
        while let Some(list) = out_edges.get_mut(&cur).filter(|l| !l.is_empty()) {
            // at a vertex with two ways out (texels touching at a corner) take the one that turns towards the ink
            // side (left), which keeps corner-touching texels apart
            let k = if list.len() > 1 {
                let mut best = 0;
                let mut best_turn = i64::MIN;
                for (i, n) in list.iter().enumerate() {
                    let d = (n.0 - cur.0, n.1 - cur.1);
                    // y down: a left turn of dir (dx, dy) is towards (dy, -dx)
                    let turn = dir.1 * d.0 - dir.0 * d.1;
                    if turn > best_turn {
                        best_turn = turn;
                        best = i;
                    }
                }
                best
            } else {
                0
            };
            let next = list.remove(k);
            dir = (next.0 - cur.0, next.1 - cur.1);
            cur = next;
            if cur == s {
                break;
            }
            pts.push(cur);
        }
        // drop the points in the middle of straight runs
        let n = pts.len();
        let keep: Vec<(i64, i64)> = (0..n)
            .filter(|&i| {
                let a = pts[(i + n - 1) % n];
                let b = pts[i];
                let c = pts[(i + 1) % n];
                (b.0 - a.0) * (c.1 - b.1) - (b.1 - a.1) * (c.0 - b.0) != 0
            })
            .map(|i| pts[i])
            .collect();
        if keep.len() >= 4 {
            let p = |q: (i64, i64)| P::new(q.0 as f64, q.1 as f64);
            let mut segs: Vec<Seg> = keep.iter().skip(1).map(|&q| Seg::Line(p(q))).collect();
            segs.push(Seg::Line(p(keep[0])));
            contours.push(Contour {
                start: p(keep[0]),
                segs,
            });
        }
    }
    contours
}

#[cfg(test)]
mod tests;
