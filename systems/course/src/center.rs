//! The middle of a course's road, for drawing the course from above (the race map and the menus' outlines).
//!
//! The sections' start-plane points are no line to draw: GT2 stores many courses' sections out of lap order (every
//! reverse course, the Test Course: the order is the `next` links), and GT3's and GT4's points lie along the road's
//! edge or off it (Motegi East by 50 m). The racing line stays on the road, so the road's middle is found from it:
//! square to the line at every step, the stretch of road the line is on, its middle kept, then evened out. Where the
//! road is much wider than usual (a pit straight, a junction) the middle is carried over from each side.
//!
//! A course whose racing line does not go all the way round (Pikes Peak) is drawn by its sections in lap order.

use crate::course::{Course, CourseSection};
use crate::line_check::sample;

const UNIT: f64 = 65536.0;
/// The distance between two points of the line, m.
const STEP_M: f64 = 8.0;
/// How far to each side of the racing line the road is looked for, m.
const REACH_M: f64 = 40.0;
/// Road faces nearer each other than this are one road, m.
const JOIN_M: f64 = 0.3;
/// Road wider than this many times the course's usual width has no middle of its own.
const WIDE: f64 = 1.6;
/// Points averaged to each side.
const EVEN: usize = 3;
/// The racing line must be this much of the lap to be followed.
const COVER: f64 = 0.8;
/// Two sections further apart than this do not join, m.
const GAP_M: f64 = 300.0;
/// The road grid's cell, m.
const CELL_M: f64 = 16.0;

/// A course from above: points in meters (the course's x and z) in lap order, the start first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Center {
    pub points: Vec<[f64; 2]>,
    /// The last point joins the first.
    pub closed: bool,
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    libm::hypot(b[0] - a[0], b[1] - a[1])
}

fn lerp(a: [f64; 2], b: [f64; 2], t: f64) -> [f64; 2] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

fn point(s: &CourseSection) -> [f64; 2] {
    [f64::from(s.plane_point[0]) / UNIT, f64::from(s.plane_point[2]) / UNIT]
}

/// The sections' points in lap order (their `next` links), cut at a gap: GT2 closes its hill climbs and test straights
/// with one section from the far end back to the start (Pikes Peak: 1,943 m), which is no road.
fn by_sections(c: &Course) -> Center {
    let n = c.sections.len();
    let mut seen = vec![false; n];
    let mut order = Vec::with_capacity(n);
    let mut at = 0usize;
    while at < n && !std::mem::replace(&mut seen[at], true) {
        order.push(at);
        at = usize::from(c.sections[at].next);
    }
    let pts: Vec<[f64; 2]> = order.iter().map(|&k| point(&c.sections[k])).collect();
    let m = pts.len();
    let gap = (0..m).find(|&i| dist(pts[i], pts[(i + 1) % m]) > GAP_M);
    match gap {
        // (from the far side of the gap round to its near side)
        Some(i) => Center { points: (1..=m).map(|k| pts[(i + k) % m]).collect(), closed: false },
        None => Center { points: pts, closed: !c.point_to_point },
    }
}

/// The road as it is looked up: each face's corners in meters, by the cells its box covers.
struct Road {
    faces: Vec<([[f64; 2]; 4], usize)>,
    cells: std::collections::HashMap<(i32, i32), Vec<u32>>,
}

impl Road {
    fn new(c: &Course) -> Road {
        let mut r = Road { faces: Vec::new(), cells: std::collections::HashMap::new() };
        for s in &c.sections {
            let o = [s.centre[0], s.centre[2]].map(|v| f64::from(v & 0xFFC0_0000u32 as i32));
            for f in &s.faces {
                // (tarmac and curbs, and the dirt of a dirt course; not the pit lane)
                if f.surface > 1 && !(c.dirt && f.surface == 5) || f.zone & 2 != 0 {
                    continue;
                }
                let n = if f.quad { 4 } else { 3 };
                let mut v = [[0.0; 2]; 4];
                let mut whole = true;
                for (k, p) in v.iter_mut().enumerate().take(n) {
                    match s.vertices.get(usize::from(f.v[k])) {
                        Some(q) => {
                            *p = [(o[0] + f64::from(q.x) * 1024.0) / UNIT, (o[1] + f64::from(q.z) * 1024.0) / UNIT];
                        }
                        None => whole = false,
                    }
                }
                if !whole {
                    continue;
                }
                let cell = |a: usize, hi: bool| {
                    let it = v[..n].iter().map(|p| p[a]);
                    (if hi { it.fold(f64::MIN, f64::max) } else { it.fold(f64::MAX, f64::min) } / CELL_M).floor() as i32
                };
                let id = r.faces.len() as u32;
                for x in cell(0, false)..=cell(0, true) {
                    for z in cell(1, false)..=cell(1, true) {
                        r.cells.entry((x, z)).or_default().push(id);
                    }
                }
                r.faces.push((v, n));
            }
        }
        r
    }

    /// The road through `p` square to the direction `u`: its two edges from `p` (m, along the left of `u`).
    fn across(&self, p: [f64; 2], u: [f64; 2]) -> Option<[f64; 2]> {
        let t = [-u[1], u[0]];
        let half = CELL_M / 2.0;
        let k = (REACH_M / half) as i32;
        let mut ids: Vec<u32> = (-k..=k)
            .filter_map(|q| {
                let d = f64::from(q) * half;
                let at = |a: usize| ((p[a] + t[a] * d) / CELL_M).floor() as i32;
                self.cells.get(&(at(0), at(1)))
            })
            .flatten()
            .copied()
            .collect();
        ids.sort_unstable();
        ids.dedup();
        let mut cuts: Vec<[f64; 2]> = Vec::new();
        for id in ids {
            let (v, n) = &self.faces[id as usize];
            let ahead = |q: [f64; 2]| (q[0] - p[0]) * u[0] + (q[1] - p[1]) * u[1];
            let (mut lo, mut hi) = (f64::MAX, f64::MIN);
            for e in 0..*n {
                let (a, b) = (v[e], v[(e + 1) % n]);
                let (ha, hb) = (ahead(a), ahead(b));
                if (ha <= 0.0) != (hb <= 0.0) {
                    let q = lerp(a, b, ha / (ha - hb));
                    let s = (q[0] - p[0]) * t[0] + (q[1] - p[1]) * t[1];
                    (lo, hi) = (lo.min(s), hi.max(s));
                }
            }
            if lo < hi {
                cuts.push([lo, hi]);
            }
        }
        cuts.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let mut joined: Vec<[f64; 2]> = Vec::new();
        for c in cuts {
            match joined.last_mut() {
                Some(l) if c[0] <= l[1] + JOIN_M => l[1] = l[1].max(c[1]),
                _ => joined.push(c),
            }
        }
        // (the line may run just over the edge)
        joined.into_iter().find(|c| c[0] <= 1.0 && c[1] >= -1.0)
    }
}

/// `pts` at every [`STEP_M`].
fn even_steps(pts: &[[f64; 2]], closed: bool) -> Vec<[f64; 2]> {
    let n = pts.len();
    let mut out = Vec::new();
    let mut at = 0.0;
    for i in 0..if closed { n } else { n.saturating_sub(1) } {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        let d = dist(a, b);
        while at < d {
            out.push(lerp(a, b, at / d));
            at += STEP_M;
        }
        at -= d;
    }
    out
}

/// The middle of the road along the racing line. None: the line does not go round the course, or is not on a road.
fn by_road(c: &Course) -> Option<Center> {
    if c.point_to_point {
        return None;
    }
    let nodes = c.ai_lines[6].as_ref().filter(|l| l.len() > 2)?;
    // (the nodes' frame has z the other way)
    let line: Vec<[f64; 2]> = sample(nodes, true).iter().map(|s| [s.p[0], -s.p[1]]).collect();
    let p = even_steps(&line, true);
    let n = p.len();
    if n < 8 || (n as f64) * STEP_M < COVER * f64::from(c.length) / UNIT {
        return None;
    }
    // (a line with a hole in it: one step may not be a jump)
    if (0..line.len()).any(|i| dist(line[i], line[(i + 1) % line.len()]) > 200.0) {
        return None;
    }
    let road = Road::new(c);
    let side: Vec<[f64; 2]> = (0..n)
        .map(|i| {
            let (a, b) = (p[(i + n - 1) % n], p[(i + 1) % n]);
            let d = dist(a, b).max(1e-6);
            [-(b[1] - a[1]) / d, (b[0] - a[0]) / d]
        })
        .collect();
    let cuts: Vec<Option<[f64; 2]>> = (0..n).map(|i| road.across(p[i], [side[i][1], -side[i][0]])).collect();
    let mut widths: Vec<f64> = cuts.iter().flatten().map(|c| c[1] - c[0]).collect();
    widths.sort_by(f64::total_cmp);
    let usual = widths.get(widths.len() / 2).copied().unwrap_or(0.0);
    let known: Vec<(usize, f64)> = cuts
        .iter()
        .enumerate()
        .filter_map(|(i, c)| c.filter(|c| c[1] - c[0] < WIDE * usual).map(|c| (i, (c[0] + c[1]) / 2.0)))
        .collect();
    let mut off = vec![0.0; n];
    for (k, &(i, a)) in known.iter().enumerate() {
        let (j, b) = known[(k + 1) % known.len()];
        let span = if j > i { j - i } else { j + n - i };
        for s in 0..span {
            off[(i + s) % n] = a + (b - a) * s as f64 / span as f64;
        }
    }
    let mid: Vec<[f64; 2]> = (0..n).map(|i| [p[i][0] + side[i][0] * off[i], p[i][1] + side[i][1] * off[i]]).collect();
    let m = 2 * EVEN + 1;
    let mut points: Vec<[f64; 2]> = (0..n)
        .map(|i| {
            let sum = (0..m).fold([0.0; 2], |s, k| {
                let q = mid[(i + n + k - EVEN) % n];
                [s[0] + q[0], s[1] + q[1]]
            });
            sum.map(|v| v / m as f64)
        })
        .collect();
    // the lap starts where the first section (the one with the least distance) does
    if let Some(s) = c.sections.iter().min_by_key(|s| s.distance) {
        let s = point(s);
        let k = (0..n).min_by(|&a, &b| dist(points[a], s).total_cmp(&dist(points[b], s))).unwrap_or(0);
        points.rotate_left(k);
    }
    Some(Center { points, closed: true })
}

/// The line course `c` is drawn with from above.
pub fn center(c: &Course) -> Center {
    by_road(c).unwrap_or_else(|| by_sections(c))
}

#[cfg(test)]
mod tests;
