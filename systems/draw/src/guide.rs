//! A course's physics as plain geometry in meters: the road, the route, the AI lines, the grid
//! and the sector lines, built from the `Physics` record for the course overlays ([`crate::CourseOverlay`]) and for
//! cameras that follow the course (a grid view, a camera run along the line). Title-neutral: what a title's numbers
//! mean comes from the record itself or from the course's [`Look`] (zone bits, AI line kinds).

use ovol::io::Ovol;
use ovol::models::container::kind::Kind;
use ovol::models::records::course::{AiLine, Physics, SectorKind, Surfaces, ZoneBit};
use ovol::models::records::race_lines::RaceLines;

use crate::DrawError;
use crate::convert::{read, title_of};
use crate::look::{LineRole, Look, Title, look_of};
use crate::roadcells::{Edge, Inside, RoadCells};

/// A place and a heading on the course (a grid slot, a start point).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    /// Meters, OVol's frame.
    pub position: [f32; 3],
    /// Radians: 0 along -z, a quarter turn along +x.
    pub heading_rad: f32,
    /// The height the record stores, meters (`position` is on the road under it, nearest this; the record's own
    /// when no road is near).
    pub record_y: f32,
}

impl Pose {
    /// The unit vector the pose faces (on the ground plane).
    pub fn forward(&self) -> [f32; 3] {
        [self.heading_rad.sin(), 0.0, -self.heading_rad.cos()]
    }
}

/// The distance between two points of an AI line, meters.
const LINE_STEP_M: f64 = 2.0;
/// Where the roads over a point are no farther apart than this, they are one, meters.
const ONE_ROAD_M: f32 = 0.5;

/// An AI line as points in meters.
#[derive(Clone, Debug, PartialEq)]
pub struct GuideLine {
    /// The title's kind number.
    pub kind: u8,
    /// What it is for, where known (the look's numbering, or the record's `pit_lines`).
    pub role: Option<LineRole>,
    /// The line node by node with a point each [`LINE_STEP_M`] between, arcs as curves: x and z from the record, y the
    /// height of the road the line runs on ([`CourseGuide::on_road`]).
    pub points: Vec<[f32; 3]>,
    /// The record's nodes.
    pub nodes: usize,
}

/// What a sector line is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GateKind {
    /// `Physics.timing`: 0 start / finish, 1 a split.
    Timing(u8),
    /// A line of `Physics.sector_sets[set]`.
    Sector { set: usize, kind: SectorKind },
}

/// A line across the route at a distance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gate {
    pub kind: GateKind,
    pub dist_m: f64,
    /// Where the route is at that distance (meters) and the way it runs there (unit, on the ground plane).
    pub position: [f32; 3],
    pub forward: [f32; 3],
}

/// A route section's start (its plane).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SectionMark {
    pub start_m: f64,
    pub point: [f32; 3],
    pub normal: [f32; 3],
}

/// The road surface in meters.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Road {
    pub points: Vec<[f32; 3]>,
    pub tris: Vec<[u32; 3]>,
    /// Per triangle (empty when the record has none): the title's surface code, its flags, its route section.
    pub surface: Vec<u8>,
    pub flags: Vec<u8>,
    pub section: Vec<u16>,
}

/// A course's physics as geometry: what overlays and course cameras use.
#[derive(Clone, Debug, Default)]
pub struct CourseGuide {
    /// The route's length, meters.
    pub length_m: f64,
    pub road: Road,
    /// Walls: (a, b) in meters, and the side they face (x, z).
    pub walls: Vec<([f32; 3], [f32; 3], [f32; 2])>,
    /// Route section starts, by start distance.
    pub sections: Vec<SectionMark>,
    /// The AI lines as the disc has them.
    pub lines: Vec<GuideLine>,
    /// The lines as the opponents drive them, where the installer made them ([`CourseGuide::add_raced`]). Empty: the
    /// disc's (GT2's own courses, and an install without them).
    pub raced: Vec<GuideLine>,
    /// Grid slots (pole first) or start points.
    pub grid: Vec<Pose>,
    /// The record's timing lines and every sector set's lines, placed on the route.
    pub gates: Vec<Gate>,
    /// What the surface codes mean (the record's; None: the title's own code knows and the record says nothing).
    pub surfaces: Option<Surfaces>,
    /// The zone bits of `road.flags`: the record's, else the look's.
    pub zones: Vec<ZoneBit>,
    /// Lines in `Physics.sector_sets` the route could not place (no route sections).
    pub unplaced: usize,
    /// `road.tris` by place, in the same order.
    heights: RoadCells,
}

/// Size of a height-lookup cell, meters.
const CELL_M: f32 = 8.0;
/// A road triangle over more cells than this along x or z is a bad record: it is left out of the lookup.
const MAX_SPAN: i32 = 64;
/// A point up to 1e-4 of a triangle's weight past its edge is on it.
const INSIDE: Inside = Inside { flat: 1e-9, edge: Edge::AtLeast(-1e-4) };

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// `v` on the ground plane, unit length (None: vertical or zero).
fn flat_unit(v: [f32; 3]) -> Option<[f32; 3]> {
    let l = (v[0] * v[0] + v[2] * v[2]).sqrt();
    (l > 1e-6).then(|| [v[0] / l, 0.0, v[2] / l])
}

impl CourseGuide {
    /// Course `id`'s guide: its `Physics` and `RaceLines` records through the typed read path, under the look of the
    /// volume holding it.
    pub fn from_course(o: &Ovol, id: &str) -> Result<CourseGuide, DrawError> {
        let p: Physics = read(o, id, Kind::Physics, 0)?;
        let look = look_of(title_of(o, id, Kind::Physics));
        let mut g = CourseGuide::from_physics(&p, look);
        match read(o, id, Kind::RaceLines, 0) {
            Ok(r) => g.add_raced(&p, &r, look),
            Err(DrawError::Missing(_)) => {}
            Err(e) => return Err(e),
        }
        Ok(g)
    }

    /// The finished racing lines `r` of the guide's course `p`.
    pub fn add_raced(&mut self, p: &Physics, r: &RaceLines, look: &dyn Look) {
        let line = |l: &AiLine| {
            let g = self.guide_line(p, l, look);
            // (the race numbers its lines as GT2 does, whatever the title)
            GuideLine { role: g.role.or_else(|| Title::Gt2.look().ai_line_role(l.kind)), ..g }
        };
        self.raced = r.in_record().iter().map(line).collect();
    }

    /// Line `l` of course `p` on its road.
    fn guide_line(&self, p: &Physics, l: &AiLine, look: &dyn Look) -> GuideLine {
        let role = match p.pit_lines {
            Some(pl) if l.kind == pl.path => Some(LineRole::PitLane),
            Some(pl) if l.kind == pl.stops => Some(LineRole::PitStop),
            _ => look.ai_line_role(l.kind),
        };
        let of = |closed| l.path(LINE_STEP_M, closed).into_iter().map(|p| p.map(|m| m as f32)).collect::<Vec<[f32; 2]>>();
        // on to its first node where there is road all the way (not a line for a part of the route, or the pit's marks)
        let (round, open) = (of(true), of(false));
        let joined = l.nodes.len() > 2 && round[open.len().min(round.len())..].iter().all(|p| !self.heights_at(p[0], p[1]).is_empty());
        let path = if joined { round } else { open };
        GuideLine { kind: l.kind, role, points: self.on_road(&path), nodes: l.nodes.len() }
    }

    /// A way over the ground (x, z) on the road it runs on: followed from a place with one road, onward and back, each point
    /// on the road nearest in height to the one before, so that a line under a bridge stays under it. Where there is no
    /// road it goes straight from where it leaves the road to where it comes back.
    pub fn on_road(&self, path: &[[f32; 2]]) -> Vec<[f32; 3]> {
        let roads: Vec<Vec<f32>> = path.iter().map(|p| self.heights_at(p[0], p[1])).collect();
        let spread = |l: &[f32]| match l {
            [] => f32::MAX,
            l => l.iter().copied().fold(f32::MIN, f32::max) - l.iter().copied().fold(f32::MAX, f32::min),
        };
        let mut y: Vec<Option<f32>> = vec![None; path.len()];
        let sure = roads.iter().position(|l| spread(l) < ONE_ROAD_M);
        if let Some(from) = sure.or_else(|| roads.iter().position(|l| !l.is_empty())) {
            let nearest = |l: &[f32], h: f32| l.iter().copied().min_by(|a, b| (a - h).abs().total_cmp(&(b - h).abs()));
            let first = roads[from].iter().copied().fold(f32::MIN, f32::max);
            let mut last = first;
            for k in from..path.len() {
                y[k] = nearest(&roads[k], last);
                last = y[k].unwrap_or(last);
            }
            last = first;
            for k in (0..from).rev() {
                y[k] = nearest(&roads[k], last);
                last = y[k].unwrap_or(last);
            }
        }
        let (mut out, mut before): (Vec<[f32; 3]>, Option<usize>) = (Vec::with_capacity(path.len()), None);
        for (k, p) in path.iter().enumerate() {
            let h = y[k].unwrap_or_else(|| {
                let after = (k..path.len()).find(|&j| y[j].is_some());
                match (before.and_then(|j| Some((j, y[j]?))), after.and_then(|j| Some((j, y[j]?)))) {
                    (Some((i, a)), Some((j, b))) => a + (b - a) * (k - i) as f32 / (j - i) as f32,
                    (Some((_, a)), None) | (None, Some((_, a))) => a,
                    (None, None) => self.height_at(p[0], p[1]).unwrap_or(0.0),
                }
            });
            if y[k].is_some() {
                before = Some(k);
            }
            out.push([p[0], h, p[1]]);
        }
        out
    }

    /// The heights of every road triangle over (x, z).
    fn heights_at(&self, x: f32, z: f32) -> Vec<f32> {
        self.heights.over(x, z, INSIDE).map(|h| h.y).collect()
    }

    /// The guide of a `Physics` record under `look`.
    pub fn from_physics(p: &Physics, look: &dyn Look) -> CourseGuide {
        let u = p.unit_m as f32;
        let m = |v: [i32; 3]| [v[0] as f32 * u, v[1] as f32 * u, v[2] as f32 * u];
        let n = p.road_tris.len();
        let per_tri = |v: &[u8]| if v.len() == n { v.to_vec() } else { Vec::new() };
        let road = Road {
            points: p.road_points.iter().map(|&v| m(v)).collect(),
            tris: p
                .road_tris
                .iter()
                .filter(|t| t.iter().all(|&k| (k as usize) < p.road_points.len()))
                .copied()
                .collect(),
            surface: per_tri(&p.road_surface),
            flags: per_tri(&p.road_flags),
            section: if p.road_section.len() == n {
                p.road_section.clone()
            } else {
                Vec::new()
            },
        };
        // a triangle past the points leaves the per-triangle data out of step: drop it then
        let road = if road.tris.len() == n {
            road
        } else {
            Road {
                surface: Vec::new(),
                flags: Vec::new(),
                section: Vec::new(),
                ..road
            }
        };
        let corners = road.tris.iter().map(|t| t.map(|i| road.points[i as usize]));
        let heights = RoadCells::new(CELL_M, Some(MAX_SPAN), corners);
        let mut sections: Vec<SectionMark> = p
            .sections
            .iter()
            .filter(|s| s.start_m.is_finite())
            .map(|s| SectionMark {
                start_m: s.start_m,
                point: s.plane_point,
                normal: s.plane_normal,
            })
            .collect();
        sections.sort_by(|a, b| a.start_m.total_cmp(&b.start_m));
        let mut g = CourseGuide {
            length_m: p.length_m,
            road,
            walls: p
                .walls
                .iter()
                .map(|w| (m(w.a), m(w.b), [w.normal[0] as f32, w.normal[1] as f32]))
                .collect(),
            sections,
            surfaces: p.surfaces.clone(),
            zones: match &p.surfaces {
                Some(s) if !s.zones.is_empty() => s.zones.clone(),
                _ => look.zone_bits(),
            },
            heights,
            ..CourseGuide::default()
        };
        // the AI lines, on the road
        g.lines = p.ai_lines.iter().map(|l| g.guide_line(p, l, look)).collect();
        // the grid: start points (their own headings) where the record has them, else the grid slots
        if !p.starts.is_empty() {
            g.grid = p
                .starts
                .iter()
                .map(|s| Pose {
                    position: s.position_m.map(|c| c as f32),
                    heading_rad: s.heading_rad as f32,
                    record_y: s.position_m[1] as f32,
                })
                .collect();
        } else {
            let gu = p.grid_unit_m as f32;
            let h = p.grid_heading_raw as f32 / 4096.0 * std::f32::consts::TAU;
            g.grid = p
                .grid
                .iter()
                .map(|s| Pose {
                    position: [s[0] as f32 * gu, s[1] as f32 * gu, s[2] as f32 * gu],
                    heading_rad: h,
                    record_y: s[1] as f32 * gu,
                })
                .collect();
        }
        // on the road: the stored height is often not the car's (GT3 starts its ground query there; many GT1 and GT2
        // slots hold 0), so each place takes the road height under it nearest the stored one
        for i in 0..g.grid.len() {
            let p = g.grid[i].position;
            if let Some(y) = g.height_near(p[0], p[2], Some(p[1])) {
                g.grid[i].position[1] = y;
            }
        }
        // the sector lines on the route
        let mut gates = Vec::new();
        for t in &p.timing {
            gates.push((GateKind::Timing(t.kind), t.dist_m));
        }
        for (k, s) in p.sector_sets.iter().enumerate() {
            for l in &s.lines {
                gates.push((GateKind::Sector { set: k, kind: s.kind }, l.dist_m));
            }
        }
        for (kind, d) in gates {
            match g.route_at(d) {
                Some((position, forward)) => g.gates.push(Gate {
                    kind,
                    dist_m: d,
                    position,
                    forward,
                }),
                None => g.unplaced += 1,
            }
        }
        g
    }

    /// The road's bounds (min, max), meters: what a course view frames (a drawable's bounds also hold far scenery
    /// rings and backdrops). None: no road.
    pub fn road_bounds(&self) -> Option<([f32; 3], [f32; 3])> {
        let mut it = self.road.tris.iter().flatten().map(|&i| self.road.points[i as usize]);
        let first = it.next()?;
        Some(it.fold((first, first), |(lo, hi), p| {
            (
                std::array::from_fn(|k| lo[k].min(p[k])),
                std::array::from_fn(|k| hi[k].max(p[k])),
            )
        }))
    }

    /// The road's height under (x, z): the highest road triangle there, else the nearest road point's in the
    /// bucket's neighborhood. None: no road near.
    pub fn height_at(&self, x: f32, z: f32) -> Option<f32> {
        self.height_near(x, z, None)
    }

    /// As [`CourseGuide::height_at`], but where several road triangles lie over (x, z) (a bridge), the one nearest
    /// `near` (None: the highest).
    pub fn height_near(&self, x: f32, z: f32, near: Option<f32>) -> Option<f32> {
        let mut best: Option<f32> = None;
        for y in self.heights.over(x, z, INSIDE).map(|h| h.y) {
            best = Some(match (best, near) {
                (None, _) => y,
                (Some(b), None) => b.max(y),
                (Some(b), Some(n)) => {
                    if (y - n).abs() < (b - n).abs() {
                        y
                    } else {
                        b
                    }
                }
            });
        }
        if best.is_some() {
            return best;
        }
        let mut near: Option<(f32, f32)> = None;
        for q in self.heights.around(x, z).flatten() {
            let d = (q[0] - x).powi(2) + (q[2] - z).powi(2);
            if near.is_none_or(|(b, _)| d < b) {
                near = Some((d, q[1]));
            }
        }
        near.map(|(_, y)| y)
    }

    /// The route's place and direction at `dist_m` along it: between the two route section starts around it, by
    /// distance (the last one runs on to the first at the route's length). None: fewer than two sections.
    pub fn route_at(&self, dist_m: f64) -> Option<([f32; 3], [f32; 3])> {
        let s = &self.sections;
        if s.len() < 2 {
            return None;
        }
        let d = if self.length_m > 0.0 {
            dist_m.rem_euclid(self.length_m)
        } else {
            dist_m
        };
        let k = match s.iter().rposition(|m| m.start_m <= d) {
            Some(k) => k,
            None => s.len() - 1,
        };
        let a = &s[k];
        let (b, span) = if k + 1 < s.len() {
            (&s[k + 1], s[k + 1].start_m - a.start_m)
        } else {
            (&s[0], self.length_m - a.start_m + s[0].start_m)
        };
        let f = if span > 1e-9 {
            (((d - a.start_m).rem_euclid(self.length_m.max(span))) / span).clamp(0.0, 1.0)
        } else {
            0.0
        } as f32;
        let p = std::array::from_fn(|i| a.point[i] + (b.point[i] - a.point[i]) * f);
        let forward = flat_unit(a.normal)
            .or_else(|| flat_unit(sub(b.point, a.point)))
            .unwrap_or([0.0, 0.0, -1.0]);
        Some((p, forward))
    }

    /// The path a camera runs along: the racing line where one is known, else the longest AI line, else the route
    /// section starts. Points in meters, in order; empty when the record holds none of these.
    pub fn run_path(&self) -> Vec<[f32; 3]> {
        if let Some(l) = (self.raced.iter().chain(&self.lines))
            .find(|l| l.role == Some(LineRole::Racing) && l.points.len() > 1)
        {
            return l.points.clone();
        }
        if let Some(l) = self
            .lines
            .iter()
            .filter(|l| !l.role.is_some_and(LineRole::is_pit) && l.points.len() > 1)
            .max_by(|a, b| path_length(&a.points).total_cmp(&path_length(&b.points)))
        {
            return l.points.clone();
        }
        self.sections.iter().map(|s| s.point).collect()
    }
}

/// A path's length, meters.
pub fn path_length(p: &[[f32; 3]]) -> f32 {
    p.windows(2)
        .map(|w| {
            let d = sub(w[1], w[0]);
            (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
        })
        .sum()
}

#[cfg(test)]
pub(crate) mod tests;
