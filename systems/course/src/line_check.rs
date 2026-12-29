//! AI lines checked against the course's road and walls, and repaired (AI-FIX E).
//! An imported course's AI line comes from its source game's record (or the route's middle when the
//! record has none) and its walls from the road mesh's open edges: nothing made the two agree, and a line point
//! behind a wall pulls the AI into it however it recovers.
//!
//! **The check** ([`check`]): the line sampled every [`STEP_M`] along its straights and arcs (the arcs as GT2's loader
//! lays them: the node's heading and signed radius), each point probed for road (the course's own probe, from
//! [`PROBE_UP_M`] over the last height) and measured to the nearest wall whose height band holds the road there; a
//! span between two points that crosses a wall is a crossing. A line passes with every point on the road, at least
//! [`CLEAR_M`] from every wall and no crossing.
//!
//! **The repair** ([`repair`]): rounds of (1) each node on a failing stretch moved sideways (across its own heading,
//! the nearer side first, in [`SHIFT_STEP_M`] steps up to [`SHIFT_MAX_M`]) to the nearest spot on the road with
//! [`CLEAR_M`] + [`REPAIR_MARGIN_M`] of clearance; (2) a failing span with good nodes at both ends gets a straight node
//! at its first failing point, moved the same way (at most [`MAX_NODES`] nodes); (3) the moved nodes smoothed toward their
//! neighbors where that keeps their clearance; (4) the headings made again from the geometry; the best round's line is
//! the answer (never worse than the record's) (the caller's: gt2-ovol
//! `present::headings`, as COURSE-NO-TRO makes them). The course record is not touched: the repair is the
//! presentation's.
//!
//! Frames: the nodes are GT2's AI node frame (x, -z at 4,096 to the meter, [`AiNodeDef`]); the course is in course
//! units (65,536 to the meter, z as stored).

use crate::course::{AiNodeDef, Course, CoursePoint};
use std::f64::consts::TAU;

/// Node units per meter.
const NODE: f64 = 4096.0;
/// Course units per meter.
const UNIT: f64 = 65536.0;
const ORIGIN_MASK: i32 = 0xFFC0_0000u32 as i32;
const NO_ROAD: i32 = 0x7FFF_FFFF;

/// Sample spacing along the line (m).
pub const STEP_M: f64 = 2.0;
/// The clearance a line point keeps from every wall (m): a car's half width (0.9 m) and a little. GT2's own racing
/// lines go closer at apexes (main lines of the 92 race and test courses: median 1.31 m, Grindelwald 0.40 m, Rome
/// 0.58 to 0.75 m; gt2-trackc check), so the bar is the car's width, not a racing margin; the repair aims at
/// [`CLEAR_M`] + [`REPAIR_MARGIN_M`].
pub const CLEAR_M: f64 = 1.0;
/// The repair aims this much past [`CLEAR_M`] (m).
pub const REPAIR_MARGIN_M: f64 = 0.5;
/// The repair's sideways search (m).
pub const SHIFT_STEP_M: f64 = 0.25;
pub const SHIFT_MAX_M: f64 = 10.0;
/// The repair's rounds.
pub const ROUNDS: usize = 8;
/// At most this many nodes in a repaired line (GT2's next node is a byte, `count` = past the last).
pub const MAX_NODES: usize = 250;
/// The probe looks for the road from this far over the last height (m).
pub const PROBE_UP_M: f64 = 1.5;
/// A wall reaches this far under its lower foot and over its higher foot (m; course_whole's band).
const WALL_BELOW_M: f64 = 2.0;
const WALL_ABOVE_M: f64 = 3.0;
/// The wall index's cell (m).
const CELL_M: f64 = 8.0;

/// One wall in meters: the node frame's (x, z) ends and the height band.
#[derive(Clone, Copy, Debug)]
struct Seg {
    a: [f64; 2],
    b: [f64; 2],
    lo: f64,
    hi: f64,
}

/// Every wall of a course, in cells.
pub struct WallIndex {
    segs: Vec<Seg>,
    x0: f64,
    z0: f64,
    nx: usize,
    nz: usize,
    cells: Vec<Vec<u32>>,
}

impl WallIndex {
    pub fn new(c: &Course) -> WallIndex {
        let mut segs = Vec::new();
        for s in &c.sections {
            let (ox, oy, oz) = (
                (s.centre[0] & ORIGIN_MASK) as f64,
                (s.centre[1] & ORIGIN_MASK) as f64,
                (s.centre[2] & ORIGIN_MASK) as f64,
            );
            let p = |i: u16| {
                let v = s.vertices.get(i as usize).copied().unwrap_or_default();
                (
                    [(ox + v.x as f64 * 1024.0) / UNIT, -(oz + v.z as f64 * 1024.0) / UNIT],
                    (oy + v.y as f64 * 1024.0) / UNIT,
                )
            };
            for w in &s.walls {
                let ((a, ha), (b, hb)) = (p(w.a), p(w.b));
                segs.push(Seg {
                    a,
                    b,
                    lo: ha.min(hb) - WALL_BELOW_M,
                    hi: ha.max(hb) + WALL_ABOVE_M,
                });
            }
        }
        let mut w = WallIndex {
            segs,
            x0: 0.0,
            z0: 0.0,
            nx: 0,
            nz: 0,
            cells: Vec::new(),
        };
        if w.segs.is_empty() {
            return w;
        }
        let fold =
            |f: fn(f64, f64) -> f64, k: usize, init: f64| w.segs.iter().fold(init, |m, s| f(f(m, s.a[k]), s.b[k]));
        let (x0, x1, z0, z1) = (
            fold(f64::min, 0, f64::MAX),
            fold(f64::max, 0, f64::MIN),
            fold(f64::min, 1, f64::MAX),
            fold(f64::max, 1, f64::MIN),
        );
        w.x0 = x0;
        w.z0 = z0;
        w.nx = ((x1 - x0) / CELL_M) as usize + 1;
        w.nz = ((z1 - z0) / CELL_M) as usize + 1;
        w.cells = vec![Vec::new(); w.nx * w.nz];
        for (i, s) in w.segs.iter().enumerate() {
            let (cx0, cx1) = (w.cx(s.a[0].min(s.b[0])), w.cx(s.a[0].max(s.b[0])));
            let (cz0, cz1) = (w.cz(s.a[1].min(s.b[1])), w.cz(s.a[1].max(s.b[1])));
            for cz in cz0..=cz1 {
                for cx in cx0..=cx1 {
                    w.cells[cz * w.nx + cx].push(i as u32);
                }
            }
        }
        w
    }

    fn cx(&self, x: f64) -> usize {
        (((x - self.x0) / CELL_M).floor().max(0.0) as usize).min(self.nx.saturating_sub(1))
    }
    fn cz(&self, z: f64) -> usize {
        (((z - self.z0) / CELL_M).floor().max(0.0) as usize).min(self.nz.saturating_sub(1))
    }

    /// The walls whose cells meet the box around `a` and `b` grown by `r`, each once.
    fn near(&self, a: [f64; 2], b: [f64; 2], r: f64, out: &mut Vec<u32>) {
        out.clear();
        if self.cells.is_empty() {
            return;
        }
        let (lx, hx, lz, hz) = (
            a[0].min(b[0]) - r,
            a[0].max(b[0]) + r,
            a[1].min(b[1]) - r,
            a[1].max(b[1]) + r,
        );
        if hx < self.x0
            || hz < self.z0
            || lx > self.x0 + self.nx as f64 * CELL_M
            || lz > self.z0 + self.nz as f64 * CELL_M
        {
            return;
        }
        for cz in self.cz(lz)..=self.cz(hz) {
            for cx in self.cx(lx)..=self.cx(hx) {
                out.extend_from_slice(&self.cells[cz * self.nx + cx]);
            }
        }
        out.sort_unstable();
        out.dedup();
    }

    /// The distance from `p` to the nearest wall whose band holds height `h` (m; at most `r`, else `r`).
    pub fn clearance(&self, p: [f64; 2], h: f64, r: f64, scratch: &mut Vec<u32>) -> f64 {
        self.near(p, p, r, scratch);
        let mut best = r;
        for &i in scratch.iter() {
            let s = &self.segs[i as usize];
            if h < s.lo || h > s.hi {
                continue;
            }
            best = best.min(seg_dist(p, s.a, s.b));
        }
        best
    }

    /// Whether the span `p` -> `q` crosses a wall whose band holds height `h`.
    pub fn crosses(&self, p: [f64; 2], q: [f64; 2], h: f64, scratch: &mut Vec<u32>) -> bool {
        self.near(p, q, 0.0, scratch);
        scratch.iter().any(|&i| {
            let s = &self.segs[i as usize];
            h >= s.lo && h <= s.hi && seg_cross(p, q, s.a, s.b)
        })
    }
}

fn seg_dist(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let l2 = d[0] * d[0] + d[1] * d[1];
    let t = if l2 < 1e-12 {
        0.0
    } else {
        (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l2).clamp(0.0, 1.0)
    };
    libm::hypot(p[0] - a[0] - t * d[0], p[1] - a[1] - t * d[1])
}

fn seg_cross(p: [f64; 2], q: [f64; 2], a: [f64; 2], b: [f64; 2]) -> bool {
    let cr = |o: [f64; 2], u: [f64; 2], v: [f64; 2]| (u[0] - o[0]) * (v[1] - o[1]) - (u[1] - o[1]) * (v[0] - o[0]);
    let (d1, d2, d3, d4) = (cr(a, b, p), cr(a, b, q), cr(p, q, a), cr(p, q, b));
    d1 * d2 < 0.0 && d3 * d4 < 0.0
}

/// A point along the line (m, node frame) and the node whose span it is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub p: [f64; 2],
    pub node: usize,
}

/// The line's points every [`STEP_M`] (each node's own point first): straights to the next node, arcs about the
/// center GT2's loader takes (the node minus the signed radius along the heading's radial, gt2-trackc `ai::sample`).
pub fn sample(nodes: &[AiNodeDef], closed: bool) -> Vec<Sample> {
    let n = nodes.len();
    let mut out = Vec::new();
    for k in 0..n {
        let a = &nodes[k];
        let p0 = [a.x as f64 / NODE, a.z as f64 / NODE];
        out.push(Sample { p: p0, node: k });
        if k + 1 == n && !closed {
            break;
        }
        let b = &nodes[(k + 1) % n];
        let p1 = [b.x as f64 / NODE, b.z as f64 / NODE];
        if a.kind == 0 || a.radius == 0 {
            let len = libm::hypot(p1[0] - p0[0], p1[1] - p0[1]);
            let m = ((len / STEP_M).ceil() as usize).max(1);
            for i in 1..m {
                let t = i as f64 / m as f64;
                out.push(Sample {
                    p: [p0[0] + (p1[0] - p0[0]) * t, p0[1] + (p1[1] - p0[1]) * t],
                    node: k,
                });
            }
        } else {
            let r = a.radius as f64 / NODE;
            let h = (a.heading & 0xFFF) as f64 / 4096.0 * TAU;
            let c = [p0[0] - libm::cos(h) * r, p0[1] - libm::sin(h) * r];
            let a0 = libm::atan2(p0[1] - c[1], p0[0] - c[0]);
            let mut a1 = libm::atan2(p1[1] - c[1], p1[0] - c[0]);
            if r > 0.0 {
                while a1 < a0 {
                    a1 += TAU;
                }
            } else {
                while a1 > a0 {
                    a1 -= TAU;
                }
            }
            let rr = r.abs();
            let m = (((a1 - a0).abs() * rr / STEP_M).ceil() as usize).max(1);
            for i in 1..m {
                let ang = a0 + (a1 - a0) * i as f64 / m as f64;
                out.push(Sample {
                    p: [c[0] + rr * libm::cos(ang), c[1] + rr * libm::sin(ang)],
                    node: k,
                });
            }
        }
    }
    out
}

/// What [`check`] found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LineCheck {
    pub nodes: usize,
    pub points: usize,
    /// Points with no road under them.
    pub off_road: usize,
    /// Points closer than [`CLEAR_M`] to a wall.
    pub near_wall: usize,
    /// Spans between two points that cross a wall.
    pub crossings: usize,
    /// The smallest clearance of a point on the road (m; capped at 10).
    pub min_clear_m: f64,
    /// Per point: failing (off the road, near a wall, or its span to the next crosses one).
    pub bad: Vec<bool>,
    pub samples: Vec<Sample>,
    /// Per point: the section hint and the road height (m) the walk had there (the last height off the road).
    pub at: Vec<(u16, f64)>,
}

impl LineCheck {
    pub fn passes(&self) -> bool {
        self.points > 0 && self.off_road == 0 && self.near_wall == 0 && self.crossings == 0
    }

    /// One line of text: `N nodes, P points: X off the road, Y near a wall (< 1.0 m), Z crossing; min clearance M m`.
    pub fn summary(&self) -> String {
        format!(
            "{} nodes, {} points: {} off the road, {} near a wall (< {CLEAR_M} m), {} crossing a wall; min clearance {:.2} m",
            self.nodes, self.points, self.off_road, self.near_wall, self.crossings, self.min_clear_m
        )
    }
}

/// The road's height at `p` (m, node frame), probed from [`PROBE_UP_M`] over `h_hint`, with the section hint moved
/// along; None off the road.
fn road_at(c: &Course, hint: &mut u16, p: [f64; 2], h_hint: f64) -> Option<f64> {
    let pt = CoursePoint {
        x: (p[0] * UNIT).round() as i32,
        y: ((h_hint + PROBE_UP_M) * UNIT).round() as i32,
        z: (-p[1] * UNIT).round() as i32,
    };
    let hit = c.probe(*hint, pt);
    *hint = hit.section;
    (hit.height != NO_ROAD).then(|| hit.height as f64 / UNIT)
}

fn start_hint(c: &Course, p: [f64; 2]) -> (u16, f64) {
    let pt = CoursePoint {
        x: (p[0] * UNIT).round() as i32,
        y: 0,
        z: (-p[1] * UNIT).round() as i32,
    };
    // the nearest section by its plane point in the plane (the line's first node has no height of its own)
    let k = (0..c.sections.len())
        .min_by(|&a, &b| {
            let d = |i: usize| {
                let s = &c.sections[i];
                (s.plane_point[0] as f64 - pt.x as f64).powi(2) + (s.plane_point[2] as f64 - pt.z as f64).powi(2)
            };
            d(a).total_cmp(&d(b))
        })
        .unwrap_or(0);
    (
        k as u16,
        c.sections.get(k).map_or(0.0, |s| s.plane_point[1] as f64 / UNIT),
    )
}

/// A racing line's start as GT2's loader finds it (`80038D4C`): the section reached from the grid's first slot, which
/// has a height, along the route to the node `first`. A closed line that starts well before the lap line can come out on
/// the wrong road that way (GT3's Midfield II license: 590 m before it, and the walk back stops after 90 m), so there
/// it is the section after a lap along `samples`. None: no grid, or the walk does not come round to one place.
pub(crate) fn route_start(c: &Course, samples: &[Sample], closed: bool) -> Option<u16> {
    let &[x, y, z] = c.grid_slots.first()?;
    let pt = |p: [f64; 2]| CoursePoint { x: (p[0] * UNIT).round() as i32, y: 0, z: (-p[1] * UNIT).round() as i32 };
    let first = pt(samples.first()?.p);
    let lap = |from: u16| c.locate(samples.iter().fold(from, |h, s| c.locate(h, pt(s.p))), first);
    let start = c.locate(c.nearest_section(CoursePoint { x, y, z }), first);
    if !closed {
        return Some(start);
    }
    let round = lap(start);
    (lap(round) == round).then_some(round)
}

/// [`start_hint`] from [`route_start`]: where one road passes over another at the line's start, the nearest section from
/// above can be the other road's (GT1's Special Stage Route 11: the line starts on the main straight, 15 m over the
/// lower road, and the walk along the lower one met a wall that is not the line's).
fn grid_hint(c: &Course, samples: &[Sample], closed: bool) -> Option<(u16, f64)> {
    let k = route_start(c, samples, closed)?;
    Some((k, c.sections.get(usize::from(k))?.plane_point[1] as f64 / UNIT))
}

/// The line checked against the course's road and walls, walked from the grid's section ([`grid_hint`]) or, `from_grid`
/// off, from the section nearest its first node.
pub fn check(c: &Course, walls: &WallIndex, nodes: &[AiNodeDef], closed: bool, from_grid: bool) -> LineCheck {
    let samples = sample(nodes, closed);
    let mut r = LineCheck {
        nodes: nodes.len(),
        points: samples.len(),
        min_clear_m: 10.0,
        bad: vec![false; samples.len()],
        ..Default::default()
    };
    if samples.is_empty() || c.sections.is_empty() {
        return r;
    }
    let grid = from_grid.then(|| grid_hint(c, &samples, closed)).flatten();
    let (mut hint, mut h) = grid.unwrap_or_else(|| start_hint(c, samples[0].p));
    if grid.is_some() && closed {
        // a lap first: where two roads cross, a record's section can have the other road's height
        for s in &samples {
            let before = hint;
            match road_at(c, &mut hint, s.p, h) {
                Some(y) => h = y,
                None => hint = before,
            }
        }
    }
    let mut scratch = Vec::new();
    let mut heights = vec![h; samples.len()];
    r.at = vec![(hint, h); samples.len()];
    for (i, s) in samples.iter().enumerate() {
        let before = hint;
        match road_at(c, &mut hint, s.p, h) {
            Some(y) => {
                h = y;
                heights[i] = y;
                r.at[i] = (hint, y);
                let cl = walls.clearance(s.p, y, 10.0, &mut scratch);
                r.min_clear_m = r.min_clear_m.min(cl);
                if cl < CLEAR_M {
                    r.near_wall += 1;
                    r.bad[i] = true;
                }
            }
            None => {
                heights[i] = h;
                // off the road: the walk's hint stays where the road was
                hint = before;
                r.at[i] = (hint, h);
                r.off_road += 1;
                r.bad[i] = true;
            }
        }
    }
    let m = samples.len();
    let spans = if closed { m } else { m - 1 };
    for i in 0..spans {
        let j = (i + 1) % m;
        if walls.crosses(samples[i].p, samples[j].p, heights[i], &mut scratch) {
            r.crossings += 1;
            r.bad[i] = true;
            r.bad[j] = true;
        }
    }
    r.samples = samples;
    r
}

/// What [`repair`] did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Repair {
    pub before: LineCheck,
    pub after: LineCheck,
    /// Nodes moved, nodes added.
    pub moved: usize,
    pub added: usize,
    pub rounds: usize,
}

/// Whether the whole line still passes and its nodes `span` keep `clear` meters from the walls.
pub(crate) fn keeps_clear(
    c: &Course,
    walls: &WallIndex,
    nodes: &[AiNodeDef],
    closed: bool,
    span: (usize, usize),
    clear: f64,
) -> bool {
    let r = check(c, walls, nodes, closed, true);
    let mut scratch = Vec::new();
    let near = |s: &Sample, h: f64, sc: &mut Vec<u32>| walls.clearance(s.p, h, clear, sc) < clear;
    r.passes()
        && !r
            .samples
            .iter()
            .zip(&r.at)
            .any(|(s, at)| (span.0..span.1).contains(&s.node) && near(s, at.1, &mut scratch))
}

/// The direction of travel at node `k` (unit, node frame): toward the next node (the previous one's at an open end).
fn along(nodes: &[AiNodeDef], k: usize, closed: bool) -> [f64; 2] {
    let n = nodes.len();
    let (a, b) = if k + 1 < n {
        (k, k + 1)
    } else if closed {
        (k, 0)
    } else {
        (k.saturating_sub(1), k)
    };
    let d = [(nodes[b].x - nodes[a].x) as f64, (nodes[b].z - nodes[a].z) as f64];
    let l = libm::hypot(d[0], d[1]).max(1e-9);
    [d[0] / l, d[1] / l]
}

/// The nearest spot to `p` across direction `t` that is on the road with `need` meters of clearance, and from which
/// the spans to `prev` and `next` (when given) cross no wall.
fn shift(
    c: &Course,
    walls: &WallIndex,
    p: [f64; 2],
    at: (u16, f64),
    t: [f64; 2],
    need: f64,
    ends: [Option<[f64; 2]>; 2],
    scratch: &mut Vec<u32>,
) -> Option<[f64; 2]> {
    let (hint, h0) = at;
    let left = [-t[1], t[0]];
    let steps = (SHIFT_MAX_M / SHIFT_STEP_M) as i32;
    for k in 0..=steps {
        for sgn in [1.0, -1.0] {
            if k == 0 && sgn < 0.0 {
                continue;
            }
            let d = sgn * k as f64 * SHIFT_STEP_M;
            let q = [p[0] + left[0] * d, p[1] + left[1] * d];
            let mut hh = hint;
            let Some(y) = road_at(c, &mut hh, q, h0) else { continue };
            if walls.clearance(q, y, need, scratch) < need {
                continue;
            }
            if ends.iter().flatten().any(|&e| walls.crosses(e, q, y, scratch)) {
                continue;
            }
            return Some(q);
        }
    }
    None
}

/// The line repaired in place (see the module docs); `headings` makes the nodes' headings and arc signs from the
/// geometry after each round (gt2-ovol `present::headings`).
pub fn repair(
    c: &Course,
    walls: &WallIndex,
    nodes: &mut Vec<AiNodeDef>,
    closed: bool,
    from_grid: bool,
    headings: &dyn Fn(&mut [AiNodeDef], bool),
) -> Repair {
    let before = check(c, walls, nodes, closed, from_grid);
    let mut rep = Repair {
        after: before.clone(),
        before,
        ..Default::default()
    };
    // the best line seen (a round can make a line worse: an added node bends an arc off the road): kept, and the
    // answer; the record's own line when no round beat it
    let mut best = (badness(&rep.after), nodes.clone(), rep.after.clone(), 0usize, 0usize);
    let need = CLEAR_M + REPAIR_MARGIN_M;
    let mut scratch = Vec::new();
    let mut moved_ever = vec![false; nodes.len()];
    for round in 0..ROUNDS {
        let cur = &rep.after;
        if cur.passes() || nodes.len() < 2 {
            break;
        }
        rep.rounds = round + 1;
        let n = nodes.len();
        // the nodes on a failing stretch: the node's own point or a failing point of a span it ends
        let mut node_bad = vec![false; n];
        let mut span_bad: Vec<Option<usize>> = vec![None; n];
        for (i, s) in cur.samples.iter().enumerate() {
            if !cur.bad[i] {
                continue;
            }
            let is_node = i == 0 || cur.samples[i - 1].node != s.node;
            if is_node {
                node_bad[s.node] = true;
            } else if span_bad[s.node].is_none() {
                // the span's first failing point gets the added node
                span_bad[s.node] = Some(i);
            }
        }
        let pos = |nodes: &[AiNodeDef], k: usize| [nodes[k].x as f64 / NODE, nodes[k].z as f64 / NODE];
        let mut changed = false;
        // the spot a moved node takes: the full margin, else just past the bar
        let shift2 = |p: [f64; 2], at: (u16, f64), t: [f64; 2], ends: [Option<[f64; 2]>; 2], sc: &mut Vec<u32>| {
            shift(c, walls, p, at, t, need, ends, sc).or_else(|| shift(c, walls, p, at, t, CLEAR_M + 0.05, ends, sc))
        };
        // each node's hint and height: its own point's in the walk
        let mut node_at: Vec<(u16, f64)> = vec![(0, 0.0); n];
        for (i, s) in cur.samples.iter().enumerate() {
            if i == 0 || cur.samples[i - 1].node != s.node {
                node_at[s.node] = cur.at[i];
            }
        }
        // (1) bad nodes moved sideways
        for k in 0..n {
            if !node_bad[k] {
                continue;
            }
            let t = along(nodes, k, closed);
            let prev = if k > 0 {
                Some(pos(nodes, k - 1))
            } else if closed {
                Some(pos(nodes, n - 1))
            } else {
                None
            };
            let next = if k + 1 < n {
                Some(pos(nodes, k + 1))
            } else if closed {
                Some(pos(nodes, 0))
            } else {
                None
            };
            if let Some(q) = shift2(pos(nodes, k), node_at[k], t, [prev, next], &mut scratch)
                .or_else(|| shift2(pos(nodes, k), node_at[k], t, [None, None], &mut scratch))
            {
                nodes[k].x = (q[0] * NODE).round() as i32;
                nodes[k].z = (q[1] * NODE).round() as i32;
                if !moved_ever[k] {
                    moved_ever[k] = true;
                    rep.moved += 1;
                }
                changed = true;
            }
        }
        // (2) a failing span whose nodes are good: a straight node at its first failing point, moved the same way
        let mut inserts: Vec<(usize, (u16, f64), AiNodeDef)> = Vec::new();
        for k in 0..n {
            let Some(i) = span_bad[k] else { continue };
            let next_k = (k + 1) % n;
            if node_bad[k] || node_bad[next_k] || nodes.len() + inserts.len() >= MAX_NODES {
                continue;
            }
            let p = cur.samples[i].p;
            let t = along(nodes, k, closed);
            // (the spans to the ends need not be straight: an arc node keeps its arc to the added node, so a chord
            // through the corner's wall is no reason to refuse; the next round's check has the last word)
            if let Some(q) = shift2(
                p,
                cur.at[i],
                t,
                [Some(pos(nodes, k)), Some(pos(nodes, next_k))],
                &mut scratch,
            )
            .or_else(|| shift2(p, cur.at[i], t, [None, None], &mut scratch))
            {
                // on an arc the added node continues it (same kind and radius: both halves stay arcs of the corner)
                let (kind, radius) = (nodes[k].kind, nodes[k].radius);
                let heading = nodes[k].heading_at(p.map(|m| m * NODE));
                inserts.push((
                    k + 1,
                    cur.at[i],
                    AiNodeDef {
                        kind,
                        x: (q[0] * NODE).round() as i32,
                        z: (q[1] * NODE).round() as i32,
                        radius,
                        heading,
                    },
                ));
            }
        }
        for (at, h, nd) in inserts.into_iter().rev() {
            nodes.insert(at, nd);
            node_at.insert(at, h);
            moved_ever.insert(at, true);
            rep.added += 1;
            changed = true;
        }
        if !changed {
            break;
        }
        // (3) the moved nodes halfway toward their neighbors' middle where that keeps the clearance
        let n = nodes.len();
        for k in 0..n {
            if !moved_ever[k] || (!closed && (k == 0 || k + 1 == n)) {
                continue;
            }
            let (a, b) = (pos(nodes, (k + n - 1) % n), pos(nodes, (k + 1) % n));
            let p = pos(nodes, k);
            let q = [(p[0] + (a[0] + b[0]) / 2.0) / 2.0, (p[1] + (a[1] + b[1]) / 2.0) / 2.0];
            let (mut hint, h0) = node_at[k];
            let ok = road_at(c, &mut hint, q, h0).is_some_and(|y| {
                walls.clearance(q, y, need, &mut scratch) >= need
                    && !walls.crosses(a, q, y, &mut scratch)
                    && !walls.crosses(q, b, y, &mut scratch)
            });
            if ok {
                nodes[k].x = (q[0] * NODE).round() as i32;
                nodes[k].z = (q[1] * NODE).round() as i32;
            }
        }
        headings(nodes, closed);
        rep.after = check(c, walls, nodes, closed, from_grid);
        let b = badness(&rep.after);
        if b < best.0 {
            best = (b, nodes.clone(), rep.after.clone(), rep.moved, rep.added);
        }
    }
    let (_, bn, ba, bm, bd) = best;
    *nodes = bn;
    rep.after = ba;
    rep.moved = bm;
    rep.added = bd;
    rep
}

/// How bad a line is (lower is better): off-road points and crossings weigh most.
fn badness(r: &LineCheck) -> usize {
    r.off_road * 4 + r.crossings * 8 + r.near_wall
}

/// One line's result in [`fix_course_lines`].
#[derive(Clone, Debug, PartialEq)]
pub struct LineResult {
    pub kind: usize,
    pub repair: Repair,
    /// A passing line that still fails is left out (the AI keeps to the lines that pass).
    pub dropped: bool,
}

/// Every racing line of a course (kinds 6, 0, 1, 2: the main line and the passing lines; not the side selector 5,
/// whose node types are what GT2 reads, nor the pit lines 3 and 4) checked and repaired; a passing line that still
/// fails is left out. The answer's [`CourseLines::ai`]: the main line (6, else 0) passes, so AI opponents may race
/// here.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CourseLines {
    pub lines: Vec<LineResult>,
    pub ai: bool,
}

impl CourseLines {
    /// The log lines: one per line checked.
    pub fn report(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .lines
            .iter()
            .map(|l| {
                let r = &l.repair;
                let verdict = if r.after.passes() {
                    "passes"
                } else if l.dropped {
                    "fails: left out"
                } else {
                    "fails"
                };
                if r.before.passes() {
                    format!("AI line {}: {}; passes", l.kind, r.before.summary())
                } else {
                    format!(
                        "AI line {}: {}; repaired ({} nodes moved, {} added, {} rounds): {}; {verdict}",
                        l.kind,
                        r.before.summary(),
                        r.moved,
                        r.added,
                        r.rounds,
                        r.after.summary()
                    )
                }
            })
            .collect();
        v.push(if self.ai {
            "AI lines: the main line passes: AI opponents race here".into()
        } else {
            "AI lines: the main line fails: one car only (no AI opponents)".into()
        });
        v
    }
}

/// [`repair`] on every racing line of `c` (see [`CourseLines`]); `headings` as for [`repair`].
pub fn fix_course_lines(
    c: &mut Course,
    closed: bool,
    from_grid: bool,
    headings: &dyn Fn(&mut [AiNodeDef], bool),
) -> CourseLines {
    let walls = WallIndex::new(c);
    let mut out = CourseLines::default();
    let main = if c.ai_lines[6].is_some() { 6 } else { 0 };
    for kind in [6usize, 0, 1, 2] {
        let Some(mut nodes) = c.ai_lines[kind].clone() else {
            continue;
        };
        let rep = repair(c, &walls, &mut nodes, closed, from_grid, headings);
        let ok = rep.after.passes();
        let dropped = !ok && kind != main;
        c.ai_lines[kind] = if dropped { None } else { Some(nodes) };
        if kind == main {
            out.ai = ok;
        }
        out.lines.push(LineResult {
            kind,
            repair: rep,
            dropped,
        });
    }
    out
}

#[cfg(test)]
mod tests;
