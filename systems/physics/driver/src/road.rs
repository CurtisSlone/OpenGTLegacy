//! The road as the game's own driver knows it: a line of the game's own between the road's edges, worked out once
//! when a race loads from the course's main line, the road's surface and its walls. Meters, the physics frame (x, y).

use course::course::{Course, CoursePoint};
use course::line_check::WallIndex;

use profile_classic::ai::lines::AiLines;
use profile_classic::classic::ClassicTables;
use profile_classic::components::race::AiLine;

/// The distance between two stations, about.
pub const STEP_M: f64 = 2.5;
/// How far to each side the road is looked at.
const OUT_M: f64 = 14.0;
/// The game's line keeps its middle this far from the road's end and from a wall, and this near to the course's line.
const FROM_EDGE_M: f64 = 1.3;
const FROM_WALL_M: f64 = 1.9;
const FROM_LINE_M: f64 = 6.0;
/// How many places each way say whether the road is paved here.
const NEAR: isize = 30;
/// An open course's road goes on straight before its line's start and after its end.
const BEFORE_M: f64 = 150.0;
const AFTER_M: f64 = 400.0;
/// Course units in a meter.
const UNIT: f64 = 65536.0;

pub type P2 = [f64; 2];

pub fn sub(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}

pub fn dot(a: P2, b: P2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

pub fn len(a: P2) -> f64 {
    dot(a, a).sqrt()
}

/// A quarter turn to the left.
pub fn left(a: P2) -> P2 {
    [-a[1], a[0]]
}

/// One place of the line.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Station {
    pub p: P2,
    /// The way of the line here, length 1.
    pub way: P2,
    /// Along the line from its first station.
    pub s: f64,
    /// 1 / m, left positive.
    pub bend: f64,
    /// From the line to the road's end and to the first wall: to the left, to the right.
    pub edge: [f64; 2],
    pub wall: [f64; 2],
    /// Where the course's own line is, to the left.
    pub main: f64,
    /// The road's height, and how it rises: along the line and to the left.
    pub height: f64,
    pub rise: [f64; 2],
    /// 1 / m: a hollow is positive, a crest negative.
    pub hollow: f64,
    pub surface: u8,
    /// The course distance, m.
    pub distance: f64,
}

/// The line all cars of a race drive, and the room beside it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Road {
    pub at: Vec<Station>,
    pub closed: bool,
    /// Along the line, once round (an open course: from end to end).
    pub length: f64,
    /// The course's length by its own distances.
    pub course_length: f64,
}

/// Where something is on the line.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Place {
    pub k: usize,
    pub s: f64,
    /// To the left of the line.
    pub n: f64,
}

impl Road {
    /// None: a course without a line.
    pub fn of(course: &Course, lines: &AiLines, t: &ClassicTables) -> Option<Road> {
        let line =
            [AiLine::Main, AiLine::Line0, AiLine::Passing1, AiLine::Passing2].into_iter().find(|l| lines.has(*l))?;
        let closed = !course.point_to_point;
        let base = base_line(lines, t, line, closed)?;
        let n = base.len();
        if n < 16 {
            return None;
        }
        let ways = ways(&base.iter().map(|b| b.0).collect::<Vec<_>>(), closed);
        let walls = WallIndex::new(course);
        let mut scratch = Vec::new();
        let mut hint = course.section_at(gt2_distance(base[0].1));
        let mut height = None::<f64>;
        // what the line itself lies on
        let mut under = Vec::with_capacity(n);
        for (k, (p, d)) in base.iter().enumerate() {
            if k > 0 && len(sub(*p, base[k - 1].0)) > 3.0 * STEP_M {
                height = None;
            }
            if height.is_none() {
                hint = course.section_at(gt2_distance(*d));
            }
            let up = height.map_or(100.0, |h| h + 1.5);
            let mut on = probe(course, hint, *p, up);
            if on.surface == 7 {
                on = probe(course, hint, *p, up + 50.0);
            }
            hint = on.section;
            let here = if on.surface == 7 { height.unwrap_or(0.0) } else { f64::from(on.height) / UNIT };
            height = Some(here);
            under.push((on, here));
        }
        let mut seen = Vec::with_capacity(n);
        for (k, (p, _)) in base.iter().enumerate() {
            let side = left(ways[k]);
            let at = |m: f64| [p[0] + side[0] * m, p[1] + side[1] * m];
            let (mut on, here) = under[k];
            hint = on.section;
            // a line that cuts over the grass beside a bend: its road is the tarmac next to it
            let mut from = 0.0;
            if on.surface > 1 {
                let paved = (-NEAR..=NEAR).filter(|d| under[self::on(k, *d, n, closed)].0.surface <= 1).count();
                if paved as isize > NEAR {
                    let found = (1..=16).flat_map(|j| [0.5 * f64::from(j), -0.5 * f64::from(j)]).find_map(|m| {
                        let h = probe(course, hint, at(m), here + 2.5);
                        let beyond = probe(course, hint, at(m + m.signum()), here + 2.5);
                        (h.surface <= 1 && beyond.surface <= 1).then_some((m, h))
                    });
                    if let Some((m, h)) = found.filter(|(m, _)| !walls.crosses(*p, at(*m), here + 0.5, &mut scratch)) {
                        (from, on) = (m, h);
                    }
                }
            }
            // (tarmac and curb are one road, and so is what the line lies on round here: a dirt road is of several.
            // The pit lane is another)
            let mut kinds = [0isize; 8];
            for d in -NEAR..=NEAR {
                kinds[usize::from(under[self::on(k, d, n, closed)].0.surface & 7)] += 1;
            }
            let much = |s: u8| s != 7 && s != 6 && kinds[usize::from(s & 7)] * 4 > NEAR * 2;
            let road = |h: &course::course::ProbeHit| {
                (h.surface == on.surface
                    || much(h.surface)
                    || (h.surface <= 1 && (on.surface <= 1 || much(0) || much(1))))
                    && (h.zone & 2 == on.zone & 2)
            };
            let (mut wall, mut edge, mut beside) = ([OUT_M; 2], [OUT_M; 2], [here; 2]);
            for (i, sign) in [1.0, -1.0].into_iter().enumerate() {
                let at = |m: f64| at(from + sign * m);
                for j in 1..=(OUT_M * 2.0) as u32 {
                    let m = f64::from(j) * 0.5;
                    if walls.crosses(at(m - 0.5), at(m), here + 0.5, &mut scratch) {
                        wall[i] = m - 0.25;
                        edge[i] = edge[i].min(wall[i]);
                        break;
                    }
                    if edge[i] == OUT_M {
                        let h = probe(course, hint, at(m), here + 2.5);
                        if !road(&h) {
                            edge[i] = m - 0.25;
                        } else if j == 4 {
                            beside[i] = f64::from(h.height) / UNIT;
                        }
                    }
                }
            }
            // (the course's own line can be driven, over a curb's end or a corner of grass too)
            let near = from.abs() <= 2.0;
            let bank = if edge[0] > 2.0 && edge[1] > 2.0 { (beside[0] - beside[1]) / 4.0 } else { 0.0 };
            for (i, sign) in [1.0, -1.0].into_iter().enumerate() {
                wall[i] += sign * from;
                edge[i] += sign * from;
                if near {
                    edge[i] = edge[i].max(FROM_EDGE_M).min(wall[i]);
                }
            }
            seen.push(Seen { wall, edge, height: here, bank: bank.clamp(-0.6, 0.6), surface: on.surface });
        }
        // walls that begin between two stations (the nose of a divider), or stand across the way there
        for k in 0..if closed { n } else { n - 1 } {
            let j = (k + 1) % n;
            if len(sub(base[j].0, base[k].0)) > 3.0 * STEP_M {
                continue;
            }
            let at = |k: usize, m: f64| {
                let side = left(ways[k]);
                [base[k].0[0] + side[0] * m, base[k].0[1] + side[1] * m]
            };
            let height = (seen[k].height + seen[j].height) / 2.0 + 0.5;
            for (i, sign) in [1.0, -1.0].into_iter().enumerate() {
                let most = seen[k].wall[i].min(seen[j].wall[i]).min(FROM_LINE_M + 4.0);
                let found = (2..=(most * 2.0).max(0.0) as u32).map(|m| f64::from(m) * 0.5).find(|m| {
                    walls.crosses(at(k, sign * m), at(j, sign * m), height, &mut scratch)
                });
                if let Some(m) = found {
                    for k in [k, j] {
                        seen[k].wall[i] = seen[k].wall[i].min(m - 0.25);
                        seen[k].edge[i] = seen[k].edge[i].min(m - 0.25);
                    }
                }
            }
        }
        Some(lay(&base, &ways, &seen, closed, f64::from(course.length) / UNIT))
    }

    /// The station after `k`, and the one before.
    pub fn next(&self, k: usize) -> usize {
        if k + 1 < self.at.len() {
            k + 1
        } else if self.closed {
            0
        } else {
            k
        }
    }

    fn before(&self, k: usize) -> usize {
        if k > 0 {
            k - 1
        } else if self.closed {
            self.at.len() - 1
        } else {
            0
        }
    }

    /// From `a` on to `b` along the line, the short way round.
    pub fn ahead(&self, a: f64, b: f64) -> f64 {
        let d = b - a;
        if !self.closed {
            return d;
        }
        let d = d - (d / self.length).floor() * self.length;
        if d > self.length / 2.0 { d - self.length } else { d }
    }

    /// The station at `s`.
    pub fn station(&self, s: f64) -> usize {
        let n = self.at.len();
        let s = if self.closed { s - (s / self.length).floor() * self.length } else { s.clamp(0.0, self.length) };
        let mut k = ((s / self.length * n as f64) as usize).min(n - 1);
        while k + 1 < n && self.at[k + 1].s <= s {
            k += 1;
        }
        while k > 0 && self.at[k].s > s {
            k -= 1;
        }
        k
    }

    fn place(&self, k: usize, p: P2) -> Place {
        let a = &self.at[k];
        let to = sub(p, a.p);
        let along = dot(to, a.way);
        // (inside a bend the stations lie closer together)
        let n = dot(to, left(a.way));
        let on = along / (1.0 - a.bend * n).max(0.3);
        let mut s = a.s + on.clamp(-STEP_M * 2.0, STEP_M * 2.0);
        if self.closed && s < 0.0 {
            s += self.length;
        }
        // (the line bends away from the station's tangent)
        Place { k, s, n: n - a.bend * along * along / 2.0 }
    }

    /// Where `p` is, looked for from station `from`.
    pub fn near(&self, from: usize, p: P2) -> Place {
        let far = |k: usize| {
            let d = sub(p, self.at[k].p);
            dot(d, d)
        };
        let mut k = from.min(self.at.len() - 1);
        let mut best = far(k);
        loop {
            let (a, b) = (self.next(k), self.before(k));
            let (fa, fb) = (far(a), far(b));
            if fa < best && fa <= fb {
                (k, best) = (a, fa);
            } else if fb < best {
                (k, best) = (b, fb);
            } else {
                break;
            }
        }
        self.place(k, p)
    }

    /// Where `p` is, its course distance being `d` (m), looked for everywhere.
    pub fn find(&self, p: P2, d: f64) -> Place {
        let mut best = (f64::MAX, 0);
        for (k, a) in self.at.iter().enumerate() {
            let off = (a.distance - d).abs();
            let off = off.min((self.course_length - off).abs());
            let to = sub(p, a.p);
            let f = dot(to, to) + if off > 80.0 { 1e5 } else { 0.0 };
            if f < best.0 {
                best = (f, k);
            }
        }
        self.place(best.1, p)
    }
}

impl race::grid::GridRoad for Road {
    fn closed(&self) -> bool {
        self.closed
    }

    fn length(&self) -> f64 {
        self.length
    }

    fn point_at(&self, s: f64) -> race::grid::RoadPoint {
        let a = &self.at[self.station(s)];
        race::grid::RoadPoint { s: a.s, p: a.p, way: a.way, edge: a.edge, wall: a.wall, distance: a.distance }
    }

    fn place_of(&self, p: P2, distance: f64) -> (f64, f64) {
        let Place { s, n, .. } = self.find(p, distance);
        (s, n)
    }
}

struct Seen {
    wall: [f64; 2],
    edge: [f64; 2],
    height: f64,
    bank: f64,
    surface: u8,
}

fn gt2_distance(m: f64) -> classic_core::units::CourseDistanceQ {
    classic_core::units::CourseDistanceQ((m.max(0.0) * UNIT) as i32)
}

fn probe(course: &Course, hint: u16, p: P2, height: f64) -> course::course::ProbeHit {
    let at = CoursePoint { x: (p[0] * UNIT) as i32, y: (height * UNIT) as i32, z: -((p[1] * UNIT) as i32) };
    course.probe(hint, at)
}

/// The course's line as places the same way apart, each with its course distance (m).
fn base_line(lines: &AiLines, t: &ClassicTables, line: AiLine, closed: bool) -> Option<Vec<(P2, f64)>> {
    let l = lines.get(line)?;
    let nodes = l.nodes.get(..l.count)?;
    let (first, last) = (nodes.first()?.distance.0, nodes.last()?.distance.0);
    let length = lines.course_length.0;
    if length <= 0 {
        return None;
    }
    let (from, to) = if closed { (0, length) } else { (first, last) };
    let mut raw: Vec<(P2, f64)> = Vec::new();
    let (mut d, mut j) = (from, 0usize);
    while d < to {
        while j < l.count && nodes[j].distance.0 <= d {
            j += 1;
        }
        if let Some((x, y)) = lines.point(t, line, j, d) {
            let p = [f64::from(x) / 4096.0, f64::from(y) / 4096.0];
            if raw.last().is_none_or(|q| len(sub(p, q.0)) > 0.3) {
                raw.push((p, f64::from(d) / UNIT));
            }
        }
        d = d.saturating_add(1 << 16);
    }
    if raw.len() < 16 {
        return None;
    }
    if closed {
        while raw.len() > 16 && len(sub(raw[raw.len() - 1].0, raw[0].0)) < 0.3 {
            raw.pop();
        }
        raw.push((raw[0].0, f64::from(length) / UNIT));
    } else {
        let n = raw.len();
        let way = |a: P2, b: P2| {
            let w = sub(b, a);
            let l = len(w).max(1e-6);
            [w[0] / l, w[1] / l]
        };
        let (b, e) = (way(raw[0].0, raw[3].0), way(raw[n - 4].0, raw[n - 1].0));
        let (p, q) = (raw[0], raw[n - 1]);
        raw.insert(0, ([p.0[0] - b[0] * BEFORE_M, p.0[1] - b[1] * BEFORE_M], p.1 - BEFORE_M));
        raw.push(([q.0[0] + e[0] * AFTER_M, q.0[1] + e[1] * AFTER_M], q.1 + AFTER_M));
    }
    let total: f64 = raw.windows(2).map(|w| len(sub(w[1].0, w[0].0))).sum();
    let n = ((total / STEP_M) as usize).max(16);
    let step = total / n as f64;
    let (mut out, mut k, mut gone) = (Vec::with_capacity(n), 0, 0.0);
    for i in 0..n {
        let want = i as f64 * step;
        while k + 2 < raw.len() && gone + len(sub(raw[k + 1].0, raw[k].0)) < want {
            gone += len(sub(raw[k + 1].0, raw[k].0));
            k += 1;
        }
        let (a, b) = (raw[k], raw[k + 1]);
        let f = ((want - gone) / len(sub(b.0, a.0)).max(1e-9)).clamp(0.0, 1.0);
        out.push(([a.0[0] + (b.0[0] - a.0[0]) * f, a.0[1] + (b.0[1] - a.0[1]) * f], a.1 + (b.1 - a.1) * f));
    }
    Some(out)
}

/// Station `k + by`, kept inside.
fn on(k: usize, by: isize, n: usize, closed: bool) -> usize {
    let j = k as isize + by;
    if closed { j.rem_euclid(n as isize) as usize } else { j.clamp(0, n as isize - 1) as usize }
}

fn ways(p: &[P2], closed: bool) -> Vec<P2> {
    let n = p.len();
    (0..n)
        .map(|k| {
            let w = sub(p[on(k, 1, n, closed)], p[on(k, -1, n, closed)]);
            let l = len(w).max(1e-6);
            [w[0] / l, w[1] / l]
        })
        .collect()
}

/// The game's line between the road's edges: the one that bends least, held near the course's.
fn lay(base: &[(P2, f64)], ways: &[P2], seen: &[Seen], closed: bool, course_length: f64) -> Road {
    let n = base.len();
    let room = |k: usize, i: usize| (seen[k].edge[i] - FROM_EDGE_M).min(seen[k].wall[i] - FROM_WALL_M).min(FROM_LINE_M);
    // (the narrowest within 7.5 m each way: a car has a length)
    let bounds: Vec<[f64; 2]> = (0..n)
        .map(|k| {
            let least = |i: usize| (-3..=3).map(|d| room(on(k, d, n, closed), i)).fold(f64::MAX, f64::min);
            let (hi, lo) = (least(0), -least(1));
            if lo > hi { [(lo + hi) / 2.0; 2] } else { [lo, hi] }
        })
        .collect();
    let side: Vec<P2> = ways.iter().map(|w| left(*w)).collect();
    let mut off = vec![0.0f64; n];
    for (k, o) in off.iter_mut().enumerate() {
        *o = 0.0f64.clamp(bounds[k][0], bounds[k][1]);
    }
    let place = |k: usize, o: f64| [base[k].0[0] + side[k][0] * o, base[k].0[1] + side[k][1] * o];
    // the coarse line first: each round looks at places `by` stations apart
    for (by, rounds) in [(16usize, 60), (8, 80), (4, 120), (2, 120), (1, 80)] {
        if n / by < 8 {
            continue;
        }
        let picks: Vec<usize> = (0..n).step_by(by).collect();
        let m = picks.len();
        let mut p: Vec<P2> = picks.iter().map(|&k| place(k, off[k])).collect();
        for _ in 0..rounds {
            for i in 0..m {
                if !closed && (i < 2 || i + 2 >= m) {
                    continue;
                }
                let q = |d: isize| p[on(i, d, m, closed)];
                let (a, b, c, d) = (q(-2), q(-1), q(1), q(2));
                let k = picks[i];
                let want = [(4.0 * (b[0] + c[0]) - a[0] - d[0]) / 6.0, (4.0 * (b[1] + c[1]) - a[1] - d[1]) / 6.0];
                let o = dot(sub(want, base[k].0), side[k]);
                // (over-relaxed: the long waves settle slowly)
                let o = (off[k] + 1.5 * (o - off[k])).clamp(bounds[k][0], bounds[k][1]);
                off[k] = o;
                p[i] = place(k, o);
            }
        }
        if by > 1 {
            for i in 0..m {
                let (a, b) = (picks[i], if i + 1 < m { picks[i + 1] } else if closed { picks[0] + n } else { break });
                for k in a + 1..b.min(if closed { n } else { b }) {
                    let f = (k - a) as f64 / (b - a) as f64;
                    let v = off[a] + (off[b % n] - off[a]) * f;
                    off[k] = v.clamp(bounds[k][0], bounds[k][1]);
                }
            }
        }
    }
    let p: Vec<P2> = (0..n).map(|k| place(k, off[k])).collect();
    let way = self::ways(&p, closed);
    let mut s = vec![0.0; n];
    for k in 1..n {
        s[k] = s[k - 1] + len(sub(p[k], p[k - 1]));
    }
    let length = if closed { s[n - 1] + len(sub(p[0], p[n - 1])) } else { s[n - 1] };
    let mean = |v: &[f64], k: usize, by: isize| {
        (-by..=by).map(|d| v[on(k, d, n, closed)]).sum::<f64>() / (2 * by + 1) as f64
    };
    let gap = |a: usize, b: usize| len(sub(p[b], p[a])).max(0.2);
    let bend: Vec<f64> = (0..n)
        .map(|k| {
            let (a, b) = (on(k, -1, n, closed), on(k, 1, n, closed));
            if a == k || b == k {
                return 0.0;
            }
            let (u, v) = (sub(p[k], p[a]), sub(p[b], p[k]));
            libm::atan2(u[0] * v[1] - u[1] * v[0], dot(u, v)) / ((gap(a, k) + gap(k, b)) / 2.0)
        })
        .collect();
    let tall: Vec<f64> = seen.iter().map(|x| x.height).collect();
    let bank: Vec<f64> = seen.iter().map(|x| x.bank).collect();
    let even: Vec<f64> = (0..n).map(|k| mean(&tall, k, 3)).collect();
    let at = (0..n)
        .map(|k| {
            let (a, b) = (on(k, -4, n, closed), on(k, 4, n, closed));
            let run = 4.0 * STEP_M;
            let hollow = if a == b || (!closed && (k < 8 || k + 8 > n)) {
                0.0
            } else {
                (even[a] + even[b] - 2.0 * even[k]) / (run * run)
            };
            Station {
                p: p[k],
                way: way[k],
                s: s[k],
                bend: mean(&bend, k, 1),
                edge: [seen[k].edge[0] - off[k], seen[k].edge[1] + off[k]],
                wall: [seen[k].wall[0] - off[k], seen[k].wall[1] + off[k]],
                main: -off[k],
                height: even[k],
                rise: [(even[b] - even[a]) / (2.0 * run), mean(&bank, k, 2)],
                hollow: hollow.clamp(-0.02, 0.02),
                surface: seen[k].surface,
                distance: base[k].1,
            }
        })
        .collect();
    Road { at, closed, length, course_length }
}

engine_storage::keep!(Place { k, s, n });

#[cfg(test)]
pub mod tests;
