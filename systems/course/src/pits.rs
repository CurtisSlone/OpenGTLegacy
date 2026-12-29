//! An imported course's pit lane, so that GT2's own pit rules run on it.
//!
//! GT1, GT3 and GT4 keep GT2's numbering: AI line 3 is the line a car drives into the pits and out again, line 4 the
//! marks beside it (nodes 0 and 1 the entry, 3 to 8 the boxes, car `k`'s is node `8 - k`, the last two the exit), and
//! the lane's ground has a flag the presentation already turns into GT2's pit zone. What GT2 needs besides, and its
//! loader (`80038D4C`) does not find on a course that was not made for it:
//!
//! * **Where the marks are along the lap.** GT2 compares a car's course distance with theirs, and its loader takes a
//!   mark's distance from the first section of the racing line that has road under it, which on a hairpin or beside a
//!   back straight is the other road's. Here they are measured as a car's own distance is, by walking the sections
//!   along line 3 ([`Course::pit_nodes`]).
//! * **Line 3 on the road for the rest of the lap**, where cars only look ahead along it: GT3's Cote d'Azur has rough
//!   chords there. The racing line takes their place.
//! * **No wide arcs in the lane.** GT2 takes an arc's points from a sine in 4,096ths, so they lie up to a 4,096th of the
//!   radius off it: two meters and more at 8 km, which a racing line has room for and a lane 7 m wide between walls has
//!   not. Cars drove into the wall at one place of GT4's Suzuka and one of its Yosemite until the lane was full. Such
//!   an arc becomes short straights.
//! * **An entry the player can be seen to take**: GT2 takes over a player's car that is on the pit zone when it passes
//!   mark 1, so the mark must not lie before the zone.
//!
//! * **Marks where GT2 slows for bends.** From mark 1 to the last mark but two GT2's driver holds 79 km/h whatever the
//!   road does, and slows for a bend before and after that only. Most discs have their tight bends outside these marks;
//!   where one lies inside, the mark moves past it ([`marks_to_bends`]).
//! * **Bends GT2's driver can take.** It drives a straight flat out and brakes for the next node only, so the straights
//!   before the lane's tight bends become arcs too wide to see, on which it holds the 102 km/h of the way in
//!   ([`held_back`]); and it takes the lane's bends a fifth slower than its racing speed, which needs a road's width to run
//!   wide on ([`PitNodes::slower`]).
//! * **Room beside the line** ([`off_walls`]): where the disc's line is closer to a wall than 2.2 m and the lane is
//!   wider, the line moves over.
//!
//! A lane that does not pass [`fault`] is left out, and the course has none, as before.

use crate::course::{AiNodeDef, Course, CoursePoint, PitNodes};
use crate::line_check::{MAX_NODES, STEP_M, WallIndex, sample};

/// Course units and AI node units per meter.
const UNIT: f64 = 65536.0;
const NODE: f64 = 4096.0;
const NO_ROAD: i32 = 0x7FFF_FFFF;
/// GT2's boxes: nodes 3 to 8, and after them at least the lane's end, the exit's last part and its end.
const FIRST_BOX: usize = 3;
const LAST_BOX: usize = 8;
/// The distance before its box at which a car turns to it (`80036C50`'s 25 m).
const TO_BOX_M: f64 = 25.0;
/// How far into the pit zone mark 1 lies at least: more than a tick's way at the 160 km/h of a late braker.
const INTO_ZONE_M: f64 = 2.0;
/// No part of the way in and out is closer to a wall than this, m: a car's half width.
pub const CLEAR_M: f64 = 0.9;

/// An arc wider than this in the lane becomes straights, m: GT2 has its points within 0.15 m up to here.
const WIDE_M: f64 = 600.0;
/// How far those straights leave the arc at most, m.
const OFF_ARC_M: f64 = 0.1;

/// A bend tighter than this is too tight for the 79 km/h of the lane, m
/// (1.1 g).
const TIGHT_M: f64 = 45.0;
/// A bend tighter than this is one to brake for from racing speed, m.
const BRAKE_M: f64 = 60.0;
/// On the way in, the car has slowed before a bend tighter than this one, m: at 190 km/h a bend of 250 m takes all of
/// the grip, and the modern physics on worn tires spins a car that brakes for the lane in one of 115 m (Yosemite).
const EASE_M: f64 = 250.0;
/// A bend of the way in is measured over this much on either side, m.
const EASE_SPAN_M: f64 = 30.0;
/// A bend tighter than this is taken slower than GT2 would, m.
const BEND_M: f64 = 100.0;

/// How much slower a car takes the lane's bends, km/h by the root of the radius in meters: about a fifth.
const SLOWER: f64 = 3.1;
/// The way before a tight bend on which a car is held at 102 km/h, m: braking for that from 290 km/h.
const HOLD_M: f64 = 250.0;
/// Those arcs' radius and longest span, m: within half a meter of the straight as GT2 reads them.
const HOLD_RADIUS_M: f64 = 800.0;
const HOLD_SPAN_M: f64 = 40.0;
/// The room the line gets to a wall where there is any, m.
const ROOM_M: f64 = 2.2;

/// Nodes of a disc's line 3 replaced by the game's own, between two of its own; meters in the AI nodes' frame.
struct Mended {
    course: &'static str,
    from: [f64; 2],
    to: [f64; 2],
    /// x, z, the arc's radius from there, how much slower than it says, km/h.
    nodes: &'static [(f64, f64, f64, u8)],
}

/// GT4's Nurburgring: a bend of 49 m to the right and one of 41 m to the left lead straight into a mouth 5 m wide between
/// two walls. GT2's driver swings 4 m wide of the second and ends on the circuit's side of the dividing wall, where it
/// stays. The line turns for the mouth earlier, and slowly.
const MENDED: &[Mended] = &[Mended {
    course: "gt4-nurburgring",
    from: [-692.8, -2405.8],
    to: [-791.8, -2433.2],
    nodes: &[(-738.0, -2438.5, 100.0, 70), (-755.0, -2436.2, 100.0, 80), (-770.0, -2433.7, 60.0, 55)],
}];

/// A point of a line as a car on it would find it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Step {
    /// Meters in the AI nodes' frame.
    pub p: [f64; 2],
    pub node: usize,
    pub section: u16,
    /// Course distance, meters, rising along the walk past the lap line.
    pub d: f64,
    pub height: f64,
    pub road: bool,
    /// On the pit zone.
    pub pit: bool,
    /// To the nearest wall, m (at most 10).
    pub clear: f64,
    /// A wall between this point and the next.
    pub wall: bool,
}

fn point(p: [f64; 2], height: f64) -> CoursePoint {
    CoursePoint {
        x: (p[0] * UNIT).round() as i32,
        y: (height * UNIT).round() as i32,
        z: (-p[1] * UNIT).round() as i32,
    }
}

fn at(n: &AiNodeDef) -> [f64; 2] {
    [f64::from(n.x) / NODE, f64::from(n.z) / NODE]
}

fn apart(a: [f64; 2], b: [f64; 2]) -> f64 {
    libm::hypot(a[0] - b[0], a[1] - b[1])
}

/// A lap of `nodes` walked the way a car's section and distance follow it, in steps of two meters from the grid on:
/// where two roads cross, the grid is the one place whose height and section are known. The points are in the line's
/// order from its first node. None: the line does not pass the grid, or nothing to walk.
pub fn walk(c: &Course, walls: &WallIndex, nodes: &[AiNodeDef]) -> Option<Vec<Step>> {
    let samples = sample(nodes, true);
    let n = samples.len();
    let g = c.grid_slots.first()?;
    let (gp, gy) = ([f64::from(g[0]) / UNIT, -f64::from(g[2]) / UNIT], f64::from(g[1]) / UNIT);
    let from = c.nearest_section(CoursePoint { x: g[0], y: g[1], z: g[2] });
    let ground = c.probe(from, point(gp, gy + 1.5)).height;
    let gy = if ground == NO_ROAD { gy } else { f64::from(ground) / UNIT };
    let level = |s: &[f64; 2]| {
        let h = c.probe(from, point(*s, gy + 1.5)).height;
        h != NO_ROAD && (f64::from(h) / UNIT - gy).abs() < 3.0
    };
    let start = (0..n)
        .filter(|&k| apart(samples[k].p, gp) < 60.0 && level(&samples[k].p))
        .min_by(|&a, &b| apart(samples[a].p, gp).total_cmp(&apart(samples[b].p, gp)))?;
    let lap = f64::from(c.length) / UNIT;
    let mut out = vec![Step::default(); n];
    let (mut section, mut height) = (from, gy);
    let mut scratch = Vec::new();
    for j in 0..n {
        let k = (start + j) % n;
        let s = samples[k];
        let pt = point(s.p, height + 1.5);
        section = c.locate(section, pt);
        let hit = c.probe(section, pt);
        let road = hit.height != NO_ROAD;
        if road {
            height = f64::from(hit.height) / UNIT;
        }
        out[k] = Step {
            p: s.p,
            node: s.node,
            section,
            d: f64::from(c.track_distance(section, pt).0) / UNIT,
            height,
            road,
            pit: road && hit.zone & 2 != 0,
            clear: walls.clearance(s.p, height, 10.0, &mut scratch),
            wall: walls.crosses(s.p, samples[(k + 1) % n].p, height, &mut scratch),
        };
    }
    // rising distances: a step back by more than half a lap is the lap line
    for k in 1..n {
        let turns = ((out[k - 1].d - out[k].d) / lap).round();
        out[k].d += turns * lap;
    }
    Some(out)
}

/// Where each mark of line 4 lies on the walk of line 3: the nearest point, from mark 0 on each ahead of the one before,
/// so that a road beside the lane is not taken for it.
fn marks_on(way: &[Step], marks: &[AiNodeDef]) -> Option<Vec<usize>> {
    let n = way.len();
    let near = |from: usize, span: usize, p: [f64; 2]| {
        (0..span.min(n)).map(|j| from + j).min_by(|&a, &b| apart(way[a % n].p, p).total_cmp(&apart(way[b % n].p, p)))
    };
    let mut out = vec![near(0, n, at(marks.first()?))?];
    for w in marks.windows(2) {
        // (line 3 takes at most three times the straight way, and the samples are up to 2 m apart)
        let reach = (apart(at(&w[0]), at(&w[1])) * 3.0 + 40.0) as usize;
        out.push(near(*out.last()?, reach, at(&w[1]))?);
    }
    Some(out)
}

/// A pit lane made ready for GT2's rules.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lane {
    /// Line 3's walk (empty on a lane the install has) and, for each mark, the walk's point beside it.
    pub way: Vec<Step>,
    pub marks: Vec<usize>,
    /// The marks' course distances, m, rising past the lap line.
    pub at_m: Vec<f64>,
    /// The racing line stands in for line 3 outside the lane.
    pub spliced: bool,
    /// How far mark 1 was moved along the lane to lie in the pit zone and past its tight bends, m.
    pub entry_moved_m: f64,
    /// How far the entry (mark 0) begins before the disc's, and the slow part and the exit end before the disc's, m.
    pub moved_m: [f64; 3],
}

impl Lane {
    /// One line: where the lane is and what was done to it.
    pub fn summary(&self) -> String {
        let (a, b) = (self.at_m.first().copied().unwrap_or(0.0), self.at_m.last().copied().unwrap_or(0.0));
        let from_to = format!("pit lane from {a:.0} to {b:.0} m");
        if self.way.is_empty() {
            return from_to; // (the install's: not walked again)
        }
        let clear = self.between(0, self.marks.len() - 1).map(|s| s.clear).fold(10.0, f64::min);
        let moved = if self.entry_moved_m > 0.0 { format!(", entry moved {:.0} m on", self.entry_moved_m) } else { String::new() };
        let [from, slow, to] = self.moved_m.map(|m| format!("{m:.0} m"));
        let mut moved = moved;
        for (m, w) in self.moved_m.iter().zip([
            format!(", begins {from} earlier"),
            format!(", its slow part ends {slow} earlier"),
            format!(", ends {to} earlier"),
        ]) {
            moved += if *m > 0.0 { &w } else { "" };
        }
        let spliced = if self.spliced { ", the racing line round the rest" } else { "" };
        format!("{from_to}, at least {clear:.1} m from a wall{spliced}{moved}")
    }

    /// The points a car drives between marks `a` and `b`.
    pub fn between(&self, a: usize, b: usize) -> impl Iterator<Item = &Step> {
        let n = self.way.len().max(1);
        (self.marks[a]..=self.marks[b]).map(move |k| &self.way[k % n])
    }
}

/// Line 3 turned to start at its first node past the lap line, as GT2 reads its lines.
fn from_lap_line(c: &Course, way: &[Step], nodes: &mut [AiNodeDef]) {
    let lap = f64::from(c.length) / UNIT;
    let mut d = vec![0.0; nodes.len()];
    for s in way.iter().rev() {
        d[s.node] = s.d.rem_euclid(lap);
    }
    let drops: Vec<usize> = (1..d.len()).filter(|&k| d[k - 1] - d[k] > lap / 2.0).collect();
    if let [k] = drops[..] {
        nodes.rotate_left(k);
    }
}

/// Line 3 with its nodes from mark `a`'s (`earlier`: and the one before) to mark `b`'s points on the walk and the racing line
/// round the rest of the lap.
#[allow(clippy::too_many_arguments)]
fn splice(
    main: &[Step],
    racing: &[AiNodeDef],
    way: &[Step],
    line: &[AiNodeDef],
    a: usize,
    b: usize,
    lap: f64,
    earlier: bool,
) -> Vec<AiNodeDef> {
    let n = way.len();
    let first = (way[a % n].node + if earlier { line.len() - 1 } else { 0 }) % line.len();
    let last = (way[b % n].node + 1) % line.len();
    let mut lane = vec![line[first]];
    let mut k = first;
    while k != last {
        k = (k + 1) % line.len();
        lane.push(line[k]);
    }
    // (a straight from the lane's last node back to the racing line, and from the racing line to its first)
    if let Some(l) = lane.last_mut() {
        (l.kind, l.radius) = (0, 0);
    }
    let of = |node: usize| way.iter().find(|s| s.node == node).map_or(0.0, |s| s.d);
    let (from, to) = (of(last), of(first));
    let rest = (to - from).rem_euclid(lap);
    let mut round: Vec<(f64, AiNodeDef)> = Vec::new();
    for (j, r) in racing.iter().enumerate() {
        let d = main.iter().find(|s| s.node == j).map_or(0.0, |s| s.d);
        let ahead = (d - from).rem_euclid(lap);
        if ahead > 20.0 && ahead < rest - 20.0 {
            round.push((ahead, *r));
        }
    }
    round.sort_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((_, l)) = round.last_mut() {
        (l.kind, l.radius) = (0, 0);
    }
    lane.extend(round.into_iter().map(|x| x.1));
    lane
}

/// Line 3 with the wide arcs between the walk's points `a` and `b`, and 100 m before and after, as short straights.
fn without_wide_arcs(way: &[Step], line: &[AiNodeDef], a: usize, b: usize) -> Vec<AiNodeDef> {
    let n = way.len();
    let near: std::collections::BTreeSet<usize> = (a + n - 50..=b + n + 50).map(|k| way[k % n].node).collect();
    let mut out = Vec::new();
    for (k, l) in line.iter().enumerate() {
        let radius = f64::from(l.radius).abs() / NODE;
        if l.kind == 0 || radius <= WIDE_M || !near.contains(&k) {
            out.push(*l);
            continue;
        }
        let on: Vec<[f64; 2]> = way.iter().filter(|s| s.node == k).map(|s| s.p).collect();
        let step = ((8.0 * radius * OFF_ARC_M).sqrt() / 2.0).floor().max(1.0) as usize;
        let parts = on.len().div_ceil(step).max(1);
        for j in 0..parts {
            let p = on[j * on.len() / parts];
            let (x, z) = ((p[0] * NODE).round() as i32, (p[1] * NODE).round() as i32);
            let (x, z) = if j == 0 { (l.x, l.z) } else { (x, z) };
            out.push(AiNodeDef { kind: 0, radius: 0, x, z, ..*l });
        }
    }
    out
}

/// The walk's points at `m` meters.
fn ahead(m: f64) -> usize {
    (m / STEP_M) as usize
}

/// Line 3 with its nodes between the walk's points `a` and `b` that are closer to a wall than [`ROOM_M`] moved across
/// the lane to where there is that room, or the most. The ends of bends stay.
fn off_walls(c: &Course, walls: &WallIndex, way: &[Step], line: &[AiNodeDef], a: usize, b: usize) -> Vec<AiNodeDef> {
    let n = way.len();
    let mut out = line.to_vec();
    let mut scratch = Vec::new();
    let gentle = |l: &AiNodeDef| l.kind == 0 || f64::from(l.radius).abs() > 2.0 * BRAKE_M * NODE;
    for k in a.max(1)..=b {
        let (s, before) = (&way[k % n], &way[(k - 1) % n]);
        if s.node == before.node || s.clear >= ROOM_M || !gentle(&line[s.node]) || !gentle(&line[before.node]) {
            continue;
        }
        let q = way[(k + 1) % n].p;
        let d = apart(before.p, q).max(1e-6);
        let across = [(before.p[1] - q[1]) / d, (q[0] - before.p[0]) / d];
        let mut best = (s.clear, s.p);
        for i in 1..=40 {
            let by = f64::from((i + 1) / 2) * if i % 2 == 0 { 0.1 } else { -0.1 };
            let p = [s.p[0] + across[0] * by, s.p[1] + across[1] * by];
            let clear = walls.clearance(p, s.height, 10.0, &mut scratch);
            let road = c.probe(s.section, point(p, s.height + 1.5)).height != NO_ROAD;
            if road && !walls.crosses(s.p, p, s.height, &mut scratch) && clear > best.0 + 0.01 {
                best = (clear, p);
                if clear >= ROOM_M {
                    break;
                }
            }
        }
        let l = &mut out[s.node];
        (l.x, l.z) = ((best.1[0] * NODE).round() as i32, (best.1[1] * NODE).round() as i32);
    }
    out
}

/// Line 3 with the straights on the last [`HOLD_M`] before each of the tight bends between the walk's points `a` and
/// `b` as arcs of [`HOLD_RADIUS_M`].
fn held_back(way: &[Step], line: &[AiNodeDef], a: usize, b: usize) -> Vec<AiNodeDef> {
    let n = way.len();
    let tight = |k: usize| {
        let l = &line[way[k % n].node];
        (l.kind != 0 && f64::from(l.radius).abs() < EASE_M * NODE) || radius_over(way, k, EASE_SPAN_M) < EASE_M
    };
    let mut hold = vec![false; n];
    // (a bend that mark 0 lies in begins there: both Super Speedways' ways down off the banking)
    for k in (a..b).filter(|&k| tight(k) && (k == a || !tight(k - 1))) {
        for j in k.saturating_sub(ahead(HOLD_M)).max(a.saturating_sub(ahead(HOLD_M)))..k {
            hold[j % n] = true;
        }
    }
    let mut out = Vec::new();
    let mut k = 0;
    while k < n {
        let l = line[way[k].node];
        let end = (k..n).find(|&j| way[j].node != way[k].node).unwrap_or(n);
        let mut from = k;
        out.push(l);
        while l.kind == 0 && from < end {
            // the next stretch with one answer, in pieces
            let to = (from..end).find(|&j| hold[j] != hold[from]).unwrap_or(end);
            let parts = if hold[from] { (to - from).div_ceil(ahead(HOLD_SPAN_M)) } else { 1 };
            for i in 0..parts {
                let p = way[from + i * (to - from) / parts].p;
                let (x, z) = ((p[0] * NODE).round() as i32, (p[1] * NODE).round() as i32);
                let mut d = if hold[from] { AiNodeDef { kind: 1, radius: (HOLD_RADIUS_M * NODE) as i32, ..l } } else { l };
                if from + i == k {
                    out.pop();
                } else {
                    (d.x, d.z) = (x, z);
                }
                out.push(d);
            }
            from = to;
        }
        k = end;
    }
    out
}

/// Line 3 of course `id` with its mended nodes ([`MENDED`]); a mod's copy of a course goes as the course.
fn mended(id: &str, line: &[AiNodeDef]) -> Vec<AiNodeDef> {
    let id = id.split('~').next().unwrap_or(id);
    let mut out = line.to_vec();
    for m in MENDED.iter().filter(|m| m.course == id) {
        let near = |p: [f64; 2]| (0..line.len()).find(|&k| apart(at(&line[k]), p) < 1.0);
        let (Some(a), Some(b)) = (near(m.from), near(m.to)) else { continue };
        if a < b {
            let made = m.nodes.iter().map(|&(x, z, r, _)| {
                let of = |m: f64| (m * NODE).round() as i32;
                AiNodeDef { kind: 1, radius: of(r), x: of(x), z: of(z), ..line[a] }
            });
            out.splice(a + 1..b, made);
        }
    }
    out
}

/// How much slower than its radius says a car takes the arc from node `l`, km/h.
fn slower(id: &str, l: &AiNodeDef) -> u8 {
    let id = id.split('~').next().unwrap_or(id);
    let r = f64::from(l.radius).abs() / NODE;
    if l.kind == 0 {
        return 0;
    }
    let made = MENDED.iter().filter(|m| m.course == id).flat_map(|m| m.nodes);
    let made = made.filter(|n| apart([n.0, n.1], at(l)) < 0.1).map(|n| n.3).next();
    made.unwrap_or(if r < BEND_M { (SLOWER * r.sqrt()).round() as u8 } else { 0 })
}

/// Where the marks move for the lane's bends: the walk's points for mark 0, mark 1, the last but two and the last.
fn marks_to_bends(way: &[Step], on: &[usize]) -> [usize; 4] {
    let (n, m) = (way.len(), on.len());
    let bend = |k: usize, most: f64| radius(way, k) < most;
    // past the last tight bend before the first box and the 25 m to it
    let one = (on[1]..on[FIRST_BOX].saturating_sub(ahead(TO_BOX_M + 6.0))).rev().find(|&k| bend(k, TIGHT_M));
    let one = one.map_or(on[1], |k| k + 1);
    // before the first tight bend after the last box, which a car leaves half a meter on
    let slow = (on[LAST_BOX] + 3..on[m - 3]).find(|&k| bend(k, TIGHT_M)).map_or(on[m - 3], |k| k - 1);
    // a bend right after mark 0, where a car only then begins to slow for the lane: it begins before the bend
    let first = (on[0]..on[0] + ahead(40.0)).find(|&k| radius_over(way, k, EASE_SPAN_M) < EASE_M);
    let open = |k: usize| way[k % n].road && !way[k % n].wall && way[k % n].clear >= CLEAR_M + 0.5;
    let nought = first.map_or(on[0], |k| {
        let from = k.saturating_sub(ahead(HOLD_M)).min(on[0]);
        (from..on[0]).rev().take_while(|&k| open(k)).last().unwrap_or(on[0])
    });
    // an exit that runs on into the circuit's next corner ends well before it: GT2 drives its end flat out
    let zone = (on[LAST_BOX]..on[m - 1]).rev().find(|&k| way[k % n].pit).unwrap_or(on[m - 1]);
    let corner = (zone + ahead(400.0)..on[m - 1]).find(|&k| bend(k, BRAKE_M));
    let last = corner.map_or(on[m - 1], |k| (k - ahead(300.0)).max(on[m - 2] + 5));
    [nought, one, slow, last]
}

/// The pit lane of course `id`, whose lines 3 and 4 are the record's: made ready for GT2's rules in place, or why there is none.
pub fn lane(id: &str, c: &mut Course, headings: &dyn Fn(&mut [AiNodeDef], bool)) -> Result<Lane, String> {
    // (Route 5's way in begins inside an arc whose node lies before the dividing wall and whose racing line passes it on the
    // other side: there the pit's own line is kept from a node earlier on. Only where the lane is no good without)
    lane_from(id, c, headings, false).or_else(|why| lane_from(id, c, headings, true).map_err(|_| why))
}

fn lane_from(id: &str, c: &mut Course, headings: &dyn Fn(&mut [AiNodeDef], bool), earlier: bool) -> Result<Lane, String> {
    let (Some(mut line), Some(mut marks)) = (c.ai_lines[3].clone(), c.ai_lines[4].clone()) else {
        return Err("no pit line".into());
    };
    if c.point_to_point {
        return Err("not a lap".into());
    }
    let n = marks.len();
    if n < LAST_BOX + 4 || line.len() < 3 {
        return Err(format!("{n} marks on a line of {} nodes", line.len()));
    }
    let walls = WallIndex::new(c);
    line = mended(id, &line);
    headings(&mut line, true);
    let lap = f64::from(c.length) / UNIT;
    let walked = |c: &Course, line: &[AiNodeDef]| walk(c, &walls, line).ok_or("the line does not pass the grid");
    let mut way = walked(c, &line)?;
    from_lap_line(c, &way, &mut line);
    way = walked(c, &line)?;
    let mut on = marks_on(&way, &marks).ok_or("no marks")?;
    let outside = |way: &[Step], on: &[usize]| {
        let (a, b, n) = (on[0], on[on.len() - 1], way.len());
        (b + 1..a + n).any(|k| !way[k % n].road || way[k % n].wall)
    };
    let spliced = outside(&way, &on);
    if earlier && !spliced {
        return Err("its own line runs round the lap".into());
    }
    if spliced {
        let racing = c.ai_lines[6].clone().ok_or("no racing line")?;
        let main = walked(c, &racing)?;
        line = splice(&main, &racing, &way, &line, on[0], on[n - 1], lap, earlier);
        if line.len() > MAX_NODES {
            return Err(format!("a pit line of {} nodes", line.len()));
        }
        headings(&mut line, true);
        way = walked(c, &line)?;
        from_lap_line(c, &way, &mut line);
        headings(&mut line, true);
        way = walked(c, &line)?;
        on = marks_on(&way, &marks).ok_or("no marks")?;
    }
    let least = |way: &[Step], on: &[usize]| (on[0]..=on[n - 1]).map(|k| way[k % way.len()].clear).fold(10.0, f64::min);
    for step in 0..3 {
        let (a, b) = (on[0], on[n - 1]);
        let mut next = match step {
            0 => without_wide_arcs(&way, &line, a, b),
            1 => off_walls(c, &walls, &way, &line, a, b),
            _ => held_back(&way, &line, a, on[FIRST_BOX]),
        };
        if next == line {
            continue;
        }
        if next.len() > MAX_NODES {
            return Err(format!("a pit line of {} nodes", next.len()));
        }
        headings(&mut next, true);
        let w = walked(c, &next)?;
        let o = marks_on(&w, &marks).ok_or("no marks")?;
        // (a moved node may bend a span the other way)
        if step != 1 || least(&w, &o) >= least(&way, &on) {
            (line, way, on) = (next, w, o);
        }
    }
    // (the stretch over the lap line may be in pieces now: the line begins at the first past it again, or GT2's search takes
    // every place for one behind its last node)
    let first = line[0];
    from_lap_line(c, &way, &mut line);
    if line[0] != first {
        headings(&mut line, true);
        way = walked(c, &line)?;
        on = marks_on(&way, &marks).ok_or("no marks")?;
    }
    let len = way.len();
    // a mark's distance, as a car beside it has it: from its own place, in laps with the walk's
    let beside = |k: usize, p: [f64; 2]| {
        let s = &way[k % len];
        let d = f64::from(c.track_distance(s.section, point(p, s.height)).0) / UNIT;
        d + ((s.d - d) / lap).round() * lap + if k >= len { lap } else { 0.0 }
    };
    let mut at_m: Vec<f64> = on.iter().zip(&marks).map(|(&k, m)| beside(k, at(m))).collect();
    // mark 1 in the pit zone, where the player's car is taken over
    let mut entry_moved_m = 0.0;
    let mut k = on[1];
    while k < on[2] && !(way[k % len].pit && way[(k + len - 1) % len].pit) {
        k += 1;
    }
    // mark `m` on line 3 at the walk's point `k`; how far on that is
    let put = |marks: &mut [AiNodeDef], on: &mut [usize], at_m: &mut [f64], m: usize, k: usize| {
        let (p, was) = (way[k % len].p, at_m[m]);
        (on[m], at_m[m]) = (k, beside(k, p));
        (marks[m].x, marks[m].z) = ((p[0] * NODE).round() as i32, (p[1] * NODE).round() as i32);
        at_m[m] - was
    };
    if k != on[1] {
        entry_moved_m = put(&mut marks, &mut on, &mut at_m, 1, k);
    }
    // the marks that lie wrong for the lane's bends
    let mut moved = marks_to_bends(&way, &on);
    // (GT2 counts the lane from the half lap on)
    moved[0] = (moved[0]..=on[0]).find(|&k| beside(k, way[k % len].p) > lap / 2.0 + 5.0).unwrap_or(on[0]);
    let mut moved_m = [0.0; 3];
    for (j, (m, to)) in [0, 1, n - 3, n - 1].into_iter().zip(moved).enumerate() {
        if to != on[m] {
            let by = put(&mut marks, &mut on, &mut at_m, m, to);
            match j {
                0 => moved_m[0] = -by,
                1 => entry_moved_m += by,
                _ => moved_m[j - 1] = -by,
            }
        }
    }
    // (mark 2, the end of the braking for the lane, comes after)
    if at_m[2] < at_m[1] + 1.0 {
        let to = on[1] + 1;
        put(&mut marks, &mut on, &mut at_m, 2, to);
    }
    // GT2 counts the half lap after the lap line on from the half before it, and the lane must end inside (GT3's and
    // GT4's Super Speedway: the exit road runs on to the back straight, where the last mark lies past the middle)
    let until = lap * 1.5 - 30.0;
    let mut k = on[n - 1];
    if at_m[n - 1] > until {
        k = (on[n - 2]..k).rev().find(|&k| beside(k, way[k % len].p) <= until).unwrap_or(k);
        moved_m[2] = -put(&mut marks, &mut on, &mut at_m, n - 1, k);
    }
    if at_m[0] <= lap / 2.0 || at_m[n - 1] > until {
        return Err(format!("from {:.0} to {:.0} m: not within half a lap of the line", at_m[0], at_m[n - 1]));
    }
    let l = Lane { way, marks: on, at_m, spliced, entry_moved_m, moved_m };
    if let Some(why) = fault(&l) {
        return Err(why);
    }
    // what GT2's loader would look for: each node's section and distance
    let unit = |m: f64| (m.rem_euclid(lap) * UNIT).round() as i32;
    let mut first = vec![(0u16, 0i32); line.len()];
    for s in l.way.iter().rev() {
        first[s.node] = (s.section, unit(s.d));
    }
    let four = l.marks.iter().zip(&l.at_m).map(|(&k, &d)| (l.way[k % len].section, unit(d))).collect();
    let mut slower = vec![0u8; line.len()];
    for k in l.marks[0]..=l.marks[n - 1] {
        let j = l.way[k % len].node;
        slower[j] = self::slower(id, &line[j]);
    }
    c.pit_nodes = Some(PitNodes { at: [first, four], slower });
    c.ai_lines[3] = Some(line);
    c.ai_lines[4] = Some(marks);
    Ok(l)
}

/// The radius of the bend at point `k` of a walk (a multiple of its length on is the same point), m, over 8 m either way.
pub fn radius(way: &[Step], k: usize) -> f64 {
    radius_over(way, k, 8.0)
}

/// [`radius`] over `span` meters either way: the bend a line of short straights makes is seen over several of them.
fn radius_over(way: &[Step], k: usize, span: f64) -> f64 {
    let n = way.len();
    let along = |from: usize, dir: usize| {
        let mut j = from;
        let mut m = 0.0;
        while m < span && (j + n * 2 - from % n) % n != n / 2 {
            let next = (j + dir) % n;
            m += apart(way[j % n].p, way[next].p);
            j = next;
        }
        way[j % n].p
    };
    let (a, b, c) = (along(k % n, n - 1), way[k % n].p, along(k % n, 1));
    let area = ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs();
    if area < 1e-6 { f64::MAX } else { apart(a, b) * apart(b, c) * apart(a, c) / (2.0 * area) }
}

/// What is wrong with a lane for GT2's rules (None: nothing).
pub fn fault(l: &Lane) -> Option<String> {
    let n = l.marks.len();
    // (GT4's Le Mans has the mark after the last box in it)
    if let Some(k) = (1..n).find(|&k| l.at_m[k] < l.at_m[k - 1] + if k == LAST_BOX + 1 { -0.5 } else { 0.5 }) {
        return Some(format!("mark {k} at {:.0} m comes before mark {} at {:.0} m", l.at_m[k], k - 1, l.at_m[k - 1]));
    }
    let way = |a, b| l.between(a, b);
    if let Some(s) = way(0, n - 1).find(|s| !s.road) {
        return Some(format!("no road at {:.0} m", s.d));
    }
    if let Some(s) = way(0, n - 1).find(|s| s.wall) {
        return Some(format!("a wall across it at {:.0} m", s.d));
    }
    if let Some(s) = way(0, n - 1).find(|s| s.clear < CLEAR_M) {
        return Some(format!("{:.1} m from a wall at {:.0} m", s.clear, s.d));
    }
    // a car's distance must rise along it, or it would pass a mark twice or never
    // (the walk goes round once: past its last point it is a lap on. Back on the road, the last part may step further on
    // round a hairpin, as the racing line's does there: Fuji's first corner, 25 m)
    let len = l.way.len();
    for k in l.marks[0]..l.marks[n - 1] {
        let (a, b) = (&l.way[k % len], &l.way[(k + 1) % len]);
        let most = if k >= l.marks[n - 2] { 40.0 } else { 12.0 };
        if (k + 1) % len != 0 && !(-0.5..=most).contains(&(b.d - a.d)) {
            return Some(format!("the distance jumps from {:.0} to {:.0} m", a.d, b.d));
        }
    }
    // GT2 gives the player's car back when it leaves the pit zone before its box
    if let Some(s) = way(1, LAST_BOX).skip(1).find(|s| !s.pit) {
        return Some(format!("no pit zone at {:.0} m", s.d));
    }
    if l.at_m[FIRST_BOX] - l.at_m[2] < TO_BOX_M - INTO_ZONE_M && l.at_m[FIRST_BOX] - l.at_m[1] < TO_BOX_M {
        return Some("its first box is at the entry".into());
    }
    None
}

#[cfg(test)]
mod tests;
