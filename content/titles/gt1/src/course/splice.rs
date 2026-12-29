//! Special Stage City: one course of two of the disc's, made by the install like any other (the earlier
//! port's). [`CITY`] is the recipe, the game's own numbers; everything drawn and driven is the disc's.
//!
//! Special Stage Route 5 and Special Stage Route 11 both have a hairpin between two straights 57.5 m apart, driven in
//! opposite directions, so Route 11 runs in reverse here. Both tips are left out and the straights joined:
//!
//! * **placement**: the second course turned and moved onto the first;
//! * **route**: the pieces' sections in order, linked into one lap that starts at the first course's lap line. A section keeps
//!   its source's length; near a join it is measured again;
//! * **joins** ([`Weld`]): the second piece's first row of road goes onto the first piece's last row, its edges (and so its walls)
//!   onto the edges there, and the move fades out over [`Recipe::blend_m`]. The road, the walls and the drawing move alike;
//! * **racing lines**: each line kind both courses have, the nodes at the joins left out (they lie on straights, so a
//!   straight joins the rest); the installer's line rules do the rest ([`Liner`](ovol::models::records::race_lines::Liner));
//! * **pit lane**: one course's lines 3 and 4; where the pit line is on the other course it is that one's racing line. The other
//!   course's lane stays open as a road, without its pit flag;
//! * **drawing**: the kept sections' meshes and the objects any of them draws, less what would stand on the other course's
//!   road and less the signs of the corners left out ([`Recipe::signs`]); the sky, the light and the car light from the first course;
//! * **splits**: three of the sources' own, nearest to the quarters of the lap.

use std::collections::{BTreeMap, BTreeSet};

use ovol::format::Error;
use ovol::models::records::course::{AiLine, AiNode, Physics, RouteSection, TimingLine, Wall};
use ovol::models::records::mesh::{Indices, Mesh, Positions};
use ovol::models::records::origin::{Origin, Step, Tool};

use super::physics::{STEPS, UNITS};
use super::view::View;
use super::{Entry, Parts, cells};
use crate::draw::car::positions;

/// This step, as the course's origin names it.
pub const TOOL: &str = "ovol-install gt1splice";
/// Its version.
pub const VERSION: u32 = 1;

/// A stretch of one of the two courses along its own route.
pub struct Piece {
    /// 0 or 1: an index into [`Recipe::sources`].
    pub source: usize,
    /// Its first and last section, by the disc's numbers.
    pub sections: [u16; 2],
}

/// A course made of two.
pub struct Recipe {
    pub id: &'static str,
    /// The shown name, in capitals as the disc's are.
    pub shown: &'static str,
    /// The two courses' content IDs. The first keeps its place and gives the lap line, the grid, the sky and the light.
    pub sources: [&'static str; 2],
    /// The second course's turn about the vertical: its cosine and sine, and the same in the AI nodes' 4,096ths of a turn
    /// (numbers, not worked out here: the result is the same on every platform).
    pub turn: ([f64; 2], i32),
    /// Its move after the turn, meters: x, height, z.
    pub shift_m: [f64; 3],
    /// The route: two pieces, the second source's between two halves of the first or the other way round.
    pub pieces: [Piece; 2],
    /// The way over which a join's move fades out.
    pub blend_m: f64,
    /// The AI nodes nearer to a join than this are left out.
    pub line_gap_m: f64,
    /// The source whose pit lane the course has.
    pub pits: usize,
    /// Signs of a corner the course does not have: the source, the section whose mesh has it, and the box its faces are in
    /// (lowest and highest corner, m, in the source's own place).
    pub signs: &'static [(usize, u16, [[f64; 3]; 2])],
}

/// Special Stage City.
pub const CITY: Recipe = Recipe {
    id: "gt1-special-stage-city",
    shown: "SPECIAL STAGE CITY",
    sources: ["gt1-highway", "gt1-rev-outbahn"],
    turn: ([0.884_361_439_663_597_3, -0.466_802_789_233_451], -317),
    shift_m: [-289.959_478, -18.109_855, -526.848_491],
    pieces: [Piece { source: 0, sections: [123, 113] }, Piece { source: 1, sections: [180, 189] }],
    blend_m: 40.0,
    line_gap_m: 20.0,
    pits: 0,
    // Route 5's hairpin: three boards with an arrow to the left, three signs with the distance to the turn
    signs: &[
        (0, 108, [[-244.1, -13.8, -377.4], [-243.5, -11.9, -374.9]]),
        (0, 110, [[-269.4, -11.9, -377.4], [-268.8, -10.0, -374.9]]),
        (0, 112, [[-294.7, -10.7, -377.4], [-294.1, -8.7, -374.9]]),
        (0, 108, [[-232.5, -15.2, -377.1], [-232.2, -8.3, -371.0]]),
        (0, 111, [[-282.5, -11.9, -377.1], [-282.2, -5.0, -371.0]]),
        (0, 113, [[-307.5, -11.2, -377.1], [-307.2, -4.4, -371.0]]),
    ],
};

/// GT1's pit flag on a road face.
const PIT_FLAG: u8 = 2;
/// A road point is on a join's row this near to the section's plane, m, and this near to the route.
const ROW_M: f64 = 0.1;
const ROW_WIDE_M: f64 = 25.0;
/// The road between these is not moved sideways at a join, m from the middle: the racing lines run there.
const INNER_M: f64 = 4.0;
/// What stands over the other course's road, m above it (a bridge is higher).
const OVER_M: std::ops::Range<f64> = 0.5..6.0;

fn no(id: &str, what: impl std::fmt::Display) -> Error {
    Error(format!("{id}: {what}"))
}

/// Where a source's points go: for the second course the recipe's turn and move.
struct Place {
    turn: [f64; 2],
    shift: [f64; 3],
    heading: i32,
}

impl Place {
    fn of(r: &Recipe, source: usize) -> Place {
        match source {
            0 => Place { turn: [1.0, 0.0], shift: [0.0; 3], heading: 0 },
            _ => Place { turn: r.turn.0, shift: r.shift_m, heading: r.turn.1 },
        }
    }
    fn dir(&self, [x, z]: [f64; 2]) -> [f64; 2] {
        let [c, s] = self.turn;
        [x * c - z * s, x * s + z * c]
    }
    fn point(&self, p: [f64; 3]) -> [f64; 3] {
        let [x, z] = self.dir([p[0], p[2]]);
        [x + self.shift[0], p[1] + self.shift[1], z + self.shift[2]]
    }
}

/// How the piece after a join is moved onto the end of the one before.
struct Weld {
    /// The later piece's start plane: a point, forward, to the side (x, z).
    at: [f64; 3],
    fwd: [f64; 2],
    side: [f64; 2],
    /// The two rows of road there: how far to the side, height, how far forward of the plane.
    before: Vec<[f64; 3]>,
    after: Vec<[f64; 3]>,
    blend: f64,
}

/// A row's height and forward place at `t` to the side.
fn on_row(row: &[[f64; 3]], t: f64) -> [f64; 2] {
    let k = row.partition_point(|q| q[0] < t);
    let (a, b) = match (k.checked_sub(1).and_then(|k| row.get(k)), row.get(k)) {
        (Some(a), Some(b)) => (a, b),
        (Some(a), None) | (None, Some(a)) => return [a[1], a[2]],
        (None, None) => return [0.0; 2],
    };
    let f = if b[0] - a[0] > 1e-9 { (t - a[0]) / (b[0] - a[0]) } else { 0.0 };
    [a[1] + (b[1] - a[1]) * f, a[2] + (b[2] - a[2]) * f]
}

impl Weld {
    fn of(plane: &RouteSection, before: &[[f64; 3]], after: &[[f64; 3]], blend: f64) -> Option<Weld> {
        let n = plane.plane_normal.map(f64::from);
        let l = (n[0] * n[0] + n[2] * n[2]).sqrt();
        let fwd = [n[0] / l, n[2] / l];
        let mut w = Weld {
            at: plane.plane_point.map(f64::from),
            fwd,
            side: [-fwd[1], fwd[0]],
            before: Vec::new(),
            after: Vec::new(),
            blend,
        };
        let row = |points: &[[f64; 3]]| {
            let mut v: Vec<[f64; 3]> = points
                .iter()
                .map(|p| (w.local(*p), p[1]))
                .filter(|([_, t], _)| t.abs() < ROW_WIDE_M)
                .map(|([s, t], h)| [t, h, s])
                .collect();
            v.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
            v.dedup_by(|a, b| a[0] - b[0] < 0.005);
            v
        };
        let (a, b) = (row(before), row(after));
        (w.before, w.after) = (a, b);
        (w.before.len() > 1 && w.after.len() > 1).then_some(w)
    }

    /// Forward of the plane and to the side.
    fn local(&self, p: [f64; 3]) -> [f64; 2] {
        let d = [p[0] - self.at[0], p[2] - self.at[2]];
        [d[0] * self.fwd[0] + d[1] * self.fwd[1], d[0] * self.side[0] + d[1] * self.side[1]]
    }

    /// How far the road's edge on `t`'s side goes to the side for a point at `t`.
    fn sideways(&self, t: f64) -> f64 {
        let edge = |r: &[[f64; 3]]| if t < 0.0 { r.first() } else { r.last() }.map_or(0.0, |q| q[0]);
        let (was, to) = (edge(&self.after), edge(&self.before));
        let f = (t.abs() - INNER_M) / (was.abs() - INNER_M).max(1.0);
        (to - was) * f.clamp(0.0, 1.0)
    }

    fn moved(&self, p: [f64; 3]) -> [f64; 3] {
        let [s, t] = self.local(p);
        let x = (s / self.blend).clamp(0.0, 1.0);
        let left = 1.0 - x * x * (3.0 - 2.0 * x);
        if left <= 0.0 {
            return p;
        }
        let by = self.sideways(t);
        let (to, was) = (on_row(&self.before, t + by), on_row(&self.after, t));
        let (up, on, by) = ((to[0] - was[0]) * left, (to[1] - was[1]) * left, by * left);
        [p[0] + self.fwd[0] * on + self.side[0] * by, p[1] + up, p[2] + self.fwd[1] * on + self.side[1] * by]
    }
}

/// A section of the new route.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Of {
    source: usize,
    section: u16,
}

/// The sections of `piece` along its course's own route.
fn walk(p: &Physics, piece: &Piece) -> Result<Vec<Of>, Error> {
    let [first, last] = piece.sections;
    let mut v = vec![first];
    while v.last() != Some(&last) {
        let at = v[v.len() - 1];
        let next = p.sections.get(usize::from(at)).map(|s| s.next);
        match next {
            Some(n) if v.len() < p.sections.len() => v.push(n),
            _ => return Err(no(&p.id, format!("no way from section {first} to {last}"))),
        }
    }
    Ok(v.into_iter().map(|section| Of { source: piece.source, section }).collect())
}

/// The plan of the new course: its sections, what they come from, and the two joins.
struct Plan<'a> {
    parts: &'a [Parts; 2],
    places: [Place; 2],
    route: Vec<Of>,
    new: BTreeMap<Of, u16>,
    /// Per section of the route, the join whose fading move it is in.
    welds: BTreeMap<Of, usize>,
    joins: Vec<Weld>,
}

impl Plan<'_> {
    fn physics(&self, source: usize) -> &Physics {
        &self.parts[source].physics
    }
    fn section(&self, o: Of) -> &RouteSection {
        &self.physics(o.source).sections[usize::from(o.section)]
    }
    /// Section `o`'s point `p` (its source's meters) in the new course.
    fn point(&self, o: Of, p: [f64; 3]) -> [f64; 3] {
        let q = self.places[o.source].point(p);
        self.welds.get(&o).map_or(q, |&w| self.joins[w].moved(q))
    }
    /// The section's start plane on the new course, before the joins.
    fn plane(&self, o: Of) -> RouteSection {
        let (s, at) = (self.section(o), &self.places[o.source]);
        let n = at.dir([f64::from(s.plane_normal[0]), f64::from(s.plane_normal[2])]);
        RouteSection {
            plane_point: at.point(s.plane_point.map(f64::from)).map(|x| x as f32),
            plane_normal: [n[0] as f32, s.plane_normal[1], n[1] as f32],
            ..s.clone()
        }
    }
    /// The road points of section `o` on plane `at`, placed.
    fn row(&self, o: Of, at: &RouteSection) -> Vec<[f64; 3]> {
        let (p, place) = (self.physics(o.source), &self.places[o.source]);
        let (n, c) = (at.plane_normal.map(f64::from), at.plane_point.map(f64::from));
        let tris = p.road_tris.iter().zip(&p.road_section).filter(|(_, s)| **s == o.section);
        let points: BTreeSet<u32> = tris.flat_map(|(t, _)| *t).collect();
        points
            .into_iter()
            .map(|k| place.point(p.road_points[k as usize].map(|v| f64::from(v) / STEPS)))
            .filter(|q| ((q[0] - c[0]) * n[0] + (q[2] - c[2]) * n[2]).abs() < ROW_M)
            .collect()
    }
}

fn plan<'a>(r: &Recipe, parts: &'a [Parts; 2]) -> Result<Plan<'a>, Error> {
    let [a, b] = &r.pieces;
    let mut route = walk(&parts[a.source].physics, a)?;
    let first = route.len();
    route.extend(walk(&parts[b.source].physics, b)?);
    let mut p = Plan {
        parts,
        places: [Place::of(r, 0), Place::of(r, 1)],
        route: Vec::new(),
        new: BTreeMap::new(),
        welds: BTreeMap::new(),
        joins: Vec::new(),
    };
    // each join: the last section before it, and the first after it
    let n = route.len();
    for k in [first, 0] {
        let (before, after) = (route[(k + n - 1) % n], route[k]);
        let end = p.plane(Of { section: p.section(before).next, ..before });
        let start = p.plane(after);
        let w = Weld::of(&start, &p.row(before, &end), &p.row(after, &start), r.blend_m)
            .ok_or_else(|| no(r.id, format!("no road at the join before section {}", after.section)))?;
        // (the two straights on one another: a recipe for other data would not be)
        let [s, t] = w.local(end.plane_point.map(f64::from));
        if s.abs() > 5.0 || t.abs() > 1.0 || (end.plane_point[1] - start.plane_point[1]).abs() > 1.0 {
            return Err(no(r.id, format!("the join before section {}: {s:.2} m apart, {t:.2} m to the side", after.section)));
        }
        // (the sections the fading reaches, and one more)
        let mut far = 0.0;
        for j in 0..n {
            let o = route[(k + j) % n];
            p.welds.insert(o, p.joins.len());
            if far > r.blend_m {
                break;
            }
            let (here, next) = (p.section(o).plane_point, p.section(Of { section: p.section(o).next, ..o }).plane_point);
            far += f64::from((here[0] - next[0]).hypot(here[2] - next[2]));
        }
        p.joins.push(w);
    }
    // the lap from the first section past the first course's lap line on (the line lies inside the one before)
    let one = &parts[0].physics;
    let line = (0..one.sections.len()).min_by_key(|&k| one.sections[k].dist_raw);
    let line = route.iter().position(|o| o.source == 0 && Some(usize::from(o.section)) == line);
    let line = line.filter(|&k| k > 0 && route[k - 1].source == 0);
    route.rotate_left(line.ok_or_else(|| no(r.id, "its lap line is not on the route"))?);
    p.new = route.iter().enumerate().map(|(k, o)| (*o, k as u16)).collect();
    p.route = route;
    Ok(p)
}

/// The route's sections with their planes and distances, and the lap's length in course units.
fn sections(p: &Plan) -> (Vec<RouteSection>, i64) {
    let n = p.route.len();
    let mut out: Vec<RouteSection> = Vec::with_capacity(n);
    for (k, &o) in p.route.iter().enumerate() {
        let before = p.route[(k + n - 1) % n];
        let follows = p.section(before).next;
        // (after a join the plane is the one the piece before ends on)
        let end = Of { section: follows, ..before };
        let mut s = p.plane(if end == o { o } else { end });
        if end == o {
            s.plane_point = p.point(o, p.section(o).plane_point.map(f64::from)).map(|x| x as f32);
        }
        (s.prev, s.next) = (((k + n - 1) % n) as u16, ((k + 1) % n) as u16);
        out.push(s);
    }
    let first = p.route.first().map_or(0, |&o| p.section(o).dist_raw);
    let mut at = first;
    for k in 0..n {
        let o = p.route[k];
        let (s, lap) = (p.section(o), p.physics(o.source).length_raw);
        out[k].dist_raw = at;
        out[k].start_m = at as f64 / UNITS;
        let own = (p.section(Of { section: s.next, ..o }).dist_raw - s.dist_raw).rem_euclid(lap);
        let (a, b) = (out[k].plane_point.map(f64::from), out[(k + 1) % n].plane_point.map(f64::from));
        let d: [f64; 3] = std::array::from_fn(|i| b[i] - a[i]);
        let now = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        at += if p.welds.contains_key(&o) { (now * UNITS).round() as i64 } else { own };
    }
    (out, at - first)
}

/// Three of the sources' splits on the route, nearest to the quarters of the lap, after the lap line.
fn timing(p: &Plan, sections: &[RouteSection], lap: i64) -> Vec<TimingLine> {
    let mut on: Vec<i64> = Vec::new();
    for (source, part) in p.parts.iter().enumerate() {
        for t in part.physics.timing.iter().filter(|t| t.kind == 1) {
            let starts = part.physics.sections.iter().enumerate().filter(|(_, s)| s.dist_raw <= t.raw);
            let Some((section, s)) = starts.max_by_key(|(_, s)| s.dist_raw) else { continue };
            if let Some(&k) = p.new.get(&Of { source, section: section as u16 }) {
                on.push(sections[usize::from(k)].dist_raw + t.raw - s.dist_raw);
            }
        }
    }
    let mut v: Vec<i64> =
        (1..4).filter_map(|q| on.iter().copied().min_by_key(|d| (d - lap * q / 4).abs())).collect();
    v.sort_unstable();
    v.dedup();
    let line = |kind: u8, raw: i64| TimingLine { kind, dist_m: raw as f64 / UNITS, raw };
    std::iter::once(line(0, 0)).chain(v.into_iter().map(|d| line(1, d))).collect()
}

/// One line of the new course: each piece's nodes of its own line `kinds[source]`, in the route's order.
fn line(r: &Recipe, p: &Plan, kind: u8, kinds: [u8; 2]) -> Option<AiLine> {
    let joins: Vec<[f64; 3]> = p.joins.iter().map(|w| w.at).collect();
    let mut nodes: Vec<AiNode> = Vec::new();
    for piece in &r.pieces {
        let part = &p.parts[piece.source];
        let (l, place) = (part.physics.ai_lines.iter().find(|l| l.kind == kinds[piece.source])?, &p.places[piece.source]);
        let n = l.nodes.len();
        // a node is on the piece when the section of the route nearest to it is
        let near = |node: &AiNode| {
            let d = |s: &RouteSection| {
                let q = [s.plane_point[0] - node.position_m[0], s.plane_point[2] - node.position_m[1]].map(f64::from);
                q[0] * q[0] + q[1] * q[1]
            };
            let s = &part.physics.sections;
            (0..s.len()).min_by(|&a, &b| d(&s[a]).total_cmp(&d(&s[b]))).unwrap_or(0)
        };
        let keep: Vec<bool> = l
            .nodes
            .iter()
            .map(|node| {
                let [x, z] = node.position_m.map(f64::from);
                let q = place.point([x, 0.0, z]);
                let clear = joins.iter().all(|j| (q[0] - j[0]).hypot(q[2] - j[2]) > r.line_gap_m);
                clear && p.new.contains_key(&Of { source: piece.source, section: near(node) as u16 })
            })
            .collect();
        // the one run of kept nodes, from its first
        let starts: Vec<usize> = (0..n).filter(|&k| keep[k] && !keep[(k + n - 1) % n]).collect();
        let [start] = starts[..] else { return None };
        let run = (0..n).map(|j| (start + j) % n).take_while(|&k| keep[k]);
        for k in run {
            let a = &l.nodes[k];
            let [x, z] = a.position_m.map(f64::from);
            let q = place.point([x, 0.0, z]);
            let raw = |m: f64| (m * UNITS / 16.0).round() as i32;
            // (GT2's heading words count the other way round from the turn)
            let angle = a.raw.get(4).copied().unwrap_or(0) - place.heading;
            nodes.push(AiNode {
                arc: a.arc,
                position_m: [q[0] as f32, q[2] as f32],
                radius_m: a.radius_m,
                raw: vec![i32::from(a.arc), raw(q[0]), raw(-q[2]), a.raw.get(3).copied().unwrap_or(0), angle],
            });
        }
        // straight over the join
        if let Some(a) = nodes.last_mut() {
            (a.arc, a.radius_m) = (false, 0.0);
            (a.raw[0], a.raw[3]) = (0, 0);
        }
    }
    Some(AiLine { kind, nodes })
}

/// The pit's marks, as the pit source has them.
fn marks(r: &Recipe, p: &Plan) -> Option<AiLine> {
    let place = &p.places[r.pits];
    let l = p.physics(r.pits).ai_lines.iter().find(|l| l.kind == 4)?;
    let one = |a: &AiNode| {
        let [x, z] = a.position_m.map(f64::from);
        let q = place.point([x, 0.0, z]);
        let raw = |m: f64| (m * UNITS / 16.0).round() as i32;
        let mut w = a.raw.clone();
        (w[1], w[2], w[4]) = (raw(q[0]), raw(-q[2]), w[4] - place.heading);
        AiNode { position_m: [q[0] as f32, q[2] as f32], raw: w, ..a.clone() }
    };
    Some(AiLine { kind: 4, nodes: l.nodes.iter().map(one).collect() })
}

fn physics(r: &Recipe, p: &Plan) -> Result<Physics, Error> {
    let (secs, lap) = sections(p);
    let one = p.physics(0);
    let mut out = Physics {
        id: r.id.into(),
        length_m: lap as f64 / UNITS,
        length_raw: lap,
        road_points: Vec::new(),
        road_tris: Vec::new(),
        road_surface: Vec::new(),
        road_flags: Vec::new(),
        road_section: Vec::new(),
        road_shade: Vec::new(),
        walls: Vec::new(),
        timing: timing(p, &secs, lap),
        sections: secs,
        ai_lines: Vec::new(),
        ..one.clone()
    };
    let step = |p: [f64; 3]| p.map(|v| (v * STEPS).round() as i32);
    let mut at: BTreeMap<[i32; 3], u32> = BTreeMap::new();
    for (&o, &k) in &p.new {
        let s = p.physics(o.source);
        for (j, t) in s.road_tris.iter().enumerate().filter(|(j, _)| s.road_section[*j] == o.section) {
            let t = t.map(|v| {
                let q = step(p.point(o, s.road_points[v as usize].map(|v| f64::from(v) / STEPS)));
                *at.entry(q).or_insert_with(|| {
                    out.road_points.push(q);
                    out.road_points.len() as u32 - 1
                })
            });
            out.road_tris.push(t);
            out.road_surface.push(s.road_surface[j]);
            out.road_flags.push(s.road_flags[j] & if o.source == r.pits { !0 } else { !PIT_FLAG });
            out.road_section.push(k);
            out.road_shade.push(s.road_shade[j]);
        }
        for w in s.walls.iter().filter(|w| w.section == o.section) {
            let m = |q: [i32; 3]| step(p.point(o, q.map(|v| f64::from(v) / STEPS)));
            let (a, b) = (m(w.a), m(w.b));
            let normal = if o.source == 0 && !p.welds.contains_key(&o) {
                w.normal
            } else {
                let d = [f64::from(b[0] - a[0]), f64::from(b[2] - a[2])];
                let l = (d[0] * d[0] + d[1] * d[1]).sqrt().max(1e-9);
                [(-d[1] / l * 4096.0).round() as i32, (d[0] / l * 4096.0).round() as i32]
            };
            out.walls.push(Wall { a, b, normal, section: k });
        }
    }
    for kind in [6, 1, 2] {
        let l = line(r, p, kind, [kind; 2]).ok_or_else(|| no(r.id, format!("no AI line {kind} along its route")))?;
        out.ai_lines.push(l);
    }
    let mut kinds = [6; 2];
    kinds[r.pits] = 3;
    let pit = line(r, p, 3, kinds).zip(marks(r, p)).ok_or_else(|| no(r.id, "no pit line along its route"))?;
    out.ai_lines.extend([pit.0, pit.1]);
    out.ai_lines.sort_by_key(|l| l.kind);
    Ok(out)
}

/// A source's kept road in plan view, to find what stands on it.
struct Road {
    cells: BTreeMap<[i32; 2], Vec<[[f64; 3]; 3]>>,
}

const ROAD_CELL_M: f64 = 10.0;

impl Road {
    fn of(p: &Plan, source: usize) -> Road {
        let s = p.physics(source);
        let mut cells: BTreeMap<[i32; 2], Vec<[[f64; 3]; 3]>> = BTreeMap::new();
        for (t, &section) in s.road_tris.iter().zip(&s.road_section) {
            let o = Of { source, section };
            if !p.new.contains_key(&o) {
                continue;
            }
            let t = t.map(|v| p.point(o, s.road_points[v as usize].map(|v| f64::from(v) / STEPS)));
            let cell = |f: fn(f64, f64) -> f64, k: usize| (f(f(t[0][k], t[1][k]), t[2][k]) / ROAD_CELL_M).floor() as i32;
            for x in cell(f64::min, 0)..=cell(f64::max, 0) {
                for z in cell(f64::min, 2)..=cell(f64::max, 2) {
                    cells.entry([x, z]).or_default().push(t);
                }
            }
        }
        Road { cells }
    }

    /// Whether a point stands on this road or hangs low over it.
    fn under(&self, p: [f64; 3]) -> bool {
        let cell = [p[0], p[2]].map(|v| (v / ROAD_CELL_M).floor() as i32);
        self.cells.get(&cell).is_some_and(|v| v.iter().any(|t| over(t, p).is_some_and(|h| OVER_M.contains(&h))))
    }

    /// Whether any part of the triangle does: its corners and points between, at most a meter and a half apart.
    fn under_any(&self, t: [[f64; 3]; 3]) -> bool {
        let long = |a: [f64; 3], b: [f64; 3]| (a[0] - b[0]).hypot(a[2] - b[2]).max((a[1] - b[1]).abs());
        let m = (long(t[0], t[1]).max(long(t[1], t[2])).max(long(t[2], t[0])) / 1.5).ceil().clamp(1.0, 200.0) as usize;
        (0..=m).any(|i| {
            (0..=m - i).any(|j| {
                let w = [i, j, m - i - j].map(|x| x as f64 / m as f64);
                self.under(std::array::from_fn(|k| t[0][k] * w[0] + t[1][k] * w[1] + t[2][k] * w[2]))
            })
        })
    }
}

/// How high `p` is over triangle `t` (None: not over it).
fn over(t: &[[f64; 3]; 3], p: [f64; 3]) -> Option<f64> {
    let cross = |a: [f64; 3], b: [f64; 3], q: [f64; 3]| (b[0] - a[0]) * (q[2] - a[2]) - (b[2] - a[2]) * (q[0] - a[0]);
    let whole = cross(t[0], t[1], t[2]);
    if whole.abs() < 1e-9 {
        return None;
    }
    let w = [cross(t[1], t[2], p), cross(t[2], t[0], p), cross(t[0], t[1], p)].map(|v| v / whole);
    w.iter().all(|v| *v >= 0.0).then(|| p[1] - (t[0][1] * w[0] + t[1][1] * w[1] + t[2][1] * w[2]))
}

fn points(m: &Mesh) -> Vec<[f32; 3]> {
    match &m.positions {
        Positions::F32(v) => v.clone(),
        Positions::Q16 { offset, scale, data } => {
            data.iter().map(|q| std::array::from_fn(|k| offset[k] + scale[k] * f32::from(q[k]))).collect()
        }
    }
}

fn list(m: &Mesh) -> Vec<u32> {
    match &m.indices {
        Indices::U16(v) => v.iter().map(|&i| u32::from(i)).collect(),
        Indices::U32(v) => v.clone(),
    }
}

/// A placed mesh's points in the world.
fn world(i: &ovol::models::records::model::Instance, points: &[[f32; 3]]) -> Vec<[f64; 3]> {
    let l = i.linear.map(|c| c.map(f64::from));
    let one = |q: &[f32; 3]| {
        let q = q.map(f64::from);
        std::array::from_fn(|k| i.origin[k] + l[0][k] * q[0] + l[1][k] * q[1] + l[2][k] * q[2])
    };
    points.iter().map(one).collect()
}

/// What was left out of the drawing, for the install's log.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Left {
    /// Objects of groups no kept section draws, and objects on the other course's road.
    pub unseen: usize,
    pub on_road: usize,
    /// Faces of the kept sections on the other course's road.
    pub faces: usize,
    /// Faces of the recipe's signs.
    pub signs: usize,
}

/// The drawing of the kept sections, and each new section's object groups.
fn view(r: &Recipe, p: &Plan, views: [View; 2]) -> (View, Vec<u32>, Left) {
    let mut left = Left::default();
    // the groups the kept sections draw get new bits, in order (the last is shared when there are more than 32)
    let mask = |o: &Of| p.parts[o.source].scene.draw.groups.get(usize::from(o.section)).copied().unwrap_or(0);
    let mut bits: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    for source in 0..2 {
        let all = p.route.iter().filter(|o| o.source == source).fold(0, |m, o| m | mask(o));
        for g in (0..32).filter(|g| all & 1 << g != 0) {
            bits.insert((source, g), bits.len().min(31));
        }
    }
    let groups = p.route.iter().map(|o| {
        let own = bits.iter().filter(|((s, g), _)| *s == o.source && mask(o) & 1 << g != 0);
        own.fold(0, |m, (_, b)| m | 1u32 << b)
    });
    let groups = groups.collect();
    let roads = [Road::of(p, 0), Road::of(p, 1)];
    let mut out = View {
        meshes: Vec::new(),
        placed: Vec::new(),
        materials: Vec::new(),
        textures: Vec::new(),
        texture_misses: 0,
        billboard_only: Vec::new(),
    };
    let mut count: BTreeMap<usize, usize> = BTreeMap::new();
    for (source, v) in views.into_iter().enumerate() {
        let (other, place) = (&roads[1 - source], &p.places[source]);
        let (first_material, first_texture) = (out.materials.len() as u32, out.textures.len() as u32);
        out.texture_misses += v.texture_misses;
        out.billboard_only.extend(v.billboard_only.iter().map(|t| t + first_texture));
        out.textures.extend(v.textures);
        out.materials.extend(v.materials.into_iter().map(|mut m| {
            if let Some(t) = &mut m.texture {
                t.texture += first_texture;
            }
            m
        }));
        let mut meshes: Vec<Mesh> = v.meshes;
        for m in &mut meshes {
            for r in &mut m.ranges {
                r.material += first_material;
            }
        }
        // (an object's mesh may stand in more than one place)
        let mut now: BTreeMap<usize, usize> = BTreeMap::new();
        for mut e in v.placed {
            let turned = |l: [[f32; 3]; 3]| {
                l.map(|c| {
                    let [x, z] = place.dir([f64::from(c[0]), f64::from(c[2])]);
                    [x as f32, c[1], z as f32]
                })
            };
            if let Some(section) = e.section {
                let o = Of { source, section: section as u16 };
                let Some(&k) = p.new.get(&o) else { continue };
                let mut m = meshes[e.mesh].clone();
                let signs = r.signs.iter().filter(|s| s.0 == source && s.1 == o.section);
                for (_, _, [low, high]) in signs {
                    left.signs += clear(&mut m, &e.instance, |t| {
                        t.iter().all(|q| (0..3).all(|k| (low[k]..=high[k]).contains(&q[k])))
                    });
                }
                e.instance.origin = place.point(e.instance.origin);
                e.instance.linear = turned(e.instance.linear);
                if let Some(&w) = p.welds.get(&o) {
                    // the mesh in the course's own axes from here on
                    let at = e.instance.origin;
                    let q = world(&e.instance, &points(&m)).into_iter().map(|q| p.joins[w].moved(q));
                    m.positions = positions(q.map(|q| std::array::from_fn(|k| (q[k] - at[k]) as f32)).collect());
                    e.instance.linear = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
                }
                left.faces += clear(&mut m, &e.instance, |t| other.under_any(t));
                if m.ranges.is_empty() {
                    continue;
                }
                m.name = format!("section {k:03}");
                e.instance.name = m.name.clone();
                (e.section, e.mesh) = (Some(usize::from(k)), out.meshes.len());
                out.meshes.push(m);
            } else {
                let Some(&g) = e.group.and_then(|g| bits.get(&(source, g))) else {
                    left.unseen += 1;
                    continue;
                };
                let near = Of { source, section: cells::nearest(&p.parts[source].centers, e.instance.origin) as u16 };
                e.instance.origin = p.point(near, e.instance.origin);
                e.instance.linear = turned(e.instance.linear);
                let m = &meshes[e.mesh];
                let (q, i) = (world(&e.instance, &points(m)), list(m));
                if i.chunks_exact(3).any(|t| other.under_any([t[0], t[1], t[2]].map(|k| q[k as usize]))) {
                    left.on_road += 1;
                    continue;
                }
                let c = count.entry(g).or_default();
                e.instance.name = format!("object {g}.{c}");
                *c += 1;
                (e.group, e.mesh) = (Some(g), *now.entry(e.mesh).or_insert_with(|| {
                    out.meshes.push(m.clone());
                    out.meshes.len() - 1
                }));
            }
            e.instance.mesh = e.mesh as u32;
            out.placed.push(e);
        }
    }
    (out, groups, left)
}

/// Takes the faces of a placed mesh that `is_out` names (by their corners' places) out; returns how many.
fn clear(
    m: &mut Mesh,
    i: &ovol::models::records::model::Instance,
    is_out: impl Fn([[f64; 3]; 3]) -> bool,
) -> usize {
    let (q, idx) = (world(i, &points(m)), list(m));
    let (mut kept, mut ranges, mut out) = (Vec::new(), Vec::new(), 0);
    for r in &m.ranges {
        let first = kept.len() as u32;
        let own = idx.get(r.first as usize..(r.first + r.count) as usize).unwrap_or_default();
        for t in own.chunks_exact(3) {
            if is_out([t[0], t[1], t[2]].map(|k| q[k as usize])) {
                out += 1;
            } else {
                kept.extend_from_slice(t);
            }
        }
        let count = kept.len() as u32 - first;
        if count > 0 {
            ranges.push(ovol::models::records::mesh::DrawRange { first, count, ..*r });
        }
    }
    if out > 0 {
        m.indices = crate::draw::car::indices(kept);
        m.ranges = ranges;
    }
    out
}

/// The parts of the course of recipe `r`, from its two sources' in order.
pub fn splice(r: &Recipe, parts: [Parts; 2]) -> Result<(Parts, Left), Error> {
    let mut parts = parts;
    let views = [0, 1].map(|k| {
        let empty = View {
            meshes: Vec::new(),
            placed: Vec::new(),
            materials: Vec::new(),
            textures: Vec::new(),
            texture_misses: 0,
            billboard_only: Vec::new(),
        };
        std::mem::replace(&mut parts[k].view, empty)
    });
    let p = plan(r, &parts)?;
    let physics = physics(r, &p)?;
    let (view, groups, left) = view(r, &p, views);
    let centers = p.route.iter().map(|&o| p.point(o, parts[o.source].centers[usize::from(o.section)])).collect();
    let [one, _] = parts;
    let mut scene = one.scene;
    scene.draw.groups = groups;
    Ok((Parts { id: r.id.into(), shown: r.shown.into(), physics, view, centers, scene, ..one }, left))
}

/// The origin of the course of `r`: both sources' files and places, then this step.
pub fn origin(sources: [&Entry; 2], disc: &str) -> Origin {
    let [mut a, b] = sources.map(|e| super::origin(e, disc));
    a.made_by.push(Step { tool: Tool { name: TOOL.into(), version: Some(VERSION) }, settings: Vec::new() });
    for i in b.inputs {
        if !a.inputs.contains(&i) {
            a.inputs.push(i);
        }
    }
    a.found_on.extend(b.found_on);
    a
}

#[cfg(test)]
mod tests;
