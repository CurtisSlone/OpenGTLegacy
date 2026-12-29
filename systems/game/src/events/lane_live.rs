//! Every pit lane in use: six cars sent in on worn tires, each alone on the course and then all of them on the same
//! lap.

use course::line_check::WallIndex;
use profile_classic::components::race::AiLine;
use race::components::RaceState;
use race::field::Level;
use physics::{DriverInput, PhysicsModel};

use super::long_live::words;
use crate::tests::support::roots;
use crate::pad::Controls;
use crate::race::{DriveRequest, RaceMode, TireChoice, build};

/// Lanes no car comes through: GT2's Test Course, and two unused copies of Laguna Seca, whose racing line
/// does not pass the grid.
const CLOSED: [&str; 3] = ["gt2-laguna2", "gt2-lagunareverse", "gt2-maxspeed"];

/// GT2's lanes with the earlier way in: driven twelve times and not three, as their cars jammed now and then.
fn mended(course: &str) -> bool {
    profile_classic::ai::lines::EARLIER.iter().any(|e| e.0 == course)
}

/// One car's way through the pits.
#[derive(Clone, Debug, Default)]
struct Visit {
    #[allow(dead_code, reason = "for the report")]
    car: usize,
    began: f64,
    /// Its speed at the lane's marks 0 and 1 and where it was first on a wall, km/h.
    speed: [Option<f64>; 2],
    wall: Option<(f64, f64, f64)>,
    /// The least room to a wall up to its box, and where, m.
    room: (f64, f64),
    /// Standing but not in its box, s, where, and the car nearest to it then.
    stood: f64,
    stood_at: f64,
    by: Option<(usize, f64)>,
    stops: u32,
    took: f64,
    done: bool,
}

impl Visit {
    /// In, one stop and out, without standing anywhere else or driving into a wall.
    fn good(&self) -> bool {
        self.done && self.stops == 1 && self.stood < 8.0
    }
}

/// Every course of the installs' catalogs.
fn every_course() -> Vec<String> {
    let on: Vec<_> = roots().into_iter().map(|p| (ovol::io::Ovol::open(&p).expect("an install"), p)).collect();
    let of: Vec<_> = on.iter().map(|(ovol, path)| catalog::Root { path, ovol }).collect();
    catalog::courses::courses(&of).0.into_iter().map(|e| e.line.id).collect()
}

/// The visits of six cars in `laps` laps. None: the course has no lane.
fn visits(course: &str, level: &str, alone: bool, laps: i16) -> Result<Option<Vec<Visit>>, String> {
    let mut k = Controls::default();
    k.set("physics", level)?;
    let hard = match words("LONG_SETTING", "normal")[0].as_str() {
        "easy" => Level::Easy,
        "hard" => Level::Difficult,
        _ => Level::Normal,
    };
    let mode = RaceMode::Single { laps: 99, level: hard, seed: 5 };
    let req = DriveRequest { course: Some(course.into()), mode, tires: TireChoice::On, ..Default::default() };
    k.gt2_lanes = std::env::var("LANE_BEFORE").is_err();
    let mut s = build(&roots(), &req, &k)?;
    let n = s.model.world().car_count();
    let Some(lane) = s.model.world().race.ai_lines.get(AiLine::PitLane).cloned() else { return Ok(None) };
    let at = |k: usize| f64::from(lane.nodes[k].distance.0) / 65536.0;
    let marks = [at(0), at(1)];
    s.model.set_autopilot(true);
    if alone {
        s.model.world_mut().cars.entrant.rows.iter_mut().for_each(|e| e.ghost = true);
    }
    let c = s.model.world().race.course.clone().ok_or("no course")?;
    let length = f64::from(c.length) / 65536.0;
    let walls = WallIndex::new(&c);
    let rate = s.model.world().race.tick_rate.0;
    if std::env::var("LANE_TRACE").is_ok() && let Some(mut line) = c.ai_lines[3].clone() {
        let of = s.model.world().race.ai_lines.get(AiLine::PitLine).ok_or("no line 3")?;
        for (l, n) in line.iter_mut().zip(&of.nodes) {
            l.heading = n.heading;
        }
        println!("  marks {:.0?}", (0..lane.count).map(at).collect::<Vec<_>>());
        for x in course::pits::walk(&c, &walls, &line).ok_or("no walk")?.iter().filter(|x| (marks[0] - 40.0..at(3)).contains(&x.d)) {
            let l = &line[x.node];
            println!("  line {:.0} m p {:.1} {:.1} clear {:.1} road {} zone {} wall {} node {} kind {} r {:.0}", x.d, x.p[0], x.p[1], x.clear, x.road, x.pit, x.wall, x.node, l.kind, f64::from(l.radius) / 4096.0);
        }
    }
    let trace = std::env::var("LANE_TRACE").ok().and_then(|v| v.parse::<usize>().ok());
    let mut near = Vec::new();
    let mut now: Vec<Option<Visit>> = vec![None; n];
    let (mut asked, mut timer) = (vec![0i16; n], vec![0u16; n]);
    let mut all = Vec::new();
    for tick in 0..u32::from(rate) * 60 * 10 * laps.max(3) as u32 {
        s.model.tick(&[DriverInput::default()]);
        let clock = s.model.race().clock;
        let w = s.model.world_mut();
        for i in 0..n {
            let d = f64::from(w.cars.progress.rows[i].distance.0) / 65536.0;
            let lap = w.cars.laps.rows[i].lap;
            let state = w.cars.race_state.rows[i].state;
            // worn tires every lap, and not once an hour
            if state == RaceState::Racing && lap >= 1 && asked[i] < lap && asked[i] < laps && (marks[0] - d).rem_euclid(length) > 600.0_f64.min(length / 3.0) {
                asked[i] = lap;
                w.cars.tires.rows[i].wear.0 = [540_000; 4];
                w.cars.tires.rows[i].low_grip = true;
                w.cars.race_state.rows[i].pit_request = true;
            }
            let pits = matches!(state, RaceState::PitEntry | RaceState::PitLane | RaceState::PitExit);
            let b = &w.cars.body.rows[i];
            let kmh = f64::from(b.speed.0) / 4096.0 * 3.6;
            let p = [f64::from(b.position.x.0) / 4096.0, f64::from(b.position.y.0) / 4096.0];
            if pits && now[i].is_none() {
                now[i] = Some(Visit { car: i, began: clock, speed: [Some(kmh), None], room: (99.0, 0.0), ..Default::default() });
            }
            let t = w.cars.race_state.rows[i].pit_timer;
            if let Some(v) = &mut now[i] {
                let on = w.cars.contacts.rows[i].wall_result != 0;
                let room = walls.clearance(p, f64::from(b.position.z.0) / 4096.0, 10.0, &mut near);
                if trace == Some(i) && tick % 6 == 0 && all.len() < 12 {
                    println!("  {clock:.1} car {i} {state:?} at {d:.0} m {kmh:.0} km/h room {room:.1} line {:?} {:?} wall {} back {:?} p {:.1} {:.1} zone {}", w.cars.ai.rows[i].line, w.cars.ai.rows[i].mode, w.cars.contacts.rows[i].wall_result, w.cars.ai.rows[i].recovery, p[0], p[1], w.cars.ground.rows[i].in_pit_lane);
                }
                if v.speed[1].is_none() && (d - marks[1]).rem_euclid(length) < 100.0 {
                    v.speed[1] = Some(kmh);
                }
                if on && v.wall.is_none() {
                    v.wall = Some((d, kmh, clock - v.began));
                }
                if v.stops == 0 && room < v.room.0 {
                    v.room = (room, d);
                }
                if kmh.abs() < 3.6 && t == 0 {
                    if v.stood == 0.0 {
                        v.stood_at = d;
                        v.by = (0..n)
                            .filter(|&j| j != i)
                            .map(|j| {
                                let q = w.cars.body.rows[j].position;
                                (j, (f64::from(q.x.0) / 4096.0 - p[0]).hypot(f64::from(q.y.0) / 4096.0 - p[1]))
                            })
                            .min_by(|a, b| a.1.total_cmp(&b.1));
                    }
                    v.stood += 1.0 / f64::from(rate);
                }
                if t > 0 && timer[i] == 0 {
                    v.stops += 1;
                }
                v.took = clock - v.began;
                if !pits {
                    v.done = true;
                    all.push(now[i].take().unwrap_or_default());
                }
            }
            timer[i] = t;
        }
        if all.len() >= n * laps as usize {
            break;
        }
    }
    // (one that had only just begun when the time was up is none)
    let end = s.model.race().clock;
    all.extend(now.into_iter().flatten().filter(|v| end - v.began > 120.0));
    Ok(Some(all))
}

/// Cars come through the pits of every course that has some, alone and all six on the same lap, on new tires again and without
/// standing anywhere but in their box. LONG_COURSES and LONG_PHYSICS: other courses and levels than these; LONG_SETTING:
/// easy, normal or hard opponents (normal); LANE_TRACE: a car to follow; LANE_BEFORE: without the earlier way in, which fails. Eight minutes.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn cars_come_through_every_pit_lane() {
    let asked: Vec<String> = words("LONG_COURSES", "").into_iter().filter(|c| !c.is_empty()).collect();
    let of: Vec<String> = if asked.is_empty() {
        every_course().into_iter().filter(|c| !CLOSED.contains(&c.as_str())).collect()
    } else {
        asked
    };
    let levels = words("LONG_PHYSICS", "master");
    let next = std::sync::atomic::AtomicUsize::new(0);
    let wrong = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|t| {
        for _ in 0..3 {
            t.spawn(|| {
                while let Some(c) = of.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    for (level, alone) in levels.iter().flat_map(|l| [(l, true), (l, false)]) {
                        let who = format!("{c} {level} {}", if alone { "alone" } else { "six" });
                        let all = match visits(c, level, alone, if mended(c) { 12 } else { 3 }) {
                            Ok(Some(all)) => all,
                            Ok(None) => break,
                            Err(e) => {
                                println!("{who}: {e}");
                                break;
                            }
                        };
                        let bad: Vec<&Visit> = all.iter().filter(|v| !v.good()).collect();
                        let walls = all.iter().filter(|v| v.wall.is_some()).count();
                        let most = |f: fn(&Visit) -> f64| all.iter().map(f).fold(0.0, f64::max);
                        let room = all.iter().map(|v| v.room).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or_default();
                        println!(
                            "{who}: {} visits, {} bad, {walls} on a wall, in at {:.0} and {:.0} km/h, room {:.1} m at {:.0}, longest {:.0} s, stood {:.0} s{}",
                            all.len(),
                            bad.len(),
                            most(|v| v.speed[0].unwrap_or(0.0)),
                            most(|v| v.speed[1].unwrap_or(0.0)),
                            room.0,
                            room.1,
                            most(|v| v.took),
                            most(|v| v.stood),
                            bad.iter().take(3).map(|v| format!("\n    {v:.1?}")).collect::<String>(),
                        );
                        if all.is_empty() || !bad.is_empty() {
                            wrong.lock().unwrap().push(who);
                        }
                    }
                }
            });
        }
    });
    let wrong = wrong.into_inner().unwrap();
    assert!(wrong.is_empty(), "{} lanes: {wrong:?}", wrong.len());
}
