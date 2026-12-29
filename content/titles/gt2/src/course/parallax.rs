//! A sky's parallax layers: the backdrop's textured faces unrolled into one panorama on the dome's texel grid (the
//! original texels enlarged `SCALE` times), the panorama cut at its ridgelines into depth layers far to near (each
//! farther layer filled under the nearer one), the faces' vertex colors baked in, and each layer as camera-centered
//! bands on the dome's directions in tiles at most [`TILE`] pixels wide.
//!

use std::collections::BTreeMap;

use super::scene::SkyFace;
use super::tex::{Vram, rgba};
use super::view::{cos87, sin87};

/// Pixels per texel of the panorama (the PS1 finish).
pub const SCALE: usize = 2;
/// Widest texture tile (pixels).
const TILE: usize = 2048;
/// Layer names, far to near.
const NAMES: [&str; 3] = ["far", "mid", "near"];

// ---------------------------------------------------------------------------------------------------------------
// Texel rectangles

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Rect {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}

impl Rect {
    fn right(&self) -> usize {
        self.x + self.w
    }
    fn bottom(&self) -> usize {
        self.y + self.h
    }
    fn overlaps(&self, o: &Rect) -> bool {
        self.x < o.right() && o.x < self.right() && self.y < o.bottom() && o.y < self.bottom()
    }
    fn contains(&self, o: &Rect) -> bool {
        o.x >= self.x && o.y >= self.y && o.right() <= self.right() && o.bottom() <= self.bottom()
    }
    fn union(&self, o: &Rect) -> Rect {
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        Rect {
            x,
            y,
            w: self.right().max(o.right()) - x,
            h: self.bottom().max(o.bottom()) - y,
        }
    }
}

/// Rectangles that overlap, touch at an edge or share a corner merged into their bounding boxes; sorted.
fn merge(rects: &[Rect]) -> Vec<Rect> {
    let grow = |r: &Rect| Rect {
        x: r.x.saturating_sub(1),
        y: r.y.saturating_sub(1),
        w: r.w + 1 + usize::from(r.x > 0),
        h: r.h + 1 + usize::from(r.y > 0),
    };
    let mut v: Vec<Rect> = rects.iter().copied().filter(|r| r.w > 0 && r.h > 0).collect();
    v.sort();
    v.dedup();
    loop {
        let mut merged = false;
        let mut out: Vec<Rect> = Vec::with_capacity(v.len());
        for r in v {
            let mut r = r;
            while let Some(k) = out.iter().position(|o| o.overlaps(&grow(&r))) {
                r = r.union(&out.swap_remove(k));
                merged = true;
            }
            out.push(r);
        }
        out.sort();
        v = out;
        if !merged {
            return v;
        }
    }
}

/// The texels a set of texel coordinates spans in a `w` x `h` image.
fn span(pts: impl IntoIterator<Item = [f32; 2]>, w: usize, h: usize) -> Rect {
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for [u, v] in pts {
        (x0, y0, x1, y1) = (x0.min(u), y0.min(v), x1.max(u), y1.max(v));
    }
    if x0 > x1 {
        return Rect { x: 0, y: 0, w: 1, h: 1 };
    }
    let cl = |a: f32, n: usize| (a.max(0.0) as usize).min(n - 1);
    let (a, b) = (
        cl((x0 + 1e-3).floor(), w),
        cl((x1 - 1e-3).ceil(), w).max(cl((x0 + 1e-3).floor(), w)),
    );
    let (c, d) = (
        cl((y0 + 1e-3).floor(), h),
        cl((y1 - 1e-3).ceil(), h).max(cl((y0 + 1e-3).floor(), h)),
    );
    Rect {
        x: a,
        y: c,
        w: b - a + 1,
        h: d - c + 1,
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The projection

fn tris(quad: bool) -> &'static [[usize; 3]] {
    if quad { &[[0, 1, 2], [1, 3, 2]] } else { &[[0, 1, 2]] }
}

/// Azimuth (degrees, 0..360: 0 = -z, 90 = +x: turning right) and elevation of a direction.
fn direction(p: [f32; 3]) -> (f64, f64) {
    let (x, y, z) = (f64::from(p[0]), f64::from(p[1]), f64::from(p[2]));
    (
        x.atan2(-z).to_degrees().rem_euclid(360.0),
        y.atan2(x.hypot(z)).to_degrees(),
    )
}

/// `a - b` in degrees, in (-180, 180].
fn adiff(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(360.0);
    if d > 180.0 { d - 360.0 } else { d }
}

/// Piecewise-linear maps from azimuth to panorama column (one turn = `turn` texels) and from elevation to row,
/// through knots at the dome's corner directions.
#[derive(Clone, Debug)]
struct Grid {
    turn: i64,
    xk: Vec<(f64, i64)>,
    yk: Vec<(f64, i64)>,
    xr: Vec<(f64, f64)>,
    yr: Vec<(f64, f64)>,
}

impl Grid {
    fn x(&self, az: f64) -> f64 {
        let a0 = self.xk[0].0;
        let a = (az - a0).rem_euclid(360.0);
        let mut prev = (0.0, 0i64);
        for &(k, x) in self.xk.iter().skip(1).chain(std::iter::once(&(a0 + 360.0, self.turn))) {
            let ka = (k - a0).rem_euclid(360.0);
            let ka = if ka == 0.0 && x == self.turn { 360.0 } else { ka };
            if a <= ka {
                let t = if ka > prev.0 { (a - prev.0) / (ka - prev.0) } else { 0.0 };
                return prev.1 as f64 + t * (x - prev.1) as f64;
            }
            prev = (ka, x);
        }
        self.turn as f64
    }
    fn y(&self, el: f64) -> f64 {
        let k = &self.yk;
        if k.len() < 2 {
            return 0.0;
        }
        let i = (1..k.len()).find(|&i| el >= k[i].0).unwrap_or(k.len() - 1);
        let (a, b) = (k[i - 1], k[i]);
        if a.0 == b.0 {
            return a.1 as f64;
        }
        a.1 as f64 + (a.0 - el) / (a.0 - b.0) * (b.1 - a.1) as f64
    }
    fn col(&self, az: f64) -> i64 {
        match self.xr.iter().position(|&(lo, hi)| on_arc(az, lo, hi)) {
            Some(i) => self.xk[i].1,
            None => self.x(az).round() as i64 % self.turn.max(1),
        }
    }
    fn row(&self, el: f64) -> i64 {
        match self.yr.iter().position(|&(lo, hi)| el >= lo - 1e-9 && el <= hi + 1e-9) {
            Some(i) => self.yk[i].1,
            None => self.y(el).round() as i64,
        }
    }
}

/// A face for fitting and drawing: the direction of each corner and its texel coordinates.
struct Geo {
    dirs: Vec<(f64, f64)>,
    uv: Vec<[u8; 2]>,
    prio: u8,
}

fn snap(g: &Grid, f: &Geo) -> Vec<[i64; 2]> {
    let x0 = g.col(f.dirs[0].0);
    f.dirs
        .iter()
        .map(|&(az, el)| {
            let mut x = g.col(az);
            while x - x0 > g.turn / 2 {
                x -= g.turn;
            }
            while x0 - x > g.turn / 2 {
                x += g.turn;
            }
            [x, g.row(el)]
        })
        .collect()
}

const MAX_TURN_TEXELS: i64 = 16 * 360;
const MAX_GRID_TEXELS: i64 = 4 << 20;
const KNOT_TOL: f64 = 0.25;

fn clusters(mut v: Vec<f64>, circle: bool) -> Vec<(f64, f64, f64)> {
    v.sort_by(|a, b| a.total_cmp(b));
    let mut runs: Vec<Vec<f64>> = Vec::new();
    for x in v {
        match runs.last_mut() {
            Some(r) if x - r[0] < KNOT_TOL => r.push(x),
            _ => runs.push(vec![x]),
        }
    }
    if circle
        && runs.len() > 1
        && runs[0][runs[0].len() - 1] + 360.0 - runs[runs.len() - 1][0] < KNOT_TOL
        && let Some(last) = runs.pop()
    {
        let mut r: Vec<f64> = last.into_iter().map(|x| x - 360.0).collect();
        r.extend(runs[0].iter().copied());
        runs[0] = r;
    }
    let wrap = |m: f64| if circle { m.rem_euclid(360.0) } else { m };
    runs.iter()
        .map(|r| {
            (
                wrap(r.iter().sum::<f64>() / r.len() as f64),
                wrap(r[0]),
                wrap(r[r.len() - 1]),
            )
        })
        .collect()
}

fn on_arc(v: f64, lo: f64, hi: f64) -> bool {
    let (span, off) = ((hi - lo).rem_euclid(360.0), (v - lo).rem_euclid(360.0));
    off <= span + 1e-9 || off >= 360.0 - 1e-9
}

fn nearest(k: &[f64], v: f64, circle: bool) -> usize {
    let d = |a: f64| if circle { adiff(a, v).abs() } else { (a - v).abs() };
    (0..k.len()).min_by(|&a, &b| d(k[a]).total_cmp(&d(k[b]))).unwrap_or(0)
}

type Span = (u8, Vec<usize>, i64);

fn gap_widths(angles: &[f64], mut spans: Vec<Span>) -> Vec<i64> {
    let rate = |s: &Span| s.2 as f64 / s.1.iter().map(|&k| angles[k]).sum::<f64>().max(1e-9);
    let med = median(spans.iter().filter(|s| s.0 == 0).map(rate).collect())
        .or_else(|| median(spans.iter().map(rate).collect()))
        .unwrap_or(4.0);
    spans.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| rate(b).total_cmp(&rate(a)))
            .then_with(|| a.cmp(b))
    });
    let mut w: Vec<Option<i64>> = vec![None; angles.len()];
    for (_, gaps, n) in &spans {
        let known: i64 = gaps.iter().filter_map(|&k| w[k]).sum();
        let free: Vec<usize> = gaps.iter().copied().filter(|&k| w[k].is_none()).collect();
        let rem = n - known;
        if free.is_empty() || rem < 0 {
            continue;
        }
        let total: f64 = free.iter().map(|&k| angles[k]).sum();
        let (mut acc, mut prev) = (0.0, 0i64);
        for (i, &k) in free.iter().enumerate() {
            acc += angles[k];
            let cur = if i + 1 == free.len() {
                rem
            } else if total > 0.0 {
                (rem as f64 * acc / total).round() as i64
            } else {
                0
            };
            w[k] = Some(cur - prev);
            prev = cur;
        }
    }
    w.iter()
        .zip(angles)
        .map(|(w, a)| w.unwrap_or_else(|| (a * med).round() as i64))
        .collect()
}

fn fit(faces: &[Geo]) -> Grid {
    let ac = clusters(faces.iter().flat_map(|f| f.dirs.iter().map(|d| d.0)).collect(), true);
    let mut ec = clusters(faces.iter().flat_map(|f| f.dirs.iter().map(|d| d.1)).collect(), false);
    ec.reverse();
    let ak: Vec<f64> = ac.iter().map(|c| c.0).collect();
    let ek: Vec<f64> = ec.iter().map(|c| c.0).collect();
    let amember = |v: f64| {
        ac.iter()
            .position(|&(_, lo, hi)| on_arc(v, lo, hi))
            .unwrap_or_else(|| nearest(&ak, v, true))
    };
    let emember = |v: f64| {
        ec.iter()
            .position(|&(_, lo, hi)| v >= lo - 1e-9 && v <= hi + 1e-9)
            .unwrap_or_else(|| nearest(&ek, v, false))
    };
    let n = ak.len().max(1);
    let aang: Vec<f64> = (0..n)
        .map(|k| {
            if n == 1 {
                360.0
            } else {
                (ak[(k + 1) % n] - ak[k]).rem_euclid(360.0)
            }
        })
        .collect();
    let mut xs = Vec::new();
    let mut ys = Vec::new();
    for f in faces {
        for i in 0..f.dirs.len() {
            for j in 0..f.dirs.len() {
                let (du, dv) = (
                    i64::from(f.uv[j][0]) - i64::from(f.uv[i][0]),
                    i64::from(f.uv[j][1]) - i64::from(f.uv[i][1]),
                );
                let (daz, del) = (adiff(f.dirs[j].0, f.dirs[i].0).abs(), (f.dirs[j].1 - f.dirs[i].1).abs());
                let (a, b) = (amember(f.dirs[i].0), amember(f.dirs[j].0));
                if dv == 0 && du != 0 && a != b && daz > del && adiff(f.dirs[j].0, f.dirs[i].0) > 0.0 {
                    let mut g = Vec::new();
                    let mut k = a;
                    while k != b {
                        g.push(k);
                        k = (k + 1) % n;
                    }
                    xs.push((f.prio, g, du.abs()));
                }
                let (a, b) = (emember(f.dirs[i].1), emember(f.dirs[j].1));
                if du == 0 && dv != 0 && a < b && del > daz {
                    ys.push((f.prio, (a..b).collect(), dv.abs()));
                }
            }
        }
    }
    xs.sort();
    xs.dedup();
    ys.sort();
    ys.dedup();
    let wx = gap_widths(&aang, xs);
    let eang: Vec<f64> = (0..ek.len().saturating_sub(1)).map(|k| ek[k] - ek[k + 1]).collect();
    let wy = gap_widths(&eang, ys);
    let crosses = |a0: f64| {
        faces
            .iter()
            .filter(|f| {
                let r: Vec<f64> = f.dirs.iter().map(|d| adiff(d.0, f.dirs[0].0)).collect();
                let (lo, hi) = (
                    r.iter().copied().fold(f64::MAX, f64::min),
                    r.iter().copied().fold(f64::MIN, f64::max),
                );
                let c = adiff(a0, f.dirs[0].0);
                c > lo + KNOT_TOL && c < hi - KNOT_TOL
            })
            .count()
    };
    let start = (0..n)
        .min_by_key(|&k| (crosses(ak.get(k).copied().unwrap_or(0.0)), k))
        .unwrap_or(0);
    let (mut xk, mut xr) = (Vec::new(), Vec::new());
    let mut x = 0;
    for i in 0..ac.len() {
        let k = (start + i) % n;
        xk.push((ak[k], x));
        xr.push((ac[k].1, ac[k].2));
        x += wx[k];
    }
    if xk.is_empty() {
        xk.push((0.0, 0));
        xr.push((0.0, 0.0));
    }
    let (mut yk, mut yr) = (Vec::new(), Vec::new());
    let mut y = 0;
    for (k, &e) in ek.iter().enumerate() {
        yk.push((e, y));
        yr.push((ec[k].1, ec[k].2));
        if k < wy.len() {
            y += wy[k];
        }
    }
    Grid {
        turn: x.max(1),
        xk,
        yk,
        xr,
        yr,
    }
}

fn median(mut v: Vec<f64>) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    Some(v[v.len() / 2])
}

// ---------------------------------------------------------------------------------------------------------------
// The panorama

fn bary(p: [[f64; 2]; 3], c: [f64; 2]) -> Option<[f64; 3]> {
    let d = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[2][0] - p[0][0]) * (p[1][1] - p[0][1]);
    if d.abs() < 1e-12 {
        return None;
    }
    let l1 = ((c[0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[2][0] - p[0][0]) * (c[1] - p[0][1])) / d;
    let l2 = ((p[1][0] - p[0][0]) * (c[1] - p[0][1]) - (c[0] - p[0][0]) * (p[1][1] - p[0][1])) / d;
    Some([1.0 - l1 - l2, l1, l2])
}

const EPS: f64 = 1e-9;

/// A face placed on the panorama.
struct PFace {
    /// Its place in the `.bso` and in the game's draw order.
    face: usize,
    draw: usize,
    layer: usize,
    corners: Vec<[i64; 2]>,
    uv: Vec<[u8; 2]>,
}

fn face_pixels(f: &PFace, w: usize, h: usize) -> Vec<(usize, f64, f64)> {
    let mut out = Vec::new();
    for &t in tris(f.corners.len() == 4) {
        let p = [0, 1, 2].map(|k| [f.corners[t[k]][0] as f64, f.corners[t[k]][1] as f64]);
        let uv = [0, 1, 2].map(|k| [f64::from(f.uv[t[k]][0]), f64::from(f.uv[t[k]][1])]);
        let (x0, x1) = (
            p.iter().map(|q| q[0]).fold(f64::MAX, f64::min),
            p.iter().map(|q| q[0]).fold(f64::MIN, f64::max),
        );
        let (y0, y1) = (
            p.iter().map(|q| q[1]).fold(f64::MAX, f64::min),
            p.iter().map(|q| q[1]).fold(f64::MIN, f64::max),
        );
        for y in (y0.floor() as i64).max(0)..(y1.ceil() as i64).min(h as i64) {
            for x in x0.floor() as i64..x1.ceil() as i64 {
                let c = [x as f64 + 0.5, y as f64 + 0.5];
                let Some(l) = bary(p, c) else { continue };
                if l.iter().any(|&v| v < -EPS) {
                    continue;
                }
                let u = l[0] * uv[0][0] + l[1] * uv[1][0] + l[2] * uv[2][0];
                let v = l[0] * uv[0][1] + l[1] * uv[1][1] + l[2] * uv[2][1];
                out.push((y as usize * w + x.rem_euclid(w as i64) as usize, u, v));
            }
        }
    }
    out
}

/// The panorama's projection as the bands need it.
struct Layout {
    /// (azimuth, column) and (elevation, row), texels.
    azimuth_knots: Vec<[f64; 2]>,
    elevation_knots: Vec<[f64; 2]>,
    turn: i64,
}

/// The backdrop panorama (its opaque faces' picture, w x h pixels), the faces placed on it in draw order and the
/// projection; None without opaque textured faces.
struct Export {
    layout: Layout,
    faces: Vec<PFace>,
    backdrop: Option<(usize, usize, Vec<u8>)>,
}

/// The texture (tpage, CLUT) each face is drawn with, as the sky's material assigns them (the first such face's
/// full texture page word).
fn texture_keys(faces: &[SkyFace]) -> Vec<Option<(u16, u16)>> {
    type MatKey = ((u16, u16), bool, u16, bool);
    let mut mats: BTreeMap<MatKey, (u16, u16)> = BTreeMap::new();
    faces
        .iter()
        .map(|f| {
            f.textured.then(|| {
                let key = (
                    (f.tpage & 0x1FF, f.clut),
                    f.semi,
                    if f.semi { (f.tpage >> 5) & 3 } else { 0 },
                    f.raw,
                );
                *mats.entry(key).or_insert((f.tpage, f.clut))
            })
        })
        .collect()
}

fn tri_span(f: &SkyFace, t: [usize; 3]) -> Rect {
    let px = |uv: [u8; 2]| {
        let (a, b) = ((f32::from(uv[0]) + 0.5) / 256.0, (f32::from(uv[1]) + 0.5) / 256.0);
        [a * 256.0 - 0.5, b * 256.0 - 0.5]
    };
    span(t.iter().map(|&i| px(f.uv[i])), 256, 256)
}

fn export(sky: &str, faces: &[SkyFace], vram: &Vram) -> Result<Export, String> {
    let scale = SCALE;
    let keys = texture_keys(faces);
    let mut spans: BTreeMap<(u16, u16), Vec<Rect>> = BTreeMap::new();
    let mut korder: Vec<(u16, u16)> = Vec::new();
    for (f, k) in faces.iter().zip(&keys) {
        let Some(k) = k else { continue };
        if !korder.contains(k) {
            korder.push(*k);
        }
        for &t in tris(f.quad) {
            spans.entry(*k).or_default().push(tri_span(f, t));
        }
    }
    struct P {
        key: (u16, u16),
        rect: Rect,
        tile: Vec<u8>,
    }
    let mut pieces: Vec<P> = Vec::new();
    for k in &korder {
        let page = vram.page16(k.0, k.1);
        for r in merge(&spans[k]) {
            let cols: Vec<u16> = (r.y..r.bottom())
                .flat_map(|y| page[y * 256 + r.x..y * 256 + r.right()].iter().copied())
                .collect();
            let mut t = Vec::with_capacity(r.w * r.h * scale * scale * 4);
            for y in 0..r.h * scale {
                for x in 0..r.w * scale {
                    t.extend_from_slice(&rgba(cols[(y / scale) * r.w + x / scale]));
                }
            }
            pieces.push(P {
                key: *k,
                rect: r,
                tile: t,
            });
        }
    }
    let piece_of = |f: &SkyFace, k: (u16, u16)| {
        pieces
            .iter()
            .position(|p| p.key == k && p.rect.contains(&tri_span(f, [0, 1, 2])))
    };
    let tex: Vec<(usize, &SkyFace, usize)> = faces
        .iter()
        .zip(&keys)
        .enumerate()
        .filter_map(|(i, (f, k))| Some((i, f, piece_of(f, (*k)?)?)))
        .collect();
    if tex.is_empty() {
        return Err(format!("sky {sky}: no textured faces"));
    }
    let geos: Vec<Geo> = tex
        .iter()
        .map(|(_, f, _)| Geo {
            dirs: f.pos.iter().map(|&p| direction(p)).collect(),
            uv: f.uv.clone(),
            prio: u8::from(f.semi),
        })
        .collect();
    let g = fit(&geos);
    let snapped: Vec<Vec<[i64; 2]>> = geos.iter().map(|f| snap(&g, f)).collect();
    let ymin = snapped.iter().flatten().map(|p| p[1]).min().unwrap_or(0);
    let ymax = snapped.iter().flatten().map(|p| p[1]).max().unwrap_or(0);
    let (wt, ht) = (g.turn, (ymax - ymin).max(1));
    let (w, h) = (wt as usize * scale, ht as usize * scale);
    let n = scale as i64;
    if wt > MAX_TURN_TEXELS || ht > MAX_TURN_TEXELS || wt.saturating_mul(ht) > MAX_GRID_TEXELS {
        return Err(format!("sky {sky}: the faces fit no dome grid ({wt} x {ht} texels)"));
    }
    // faces per piece, then in draw order (later faces cover earlier ones)
    let mut per_piece: Vec<Vec<PFace>> = (0..pieces.len()).map(|_| Vec::new()).collect();
    for (k, &(draw, f, pi)) in tex.iter().enumerate() {
        let corners: Vec<[i64; 2]> = snapped[k].iter().map(|p| [p[0] * n, (p[1] - ymin) * n]).collect();
        per_piece[pi].push(PFace {
            face: f.index,
            draw,
            layer: usize::from(f.semi),
            corners,
            uv: f.uv.clone(),
        });
    }
    let mut order: Vec<(usize, usize, PFace)> = Vec::new();
    for (p, fs) in per_piece.into_iter().enumerate() {
        for f in fs {
            order.push((f.draw, p, f));
        }
    }
    order.sort_by_key(|o| (o.0, o.1));
    let mut backdrop = None;
    {
        let ids: Vec<&(usize, usize, PFace)> = order.iter().filter(|o| o.2.layer == 0).collect();
        if !ids.is_empty() {
            let mut img = vec![0u8; w * h * 4];
            for (_, p, f) in ids {
                let src = &pieces[*p];
                let (r, tw) = (src.rect, src.rect.w * scale);
                for (i, u, v) in face_pixels(f, w, h) {
                    let tx = (((u - r.x as f64 + 0.5) * scale as f64).floor() as i64).clamp(0, tw as i64 - 1) as usize;
                    let ty = (((v - r.y as f64 + 0.5) * scale as f64).floor() as i64).clamp(0, (r.h * scale) as i64 - 1)
                        as usize;
                    img[i * 4..i * 4 + 4].copy_from_slice(&src.tile[(ty * tw + tx) * 4..(ty * tw + tx) * 4 + 4]);
                }
            }
            backdrop = Some((w, h, img));
        }
    }
    let layout = Layout {
        azimuth_knots: g.xk.iter().map(|&(a, x)| [(a * 1e6).round() / 1e6, x as f64]).collect(),
        elevation_knots: g
            .yk
            .iter()
            .map(|&(e, y)| [(e * 1e6).round() / 1e6, (y - ymin) as f64])
            .collect(),
        turn: wt,
    };
    Ok(Export {
        layout,
        faces: order.into_iter().map(|o| o.2).collect(),
        backdrop,
    })
}

/// The vertex color each pixel of the backdrop picture is drawn with (0x80 = neutral).
fn modulation(e: &Export, w: usize, h: usize, faces: &[SkyFace]) -> Vec<[u8; 3]> {
    let mut out = vec![[0x80u8; 3]; w * h];
    for face in e.faces.iter().filter(|f| f.layer == 0) {
        let Some(sf) = faces.iter().find(|x| x.index == face.face) else {
            continue;
        };
        let col = |k: usize| -> [f64; 3] {
            if sf.raw {
                return [128.0; 3];
            }
            let c = sf.color.get(k).copied().unwrap_or(0x80_8080);
            [
                f64::from(c & 255),
                f64::from((c >> 8) & 255),
                f64::from((c >> 16) & 255),
            ]
        };
        for &t in tris(face.corners.len() == 4) {
            let p3 = [0, 1, 2].map(|k| [face.corners[t[k]][0] as f64, face.corners[t[k]][1] as f64]);
            let (x0, x1) = (
                p3.iter().map(|q| q[0]).fold(f64::MAX, f64::min),
                p3.iter().map(|q| q[0]).fold(f64::MIN, f64::max),
            );
            let (y0, y1) = (
                p3.iter().map(|q| q[1]).fold(f64::MAX, f64::min),
                p3.iter().map(|q| q[1]).fold(f64::MIN, f64::max),
            );
            for y in (y0.floor() as i64).max(0)..(y1.ceil() as i64).min(h as i64) {
                for x in x0.floor() as i64..x1.ceil() as i64 {
                    let Some(b) = bary(p3, [x as f64 + 0.5, y as f64 + 0.5]) else {
                        continue;
                    };
                    if b.iter().any(|&v| v < -EPS) {
                        continue;
                    }
                    let c: [u8; 3] = std::array::from_fn(|ch| {
                        (0..3)
                            .map(|k| b[k] * col(t[k])[ch])
                            .sum::<f64>()
                            .round()
                            .clamp(0.0, 255.0) as u8
                    });
                    out[y as usize * w + x.rem_euclid(w as i64) as usize] = c;
                }
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------------------------
// The cut

const FEATHER: f64 = 0.5;
const ELEVATION: f64 = 0.2;
const STEP: f64 = 0.05;
const JUMP: f64 = 1e9;
const MAX_SLOPE: usize = 2;
const REGION: f64 = 1.0;
const EDGE: f64 = 0.5;
const MIN_AREA: f64 = 0.06;
const SEPARATION: f64 = 0.22;
const RIDGE: f64 = 0.11;
const SUN_WIDTH: f64 = 12.0;
const SUN_DEPTH: f64 = 0.8;

struct Tex {
    w: usize,
    h: usize,
    col: Vec<[f32; 3]>,
    op: Vec<bool>,
    top: Vec<usize>,
    bot: Vec<usize>,
}

fn texels(rgba: &[u8], w: usize, h: usize, s: usize) -> Tex {
    let (tw, th) = (w / s, h / s);
    let mut col = vec![[0.0f32; 3]; tw * th];
    let mut op = vec![false; tw * th];
    for ty in 0..th {
        for tx in 0..tw {
            let (mut n, mut c) = (0usize, [0.0f32; 3]);
            for y in ty * s..ty * s + s {
                for x in tx * s..tx * s + s {
                    let p = &rgba[(y * w + x) * 4..(y * w + x) * 4 + 4];
                    if p[3] >= 64 {
                        n += 1;
                        for k in 0..3 {
                            c[k] += f32::from(p[k]) / 255.0;
                        }
                    }
                }
            }
            if n * 2 >= s * s {
                op[ty * tw + tx] = true;
                col[ty * tw + tx] = c.map(|v| v / n as f32);
            }
        }
    }
    let top: Vec<usize> = (0..tw)
        .map(|x| (0..th).find(|&y| op[y * tw + x]).unwrap_or(th))
        .collect();
    let bot: Vec<usize> = (0..tw)
        .map(|x| (0..th).rev().find(|&y| op[y * tw + x]).map_or(th, |y| y + 1))
        .collect();
    Tex {
        w: tw,
        h: th,
        col,
        op,
        top,
        bot,
    }
}

fn luma(c: [f32; 3]) -> f32 {
    0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]
}

fn box_mean(t: &Tex, v: &[f32], rx: i64, ry: i64) -> Vec<f32> {
    let (w, h) = (t.w as i64, t.h as i64);
    let mut out = vec![0.0f32; v.len()];
    for y in 0..h {
        for x in 0..w {
            if !t.op[(y * w + x) as usize] {
                continue;
            }
            let (mut s, mut n) = (0.0f32, 0.0f32);
            for dy in -ry..=ry {
                let yy = y + dy;
                if yy < 0 || yy >= h {
                    continue;
                }
                for dx in -rx..=rx {
                    let i = (yy * w + (x + dx).rem_euclid(w)) as usize;
                    if t.op[i] {
                        s += v[i];
                        n += 1.0;
                    }
                }
            }
            out[(y * w + x) as usize] = s / n.max(1.0);
        }
    }
    out
}

fn sun_column(t: &Tex) -> Option<usize> {
    let tops: Vec<f32> = (0..t.w)
        .map(|x| {
            let ys: Vec<usize> = (t.top[x]..t.bot[x]).filter(|&y| t.op[y * t.w + x]).take(4).collect();
            if ys.is_empty() {
                0.0
            } else {
                ys.iter().map(|&y| luma(t.col[y * t.w + x])).sum::<f32>() / ys.len() as f32
            }
        })
        .collect();
    let r = (t.w / 120).max(1) as i64;
    let sm: Vec<f32> = (0..t.w as i64)
        .map(|x| {
            (-r..=r)
                .map(|d| tops[(x + d).rem_euclid(t.w as i64) as usize])
                .sum::<f32>()
        })
        .collect();
    let (i, best) = sm
        .iter()
        .enumerate()
        .fold((0, f32::MIN), |a, (i, &v)| if v > a.1 { (i, v) } else { a });
    let mut v = sm.clone();
    v.sort_by(|a, b| a.total_cmp(b));
    let median = v[v.len() / 2];
    (best > 0.0 && best >= 1.2 * median && best / (2 * r + 1) as f32 >= 0.45).then_some(i)
}

fn nearness(t: &Tex) -> Vec<f32> {
    let n = t.w * t.h;
    let l: Vec<f32> = t.col.iter().map(|&c| luma(c)).collect();
    let mut con = vec![0.0f32; n];
    for y in 0..t.h {
        for x in 0..t.w {
            let i = y * t.w + x;
            if !t.op[i] {
                continue;
            }
            let mut nb = vec![y * t.w + (x + 1) % t.w, y * t.w + (x + t.w - 1) % t.w];
            if y > 0 {
                nb.push(i - t.w);
            }
            if y + 1 < t.h {
                nb.push(i + t.w);
            }
            let mut d: Vec<f32> = nb
                .into_iter()
                .filter(|&j| t.op[j])
                .map(|j| (l[j] - l[i]).abs())
                .collect();
            d.sort_by(|a, b| a.total_cmp(b));
            d.truncate(1);
            con[i] = if d.is_empty() {
                0.0
            } else {
                d.iter().sum::<f32>() / d.len() as f32
            };
        }
    }
    let con = box_mean(t, &con, 2, 1);
    let mut far = vec![0.0f32; n];
    for i in 0..n {
        if !t.op[i] {
            continue;
        }
        let c = t.col[i];
        let (mx, mn) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
        let sat = (mx - mn) / (mx + 0.05);
        far[i] = (c[2] - c[0]) + 0.6 * l[i] - 0.6 * sat - 4.0 * con[i];
    }
    let far = box_mean(t, &far, 2, 0);
    let topf: Vec<f32> = (0..t.w)
        .map(|x| {
            let v: Vec<f32> = (t.top[x]..t.bot[x])
                .filter(|&y| t.op[y * t.w + x])
                .take(3)
                .map(|y| far[y * t.w + x])
                .collect();
            if v.is_empty() {
                0.0
            } else {
                v.iter().sum::<f32>() / v.len() as f32
            }
        })
        .collect();
    let r = (t.w / 72).max(1) as i64;
    let topf: Vec<f32> = (0..t.w as i64)
        .map(|x| {
            (-r..=r)
                .map(|d| topf[(x + d).rem_euclid(t.w as i64) as usize])
                .sum::<f32>()
                / (2 * r + 1) as f32
        })
        .collect();
    let far: Vec<f32> = (0..n)
        .map(|i| {
            if t.op[i] {
                0.5 * far[i] + 0.5 * (far[i] - topf[i % t.w])
            } else {
                0.0
            }
        })
        .collect();
    let mut idx: Vec<usize> = (0..n).filter(|&i| t.op[i]).collect();
    idx.sort_by(|&a, &b| far[a].total_cmp(&far[b]).then(a.cmp(&b)));
    let mut rank = vec![0.0f32; n];
    let m = idx.len().max(2) as f32 - 1.0;
    let mut k = 0;
    while k < idx.len() {
        let mut e = k;
        while e + 1 < idx.len() && far[idx[e + 1]] == far[idx[k]] {
            e += 1;
        }
        for &i in &idx[k..=e] {
            rank[i] = (k + e) as f32 / 2.0 / m;
        }
        k = e + 1;
    }
    let sun = sun_column(t);
    let sw = (SUN_WIDTH / 360.0 * t.w as f64) as i64;
    let spot = sun.map(|x| {
        let ys: Vec<usize> = (t.top[x]..t.bot[x]).filter(|&y| t.op[y * t.w + x]).take(4).collect();
        ys.iter().map(|&y| l[y * t.w + x]).sum::<f32>() / ys.len().max(1) as f32
    });
    let mut out = vec![0.0f32; n];
    for x in 0..t.w {
        let span = (t.bot[x].saturating_sub(t.top[x])).max(1) as f32;
        let near_sun = sun.is_some_and(|s| {
            let d = (x as i64 - s as i64).rem_euclid(t.w as i64);
            d.min(t.w as i64 - d) <= sw
        });
        for y in t.top[x]..t.bot[x] {
            let i = y * t.w + x;
            if !t.op[i] {
                continue;
            }
            let e = (y - t.top[x]) as f32 / span;
            out[i] = (1.0 - ELEVATION as f32) * (1.0 - rank[i]) + ELEVATION as f32 * e;
            if near_sun && spot.is_some_and(|b| l[i] >= SUN_DEPTH as f32 * b) {
                out[i] = 0.0;
            }
        }
    }
    out
}

fn otsu(v: &[f32]) -> f32 {
    const B: usize = 64;
    let mut hist = [0usize; B];
    for &x in v {
        hist[((x.clamp(0.0, 1.0) * (B - 1) as f32).round()) as usize] += 1;
    }
    let total = v.len() as f64;
    let sum: f64 = hist.iter().enumerate().map(|(i, &c)| i as f64 * c as f64).sum();
    let (mut wb, mut sb, mut best, mut th) = (0.0, 0.0, -1.0, B / 2);
    for (i, &c) in hist.iter().enumerate() {
        wb += c as f64;
        if wb == 0.0 {
            continue;
        }
        let wf = total - wb;
        if wf == 0.0 {
            break;
        }
        sb += i as f64 * c as f64;
        let (mb, mf) = (sb / wb, (sum - sb) / wf);
        let between = wb * wf * (mb - mf) * (mb - mf);
        if between > best {
            best = between;
            th = i;
        }
    }
    (th as f32 + 0.5) / (B - 1) as f32
}

struct Split {
    b: Vec<usize>,
    area: f64,
    separation: f64,
    ridge: f64,
    columns: f64,
}

fn split(t: &Tex, n: &[f32], lo: &[usize], hi: &[usize]) -> Option<Split> {
    let (w, h) = (t.w, t.h);
    let vals: Vec<f32> = (0..w)
        .flat_map(|x| {
            (lo[x]..hi[x])
                .filter(move |&y| t.op[y * w + x])
                .map(move |y| n[y * w + x])
        })
        .collect();
    if vals.len() < 16 {
        return None;
    }
    let tau = otsu(&vals);
    const NEG: f64 = -1e18;
    let step_at = |x: usize, y: usize| -> f64 {
        let stats = |a: usize, z: usize| {
            let v: Vec<[f32; 3]> = (a..z)
                .filter(|&yy| yy >= lo[x] && yy < hi[x] && t.op[yy * w + x])
                .map(|yy| t.col[yy * w + x])
                .collect();
            if v.len() < 2 {
                return None;
            }
            let m = [0, 1, 2].map(|k| v.iter().map(|c| c[k]).sum::<f32>() / v.len() as f32);
            let var = v
                .iter()
                .map(|c| (0..3).map(|k| (c[k] - m[k]).powi(2)).sum::<f32>())
                .sum::<f32>()
                / v.len() as f32;
            Some((m, var))
        };
        match (stats(y.saturating_sub(4), y), stats(y, y + 4)) {
            (Some((p, va)), Some((q, vb))) if y > lo[x] => {
                let d = ((0..3).map(|k| (p[k] - q[k]).powi(2)).sum::<f32>()).sqrt();
                f64::from(d / ((va + vb).sqrt() + 0.03))
            }
            _ => 0.0,
        }
    };
    let steps: Vec<Vec<f64>> = (0..w)
        .map(|x| (0..=h).map(|y| if y < hi[x] { step_at(x, y) } else { 0.0 }).collect())
        .collect();
    let mut all: Vec<f64> = steps.iter().flatten().copied().filter(|&v| v > 0.0).collect();
    all.sort_by(|a, b| a.total_cmp(b));
    let p90 = all.get(all.len() * 9 / 10).copied().unwrap_or(1.0).max(1e-3);
    let gain: Vec<Vec<f64>> = (0..w)
        .map(|x| {
            let mut g = vec![NEG; h + 1];
            if lo[x] >= hi[x] {
                g[hi[x].min(h)] = 0.0;
                return g;
            }
            let span = (hi[x] - lo[x]).max(8) as f64;
            let mut s = 0.0;
            for y in (lo[x]..=hi[x]).rev() {
                if y < hi[x] && t.op[y * w + x] {
                    s += f64::from(n[y * w + x] - tau);
                }
                let mean = |a: usize, b: usize| {
                    let v: Vec<f32> = (a..b)
                        .filter(|&yy| yy >= lo[x] && yy < hi[x] && t.op[yy * w + x])
                        .map(|yy| n[yy * w + x])
                        .collect();
                    if v.is_empty() {
                        None
                    } else {
                        Some(v.iter().sum::<f32>() / v.len() as f32)
                    }
                };
                let rise = match (mean(y.saturating_sub(3), y), mean(y, y + 3)) {
                    (Some(a), Some(b)) if y > lo[x] => f64::from(b - a),
                    _ => 0.0,
                };
                let e = if rise > 0.0 {
                    (steps[x][y] / p90).min(1.5) - 0.5
                } else {
                    -0.5
                };
                g[y] = REGION * s / span + if y < hi[x] { EDGE * e } else { 0.0 };
            }
            g
        })
        .collect();
    let laps = 3 * w;
    let mut back = vec![0u16; laps * (h + 1)];
    let mut v = gain[0].clone();
    for c in 1..laps {
        let g = &gain[c % w];
        let (pc, cc) = ((c - 1) % w, c % w);
        let mut a = vec![(NEG, 0usize); h + 1];
        for (y, ay) in a.iter_mut().enumerate() {
            let lo = y.saturating_sub(MAX_SLOPE);
            for (yy, &vy) in v.iter().enumerate().take((y + MAX_SLOPE).min(h) + 1).skip(lo) {
                let cand = vy - STEP * (yy as f64 - y as f64).abs();
                if cand > ay.0 {
                    *ay = (cand, yy);
                }
            }
        }
        let none = (hi[pc]..=h)
            .map(|yy| (v[yy], yy))
            .fold((NEG, 0usize), |m, x| if x.0 > m.0 { x } else { m });
        for ay in a.iter_mut().skip(hi[cc]) {
            if none.0 > ay.0 {
                *ay = none;
            }
        }
        let (gi, gv) = v
            .iter()
            .enumerate()
            .fold((0, NEG), |m, (i, &x)| if x > m.1 { (i, x) } else { m });
        let mut nv = vec![NEG; h + 1];
        for y in 0..=h {
            if g[y] <= NEG / 2.0 {
                continue;
            }
            let (pv, pi) = if gv - JUMP > a[y].0 { (gv - JUMP, gi) } else { a[y] };
            nv[y] = pv + g[y];
            back[c * (h + 1) + y] = pi as u16;
        }
        v = nv;
    }
    let mut y = v
        .iter()
        .enumerate()
        .fold((0, NEG), |m, (i, &x)| if x > m.1 { (i, x) } else { m })
        .0;
    let mut b = vec![0usize; w];
    for c in (1..laps).rev() {
        if c >= w && c < 2 * w {
            b[c - w] = y;
        }
        y = usize::from(back[c * (h + 1) + y]);
    }
    for x in 0..w {
        b[x] = b[x].clamp(lo[x], hi[x].max(lo[x]));
    }
    let (mut na, mut nb, mut sa, mut sb) = (0f64, 0f64, 0f64, 0f64);
    let (mut ridge, mut rn, mut cols) = (0f64, 0f64, 0f64);
    for x in 0..w {
        for y in lo[x]..hi[x] {
            if !t.op[y * w + x] {
                continue;
            }
            if y >= b[x] {
                nb += 1.0;
                sb += f64::from(n[y * w + x]);
            } else {
                na += 1.0;
                sa += f64::from(n[y * w + x]);
            }
        }
        if b[x] > lo[x] && b[x] < hi[x] {
            cols += 1.0;
            let avg = |a: usize, z: usize| {
                let v: Vec<[f32; 3]> = (a..z)
                    .filter(|&yy| yy >= lo[x] && yy < hi[x] && t.op[yy * w + x])
                    .map(|yy| t.col[yy * w + x])
                    .collect();
                if v.is_empty() {
                    None
                } else {
                    Some([0, 1, 2].map(|k| v.iter().map(|c| c[k]).sum::<f32>() / v.len() as f32))
                }
            };
            if let (Some(p), Some(q)) = (avg(b[x].saturating_sub(2), b[x]), avg(b[x], b[x] + 2)) {
                ridge += f64::from(((0..3).map(|k| (p[k] - q[k]).powi(2)).sum::<f32>()).sqrt());
                rn += 1.0;
            }
        }
    }
    let tot = (na + nb).max(1.0);
    Some(Split {
        b,
        area: na.min(nb) / tot,
        separation: if na > 0.0 && nb > 0.0 { sb / nb - sa / na } else { 0.0 },
        ridge: if rn > 0.0 { ridge / rn } else { 0.0 },
        columns: cols / w as f64,
    })
}

fn ok(s: &Split) -> bool {
    s.area >= MIN_AREA && s.separation >= SEPARATION && s.ridge >= RIDGE && s.columns >= 0.25
}

/// One layer of a cut: its picture (RGBA, the panorama's size) and the rows it uses.
struct LayerImage {
    name: String,
    rgba: Vec<u8>,
    rows: [usize; 2],
}

/// The panorama's depth layers, far to near (empty when no split passes); None for a picture too small to judge.
fn cut(rgba: &[u8], w: usize, h: usize, scale: usize) -> Option<Vec<LayerImage>> {
    let s = scale.max(1);
    if w < s || h < s || rgba.len() != w * h * 4 {
        return None;
    }
    let t = texels(rgba, w, h, s);
    let n = nearness(&t);
    let Some(first) = split(&t, &n, &t.top, &t.bot) else {
        return Some(Vec::new());
    };
    if !ok(&first) {
        return Some(Vec::new());
    }
    let mut bounds = vec![first.b.clone()];
    let upper = split(&t, &n, &t.top, &first.b);
    let lower = split(&t, &n, &first.b, &t.bot);
    let score = |x: &Option<Split>| x.as_ref().filter(|s| ok(s)).map(|s| s.ridge * s.separation);
    match (score(&upper), score(&lower)) {
        (Some(a), Some(b)) if a >= b => bounds.insert(0, upper.map(|u| u.b).unwrap_or_default()),
        (Some(_), None) => bounds.insert(0, upper.map(|u| u.b).unwrap_or_default()),
        (_, Some(_)) => bounds.push(lower.map(|l| l.b).unwrap_or_default()),
        _ => {}
    }
    let names: Vec<&str> = if bounds.len() == 2 {
        NAMES.to_vec()
    } else {
        vec!["far", "near"]
    };
    Some(assemble(rgba, w, h, s, &t, &bounds, &names))
}

fn pixel_bound(b: &[usize], tw: usize, s: usize) -> Vec<f64> {
    let w = tw * s;
    (0..w)
        .map(|x| {
            let fx = (x as f64 + 0.5) / s as f64 - 0.5;
            let x0 = fx.floor();
            let f = fx - x0;
            let a = b[(x0 as i64).rem_euclid(tw as i64) as usize] as f64;
            let c = b[(x0 as i64 + 1).rem_euclid(tw as i64) as usize] as f64;
            (a + (c - a) * f) * s as f64
        })
        .collect()
}

fn ramp(y: usize, b: f64, f: f64) -> f64 {
    ((y as f64 + 0.5 - b) / (2.0 * f) + 0.5).clamp(0.0, 1.0)
}

fn pingpong(d: usize, k: usize) -> usize {
    let m = d % (2 * k);
    if m < k { m } else { 2 * k - 1 - m }
}

fn assemble(
    rgba: &[u8],
    w: usize,
    h: usize,
    s: usize,
    t: &Tex,
    bounds: &[Vec<usize>],
    names: &[&str],
) -> Vec<LayerImage> {
    let f = (FEATHER * s as f64).max(0.5);
    let pb: Vec<Vec<f64>> = bounds.iter().map(|b| pixel_bound(b, t.w, s)).collect();
    let opaque = |x: usize, y: usize| rgba[(y * w + x) * 4 + 3] >= 64;
    let mask = |k: usize, x: usize, y: usize| if k == 0 { 1.0 } else { ramp(y, pb[k - 1][x], f) };
    let mut out = Vec::new();
    for (k, name) in names.iter().enumerate() {
        let nearest = k + 1 == names.len();
        let mut img = vec![0u8; w * h * 4];
        let fill = (!nearest).then(|| fill_under(rgba, (w, h), s, &pb[k], k, &pb, f));
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                let m = mask(k, x, y);
                if !opaque(x, y) || m <= 0.0 {
                    continue;
                }
                let covered = !nearest && mask(k + 1, x, y) >= 1.0;
                let c: [u8; 3] = match (&fill, covered) {
                    (Some(fl), true) => fl[i],
                    _ => [rgba[i * 4], rgba[i * 4 + 1], rgba[i * 4 + 2]],
                };
                img[i * 4..i * 4 + 3].copy_from_slice(&c);
                img[i * 4 + 3] = (m * 255.0).round() as u8;
            }
        }
        bleed(&mut img, w, h);
        let used: Vec<usize> = (0..h)
            .filter(|&y| (0..w).any(|x| img[(y * w + x) * 4 + 3] > 0))
            .collect();
        let rows = match (used.first(), used.last()) {
            (Some(&a), Some(&b)) => [a.saturating_sub(2), (b + 3).min(h)],
            _ => [0, 0],
        };
        out.push(LayerImage {
            name: name.to_string(),
            rgba: img,
            rows,
        });
    }
    out
}

fn fill_under(
    rgba: &[u8],
    (w, h): (usize, usize),
    s: usize,
    next: &[f64],
    k: usize,
    pb: &[Vec<f64>],
    f: f64,
) -> Vec<[u8; 3]> {
    let px = |i: usize| -> [u8; 3] { [rgba[i * 4], rgba[i * 4 + 1], rgba[i * 4 + 2]] };
    let own = |x: usize, y: usize| -> bool {
        rgba[(y * w + x) * 4 + 3] >= 64 && (k == 0 || ramp(y, pb[k - 1][x], f) >= 1.0) && ramp(y, next[x], f) <= 0.0
    };
    let vis: Vec<bool> = (0..w * h).map(|i| own(i % w, i / w)).collect();
    let r = (w / 120).max(1) as i64;
    let top: Vec<f64> = next.iter().map(|&b| (b - f).clamp(0.0, h as f64)).collect();
    let axis: Vec<f64> = (0..w as i64)
        .map(|x| {
            (-r..=r)
                .map(|d| top[(x + d).rem_euclid(w as i64) as usize])
                .sum::<f64>()
                / (2 * r + 1) as f64
        })
        .collect();
    let kk = 8 * s;
    let reach = w / 8;
    const NONE: u32 = u32::MAX;
    let mut nearest = vec![NONE; w * h];
    for y in 0..h {
        let row = &vis[y * w..(y + 1) * w];
        let (Some(first), Some(last)) = (row.iter().position(|&v| v), row.iter().rposition(|&v| v)) else {
            continue;
        };
        let mut left = vec![0usize; w];
        let mut right = vec![0usize; w];
        let mut l = last as i64 - w as i64;
        for x in 0..w {
            if row[x] {
                l = x as i64;
            }
            left[x] = (x as i64 - l) as usize;
        }
        let mut rr = (first + w) as i64;
        for x in (0..w).rev() {
            if row[x] {
                rr = x as i64;
            }
            right[x] = (rr - x as i64) as usize;
        }
        for x in 0..w {
            let (dl, dr) = (left[x], right[x]);
            let (d, xx) = if dl <= dr {
                (dl, (x + w - dl % w) % w)
            } else {
                (dr, (x + dr) % w)
            };
            if d <= reach {
                nearest[y * w + x] = xx as u32;
            }
        }
    }
    let mut out = vec![[0u8; 3]; w * h];
    for x in 0..w {
        let ax = axis[x].round() as i64;
        for y in 0..h {
            if ramp(y, next[x], f) < 1.0 {
                out[y * w + x] = px(y * w + x);
                continue;
            }
            let d = (y as i64 - ax).unsigned_abs() as usize;
            let src = (ax - 1 - pingpong(d, kk) as i64).clamp(0, h as i64 - 1) as usize;
            let n = nearest[src * w + x];
            let c = (n != NONE).then(|| px(src * w + n as usize));
            out[y * w + x] = c
                .or_else(|| (0..y).rev().find(|&yy| vis[yy * w + x]).map(|yy| px(yy * w + x)))
                .unwrap_or_else(|| px(y * w + x));
        }
    }
    out
}

fn bleed(img: &mut [u8], w: usize, h: usize) {
    for x in 0..w {
        let vis: Vec<usize> = (0..h).filter(|&y| img[(y * w + x) * 4 + 3] > 0).collect();
        if vis.is_empty() {
            continue;
        }
        let mut j = 0;
        for y in 0..h {
            if img[(y * w + x) * 4 + 3] > 0 {
                continue;
            }
            while j + 1 < vis.len() && vis[j + 1] <= y {
                j += 1;
            }
            let src = if vis[j] > y || j + 1 >= vis.len() || y - vis[j] <= vis[j + 1] - y {
                vis[j]
            } else {
                vis[j + 1]
            };
            let c = [
                img[(src * w + x) * 4],
                img[(src * w + x) * 4 + 1],
                img[(src * w + x) * 4 + 2],
            ];
            img[(y * w + x) * 4..(y * w + x) * 4 + 3].copy_from_slice(&c);
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The bands

fn azimuth(l: &Layout, col: f64) -> f64 {
    let k = &l.azimuth_knots;
    let turn = l.turn as f64;
    let mut pts: Vec<[f64; 2]> = k.clone();
    if let Some(f) = k.first() {
        pts.push([f[0] + 360.0, turn]);
    }
    for i in 1..pts.len() {
        while pts[i][0] < pts[i - 1][0] {
            pts[i][0] += 360.0;
        }
    }
    for i in 1..pts.len() {
        if col <= pts[i][1] || i + 1 == pts.len() {
            let (a, b) = (pts[i - 1], pts[i]);
            let t = if b[1] > a[1] { (col - a[1]) / (b[1] - a[1]) } else { 0.0 };
            return a[0] + (b[0] - a[0]) * t;
        }
    }
    0.0
}

fn elevation(l: &Layout, row: f64) -> f64 {
    let k = &l.elevation_knots;
    if k.len() < 2 {
        return 0.0;
    }
    let i = (1..k.len()).find(|&i| row <= k[i][1]).unwrap_or(k.len() - 1);
    let (a, b) = (k[i - 1], k[i]);
    if b[1] == a[1] {
        return a[0];
    }
    a[0] + (b[0] - a[0]) * (row - a[1]) / (b[1] - a[1])
}

fn dir(az: f64, el: f64, r: f64) -> [f32; 3] {
    let (a, e) = (az.to_radians(), el.to_radians());
    [
        (sin87(a) * cos87(e) * r) as f32,
        (sin87(e) * r) as f32,
        (-cos87(a) * cos87(e) * r) as f32,
    ]
}

/// A band tile: its picture and its grid of vertices (position, UV) with triangle indices.
pub struct Tile {
    pub image: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub material: String,
    pub positions: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
}

/// One layer as bands: its name and its tiles.
pub struct Band {
    pub name: String,
    pub tiles: Vec<Tile>,
}

/// A sky's parallax: the layers' bands far to near, and what the scene records of them.
pub struct Parallax {
    pub bands: Vec<Band>,
    /// (layer name, rows used) per layer.
    pub layers: Vec<(String, [usize; 2])>,
    pub size: [usize; 2],
}

/// Distance of each layer (course radii; 0 = the dome at infinity) and its largest angular shift (degrees, across
/// and up).
pub fn depth_of(name: &str) -> (f64, [f64; 2]) {
    match name {
        "near" => (2.5, [14.0, 1.0]),
        "mid" => (5.0, [7.0, 0.5]),
        _ => (0.0, [0.0, 0.0]),
    }
}

/// The parallax layers of sky `sky` (its faces in draw order, its VRAM): None when the backdrop does not split (or
/// there is none); an error when its faces fit no dome grid.
pub fn build(sky: &str, faces: &[SkyFace], vram: &Vram) -> Result<Option<Parallax>, String> {
    let e = export(sky, faces, vram)?;
    let Some((w, h, img)) = &e.backdrop else {
        return Ok(None);
    };
    let (w, h) = (*w, *h);
    if w > 4 * 360 * SCALE * 4 || h * 4 > w {
        return Ok(None);
    }
    let Some(mut layers) = cut(img, w, h, SCALE) else {
        return Ok(None);
    };
    if layers.len() < 2 {
        return Ok(None);
    }
    let m = modulation(&e, w, h, faces);
    for ly in &mut layers {
        for (p, q) in ly.rgba.chunks_exact_mut(4).zip(&m) {
            for k in 0..3 {
                p[k] = ((u32::from(p[k]) * u32::from(q[k]) + 64) / 128).min(255) as u8;
            }
        }
    }
    let mut radii: Vec<f64> = faces
        .iter()
        .filter(|f| f.textured && !f.semi)
        .flat_map(|f| {
            f.pos
                .iter()
                .map(|p| f64::from(p[0]).hypot(f64::from(p[1])).hypot(f64::from(p[2])))
        })
        .collect();
    radii.sort_by(|a, b| a.total_cmp(b));
    let radius = radii.get(radii.len() / 2).copied().unwrap_or(1.0);
    let l = &e.layout;
    let s = SCALE as f64;
    let mut xs: Vec<usize> = l
        .azimuth_knots
        .iter()
        .map(|k| (k[1] * s).round() as usize)
        .filter(|&x| x < w)
        .collect();
    xs.extend((0..w).step_by(TILE));
    xs.push(w);
    xs.sort_unstable();
    xs.dedup();
    let mut bands = Vec::new();
    for ly in &layers {
        let [r0, r1] = ly.rows;
        if r1 <= r0 {
            continue;
        }
        let mut ys: Vec<usize> = l
            .elevation_knots
            .iter()
            .map(|k| (k[1] * s).round() as usize)
            .filter(|&y| y > r0 && y < r1)
            .collect();
        ys.push(r0);
        ys.push(r1);
        ys.sort_unstable();
        ys.dedup();
        let mut tiles = Vec::new();
        for (ti, t0) in (0..w).step_by(TILE).enumerate() {
            let t1 = (t0 + TILE).min(w);
            let tw = t1 - t0;
            let mut tile = vec![0u8; tw * (r1 - r0) * 4];
            for y in r0..r1 {
                tile[(y - r0) * tw * 4..(y - r0 + 1) * tw * 4]
                    .copy_from_slice(&ly.rgba[(y * w + t0) * 4..(y * w + t1) * 4]);
            }
            if !tile.chunks_exact(4).any(|p| p[3] > 0) {
                continue;
            }
            let cx: Vec<usize> = xs.iter().copied().filter(|&x| x >= t0 && x <= t1).collect();
            let (mut positions, mut uvs, mut indices) = (Vec::new(), Vec::new(), Vec::new());
            let mut idx = vec![vec![0u32; ys.len()]; cx.len()];
            for (i, &x) in cx.iter().enumerate() {
                let az = azimuth(l, x as f64 / s);
                for (j, &y) in ys.iter().enumerate() {
                    let el = elevation(l, y as f64 / s);
                    positions.push(dir(az, el, radius));
                    uvs.push([(x - t0) as f32 / tw as f32, (y - r0) as f32 / (r1 - r0) as f32]);
                    idx[i][j] = (positions.len() - 1) as u32;
                }
            }
            for i in 0..cx.len().saturating_sub(1) {
                for j in 0..ys.len() - 1 {
                    let (a, b, c2, d) = (idx[i][j], idx[i + 1][j], idx[i][j + 1], idx[i + 1][j + 1]);
                    indices.extend([a, b, c2, b, d, c2]);
                }
            }
            tiles.push(Tile {
                image: format!("textures/parallax-{}-{ti}.png", ly.name),
                width: tw as u32,
                height: (r1 - r0) as u32,
                rgba: tile,
                material: format!("parallax {} tile {ti}", ly.name),
                positions,
                uvs,
                indices,
            });
        }
        if !tiles.is_empty() {
            bands.push(Band {
                name: ly.name.clone(),
                tiles,
            });
        }
    }
    Ok(Some(Parallax {
        bands,
        layers: layers.iter().map(|l| (l.name.clone(), l.rows)).collect(),
        size: [w, h],
    }))
}
