//! The AI's rescue and the lap count: a car put back on its line must not win or lose a lap or a
//! sector line by it. Each car's way round the course is added up from its course distance, tick by tick, and its laps and
//! sector lines are held against that.

use physics::RaceParts;
use std::fmt::Write as _;
use std::path::Path;

use game::events::book::Book;
use game::events::programs::{OwnEvent, Programs};
use game::events::title;
use game::mixed::data::{Pool, Profile};
use game::mixed::title as fields;
use game::race::{DriveRequest, EventCode, RaceMode, RaceSession};
use classic_core::units::{Classic, CourseDistanceQ};
use ovol::io::Ovol;
use ovol::models::container::{key::Key, kind::Kind};
use ovol::models::records::catalog::{CATALOG_ID, Catalog};
use ovol::models::records::event::{Event, EventKind};
use physics::PhysicsModel;
use race::components::FinishState;
use profile_classic::world::World;

use crate::titles::controls;
use crate::{Ctx, Res, leagues};

/// One car's way: the distance it has made (Q16 m, from the lap line it starts at) and the furthest it has been.
#[derive(Clone, Copy, Default)]
struct Way {
    at: i64,
    most: i64,
    last: i32,
}

/// Laps and sector lines against the way, all cars.
struct Audit {
    ways: Vec<Way>,
    length: i64,
    open: bool,
    /// Cars put back so far.
    backs: u64,
    /// Laps too many (or too few, below 0) and the sector line wrong, by car, as last seen.
    off: Vec<(i64, i64)>,
    /// What went wrong when, for the output.
    log: Vec<String>,
}

impl Audit {
    fn new(w: &World<Classic>) -> Audit {
        let length = i64::from(w.race.timing.length.0);
        let open = w.race.timing.point_to_point;
        // (a grid before the line is on lap 0: the way begins under 0)
        let way = |(d, lap): (i32, i16)| {
            let at = i64::from(d) + (i64::from(lap) - 1) * length;
            Way { at, most: at, last: d }
        };
        let rows = w.cars.progress.rows.iter().zip(&w.cars.laps.rows);
        let ways: Vec<Way> = rows.map(|(p, l)| way((p.distance.0, l.lap))).collect();
        Audit { off: vec![(0, 0); ways.len()], ways, length, open, backs: 0, log: Vec::new() }
    }

    fn tick(&mut self, w: &World<Classic>, clock: f64, backs: u64) {
        let put_back = std::mem::replace(&mut self.backs, backs) != backs;
        for (i, y) in self.ways.iter_mut().enumerate() {
            let d = w.cars.progress.rows[i].distance.0;
            let mut by = i64::from(d) - i64::from(y.last);
            if !self.open {
                by = (by + self.length / 2).rem_euclid(self.length) - self.length / 2;
                // (round a loop this short, the photo stages', a car put back 75 m has gone over half a lap: it went back)
                if put_back && by > 30 << 16 && self.length < 150 << 16 {
                    by -= self.length;
                }
            }
            y.last = d;
            y.at += by;
            y.most = y.most.max(y.at);
            let l = &w.cars.laps.rows[i];
            if self.open || l.finish != FinishState::Racing {
                continue;
            }
            let laps = y.most.div_euclid(self.length) + 1;
            let here = y.most.rem_euclid(self.length);
            let lines = w.race.timing.sector_lines.iter().filter(|s| i64::from(s.0) <= here).count() as i64;
            let sector = if laps > 0 { i64::from(l.sector) - lines } else { 0 };
            let off = (i64::from(l.lap) - laps, sector);
            if off != self.off[i] {
                self.log.push(format!(
                    "{clock:.2} s car {i}: lap {} sector {} (off by {} and {}), {:.2} m from the line, flag {}",
                    l.lap,
                    l.sector,
                    off.0,
                    off.1,
                    y.at as f64 / 65536.0,
                    l.backward_over_line
                ));
                self.off[i] = off;
            }
        }
    }
}

/// What each opponent has done to it at the lap line.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Plan {
    /// Put back once it is just over the line.
    After,
    /// Put back with its nose just short of it.
    Before,
    /// Over the line, and again at once where it then stands.
    AfterTwice,
    BeforeTwice,
    /// Over the line, and the next time it comes over it too.
    AfterAgain,
}

const PLANS: [Plan; 5] = [Plan::After, Plan::Before, Plan::AfterTwice, Plan::BeforeTwice, Plan::AfterAgain];
/// The lap line's neighborhood, m.
const NEAR_M: f64 = 4.0;

/// Car `i`'s clock run out: the AI's next step puts it back.
pub fn run_out(w: &mut World<Classic>, i: usize) {
    let d = w.cars.progress.rows[i].distance;
    let f = profile_classic::ai::recovery_fix::FixCar {
        mark: Some(CourseDistanceQ(d.0.wrapping_add(1))),
        stuck_s: 1000.0,
        ..Default::default()
    };
    if let Some(m) = w.race.modern_mut() {
        m.ai_fix.resize(m.ai_fix.len().max(i + 1), Default::default());
        m.ai_fix[i] = f;
    } else if let Some(a) = w.race.own_ai.as_deref_mut() {
        a.cars.resize(a.cars.len().max(i + 1), Default::default());
        a.cars[i].0 = f;
    }
}

/// A race in which the opponents are put back at the line: how many were, and the audit.
fn at_the_line(s: &mut RaceSession) -> (Vec<u32>, Audit) {
    let n = s.model.cars().len();
    let mut audit = Audit::new(s.model.world());
    let mut done = vec![0u32; n];
    // (the second one at once: where it stands)
    let mut again: Option<usize> = None;
    let want = |p: Plan| if matches!(p, Plan::After | Plan::Before) { 1 } else { 2 };
    // (the race ends a minute after the last one, and after ten anyway)
    // (counted in GT2's ticks: the clock stands once the race is over for the others)
    let (mut end, mut ticks) = (600 * 30u32, 0);
    while ticks < end {
        ticks += 1;
        let w = s.model.world();
        let m = |i: usize| audit.ways[i].at as f64 / 65536.0;
        let len = audit.length as f64 / 65536.0;
        let pick = again.take().or_else(|| {
            (1..n).find(|&i| {
                let p = PLANS[(i - 1) % PLANS.len()];
                let from_line = (m(i) + len / 2.0).rem_euclid(len) - len / 2.0;
                let there = match p {
                    Plan::Before | Plan::BeforeTwice => (-NEAR_M..0.0).contains(&from_line) && m(i) > 0.0,
                    _ => (0.0..NEAR_M).contains(&from_line),
                };
                there && done[i] < want(p) && w.cars.laps.rows[i].finish == FinishState::Racing
            })
        });
        let was = s.model.ai_resets();
        if let Some(i) = pick {
            run_out(s.model.world_mut(), i);
        }
        s.model.tick(&[physics::DriverInput::default()]);
        if let Some(i) = pick.filter(|_| s.model.ai_resets() > was) {
            done[i] += 1;
            let p = PLANS[(i - 1) % PLANS.len()];
            if (1..n).all(|i| done[i] >= want(PLANS[(i - 1) % PLANS.len()])) {
                end = end.min(ticks + 60 * 30);
            }
            again = (done[i] == 1 && matches!(p, Plan::AfterTwice | Plan::BeforeTwice)).then_some(i);
        }
        let clock = s.model.race().clock;
        audit.tick(s.model.world(), clock, s.model.ai_resets());
        let over = |l: &race::components::LapProgress| l.finish != FinishState::Racing;
        if s.model.world().cars.laps.rows.iter().all(over) {
            break;
        }
    }
    (done, audit)
}

/// The forced rescues on every course with one of `words` in its ID.
pub fn forced(c: &Ctx, out: &Path, words: &str) -> Res<()> {
    let mut ids: Vec<String> = Vec::new();
    for r in &c.roots {
        let o = Ovol::open(r).map_err(|e| format!("{}: {e}", r.display()))?;
        let key = Key { id: CATALOG_ID.into(), kind: Kind::Catalog.tag(), sub: 0 };
        for (_, cat) in o.read_each::<Catalog>(&key) {
            ids.extend(cat.map_err(|e| e.to_string())?.courses.into_iter().map(|l| l.id));
        }
    }
    ids.sort();
    ids.dedup();
    // (GT2's own: those with a field in its events; a license course has no line for six cars and never loads for them)
    let book = Book::read(&c.roots);
    let field = |e: &&Event| matches!(e.kind, EventKind::Race | EventKind::Series | EventKind::Endurance);
    let raced: std::collections::BTreeSet<&str> =
        book.events.iter().filter(field).flat_map(|e| &e.races).flat_map(|r| r.course.iter().chain(&r.courses)).map(String::as_str).collect();
    ids.retain(|id| !id.starts_with("gt2-") || raced.contains(id.as_str()));
    ids.retain(|id| words == "all" || words.split(',').any(|w| id.contains(w)));
    let work: Vec<(&str, Profile)> = ids.iter().flat_map(|id| Profile::ALL.map(|p| (id.as_str(), p))).collect();
    let rows = c.each(&work, |_, (id, p)| -> Res<(Vec<u32>, Audit)> {
        let req = DriveRequest {
            course: Some(id.trim_start_matches("gt2-").to_string()),
            car: Some("gt2-dvpgn".into()),
            mode: RaceMode::Single { laps: 3, level: race::field::Level::Normal, seed: 1 },
            ..DriveRequest::default()
        };
        let mut s = c.race(&req, &controls(*p, false))?;
        // (no lap line to be put back at, or nobody is put back: classic on GT2's own courses)
        let w = s.model.world();
        if w.race.timing.point_to_point || (w.race.modern.is_none() && w.race.own_ai.is_none()) {
            return Ok((Vec::new(), Audit::new(w)));
        }
        s.model.set_autopilot(true);
        Ok(at_the_line(&mut s))
    })?;
    let mut t = String::from("course\tprofile\tput_back\tcars_laps_off\tcars_sector_off\tlog\n");
    let mut sum = [[0u32; 5]; 2];
    for ((id, p), r) in work.iter().zip(rows) {
        match r {
            Err(x) => {
                let _ = writeln!(t, "{id}\t{}\t-\t-\t-\t{x}", p.name());
            }
            Ok((done, a)) if a.open => {
                let _ = writeln!(t, "{id}\t{}\t{}\t-\t-\topen course", p.name(), done.iter().sum::<u32>());
            }
            Ok((done, _)) if done.is_empty() => {
                let _ = writeln!(t, "{id}\t{}\t-\t-\t-\tnobody is put back here", p.name());
            }
            Ok((done, a)) => {
                let back = done.iter().sum::<u32>();
                let (laps, sectors) = (a.off.iter().filter(|o| o.0 != 0).count(), a.off.iter().filter(|o| o.1 != 0).count());
                let _ = writeln!(t, "{id}\t{}\t{back}\t{laps}\t{sectors}\t{}", p.name(), a.log.join("; "));
                let s = &mut sum[*p as usize];
                *s = [s[0] + 1, s[1] + back, s[2] + laps as u32, s[3] + u32::from(laps > 0), s[4] + sectors as u32];
            }
        }
    }
    for p in Profile::ALL {
        let s = sum[p as usize];
        println!("{}: {} circuits, {} put back at the line; {} cars with a lap too many or too few, on {}; {} with a sector line wrong", p.name(), s[0], s[1], s[2], s[3], s[4]);
    }
    std::fs::write(out, t).map_err(|e| format!("{}: {e}", out.display()))
}

/// The second round's field of event `gtl-event-EVENT` on `course`, driven by the AI `seeds` times on each physics. The
/// player's car is the middle one of those that may enter, or with `turns` each of them in turn (a field from a small pool
/// is nearly always the same cars, and the same cars drive the same race).
pub fn races(c: &Ctx, out: &Path, event: &str, course: &str, seeds: u32, turns: bool) -> Res<()> {
    let (book, pool) = (Book::with(&c.roots, &Programs::default()), Pool::read(&c.roots));
    let mut e = book.event(&format!("gtl-event-{event}")).ok_or("no such event")?.clone();
    let round = if e.races.len() > 1 { 2 } else { 0 };
    e.races[usize::from(round > 0)].course = Some(course.to_string());
    let work: Vec<(u32, Profile)> = (1..=seeds).flat_map(|s| Profile::ALL.map(|p| (s, p))).collect();
    let rows = c.each(&work, |m, (seed, p)| -> Res<(u64, Audit, String)> {
        let race = title::race_of(&e, round)?;
        let count = usize::from(title::cars(race)) - 1;
        let field = fields::draw_on(m, &c.roots, &pool, &e, count, *seed, *p, true)?.field;
        let may = leagues::by_pace(m, &pool, &e, *p, if turns { *seed as usize } else { 1 });
        let car = may.get(if turns { *seed as usize - 1 } else { 0 } % may.len().max(1)).ok_or("no car may enter it")?;
        let req = DriveRequest {
            course: race.course.clone(),
            car: Some(car.id.clone()),
            mode: RaceMode::Event { code: EventCode::new(&e.id).ok_or("no code")?, seed: *seed, round },
            field: Some(field),
            own_event: Some(OwnEvent::new(e.clone())),
            ..DriveRequest::default()
        };
        let mut s = c.race(&req, &controls(*p, true))?;
        s.model.set_autopilot(true);
        let mut a = Audit::new(s.model.world());
        for _ in 0..30 * 60 * 30 {
            s.model.tick(&[physics::DriverInput::default()]);
            let clock = s.model.race().clock;
            a.tick(s.model.world(), clock, s.model.ai_resets());
            if s.model.world().cars.laps.rows.iter().all(|l| l.finish_time.is_some()) {
                break;
            }
        }
        let times = s.model.world().cars.laps.rows.iter().map(|l| l.finish_time.map_or("-".into(), |t| t.0.to_string()));
        let times = format!("{}: {}", car.name, times.collect::<Vec<_>>().join(" "));
        Ok((s.model.ai_resets(), a, times))
    })?;
    let mut t = String::from("seed\tprofile\tput_back\tlaps_off\tplayers_car_and_times_ms\tlog\n");
    let mut sum = [[0u64; 3]; 2];
    let mut seen = [const { std::collections::BTreeSet::new() }; 2];
    for ((seed, p), r) in work.iter().zip(rows) {
        let (back, a, times) = r?;
        let off = a.log.iter().filter(|l| !l.contains("(off by 0 ")).count() as u64;
        let _ = writeln!(t, "{seed}\t{}\t{back}\t{off}\t{times}\t{}", p.name(), a.log.join("; "));
        let s = &mut sum[*p as usize];
        *s = [s[0] + 1, s[1] + back, s[2] + u64::from(off > 0)];
        seen[*p as usize].insert(times);
    }
    for p in Profile::ALL {
        let s = sum[p as usize];
        println!("{event} on {course}, {}: {} races ({} different), {} put back, {} races with a lap not driven", p.name(), s[0], seen[p as usize].len(), s[1], s[2]);
    }
    std::fs::write(out, t).map_err(|e| format!("{}: {e}", out.display()))
}

/// The most places of a course raced by [`places`].
const PLACES: usize = 6;

/// What one misplaced rescue does to a race.
#[derive(Default)]
struct Cost {
    /// The car's distance one tick after, m, and the place it stands at.
    got: f64,
    stood: f64,
    no_road: bool,
    /// How long its distance was not its place's, the running order not the one by the places, and the player's place in it
    /// not the player's, s.
    distance_s: f64,
    order_s: f64,
    player_s: f64,
    /// The most places it was wrong by.
    places: usize,
    /// How often it was put back after that.
    again: u64,
    /// Its laps at the end less those it drove, and whether the player's place at the end is the one by the way driven.
    laps: i64,
    sector: i64,
    player_end: bool,
    /// Whether it finished.
    finished: bool,
}

/// The course distance of where car `i` stands (Q16 m), the one nearest `near` of the roads under it.
fn stands_at(w: &World<Classic>, i: usize, near: i64) -> Option<i64> {
    let co = w.race.course.as_deref()?;
    let b = &w.cars.body.rows[i].position;
    let p = profile_classic::course::CoursePoint { x: b.x.0 << 4, y: course::whole::FROM_ABOVE, z: (b.y.0 << 4).wrapping_neg() };
    let len = i64::from(co.length);
    let gap = |d: i64| (d - near + len / 2).rem_euclid(len) - len / 2;
    let at = |&(s, _, h): &(u16, u32, i32)| i64::from(co.track_distance(s, profile_classic::course::CoursePoint { y: h, ..p }).0);
    co.faces_under(p, &mut ()).iter().map(at).min_by_key(|&d| gap(d).abs())
}

/// Opponent 1 put back when it comes to `from` on its first lap; the race to its end.
fn cost(s: &mut RaceSession, from: i32) -> Res<Option<Cost>> {
    let mut c = Cost::default();
    s.model.set_autopilot(true);
    let idle = [physics::DriverInput::default()];
    let len = i64::from(s.model.world().race.timing.length.0);
    let open = s.model.world().race.timing.point_to_point;
    for t in 0.. {
        let w = s.model.world();
        if w.cars.laps.rows[1].lap == 1 && (i64::from(w.cars.progress.rows[1].distance.0 - from)).abs() < 30 << 16 && w.cars.progress.rows[1].distance.0 >= from {
            break;
        }
        if t > 600 * 30 {
            return Ok(None);
        }
        s.model.tick(&idle);
    }
    let way = |w: &World<Classic>, i: usize| {
        let l = &w.cars.laps.rows[i];
        i64::from(l.lap - 1 - i16::from(l.backward_over_line)) * len + i64::from(w.cars.progress.rows[i].distance.0)
    };
    // (the car's own place stands in `true_way`: where it is, and its laps by how it got there)
    let mut true_way = i64::from(from);
    let was = s.model.ai_resets();
    run_out(s.model.world_mut(), 1);
    let mut backs = was;
    for t in 0..600 * 30 {
        s.model.tick(&idle);
        let (w, resets) = (s.model.world(), s.model.ai_resets());
        if t == 0 {
            if resets == was {
                return Ok(None);
            }
            c.got = f64::from(w.cars.progress.rows[1].distance.0) / 65536.0;
            c.no_road = crate::ends::on_no_road(w, 1);
        }
        // (put back, it is somewhere behind)
        let near = true_way - if resets != backs { 15 << 16 } else { 0 };
        backs = resets;
        if let Some(d) = stands_at(w, 1, near.rem_euclid(len)) {
            true_way = if open { d } else { near + (d - near + len / 2).rem_euclid(len) - len / 2 };
        }
        if t == 0 {
            c.stood = true_way as f64 / 65536.0;
        }
        c.again = resets - was - 1;
        let racing = |i: usize| w.cars.laps.rows[i].finish == FinishState::Racing;
        let n = w.cars.laps.rows.len();
        c.finished = !racing(1);
        if c.finished || !racing(0) {
            break;
        }
        c.laps = i64::from(w.cars.laps.rows[1].lap - i16::from(w.cars.laps.rows[1].backward_over_line)) - 1 - true_way.div_euclid(len);
        let here = true_way.rem_euclid(len);
        let lines = w.race.timing.sector_lines.iter().filter(|s| i64::from(s.0) <= here).count() as i64;
        c.sector = i64::from(w.cars.laps.rows[1].sector) - lines;
        if t < 3 {
            continue;
        }
        let off = (i64::from(w.cars.progress.rows[1].distance.0) - here).abs();
        let off = if open { off } else { off.min(len - off) };
        let real = |i: usize| if i == 1 { true_way } else { way(w, i) };
        let place = |i: usize| 1 + (0..n).filter(|&o| o != i && real(o) > real(i)).count();
        let shown = |i: usize| usize::from(w.race.order.place(race::ids::CarIndex(i as u16)).0.get());
        if off > 40 << 16 {
            c.distance_s += 1.0 / 30.0;
            c.order_s += if place(1) != shown(1) { 1.0 / 30.0 } else { 0.0 };
            c.player_s += if place(0) != shown(0) { 1.0 / 30.0 } else { 0.0 };
            c.places = c.places.max(place(1).abs_diff(shown(1)));
        }
        c.player_end = place(0) == shown(0);
    }
    Ok(Some(c))
}

/// A race of two laps for each place (at most [`PLACES`] of a course) where generation 4's rescue gives a car another
/// place's distance or no road, as that has it and as today's has it: what it costs.
pub fn places(mut c: Ctx, out: &Path, words: &str) -> Res<()> {
    let ids = crate::ends::ids(&c, words)?;
    let race = |c: &Ctx, id: &str, p: Profile| {
        let req = DriveRequest {
            course: Some(id.trim_start_matches("gt2-").to_string()),
            car: Some("gt2-dvpgn".into()),
            mode: RaceMode::Single { laps: 2, level: race::field::Level::Normal, seed: 1 },
            ..DriveRequest::default()
        };
        c.race(&req, &controls(p, false))
    };
    let runs: Vec<(&str, Profile)> = ids.iter().flat_map(|id| Profile::ALL.map(|p| (id.as_str(), p))).collect();
    c.generation = 4;
    let wrong = c.each(&runs, |_, (id, p)| -> Res<Vec<i32>> {
        let Ok(mut s) = race(&c, id, *p) else { return Ok(Vec::new()) };
        s.model.set_autopilot(true);
        for _ in 0..12 * 30 {
            s.model.tick(&[physics::DriverInput::default()]);
        }
        let Some(b) = crate::ends::back(&mut s)? else { return Ok(Vec::new()) };
        let mut all: Vec<i32> = b.elsewhere.iter().map(|x| x.0).chain(b.no_road).collect();
        all.sort_unstable();
        all.dedup();
        let n = all.len();
        Ok(if n <= PLACES { all } else { (0..PLACES).map(|k| all[k * (n - 1) / (PLACES - 1)]).collect() })
    })?;
    let mut work = Vec::new();
    for ((id, p), v) in runs.iter().zip(wrong) {
        work.extend(v?.into_iter().map(|d| (*id, *p, d)));
    }
    let mut t = String::from("generation\tcourse\tphysics\tfrom_m\tstood_m\tdistance_m\tno_road\tdistance_wrong_s\tplace_wrong_s\tby_places\tplayers_place_wrong_s\tput_back_again\tlaps_off\tsector_off\tfinished\tplayers_place_right_at_the_end\n");
    for g in [4, game::pad::GENERATION] {
        c.generation = g;
        for ((id, p, d), r) in work.iter().zip(c.each(&work, |_, (id, p, d)| cost(&mut race(&c, id, *p)?, *d))?) {
            let d = f64::from(*d) / 65536.0;
            let _ = match r? {
                None => writeln!(t, "{g}\t{id}\t{}\t{d:.0}\tnever there", p.name()),
                Some(c) => writeln!(
                    t,
                    "{g}\t{id}\t{}\t{d:.0}\t{:.0}\t{:.0}\t{}\t{:.1}\t{:.1}\t{}\t{:.1}\t{}\t{}\t{}\t{}\t{}",
                    p.name(), c.stood, c.got, c.no_road, c.distance_s, c.order_s, c.places, c.player_s, c.again, c.laps, c.sector, c.finished, c.player_end
                ),
            };
        }
    }
    std::fs::write(out, t).map_err(|e| format!("{}: {e}", out.display()))
}
