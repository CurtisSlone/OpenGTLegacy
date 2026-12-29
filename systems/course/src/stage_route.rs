//! AI-STAGES: a route and a racing line for a course whose record gives none the AI can drive, made
//! by the presentation from the record's road and walls (the record is unchanged).
//!
//! **Why.** GT4's photo stages (the `ss-` courses: Times Square, Fremont Street, Snow and the rest) are not race
//! courses in GT4. Their records carry a route of placeholder shape (Fremont: a regular ten-sided ring of 649 m beside
//! the road; Snow: 69 sections over 4,895 m of which one plane point lies on the road) and no racing line, or a
//! stub (Snow: 4 nodes, 94 m). The drivable place is a small area closed by walls (Fremont: 21 x 132 m on the street).
//! GT2's course distance follows the route, so the AI cars, steered along a line made from that route, leave the
//! road or press against the walls and never count a lap.
//!
//! **What.** [`derive`] finds the walled road area (a raster of the road from above at [`CELL_M`], the walls drawn
//! into it, the 4-connected road region they close that holds the record's grid, else the largest; when the walls
//! close none, the road's own edges bound it, [`StageRouteMode::Wide`] takes that first), measures every cell's
//! clearance to the area's edge, and when the area is wide enough ([`LOOP_MIN_ROOM_M`] of room inside the loop)
//! makes a **loop**: the edge of the cells at least `d` from the area's edge (`d` = 0.35 x the largest clearance,
//! within [`DEPTH_MIN_M`]..[`DEPTH_MAX_M`]; that set opened by [`TURN_M`], so a thin spur of it is not followed out and
//! back), smoothed and resampled every [`NODE_M`]. A narrower area (a strip, Snow's
//! 95 x 8 m) gets nothing: a point-to-point course in GT2 needs a return path behind its finish,
//! not built here; a first try with the grid behind the start line counted every car finished at
//! 0.03 s.
//!
//! The course is then the record with its route sections (one per node, the plane across the line), length, start
//! line (the loop's point nearest the record's grid, in the record's grid direction), grid (pairs behind the start,
//! [`GRID_ROW_M`] a row) and racing line (kind 6; arcs by the circle through each
//! node and its neighbors; the record's other lines left out) replaced. [`present`](crate::present) and the catalog
//! use it in place of the record; [`StageRouteMode::Off`] keeps the record's route (the build before).
//!
//! Legacy gt2-ovol `stage_route.rs`, as written; `PSX_STAGE_ROUTE` is [`StageRouteMode`], an option.
//!
//! **When** ([`needs_route`]): only a record whose racing line is missing or covers under half its route (its node
//! path against the route length), and whose route does not follow its road (under half its plane points over a road
//! triangle, or a route chord crossing a wall). A record whose route follows its road and lacks a full line gets its
//! line from the route's sections as before (COURSE-HONE2's proposal; [`LineSource::Route`]).

use ovol::models::records::course::{AiLine, AiNode, Physics, RouteSection, TimingLine};

/// Raster cell (m).
pub const CELL_M: f64 = 0.5;
/// The loop's depth inside the walled area (m): a car's half width, the line check's 1.0 m and a margin.
pub const DEPTH_MIN_M: f64 = 2.5;
pub const DEPTH_MAX_M: f64 = 6.0;
/// A loop needs this much room between its depth and the area's largest clearance (m: about the radius of its turns).
pub const LOOP_MIN_ROOM_M: f64 = 4.0;
/// The loop's area is opened by this radius (m): its edge turns no tighter.
pub const TURN_M: f64 = 2.0;
/// The start line's window: nodes behind it (the grid) and ahead of it kept straight.
pub const GRID_BACK_NODES: usize = 4;
pub const GRID_AHEAD_NODES: usize = 3;
/// Node spacing of the made line and route (m).
pub const NODE_M: f64 = 6.0;
/// The shortest made course (m).
pub const MIN_LENGTH_M: f64 = 60.0;
/// A made loop shorter than this is offered for one car only (m: Forum's 67 m loop, five AI cars jammed in it and none
/// counted a lap; the solo player's laps count on it).
pub const MIN_AI_LOOP_M: f64 = 100.0;
/// The smallest walled area taken (m2).
pub const MIN_AREA_M2: f64 = 200.0;
/// Grid rows (m) and the slots made distinct (GT2 races six cars; the rest of its 16 repeat them).
pub const GRID_ROW_M: f64 = 7.0;
pub const GRID_CARS: usize = 6;
/// A record route with at least this share of its plane points inside the area is kept (see [`derive`]).
pub const ROUTE_KEPT_INSIDE: f64 = 0.8;
/// An arc node wider than this is a straight (m).
pub const STRAIGHT_FROM_M: f64 = 400.0;

/// Where a presented course's racing line comes from (the catalog marks it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineSource {
    /// The record's own.
    Record,
    /// Made from the record's route sections (the record has none, or its own covers under half the route).
    Route,
    /// AI-STAGES: route and line made from the road area the walls (else the road's edges) close, a loop.
    StageLoop,
}

impl LineSource {
    pub fn derived(self) -> bool {
        self != LineSource::Record
    }
    pub fn note(self) -> &'static str {
        match self {
            LineSource::Record => "",
            LineSource::Route => "; AI line derived from the route sections",
            LineSource::StageLoop => "; route and AI line derived from the road inside its walls (a loop)",
        }
    }
}

/// Legacy's `PSX_STAGE_ROUTE` as an option: `Off` = the record's route and line as before AI-STAGES (no made stage
/// route, a short stored line kept); `Wide` = the made route takes the whole road the grid stands on (its edges and
/// the walls inside it bound it) before a walled area; `On` a walled area first, the whole road
/// only without one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StageRouteMode {
    Off,
    #[default]
    On,
    Wide,
}

/// The length of the record's racing line's node path (m, at scale 1; closed when the route closes) against the
/// route's: None when the record has no racing line.
pub fn line_cover(p: &Physics) -> Option<f64> {
    let l = p.ai_lines.iter().find(|l| l.kind == 6 && !l.nodes.is_empty())?;
    let path: f64 = l
        .nodes
        .windows(2)
        .map(|w| {
            libm::hypot((w[1].position_m[0] - w[0].position_m[0]) as f64, (w[1].position_m[1] - w[0].position_m[1]) as f64)
        })
        .sum();
    Some(if p.length_m > 0.0 { path / p.length_m } else { 1.0 })
}

/// The record's racing line is missing or covers under half its route.
pub fn line_short(p: &Physics) -> bool {
    line_cover(p).is_none_or(|c| c < 0.5)
}

fn on_tri(q: [f64; 2], t: &[[f64; 2]; 3]) -> bool {
    let s = |a: [f64; 2], b: [f64; 2]| (b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0]);
    let (d0, d1, d2) = (s(t[0], t[1]), s(t[1], t[2]), s(t[2], t[0]));
    !((d0 < 0.0 || d1 < 0.0 || d2 < 0.0) && (d0 > 0.0 || d1 > 0.0 || d2 > 0.0))
}

fn crosses(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> bool {
    let o = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
    let (o1, o2, o3, o4) = (o(a, b, c), o(a, b, d), o(c, d, a), o(c, d, b));
    o1 * o2 < 0.0 && o3 * o4 < 0.0
}

/// Whether the record's route follows its road: at least half its plane points over a road triangle (from above) and
/// no chord between two route planes crossing a wall. (Meters at scale 1.)
pub fn route_follows_road(p: &Physics) -> bool {
    if p.sections.len() < 2 {
        return false;
    }
    let m = |r: [i32; 3]| [r[0] as f64 * p.unit_m, r[2] as f64 * p.unit_m];
    let tris: Vec<[[f64; 2]; 3]> = p
        .road_tris
        .iter()
        .map(|t| t.map(|k| m(p.road_points[k as usize])))
        .collect();
    let on = p.sections.iter().filter(|s| {
        let q = [s.plane_point[0] as f64, s.plane_point[2] as f64];
        tris.iter().any(|t| on_tri(q, t))
    });
    if on.count() * 2 < p.sections.len() {
        return false;
    }
    let walls: Vec<[[f64; 2]; 2]> = p.walls.iter().map(|w| [m(w.a), m(w.b)]).collect();
    let n = p.sections.len();
    (0..n).all(|i| {
        let (a, b) = (&p.sections[i], &p.sections[(i + 1) % n]);
        let (pa, pb) = (
            [a.plane_point[0] as f64, a.plane_point[2] as f64],
            [b.plane_point[0] as f64, b.plane_point[2] as f64],
        );
        !walls.iter().any(|w| crosses(pa, pb, w[0], w[1]))
    })
}

/// The record needs a made route (see the module notes).
pub fn needs_route(p: &Physics) -> bool {
    line_short(p) && !route_follows_road(p)
}

/// What the raster found (for the catalog note and the census).
#[derive(Clone, Debug, PartialEq)]
pub struct StageNote {
    pub source: LineSource,
    pub length_m: f64,
    pub area_m2: f64,
    pub depth_m: f64,
    pub largest_clear_m: f64,
    /// The share of the record's route plane points inside the area (0..1).
    pub route_inside: f64,
}

struct Grid {
    x0: f64,
    z0: f64,
    c: f64,
    w: usize,
    h: usize,
}

impl Grid {
    fn at(&self, i: usize) -> [f64; 2] {
        [
            self.x0 + ((i % self.w) as f64 + 0.5) * self.c,
            self.z0 + ((i / self.w) as f64 + 0.5) * self.c,
        ]
    }
    fn cell(&self, q: [f64; 2]) -> Option<usize> {
        let (fx, fz) = ((q[0] - self.x0) / self.c, (q[1] - self.z0) / self.c);
        (fx >= 0.0 && fz >= 0.0 && (fx as usize) < self.w && (fz as usize) < self.h)
            .then(|| fz as usize * self.w + fx as usize)
    }
}

/// The record with its route, grid and racing line made from its walled road area (meters at `scale`, the record's
/// frame), or None when no area or no course of [`MIN_LENGTH_M`] is found, or when the record's route keeps to the
/// area ([`ROUTE_KEPT_INSIDE`] of its plane points inside it: the route is the course, its line problem is another).
pub fn derive(p: &Physics, scale: f64, mode: StageRouteMode) -> Option<(Physics, StageNote)> {
    derive_with(p, scale, mode == StageRouteMode::Wide)
}

/// [`derive`] with the whole road first (`wide_first`) or a walled area first.
pub fn derive_with(p: &Physics, scale: f64, wide_first: bool) -> Option<(Physics, StageNote)> {
    derive_in(p, scale, wide_first).or_else(|| derive_in(p, scale, !wide_first))
}

/// [`derive`] over the walls' box (`wide` false: a road area the walls close), or over the road's and the walls'
/// (`wide`: the road's own edges close the area too: a stage whose walls leave a side open, Tsukiji, Sagano).
fn derive_in(p: &Physics, scale: f64, wide: bool) -> Option<(Physics, StageNote)> {
    if p.walls.is_empty() || p.road_tris.is_empty() || scale <= 0.0 {
        return None;
    }
    let m3 = |r: [i32; 3]| {
        [
            r[0] as f64 * p.unit_m * scale,
            r[1] as f64 * p.unit_m * scale,
            r[2] as f64 * p.unit_m * scale,
        ]
    };
    // the raster over the walls' box and a margin
    let walls: Vec<[[f64; 3]; 2]> = p.walls.iter().map(|w| [m3(w.a), m3(w.b)]).collect();
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for w in &walls {
        for q in w {
            lo = [lo[0].min(q[0]), lo[1].min(q[2])];
            hi = [hi[0].max(q[0]), hi[1].max(q[2])];
        }
    }
    if wide {
        for q in &p.road_points {
            let v = m3(*q);
            lo = [lo[0].min(v[0]), lo[1].min(v[2])];
            hi = [hi[0].max(v[0]), hi[1].max(v[2])];
        }
    }
    let margin = 4.0;
    let mut c = CELL_M;
    while ((hi[0] - lo[0] + 2.0 * margin) / c) * ((hi[1] - lo[1] + 2.0 * margin) / c) > 16.0e6 {
        c *= 2.0;
    }
    let g = Grid {
        x0: lo[0] - margin,
        z0: lo[1] - margin,
        c,
        w: ((hi[0] - lo[0] + 2.0 * margin) / c).ceil() as usize + 1,
        h: ((hi[1] - lo[1] + 2.0 * margin) / c).ceil() as usize + 1,
    };
    let n = g.w * g.h;
    // the road's height per cell (NaN = no road)
    let mut height = vec![f32::NAN; n];
    for t in &p.road_tris {
        let q = t.map(|k| m3(p.road_points[k as usize]));
        let t2 = q.map(|v| [v[0], v[2]]);
        let (bx0, bx1) = (
            q.iter().map(|v| v[0]).fold(f64::MAX, f64::min),
            q.iter().map(|v| v[0]).fold(f64::MIN, f64::max),
        );
        let (bz0, bz1) = (
            q.iter().map(|v| v[2]).fold(f64::MAX, f64::min),
            q.iter().map(|v| v[2]).fold(f64::MIN, f64::max),
        );
        let i0 = (((bx0 - g.x0) / c).floor().max(0.0)) as usize;
        let i1 = (((bx1 - g.x0) / c).ceil().max(0.0) as usize).min(g.w);
        let j0 = (((bz0 - g.z0) / c).floor().max(0.0)) as usize;
        let j1 = (((bz1 - g.z0) / c).ceil().max(0.0) as usize).min(g.h);
        let den = (q[1][2] - q[2][2]) * (q[0][0] - q[2][0]) + (q[2][0] - q[1][0]) * (q[0][2] - q[2][2]);
        for j in j0..j1 {
            for i in i0..i1 {
                let k = j * g.w + i;
                let pt = g.at(k);
                if !on_tri(pt, &t2) {
                    continue;
                }
                let y = if den.abs() < 1e-12 {
                    q[0][1]
                } else {
                    let a = ((q[1][2] - q[2][2]) * (pt[0] - q[2][0]) + (q[2][0] - q[1][0]) * (pt[1] - q[2][2])) / den;
                    let b = ((q[2][2] - q[0][2]) * (pt[0] - q[2][0]) + (q[0][0] - q[2][0]) * (pt[1] - q[2][2])) / den;
                    a * q[0][1] + b * q[1][1] + (1.0 - a - b) * q[2][1]
                };
                if height[k].is_nan() || (y as f32) > height[k] {
                    height[k] = y as f32;
                }
            }
        }
    }
    // the walls, three cells thick (closes small gaps where two walls meet)
    let mut free: Vec<bool> = height.iter().map(|h| !h.is_nan()).collect();
    for w in &walls {
        let (a, b) = ([w[0][0], w[0][2]], [w[1][0], w[1][2]]);
        let len = libm::hypot(b[0] - a[0], b[1] - a[1]);
        let steps = ((len / (c * 0.5)).ceil() as usize).max(1);
        for s in 0..=steps {
            let t = s as f64 / steps as f64;
            let q = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            let Some(k) = g.cell(q) else { continue };
            let (i, j) = ((k % g.w) as i64, (k / g.w) as i64);
            for dj in -1..=1i64 {
                for di in -1..=1i64 {
                    let (ii, jj) = (i + di, j + dj);
                    if ii >= 0 && jj >= 0 && (ii as usize) < g.w && (jj as usize) < g.h {
                        free[jj as usize * g.w + ii as usize] = false;
                    }
                }
            }
        }
    }
    // the free regions closed by walls (not reaching the raster's edge)
    let mut comp = vec![u32::MAX; n];
    let mut regions: Vec<(usize, bool)> = Vec::new();
    for s in 0..n {
        if !free[s] || comp[s] != u32::MAX {
            continue;
        }
        let id = regions.len() as u32;
        let (mut count, mut edge) = (0usize, false);
        let mut stack = vec![s];
        comp[s] = id;
        while let Some(k) = stack.pop() {
            count += 1;
            let (i, j) = (k % g.w, k / g.w);
            if i == 0 || j == 0 || i + 1 == g.w || j + 1 == g.h {
                edge = true;
            }
            for nb in [
                (i > 0).then(|| k - 1),
                (i + 1 < g.w).then(|| k + 1),
                (j > 0).then(|| k - g.w),
                (j + 1 < g.h).then(|| k + g.w),
            ]
            .into_iter()
            .flatten()
            {
                if free[nb] && comp[nb] == u32::MAX {
                    comp[nb] = id;
                    stack.push(nb);
                }
            }
        }
        regions.push((count, edge));
    }
    let cell_area = c * c;
    let grid0 = p
        .grid
        .first()
        .map(|q| [q[0] as f64 * p.grid_unit_m * scale, q[2] as f64 * p.grid_unit_m * scale]);
    // (`wide`: every region is inside the raster, the road's edges close it)
    let closed_by = |r: usize| (wide || !regions[r].1) && regions[r].0 as f64 * cell_area >= MIN_AREA_M2;
    let at_grid = grid0
        .and_then(|q| g.cell(q))
        .map(|k| comp[k])
        .filter(|&r| r != u32::MAX && closed_by(r as usize));
    let largest_region = (0..regions.len())
        .filter(|&r| closed_by(r))
        .max_by_key(|&r| regions[r].0)
        .map(|r| r as u32);
    // the region the grid stands in, else (or when it holds no loop) the largest
    let mut made = None;
    for pick in [at_grid, largest_region].into_iter().flatten() {
        if made
            .as_ref()
            .is_some_and(|m: &(u32, f64, f64, f64, Vec<[f64; 2]>)| m.0 == pick)
        {
            continue;
        }
        let inside: Vec<bool> = comp.iter().map(|&r| r == pick).collect();
        let route_inside = p
            .sections
            .iter()
            .filter(|s| {
                g.cell([s.plane_point[0] as f64 * scale, s.plane_point[2] as f64 * scale])
                    .is_some_and(|k| inside[k])
            })
            .count() as f64
            / p.sections.len().max(1) as f64;
        // a route that keeps to the area is the record's own course (GT4's gymkhana spirals: 87 % inside; the photo
        // stages' placeholder routes 0 to 67 %): kept
        if route_inside >= ROUTE_KEPT_INSIDE {
            return None;
        }
        // the clearance of every inside cell to the region's edge (chamfer 1 / sqrt 2, cells)
        let clear = chamfer(&inside, g.w, g.h);
        let largest = clear.iter().cloned().fold(0f64, f64::max) * c;
        let depth = (0.35 * largest).clamp(DEPTH_MIN_M, DEPTH_MAX_M);
        // a loop needs room for its turns (a narrower area, a strip, gets none: GT2's point-to-point courses need a
        // return path behind the finish, not built here)
        if largest - depth < LOOP_MIN_ROOM_M {
            continue;
        }
        // the cells at the depth, opened by the turn radius (spurs and necks narrower than two radii left out: the
        // loop's edge then turns no tighter than [`TURN_M`])
        let core: Vec<bool> = clear.iter().map(|&v| v * c >= depth).collect();
        let inner: Vec<bool> = chamfer(&core, g.w, g.h).iter().map(|&v| v * c >= TURN_M).collect();
        let to_inner = chamfer_with(&inner.iter().map(|&v| !v).collect::<Vec<bool>>(), g.w, g.h, false);
        let core: Vec<bool> = (0..n)
            .map(|k| core[k] && (inner[k] || to_inner[k] * c <= TURN_M))
            .collect();
        let Some(ring) = outer_contour(&core, g.w, g.h) else {
            continue;
        };
        let ring: Vec<[f64; 2]> = ring.iter().map(|&k| g.at(k)).collect();
        made = Some((
            pick,
            depth,
            largest,
            route_inside,
            resample(&smooth(&ring, true, 3.0 / c), true, NODE_M),
        ));
        break;
    }
    let (pick, d, largest, route_inside, mut pts) = made?;
    if pts.len() < 4 {
        return None;
    }
    let len = path_len(&pts, true);
    if len < MIN_LENGTH_M {
        return None;
    }
    let road_y = |q: [f64; 2]| -> f64 {
        // the nearest road cell's height within a few cells
        let Some(k) = g.cell(q) else { return 0.0 };
        let (i, j) = ((k % g.w) as i64, (k / g.w) as i64);
        for r in 0..6i64 {
            for dj in -r..=r {
                for di in -r..=r {
                    let (ii, jj) = (i + di, j + dj);
                    if ii >= 0 && jj >= 0 && (ii as usize) < g.w && (jj as usize) < g.h {
                        let h = height[jj as usize * g.w + ii as usize];
                        if !h.is_nan() {
                            return h as f64;
                        }
                    }
                }
            }
        }
        0.0
    };
    // the direction: the record's grid heading's (taken at the loop's point nearest the record's grid)
    if let Some(q) = grid0 {
        let start = (0..pts.len())
            .min_by(|&a, &b| dist(pts[a], q).total_cmp(&dist(pts[b], q)))
            .unwrap_or(0);
        pts.rotate_left(start);
        // GT2's grid heading word: the car faces (sin h, -cos h) in the course frame (x, z)
        let h = p.grid_heading_raw as f64 / 4096.0 * std::f64::consts::TAU;
        let face = [libm::sin(h), -libm::cos(h)];
        let t = [pts[1][0] - pts[0][0], pts[1][1] - pts[0][1]];
        if t[0] * face[0] + t[1] * face[1] < 0.0 {
            pts[1..].reverse();
        }
    }
    // the start line where the grid behind it and the run to the first turn are straightest: the least turning over
    // [`GRID_BACK_NODES`] nodes back and [`GRID_AHEAD_NODES`] ahead (the record's grid spot is arbitrary on a made
    // loop: San Marco's put the grid on an 18 m side between two right angles, where the cars jammed)
    let n = pts.len();
    let turn_at = |k: usize| {
        let (a, b, c) = (pts[(k + n - 1) % n], pts[k], pts[(k + 1) % n]);
        let (h0, h1) = (libm::atan2(b[1] - a[1], b[0] - a[0]), libm::atan2(c[1] - b[1], c[0] - b[0]));
        ((h1 - h0 + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI).abs()
    };
    let turns: Vec<f64> = (0..n).map(turn_at).collect();
    let window = |s: usize| {
        (0..GRID_BACK_NODES + GRID_AHEAD_NODES + 1)
            .map(|j| turns[(s + n * 2 + j - GRID_BACK_NODES) % n])
            .sum::<f64>()
    };
    let best = (0..n).min_by(|&a, &b| window(a).total_cmp(&window(b))).unwrap_or(0);
    pts.rotate_left(best);
    let cum: Vec<f64> = std::iter::once(0.0)
        .chain(pts.windows(2).scan(0.0, |s, w| {
            *s += dist(w[0], w[1]);
            Some(*s)
        }))
        .collect();
    // the point and unit direction at path distance d (wrapping)
    let along = |d: f64| -> ([f64; 2], [f64; 2]) {
        let d = d.rem_euclid(len);
        let k = cum.partition_point(|&x| x <= d).saturating_sub(1).min(n - 1);
        let (a, b) = (pts[k], pts[(k + 1) % n]);
        let seg = dist(a, b).max(1e-9);
        let t = ((d - cum[k]) / seg).clamp(0.0, 1.0);
        (
            [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t],
            [(b[0] - a[0]) / seg, (b[1] - a[1]) / seg],
        )
    };
    // route sections: the start line half a node before node 0 (a node on the line itself is read at the lap's end
    // by GT2's line query, which then keeps it as the next node all lap: San Marco's first try), then one per node, the
    // plane across the line, distances from the start line
    let half = dist(pts[n - 1], pts[0]) / 2.0;
    let (s0, _) = along(-half);
    let sec_pts: Vec<[f64; 2]> = std::iter::once(s0).chain(pts.iter().copied()).collect();
    let sec_d: Vec<f64> = std::iter::once(0.0).chain(cum.iter().map(|d| d + half)).collect();
    let ns = sec_pts.len();
    let sections: Vec<RouteSection> = (0..ns)
        .map(|i| {
            let (a, b) = (sec_pts[i], sec_pts[(i + 1) % ns]);
            let l = dist(a, b).max(1e-9);
            let y = road_y(a);
            RouteSection {
                prev: ((i + ns - 1) % ns) as u16,
                next: ((i + 1) % ns) as u16,
                start_m: sec_d[i] / scale,
                dist_raw: 0,
                plane_point: [(a[0] / scale) as f32, (y / scale) as f32, (a[1] / scale) as f32],
                plane_normal: [((b[0] - a[0]) / l) as f32, 0.0, ((b[1] - a[1]) / l) as f32],
            }
        })
        .collect();
    // the grid: pairs side by side when the area allows, rows back from the start line along the loop; GT2's 16
    // slots (the race places cars on all of them) repeat the six made (present's `fill_grid` would move them back
    // in a straight line, out of a small area)
    let side = if d + largest >= 2.0 * 1.6 + 1.0 {
        1.6f64.min((largest - 1.5).max(0.0))
    } else {
        0.0
    };
    let u = p.grid_unit_m * scale;
    let grid: Vec<[i32; 3]> = (0..crate::present::GT2_GRID_SLOTS)
        .map(|k| k % GRID_CARS)
        .map(|k| {
            let back = (k / 2) as f64 * GRID_ROW_M
                + 3.0
                + if side == 0.0 {
                    (k % 2) as f64 * GRID_ROW_M * 0.5
                } else {
                    0.0
                };
            let (q, t) = along(-half - back);
            let s = if side == 0.0 {
                0.0
            } else if k % 2 == 0 {
                -side
            } else {
                side
            };
            let q = [q[0] - t[1] * s, q[1] + t[0] * s];
            [
                (q[0] / u).round() as i32,
                (road_y(q) / u).round() as i32,
                (q[1] / u).round() as i32,
            ]
        })
        .collect();
    let (_, t0) = along(-half);
    let grid_heading_raw = (libm::atan2(t0[0], -t0[1]) / std::f64::consts::TAU * 4096.0).round() as i32;
    // the racing line: the loop's points, arcs by the circle through each node and its neighbors
    let nodes: Vec<AiNode> = (0..n)
        .map(|k| {
            let r = circum(pts[(k + n - 1) % n], pts[k], pts[(k + 1) % n]);
            let arc = r < STRAIGHT_FROM_M;
            AiNode {
                arc,
                position_m: [(pts[k][0] / scale) as f32, (pts[k][1] / scale) as f32],
                radius_m: if arc { (r / scale) as f32 } else { 0.0 },
                raw: Vec::new(),
            }
        })
        .collect();
    let mut q = p.clone();
    q.sections = sections;
    q.length_m = len / scale;
    q.timing = vec![TimingLine {
        kind: 0,
        dist_m: 0.0,
        raw: 0,
    }];
    q.grid = grid;
    q.grid_heading_raw = grid_heading_raw;
    q.ai_lines = vec![AiLine { kind: 6, nodes }];
    let note = StageNote {
        source: LineSource::StageLoop,
        length_m: len,
        area_m2: regions[pick as usize].0 as f64 * cell_area,
        depth_m: d,
        largest_clear_m: largest,
        route_inside,
    };
    Some((q, note))
}

/// The record a course is presented from: the record itself, or with its route and line made (`derive`) when it
/// needs one and `mode` is not `Off`; and where its racing line comes from.
pub fn effective(
    p: &Physics,
    scale: f64,
    mode: StageRouteMode,
) -> (std::borrow::Cow<'_, Physics>, LineSource, Option<StageNote>) {
    if mode == StageRouteMode::Off {
        let src = if p.ai_lines.iter().any(|l| l.kind == 6 && !l.nodes.is_empty()) {
            LineSource::Record
        } else {
            LineSource::Route
        };
        return (std::borrow::Cow::Borrowed(p), src, None);
    }
    if !line_short(p) {
        return (std::borrow::Cow::Borrowed(p), LineSource::Record, None);
    }
    if !route_follows_road(p)
        && let Some((q, note)) = derive(p, scale, mode)
    {
        return (std::borrow::Cow::Owned(q), note.source, Some(note));
    }
    // the route's own sections make the line: a stored line covering under half the route is left out
    if p.ai_lines.iter().any(|l| l.kind == 6 && !l.nodes.is_empty()) {
        let mut q = p.clone();
        q.ai_lines.retain(|l| l.kind != 6);
        return (std::borrow::Cow::Owned(q), LineSource::Route, None);
    }
    (std::borrow::Cow::Borrowed(p), LineSource::Route, None)
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    libm::hypot(b[0] - a[0], b[1] - a[1])
}

fn path_len(p: &[[f64; 2]], closed: bool) -> f64 {
    let s: f64 = p.windows(2).map(|w| dist(w[0], w[1])).sum();
    if closed && p.len() > 1 {
        s + dist(p[p.len() - 1], p[0])
    } else {
        s
    }
}

/// The radius of the circle through three points (infinite when they are in a line).
fn circum(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    let (ab, bc, ca) = (dist(a, b), dist(b, c), dist(c, a));
    let area2 = ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs();
    if area2 < 1e-9 {
        f64::INFINITY
    } else {
        ab * bc * ca / (2.0 * area2)
    }
}

/// Clearance in cells of every `inside` cell to the nearest outside cell (two-pass chamfer 1 / sqrt 2; the raster's
/// border counts as outside).
fn chamfer(inside: &[bool], w: usize, h: usize) -> Vec<f64> {
    chamfer_with(inside, w, h, true)
}

/// [`chamfer`]; `edge_out` false: the raster's border is not outside (a distance to the outside cells only).
fn chamfer_with(inside: &[bool], w: usize, h: usize, edge_out: bool) -> Vec<f64> {
    let big = 1e9;
    let mut d: Vec<f64> = inside.iter().map(|&v| if v { big } else { 0.0 }).collect();
    let r2 = std::f64::consts::SQRT_2;
    for j in 0..h {
        for i in 0..w {
            let k = j * w + i;
            if d[k] == 0.0 {
                continue;
            }
            if i == 0 || j == 0 || i + 1 == w || j + 1 == h {
                if edge_out {
                    d[k] = 1.0;
                }
                continue;
            }
            d[k] = d[k]
                .min(d[k - 1] + 1.0)
                .min(d[k - w] + 1.0)
                .min(d[k - w - 1] + r2)
                .min(d[k - w + 1] + r2);
        }
    }
    for j in (0..h).rev() {
        for i in (0..w).rev() {
            let k = j * w + i;
            if d[k] == 0.0 || i == 0 || j == 0 || i + 1 == w || j + 1 == h {
                continue;
            }
            d[k] = d[k]
                .min(d[k + 1] + 1.0)
                .min(d[k + w] + 1.0)
                .min(d[k + w + 1] + r2)
                .min(d[k + w - 1] + r2);
        }
    }
    d
}

/// The outer boundary of the largest 4-connected region of `mask` (Moore neighbor tracing, cells in order), None for
/// no region.
fn outer_contour(mask: &[bool], w: usize, h: usize) -> Option<Vec<usize>> {
    // the largest region
    let mut comp = vec![u32::MAX; mask.len()];
    let mut best: Option<(usize, u32, usize)> = None;
    let mut id = 0u32;
    for s in 0..mask.len() {
        if !mask[s] || comp[s] != u32::MAX {
            continue;
        }
        let mut stack = vec![s];
        comp[s] = id;
        let mut count = 0;
        while let Some(k) = stack.pop() {
            count += 1;
            let (i, j) = (k % w, k / w);
            for nb in [
                (i > 0).then(|| k - 1),
                (i + 1 < w).then(|| k + 1),
                (j > 0).then(|| k - w),
                (j + 1 < h).then(|| k + w),
            ]
            .into_iter()
            .flatten()
            {
                if mask[nb] && comp[nb] == u32::MAX {
                    comp[nb] = id;
                    stack.push(nb);
                }
            }
        }
        if best.is_none_or(|b| count > b.0) {
            best = Some((count, id, s));
        }
        id += 1;
    }
    let (_, rid, first) = best?;
    let inr = |i: i64, j: i64| {
        i >= 0 && j >= 0 && (i as usize) < w && (j as usize) < h && comp[j as usize * w + i as usize] == rid
    };
    // `first` is the region's first cell in raster order: its left neighbor is outside. Moore tracing, clockwise in
    // the raster (8 neighbors from the west).
    let dirs: [(i64, i64); 8] = [(-1, 0), (-1, -1), (0, -1), (1, -1), (1, 0), (1, 1), (0, 1), (-1, 1)];
    let start = ((first % w) as i64, (first / w) as i64);
    let mut out = vec![first];
    let mut cur = start;
    let mut back = 0usize; // the direction the walk came from (index into dirs): start looking from the west
    for _ in 0..mask.len() * 4 {
        let mut found = None;
        for s in 0..8 {
            let dk = (back + 1 + s) % 8;
            let (ni, nj) = (cur.0 + dirs[dk].0, cur.1 + dirs[dk].1);
            if inr(ni, nj) {
                found = Some((dk, (ni, nj)));
                break;
            }
        }
        let Some((dk, nxt)) = found else { break };
        // the next search starts from the neighbor before the one found, seen from the new cell
        back = (dk + 4 + 1) % 8;
        cur = nxt;
        if cur == start {
            break;
        }
        out.push(cur.1 as usize * w + cur.0 as usize);
    }
    (out.len() >= 8).then_some(out)
}

/// Moving average over `win` points either side, `iters` times (closed wraps).
fn smooth(p: &[[f64; 2]], closed: bool, win: f64) -> Vec<[f64; 2]> {
    let n = p.len();
    let k = (win.round() as usize).max(1);
    let mut cur = p.to_vec();
    for _ in 0..3 {
        let prev = cur.clone();
        for i in 0..n {
            let (mut sx, mut sz, mut c) = (0.0, 0.0, 0.0);
            for o in -(k as i64)..=(k as i64) {
                let j = i as i64 + o;
                let j = if closed {
                    j.rem_euclid(n as i64) as usize
                } else if j < 0 || j >= n as i64 {
                    continue;
                } else {
                    j as usize
                };
                sx += prev[j][0];
                sz += prev[j][1];
                c += 1.0;
            }
            cur[i] = [sx / c, sz / c];
        }
    }
    cur
}

/// Points every `step` along the path (a closed path wraps; its last point is not its first).
fn resample(p: &[[f64; 2]], closed: bool, step: f64) -> Vec<[f64; 2]> {
    let len = path_len(p, closed);
    let m = ((len / step).round() as usize).max(2);
    let step = len / if closed { m as f64 } else { (m - 1) as f64 };
    let n = p.len();
    let segs = if closed { n } else { n - 1 };
    let mut out = vec![p[0]];
    let (mut k, mut acc) = (0usize, 0.0);
    let mut want = step;
    while out.len() < m && k < segs {
        let (a, b) = (p[k], p[(k + 1) % n]);
        let l = dist(a, b);
        if acc + l >= want {
            let t = if l > 0.0 { (want - acc) / l } else { 0.0 };
            out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
            want += step;
        } else {
            acc += l;
            k += 1;
        }
    }
    if !closed && out.len() < m {
        out.push(p[n - 1]);
    }
    out
}

#[cfg(test)]
mod tests;
