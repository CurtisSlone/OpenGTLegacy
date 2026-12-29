//! What the computer driver does in a race, counted: lap times, spins, cars put back, every contact
//! between two cars with who hit whom and how hard, every pass, and the room beside the line. It changes nothing.

use physics::RaceParts;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use game::events::book::Book;
use game::events::programs::{self, OwnEvent, Programs};
use game::events::title;
use game::difficulty::{Difficulty, table};
use game::drivers::{Choice, Dealt, Mix};
use game::garage::Garage;
use game::mixed::data::{Pool, PoolCar, Profile};
use game::mixed::entry::Maker;
use game::mixed::kit::{self, Makers};
use game::mixed::pick::{Dice, Wants};
use game::mixed::rivals::{self, lap_with};
use game::mixed::{Rival, title as fields};
use game::race::{DriveRequest, EventCode, RaceMode, RaceSession};
use ovol::models::records::event::Event;
use physics::PhysicsModel;
use physics::choice::Level;
use profile_classic::components::race::AiLine;
use race::components::RaceState;
use profile_classic::course::{Course, CoursePoint};

use crate::standing::{Act, Acting};
use crate::titles::{controls, on_dirt_tires};
use crate::{Ctx, Res, leagues};

/// Two cars of a pair touch again only after this long apart, s.
const APART_S: f64 = 1.0;
/// A pass counts when the car has been this far ahead (m) for this long (s).
const AHEAD_M: f64 = 5.0;
const AHEAD_S: f64 = 1.0;
/// How far apart the stations of the road are measured, m, and how far out.
const STATION_M: f64 = 5.0;
const OUT_M: f64 = 25.0;

/// The profile a level's fields are drawn for and its name.
pub fn profile(l: Level) -> Profile {
    if l == Level::Classic { Profile::Classic } else { Profile::Modern }
}

/// The level an own event's league races on.
fn league_level(id: &str) -> Level {
    if id.contains("-open-") {
        Level::Classic
    } else if id.contains("-pro-") {
        Level::Professional
    } else if id.contains("-master-") {
        Level::Master
    } else {
        Level::Amateur
    }
}

/// One car's moment, in the physics' meters.
#[derive(Clone, Copy, Default)]
struct Now {
    p: [f64; 2],
    v: [f64; 2],
    f: [f64; 2],
    /// Progress since the start, m.
    far: f64,
    brake: f64,
    radius: f64,
}

fn dot(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

fn sub(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

fn fp(v: i32) -> f64 {
    f64::from(v) / 4096.0
}

/// The road beside the main line each [`STATION_M`]: from the line to the first wall and to the end of the road, left and
/// right, m.
pub struct Road {
    pub walls: Vec<[f64; 2]>,
    pub edge: Vec<[f64; 2]>,
    /// The line's radius there (0: straight).
    pub radius: Vec<f64>,
    pub length: f64,
}

impl Road {
    pub fn of(course: &Course, lines: &profile_classic::ai::lines::AiLines, t: &profile_classic::classic::ClassicTables) -> Option<Road> {
        let line = [AiLine::Main, AiLine::Passing1].into_iter().find(|l| lines.has(*l))?;
        let l = lines.get(line)?;
        let length = f64::from(lines.course_length.0) / 65536.0;
        let index = course::line_check::WallIndex::new(course);
        let mut r = Road { walls: Vec::new(), edge: Vec::new(), radius: Vec::new(), length };
        let mut scratch = Vec::new();
        for k in 0..(length / STATION_M) as usize {
            let d = (k as f64 * STATION_M * 65536.0) as i32;
            let j = l.nodes[..l.count].iter().position(|n| n.distance.0 > d).unwrap_or(0);
            let (Some(a), Some(b)) = (lines.point(t, line, j, d), lines.point(t, line, j, d.wrapping_add(1 << 16))) else {
                r.walls.push([0.0; 2]);
                r.edge.push([0.0; 2]);
                r.radius.push(0.0);
                continue;
            };
            let way = sub([fp(b.0), fp(b.1)], [fp(a.0), fp(a.1)]);
            let len = way[0].hypot(way[1]).max(1e-6);
            let left = [-way[1] / len, way[0] / len];
            let from = l.node((j + l.count - 1) % l.count);
            let probe = |p: [f64; 2]| {
                let c = CoursePoint { x: (p[0] * 65536.0) as i32, y: 0x64_0000, z: -(p[1] * 65536.0) as i32 };
                course.probe(from.section as u16, c)
            };
            let p = [fp(a.0), fp(a.1)];
            let on = probe(p);
            let y = if on.surface == 7 { fp(from.height.0) } else { f64::from(on.height) / 65536.0 } + 0.5;
            // (tarmac and curb are one road; else what the line lies on)
            let road = |s: u8| s == on.surface || (s <= 1 && on.surface <= 1);
            let (mut wall, mut edge) = ([OUT_M; 2], [OUT_M; 2]);
            for (side, sign) in [1.0, -1.0].into_iter().enumerate() {
                let at = |m: f64| [p[0] + left[0] * sign * m, p[1] + left[1] * sign * m];
                for i in 1..=(OUT_M * 2.0) as u32 {
                    let m = f64::from(i) * 0.5;
                    if index.crosses(at(m - 0.5), at(m), y, &mut scratch) {
                        wall[side] = m - 0.25;
                        edge[side] = edge[side].min(m - 0.25);
                        break;
                    }
                    if edge[side] == OUT_M && !road(probe(at(m)).surface) {
                        edge[side] = m - 0.25;
                    }
                }
            }
            r.walls.push(wall);
            r.edge.push(edge);
            r.radius.push(fp(from.radius));
        }
        Some(r)
    }

    fn at(&self, d: f64) -> Option<usize> {
        (!self.edge.is_empty()).then(|| ((d.max(0.0) / STATION_M) as usize).min(self.edge.len() - 1))
    }
}

/// A contact: its row, the two cars, when, their speeds before, and whether each has spun since.
type Contact = (String, [usize; 2], f64, [f64; 2], [bool; 2]);

/// What a race left behind.
#[derive(Default)]
struct Told {
    cars: String,
    touches: String,
    passes: String,
    lost: String,
    /// The own driver's spins and cars put back, each with the 5 seconds before.
    spins: String,
    race: String,
}

/// A contact's kind, from where the two were just before it.
fn kind(a: &Now, b: &Now, half: [f64; 2]) -> (&'static str, f64, bool) {
    // (a behind b; `half`: a's length ahead of its center, b's behind it)
    let left = [-a.f[1], a.f[0]];
    let rel = sub(b.p, a.p);
    let (along, across) = (dot(rel, a.f), dot(rel, left));
    let closing = sub(a.v, b.v);
    let (slow, turned) = (b.v[0].hypot(b.v[1]), dot(a.f, b.f) < 0.707);
    let reach = half[0] + half[1];
    let (on, over) = (dot(closing, a.f), dot(closing, left) * across.signum());
    let into = if along > 0.8 * reach { on } else if along > 0.35 * reach { on.max(over) } else { over };
    let what = if slow < 5.0 {
        "stopped"
    } else if turned {
        "turned"
    } else if along > 0.8 * reach {
        "rear"
    } else if along > 0.35 * reach {
        "quarter"
    } else {
        "side"
    };
    (what, into, across > 0.0)
}

/// Race `s` driven to its end.
#[allow(clippy::too_many_lines)]
#[allow(clippy::too_many_arguments)]
fn watch(s: &mut RaceSession, c: &Ctx, key: &str, ids: &[String], pace: &[f64], minutes: f64, act: Option<Act>, gt2: bool) -> Told {
    let mut acting = Acting::default();
    acting.gt2 = gt2;
    s.model.set_autopilot(true);
    let n = s.model.cars().len();
    let k = s.draw.frame.map_or(1.0, |m| f64::from(m[0][0]));
    let laps = s.laps;
    let w = s.model.world();
    let length = f64::from(w.race.timing.length.0) / 65536.0;
    // (GT2's box: ahead of the center of gravity, behind it, and half its width)
    let half: Vec<f64> = w.cars.spec.rows.iter().map(|r| fp(r.geometry.box_half_length.0)).collect();
    let rear: Vec<f64> = w.cars.spec.rows.iter().map(|r| fp(r.geometry.box_half_width.0)).collect();
    let wide: Vec<f64> = w.cars.spec.rows.iter().map(|r| fp(i32::from(r.geometry.frontal_width.0 as i16))).collect();
    let road = w.race.course.clone().and_then(|r| Road::of(&r, &w.race.ai_lines, &c.data.tables.classic));
    let mut told = Told::default();
    let mut was = vec![Now::default(); n];
    let (mut spins, mut puts, mut walls, mut behind) = (vec![0; n], vec![0; n], vec![0; n], vec![[0.0f64; 2]; n]);
    let (mut spun, mut hit) = (vec![-9.0f64; n], vec![-9.0f64; n]);
    // per pair: the last contact, who is ahead, and since when the other has been
    let mut touched: BTreeMap<(usize, usize), f64> = BTreeMap::new();
    let mut lead: BTreeMap<(usize, usize), (bool, Option<f64>)> = BTreeMap::new();
    // contacts whose outcome is still to be seen: the row, the cars, when, their speeds before
    let mut open: Vec<Contact> = Vec::new();
    let mut trail = vec![std::collections::VecDeque::<String>::new(); n];
    let mut lapped: Vec<Vec<f64>> = vec![Vec::new(); n];
    let mut lap_at = vec![(1i16, 0.0f64); n];
    let (mut last, mut resets, mut ticks, mut spent) = (0.0f64, 0, 0u32, 0.0f64);
    let mut hits = [0u32; 6];
    // GT2's "lost" state (code 4, 80 degrees off the point it aims at): whether each car is in it, and since when
    let mut lost = vec![None::<(f64, String)>; n];
    let mut lost_n = [0u32; 2];
    // the pits: each car's state and request a tick ago, its entries asked for and not (after a wall), and the tires' grip
    // from wear, most and least
    let mut pit_was = vec![(RaceState::Racing, false); n];
    let (mut pit_asked, mut pit_wall, mut grip) = (vec![0u32; n], vec![0u32; n], vec![[0i32, i32::MAX]; n]);
    while s.model.race().clock < minutes * 60.0 && ticks < (minutes * 60.0 * 130.0) as u32 {
        ticks += 1;
        if let Some(a) = act {
            acting.step(a, s.model.world_mut(), last);
        }
        let from = std::time::Instant::now();
        s.model.tick(&[physics::DriverInput::default()]);
        spent += from.elapsed().as_secs_f64();
        let t = s.model.race().clock;
        let dt = (t - last).max(0.0);
        last = t;
        let back = s.model.ai_resets();
        let w = s.model.world();
        let now: Vec<Now> = (0..n)
            .map(|i| {
                let (b, l) = (&w.cars.body.rows[i], &w.cars.laps.rows[i]);
                let h = f64::from(b.heading.0) / 4096.0 * std::f64::consts::TAU;
                let d = f64::from(w.cars.progress.rows[i].distance.0) / 65536.0;
                let done = f64::from(l.lap - i16::from(l.backward_over_line)) - 1.0;
                let st = &w.cars.ai.rows[i];
                let radius = w.race.ai_lines.get(st.line).map_or(0.0, |l| fp(l.node((usize::from(st.next_node) + l.count - 1) % l.count).radius));
                Now {
                    p: [fp(b.position.x.0), fp(b.position.y.0)],
                    v: [fp(b.velocity.x.0), fp(b.velocity.y.0)],
                    f: [-h.sin(), h.cos()],
                    far: done * length + d,
                    brake: fp(w.cars.control.rows[i].brake.0.into()),
                    radius,
                }
            })
            .collect();
        if ticks == 1 {
            was = now;
            continue;
        }
        let speed = |a: &Now| a.v[0].hypot(a.v[1]);
        let racing = |i: usize| w.cars.laps.rows[i].finish_time.is_none();
        let mut sliding = vec![false; n];
        let mut put = vec![false; n];
        for i in 0..n {
            let a = &now[i];
            let moved = sub(a.p, was[i].p);
            put[i] = back > resets && moved[0].hypot(moved[1]) > 5.0;
            puts[i] += u32::from(put[i]);
            let slide = if speed(a) > 3.0 { (dot(a.v, a.f) / speed(a)).clamp(-1.0, 1.0).acos().to_degrees() } else { 0.0 };
            sliding[i] = slide > 45.0;
            let d = computer_driver::drivers_of(&w.race.drivers).filter(|d| d.cars.len() == n);
            if let Some(d) = d {
                if ticks % if act.is_some() { 6 } else { 12 } == 0 {
                    let (x, m) = (d.seen[i], d.cars[i].me);
                    let near = (0..n).filter(|j| if act.is_some() && i != 0 { *j == 0 } else { *j != i }).map(|j| (d.road.ahead(x.place.s, d.seen[j].place.s), d.seen[j].place.n, d.seen[j].on, d.seen[j].slows)).min_by(|a, b| a.0.abs().total_cmp(&b.0.abs())).unwrap_or_default();
                    let c = &w.cars.contacts.rows[i];
                    trail[i].push_back(format!("[{t:.1} s{:.0} n{:.1} a{:.1} to{:.1} v{:.0} p{:.0} e{:.0}/{:.0} b{:.0} tu{:.0} th{:.1} br{:.1} w{}{} near{:.1}/{:.1}/{:.1}/{:.0} {} h{:.1}]", x.place.s, x.place.n, m.across, m.traffic.to,
                        x.on, d.cars[i].plan.at(&d.road, x.place.s), d.road.at[x.place.k].edge[0], d.road.at[x.place.k].edge[1],
                        if d.road.at[x.place.k].bend.abs() > 1e-3 { 1.0 / d.road.at[x.place.k].bend } else { 0.0 }, x.turned.to_degrees(), fp(w.cars.control.rows[i].throttle.0.into()),
                        fp(w.cars.control.rows[i].brake.0.into()), c.wall_result, if c.car { "C" } else { "" }, near.0, near.1, near.2, near.3, &format!("{:?}", m.doing)[..2], m.traffic.held));
                    if std::env::var("WATCHCAR").is_ok_and(|v| v == i.to_string()) {
                        println!("{}", trail[i].back().unwrap());
                    }
                    if trail[i].len() > 14 {
                        trail[i].pop_front();
                    }
                }
                if (slide > 60.0 && t > 3.0 && t - spun[i] > 2.0) || put[i] {
                    let _ = writeln!(told.spins, "{key}\t{t:.1}\t{i}\t{}\t{}\t{}", ids[i], if put[i] { "back" } else { "spin" }, trail[i].iter().cloned().collect::<Vec<_>>().join(" "));
                }
            }
            if slide > 60.0 && t > 3.0 {
                spins[i] += u32::from(t - spun[i] > 2.0);
                spun[i] = t;
            }
            let x = &w.cars.contacts.rows[i];
            if (x.wall || x.wall_result != 0) && speed(a) > 5.0 {
                walls[i] += u32::from(t - hit[i] > 2.0);
                hit[i] = t;
            }
            let st = &w.cars.ai.rows[i];
            if st.recovery.code() == 4 && racing(i) {
                if lost[i].is_none() {
                    let (dist, k1) = (w.cars.progress.rows[i].distance.0, usize::from(st.next_node));
                    let at = |m: i32| w.race.ai_lines.point(&c.data.tables.classic, st.line, k1, m);
                    let turned = at(dist).zip(at(dist.wrapping_add(2 << 16))).map_or(0.0, |(x, y)| {
                        let way = sub([fp(y.0), fp(y.1)], [fp(x.0), fp(x.1)]);
                        (dot(way, a.f) / way[0].hypot(way[1]).max(1e-6)).clamp(-1.0, 1.0).acos().to_degrees()
                    });
                    // (a car that neither slides nor points off its line is not lost)
                    let well = slide < 30.0 && turned < 60.0 && speed(a) > 5.0;
                    lost_n[usize::from(well)] += 1;
                    lost[i] = Some((t, format!("{key}\t{t:.1}\t{:.0}\t{i}\t{}\t{:.1}\t{slide:.0}\t{turned:.0}\t{:.0}\t{}", a.far.rem_euclid(length) / k, ids[i], speed(a), a.radius / k, u8::from(well))));
                }
            } else if let Some((from, row)) = lost[i].take() {
                let _ = writeln!(told.lost, "{row}\t{:.1}", t - from);
            }
            let rs = &w.cars.race_state.rows[i];
            if rs.state == RaceState::PitEntry && pit_was[i].0 == RaceState::Racing && i > 0 {
                *if pit_was[i].1 { &mut pit_asked[i] } else { &mut pit_wall[i] } += 1;
            }
            pit_was[i] = (rs.state, rs.pit_request);
            for g in w.cars.tires.rows[i].wear_grip.0 {
                let g = i32::from(g.0 as i16);
                grip[i] = [grip[i][0].max(g), grip[i][1].min(g)];
            }
            let lap = w.cars.laps.rows[i].lap;
            if lap > lap_at[i].0 {
                lapped[i].push(t - lap_at[i].1);
                lap_at[i] = (lap, t);
            }
        }
        resets = back;
        for i in 0..n {
            for j in i + 1..n {
                let (a, b) = (&now[i], &now[j]);
                let apart = sub(a.p, b.p);
                let both = w.cars.contacts.rows[i].car && w.cars.contacts.rows[j].car;
                if both && apart[0].hypot(apart[1]) < half[i].max(rear[i]) + half[j].max(rear[j]) + 0.5 {
                    let before = touched.insert((i, j), t).unwrap_or(-9.0);
                    if t - before > APART_S && racing(i) && racing(j) {
                        // the one behind is the one that hit
                        let ahead = dot(sub(was[j].p, was[i].p), was[i].f) - dot(sub(was[i].p, was[j].p), was[j].f);
                        let (h, o) = if ahead >= 0.0 { (i, j) } else { (j, i) };
                        let (what, into, left) = kind(&was[h], &was[o], [half[h], rear[o]]);
                        let d = now[o].far.rem_euclid(length);
                        // the room on the wider side of the car that was hit, to the road's end and to the wall
                        let room = road.as_ref().and_then(|r| {
                            let q = r.at(d)?;
                            let st = &w.cars.ai.rows[o];
                            let at = |m: i32| w.race.ai_lines.point(&c.data.tables.classic, AiLine::Main, usize::from(st.next_node), m);
                            let m = w.cars.progress.rows[o].distance.0;
                            let (x, y) = (at(m)?, at(m.wrapping_add(1 << 16))?);
                            let way = sub([fp(y.0), fp(y.1)], [fp(x.0), fp(x.1)]);
                            let to = sub(now[o].p, [fp(x.0), fp(x.1)]);
                            let off = (way[0] * to[1] - way[1] * to[0]) / way[0].hypot(way[1]).max(1e-6);
                            let free = |e: &[f64; 2]| (e[0] - off - wide[o]).max(e[1] + off - wide[o]);
                            Some((free(&r.edge[q]), free(&r.walls[q])))
                        });
                        let (to_edge, to_wall) = room.unwrap_or((-1.0, -1.0));
                        let row = format!(
                            "{key}\t{t:.2}\t{:.0}\t{h}\t{}\t{o}\t{}\t{what}\t{into:.2}\t{:.1}\t{:.1}\t{:.3}\t{:.0}\t{:.2}\t{:.2}\t{}\t{to_edge:.1}\t{to_wall:.1}\t{:.1}",
                            d / k, ids[h], ids[o], speed(&was[h]), speed(&was[o]), pace[o] / pace[h], now[o].radius / k, was[h].brake,
                            was[o].brake, if left { "left" } else { "right" }, 2.0 * wide[h]
                        );
                        if act.is_some() && o == 0 {
                            let _ = writeln!(told.spins, "{key}\t{t:.1}\t{h}\t{}\t{what}\t{}", ids[h], trail[h].iter().cloned().collect::<Vec<_>>().join(" "));
                        }
                        open.push((row, [h, o], t, [speed(&was[h]), speed(&was[o])], [false; 2]));
                        hits[match what { "rear" => 0, "quarter" => 1, "side" => 2, "turned" => 3, _ => 4 }] += 1;
                    }
                }
                // passes
                let gap = a.far - b.far;
                let e = lead.entry((i, j)).or_insert((gap > 0.0, None));
                if put[i] || put[j] || !racing(i) || !racing(j) {
                    *e = (gap > 0.0, None);
                } else if (gap > 0.0) != e.0 && gap.abs() > AHEAD_M {
                    let since = *e.1.get_or_insert(t);
                    if t - since >= AHEAD_S {
                        let (p, o) = if gap > 0.0 { (i, j) } else { (j, i) };
                        let trouble = speed(&now[o]) < 0.6 * speed(&now[p]) || t - spun[o] < 6.0 || t - hit[o] < 3.0;
                        let touch = touched.get(&(i, j)).is_some_and(|x| t - x < 5.0);
                        let _ = writeln!(
                            told.passes,
                            "{key}\t{t:.1}\t{:.0}\t{p}\t{}\t{o}\t{}\t{:.3}\t{}\t{}\t{:.0}",
                            now[p].far.rem_euclid(length) / k, ids[p], ids[o], pace[o] / pace[p], u8::from(touch), u8::from(trouble), now[p].radius / k
                        );
                        *e = (gap > 0.0, None);
                    }
                } else {
                    e.1 = None;
                }
            }
            // how long it runs within a second of the car ahead, and how much of it behind one slower by over 1 %
            if racing(i) && t > 10.0 && speed(&now[i]) > 10.0 {
                let ahead = (0..n).filter(|j| *j != i && racing(*j)).map(|j| (now[j].far - now[i].far, j)).filter(|g| g.0 > 0.0).min_by(|a, b| a.0.total_cmp(&b.0));
                if let Some((g, j)) = ahead.filter(|g| g.0 < speed(&now[i])) {
                    let _ = g;
                    behind[i][0] += dt;
                    behind[i][1] += if pace[j] > 1.01 * pace[i] { dt } else { 0.0 };
                }
            }
        }
        for x in &mut open {
            for e in 0..2 {
                x.4[e] |= sliding[x.1[e]];
            }
        }
        // three seconds on: did either spin, and how fast are they
        while open.first().is_some_and(|x| t - x.2 > 3.0) {
            let x = open.remove(0);
            let v = [speed(&now[x.1[0]]), speed(&now[x.1[1]])];
            let _ = writeln!(told.touches, "{}\t{}\t{}\t{:.1}\t{:.1}", x.0, u8::from(x.4[0]), u8::from(x.4[1]), v[0], v[1]);
        }
        was = now;
        let w = s.model.world();
        if w.cars.laps.rows.iter().all(|l| l.finish_time.is_some()) {
            break;
        }
        let first = w.cars.laps.rows.iter().filter_map(|l| l.finish_time).map(|t| t.0).min();
        if first.is_some_and(|f| t > f64::from(f) * 1.25e-3 + 30.0) {
            break;
        }
    }
    for x in open {
        let _ = writeln!(told.touches, "{}\t{}\t{}\t-1\t-1", x.0, u8::from(x.4[0]), u8::from(x.4[1]));
    }
    let w = s.model.world();
    let mut times = Vec::new();
    for i in 0..n {
        let t = w.cars.laps.rows[i].finish_time.map(|t| f64::from(t.0) / 1000.0);
        times.extend(t);
        let _ = writeln!(
            told.cars,
            "{key}\t{i}\t{}\t{:.3}\t{}\t{}\t{}\t{}\t{}\t{:.1}\t{:.1}\t{}\t{}\t{:.4}",
            ids[i], pace[i], t.map_or("-".into(), |t| format!("{t:.2}")),
            lapped[i].iter().map(|x| format!("{x:.2}")).collect::<Vec<_>>().join(" "),
            spins[i], puts[i], walls[i], behind[i][0], behind[i][1], pit_asked[i], pit_wall[i],
            f64::from(grip[i][0] - grip[i][1].min(grip[i][0])) / f64::from(grip[i][0].max(1))
        );
    }
    let (lo, hi) = times.iter().fold((f64::MAX, 0.0f64), |(a, b), t| (a.min(*t), b.max(*t)));
    let _ = writeln!(
        told.race,
        "{key}\t{laps}\t{:.0}\t{}\t{n}\t{lo:.1}\t{:.4}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:.1}\t{}\t{}",
        length / k, times.len(), (hi - lo) / lo.max(1.0), spins.iter().sum::<u32>(), puts.iter().sum::<u32>(), walls.iter().sum::<u32>(),
        hits[0], hits[1], hits[2], hits[3], hits[4], told.passes.lines().count(), spent * 1e6 / f64::from(ticks), lost_n[0], lost_n[1]
    );
    told
}

/// The styles a league's level deals.
fn mix_of(l: Level) -> Mix {
    Mix::on(Some(l))
}

/// Car `car` with the best kit that the event's rules let in, of the makers the level's opponents buy from, as the player's
/// garage car; and its lap as a share of the stock car's.
fn to_limit(m: &mut Maker<'_>, e: &Event, car: &PoolCar, level: Level, seed: u32) -> Res<(DriveRequest, Option<f64>)> {
    let want = Wants::of_title(e, &Pool::default())?;
    let by = Difficulty::Hard.field(Some(level)).ok_or("no such level")?;
    let stock = m.raced(car).ok_or("it cannot race")?;
    let makers = Makers::draw(&by.tiers, &mut Dice::new(seed, 11)).ok_or("no makers")?;
    let limited = want.power_max_hp.is_some();
    let most = if limited { table().kits.len() } else { by.most };
    for n in (1..=most).rev() {
        let Some(t) = kit::fit(m, car, &stock, &makers, n, seed, "")? else { continue };
        if !want.admits_raced(&t.raced) {
            continue;
        }
        let gain = lap_with(&table().gains[profile(level) as usize], &stock, &t);
        let g = Garage { cars: vec![kit::owned(m.shop()?, &car.id, &t.serials)?], current: Some(0), ..Garage::default() };
        return Ok((g.drive_request("-")?, Some(gain)));
    }
    Ok((DriveRequest::default(), None))
}

const KEY: &str = "event\tround\tseed\tlevel\tcourse";

/// `driver OUT FIELDS [WORDS [LEVELS [band]]]`: the leagues' rounds with one of WORDS (as `standing` reads them) on LEVELS (with
/// commas; `own`: the league's), the rubber band off unless `band`. Writes `OUT.races.tsv`, `.cars.tsv`, `.touches.tsv`,
/// `.passes.tsv` and `.lost.tsv` (each time a car went into GT2's state for one that is lost).
pub fn write(c: &Ctx, out: &Path, n: u32, words: &str, levels: &str, band: bool) -> Res<()> {
    let (book, pool) = (Book::with(&c.roots, &Programs::default()), Pool::read(&c.roots));
    let named = |l: &str| Level::ALL.into_iter().find(|x| x.key() == l).ok_or(format!("{l}: no such level"));
    let levels: Vec<Option<Level>> = levels.split(',').map(|l| if l == "own" { Ok(None) } else { named(l).map(Some) }).collect::<Res<_>>()?;
    let mut work: Vec<(&Event, u8, u32, Level)> = Vec::new();
    for e in book.events.iter().filter(|e| programs::is_own(&e.id)) {
        for r in 1..=e.races.len() as u8 {
            let round = if e.races.len() > 1 { r } else { 0 };
            let on = title::race_of(e, round).ok().and_then(|r| r.course.as_deref()).unwrap_or("-");
            for seed in 1..=n {
                for l in &levels {
                    let l = l.unwrap_or(league_level(&e.id));
                    let name = format!("{}/{round}/{seed}/{}/{on}/", e.id, l.key());
                    if words == "-" || words.split(',').any(|w| w.split('+').all(|w| name.contains(w))) {
                        work.push((e, round, seed, l));
                    }
                }
            }
        }
    }
    println!("{} races", work.len());
    let rows = c.each(&work, |m, &(e, round, seed, level)| -> Res<Told> {
        let p = profile(level);
        let race = title::race_of(e, round)?;
        let count = usize::from(title::cars(race)) - 1;
        let may = leagues::by_pace(m, &pool, e, p, seed as usize);
        let mut car = *may.get((seed as usize - 1) % may.len().max(1)).ok_or("no car may enter it")?;
        let race_of = |by| rivals::Race { by, own: count, count, seed, profile: p, player: Some(&car.id), parts: true };
        let field = match c.tests.hard.and_then(|d| d.field(Some(level))) {
            Some(by) => rivals::for_event(m, &c.data, &c.roots, &pool, e, None, &race_of(by))?.ok_or("no field by the difficulty")?.field,
            None => fields::draw_on_for(m, &c.roots, &pool, e, count, seed, p, true, Some(&car.id))?.field,
        };
        let (mut mine, mut player) = (DriveRequest::default(), None);
        if c.tests.tuned {
            let mut among = vec![car];
            if c.tests.best {
                let lap = |x: &PoolCar| x.pace[p as usize].map_or(f64::INFINITY, |x| x.lap_s());
                let first = fields::band(e).map_or(0.0, |b| b.0);
                among = leagues::by_pace(m, &pool, e, p, usize::MAX);
                among.sort_by(|a, b| (lap(a) - first).abs().total_cmp(&(lap(b) - first).abs()));
                among.truncate(5);
            }
            let mut quickest = f64::INFINITY;
            for x in among {
                let (r, gain) = to_limit(m, e, x, level, seed)?;
                let with = x.pace[p as usize].map_or(f64::INFINITY, |x| x.lap_s()) * gain.unwrap_or(1.0);
                if with < quickest {
                    (quickest, car, mine, player) = (with, x, r, gain);
                }
            }
        }
        let styles = c.tests.push.map(|push| {
            let mix = mix_of(level);
            Choice::Styles(Dealt { styles: mix.deal(count, seed), push })
        });
        let req = DriveRequest {
            drivers: styles,
            garage: mine.garage,
            own_setup: mine.own_setup,
            parts: mine.parts,
            course: race.course.clone(),
            car: Some(car.id.clone()),
            mode: RaceMode::Event { code: EventCode::new(&e.id).ok_or("no code")?, seed, round },
            field: Some(field.clone()),
            own_event: Some(OwnEvent::new(e.clone())),
            ..if title::loose(e) { on_dirt_tires(c, &car.id)? } else { DriveRequest::default() }
        };
        let mut k = controls(p, true);
        k.physics = profiles::choice(level);
        k.rubber_band = band;
        let mut s = c.race(&req, &k)?;
        let ids: Vec<String> = std::iter::once(car.id.clone())
            .chain(field.iter().map(|f| if let Rival::Car { id, .. } = f { id.clone() } else { "-".into() }))
            .collect();
        let mut pace: Vec<f64> = ids
            .iter()
            .map(|id| pool.cars.iter().find(|k| k.id == *id).and_then(|k| k.pace[p as usize]).map_or(f64::NAN, |x| x.lap_s()))
            .collect();
        pace[0] *= player.unwrap_or(1.0);
        for (f, s) in field.iter().zip(&mut pace[1..]) {
            if let Rival::Car { id, parts, .. } = f && !parts.is_empty() {
                *s *= m.lap_with(id, parts, p)?;
            }
        }
        let key = format!("{}\t{round}\t{seed}\t{}\t{}", e.id, level.key(), race.course.as_deref().unwrap_or("-"));
        Ok(watch(&mut s, c, &key, &ids, &pace, 90.0, c.tests.player, c.tests.then_gt2))
    })?;
    let mut all: [String; 6] = Default::default();
    let _ = writeln!(all[0], "{KEY}\tlaps\tlength\tfinished\tcars\tfirst_s\tspread\tspins\tput_back\twall_hits\trear\tquarter\tside\tturned\tstopped\tpasses\ttick_us\tlost\tlost_for_nothing");
    let _ = writeln!(all[1], "{KEY}\tn\tid\tpace_s\tfinish_s\tlaps_s\tspins\tput_back\twall_hits\twithin_1s\tbehind_slower\tpit_asked\tpit_wall\twear_most");
    let _ = writeln!(all[2], "{KEY}\tt\td\thitter\thitter_id\thit\thit_id\twhat\tclosing\thitter_mps\thit_mps\thitter_faster\tradius\thitter_brake\thit_brake\tside\troom_edge\troom_wall\twidth\thitter_spun\thit_spun\thitter_after\thit_after");
    let _ = writeln!(all[3], "{KEY}\tt\td\tpasser\tpasser_id\tpassed\tpassed_id\tpasser_faster\ttouched\ttrouble\tradius");
    let _ = writeln!(all[4], "{KEY}\tt\td\tn\tid\tspeed\tslide\tturned\tradius\tfor_nothing\tseconds");
    let _ = writeln!(all[5], "{KEY}\tt\tn\tid\twhat\ttrail");
    for (x, r) in work.iter().zip(rows) {
        match r {
            Ok(t) => [t.race, t.cars, t.touches, t.passes, t.lost, t.spins].into_iter().zip(&mut all).for_each(|(t, a)| a.push_str(&t)),
            Err(why) => println!("WRONG {} {} {}: {why}", x.0.id, x.1, x.3.key()),
        }
    }
    for (name, t) in ["races.tsv", "cars.tsv", "touches.tsv", "passes.tsv", "lost.tsv", "spins.tsv"].iter().zip(all) {
        let f = out.with_extension(name);
        std::fs::write(&f, t).map_err(|e| format!("{}: {e}", f.display()))?;
    }
    Ok(())
}

/// `road OUT.tsv [WORD]`: the room beside the main line of every course the leagues' events race on.
pub fn road(c: &Ctx, out: &Path, word: &str) -> Res<()> {
    let book = Book::with(&c.roots, &Programs::default());
    let raced = book.events.iter().filter(|e| programs::is_own(&e.id)).flat_map(|e| &e.races).filter_map(|r| r.course.as_deref());
    let ids: std::collections::BTreeSet<&str> = raced.filter(|id| id.contains(word)).collect();
    let ids: Vec<&str> = ids.into_iter().collect();
    let rows = c.each(&ids, |_, id| -> Res<String> {
        let req = DriveRequest { course: Some(id.trim_start_matches("gt2-").into()), car: Some("gt2-dvpgn".into()), mode: RaceMode::Free, ..DriveRequest::default() };
        let s = c.race(&req, &controls(Profile::Classic, false))?;
        let w = s.model.world();
        let course = w.race.course.clone().ok_or("no course")?;
        let from = std::time::Instant::now();
        let r = Road::of(&course, &w.race.ai_lines, &c.data.tables.classic).ok_or("no line")?;
        let ms = from.elapsed().as_secs_f64() * 1e3;
        let n = r.edge.len() as f64;
        // what the widest side of a car standing on the line leaves, and the whole road
        let side = |e: &[f64; 2]| e[0].max(e[1]);
        let share = |f: &dyn Fn(usize) -> bool| (0..r.edge.len()).filter(|k| f(*k)).count() as f64 / n;
        let mut width: Vec<f64> = r.edge.iter().map(|e| e[0] + e[1]).collect();
        width.sort_by(f64::total_cmp);
        let lines = w.race.ai_lines.lines.iter().map(|l| if l.is_some() { '1' } else { '0' }).collect::<String>();
        Ok(format!(
            "{:.0}\t{}\t{lines}\t{:.1}\t{:.1}\t{:.2}\t{:.2}\t{:.2}\t{:.2}\t{ms:.0}",
            r.length, r.edge.len(), width[width.len() / 10], width[width.len() / 2],
            share(&|k| side(&r.edge[k]) >= 3.7), share(&|k| side(&r.walls[k]) >= 3.7), share(&|k| r.radius[k] == 0.0),
            share(&|k| r.radius[k] == 0.0 && side(&r.edge[k]) >= 3.7)
        ))
    })?;
    let mut t = String::from("course\tlength_m\tstations\tlines\twidth_p10\twidth_mid\tside_room\tside_room_to_wall\tstraight\tstraight_with_room\tms\n");
    for (id, r) in ids.iter().zip(rows) {
        let _ = writeln!(t, "{id}\t{}", r.unwrap_or_else(|e| e));
    }
    std::fs::write(out, t).map_err(|e| format!("{}: {e}", out.display()))
}

/// `wheels OUT.tsv WORDS SEEDS`: an Arcade race of six on each raced course with one of WORDS (with commas; `all`), half a minute on
/// Professional: the cars with a wheel that finds no road (surface 7) for 3 s on end while the car's middle is on it.
pub fn wheels(c: &Ctx, out: &Path, words: &str, seeds: u32) -> Res<()> {
    let book = Book::with(&c.roots, &Programs::default());
    let raced = book.events.iter().flat_map(|e| &e.races).filter_map(|r| r.course.as_deref());
    let ids: std::collections::BTreeSet<&str> = raced.filter(|id| words == "all" || words.split(',').any(|w| id.contains(w))).collect();
    let work: Vec<(&str, u32)> = ids.into_iter().flat_map(|id| (1..=seeds).map(move |s| (id, s))).collect();
    let rows = c.each(&work, |_, (id, seed)| -> Res<String> {
        let req = DriveRequest {
            course: Some(id.trim_start_matches("gt2-").into()),
            car: Some("gt2-dvpgn".into()),
            mode: RaceMode::Single { laps: 9, level: race::field::Level::Normal, seed: *seed },
            ..DriveRequest::default()
        };
        let mut s = c.race(&req, &controls(Profile::Modern, false))?;
        s.model.set_autopilot(true);
        let n = s.model.cars().len();
        let (mut since, mut out, mut last) = (vec![[None::<f64>; 4]; n], String::new(), 0.0);
        while s.model.race().clock < 40.0 {
            s.model.tick(&[physics::DriverInput::default()]);
            let t = s.model.race().clock;
            if t <= last {
                continue;
            }
            last = t;
            let w = s.model.world();
            let (Some(m), Some(course)) = (w.race.modern(), w.race.course.as_deref()) else { return Err("not modern".into()) };
            for (i, car) in m.cars.iter().enumerate().take(n) {
                let p = [car.pos[0], car.pos[1]].map(|v| (v * 65536.0) as i32);
                let at = CoursePoint { x: p[0], y: ((car.pos[2] + 1.0) * 65536.0) as i32, z: p[1].wrapping_neg() };
                for (k, since) in since[i].iter_mut().enumerate() {
                    if car.surface[k] != 7 {
                        *since = None;
                        continue;
                    }
                    let from = *since.get_or_insert(t);
                    if from < 0.0 || t - from < 3.0 {
                        continue;
                    }
                    *since = Some(-1.0);
                    let own = w.cars.ground.rows[i].section_hint as u16;
                    let mid = course.probe(own, at);
                    let near = course.nearest_section(at);
                    let by_near = course.probe(near, at);
                    let d = f64::from(w.cars.progress.rows[i].distance.0) / 65536.0;
                    let _ = writeln!(
                        out,
                        "{id}\t{seed}\t{i}\t{k}\t{from:.1}\t{d:.0}\t{own}\t{}\t{near}\t{}\t{}\t{:.1}\t{}\t{}",
                        car.hint[k], mid.surface, by_near.surface, car.vel[0].hypot(car.vel[1]), course.sections.len(),
                        car.wheel_ground.map(|h| format!("{h:.2}")).join(" ")
                    );
                }
            }
        }
        Ok(out)
    })?;
    let mut t = String::from("course\tseed\tcar\twheel\tfrom_s\td\tcar_section\twheel_section\tnearest\tmiddle_on\tnearest_on\tspeed\tsections\twheels_road_height\n");
    for (x, r) in work.iter().zip(rows) {
        match r {
            Ok(r) => t.push_str(&r),
            Err(e) => println!("{} {}: {e}", x.0, x.1),
        }
    }
    std::fs::write(out, t).map_err(|e| format!("{}: {e}", out.display()))
}

#[cfg(test)]
mod tests;
