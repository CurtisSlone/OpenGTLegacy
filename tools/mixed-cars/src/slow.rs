//! Cars that get away slowly: how hard every car pulls away, the slow ones raced alone and in a field, races
//! with the rule for them and without it side by side, and their lines of the figures file.

use std::fmt::Write as _;
use std::path::Path;

use game::mixed::data::{Figures, Pool};
use game::race::{DriveRequest, RaceMode, RaceSession};
use physics::PhysicsModel;
use physics::choice::Level;
use computer_driver::{Drivers, hands::SLOW};

use crate::drivers::profile;
use course::fixtures::flat;
use crate::limits::{named, run as pedals};
use crate::standing::Tests;
use crate::titles::controls;
use crate::{Ctx, Res};

const KMH_100: f64 = 100.0 / 3.6;

fn save(out: &Path, t: String) -> Res<()> {
    std::fs::write(out, t).map_err(|e| format!("{}: {e}", out.display()))
}

/// A race of `cars` (one: alone) over `laps` laps, the first in the player's place on autopilot.
fn race(c: &Ctx, cars: &[&str], course: &str, level: Level, laps: u8) -> Res<RaceSession> {
    let field = cars[1..].iter().map(|id| game::mixed::Rival::car(id, None)).collect();
    let mode = RaceMode::Single { laps, level: race::field::Level::Normal, seed: 1 };
    let req = DriveRequest {
        course: Some(course.into()),
        car: Some(cars[0].into()),
        mode: if cars.len() > 1 { mode } else { RaceMode::Free },
        field: Some(field),
        ..DriveRequest::default()
    };
    let mut k = controls(profile(level), false);
    k.physics = profiles::choice(level);
    let mut s = c.race(&req, &k)?;
    s.model.set_autopilot(true);
    Ok(s)
}

/// `launches OUT.tsv LEVELS [COURSE]`: every car of the pool, its pull from a stand as the game's driver measures it.
pub fn launches(c: &Ctx, out: &Path, levels: &str, course: &str) -> Res<()> {
    let levels = named(levels)?;
    let pool = Pool::with(&c.roots, Figures::default());
    let rows = c.each(&pool.cars, |_, p| -> Res<String> {
        let mut t = p.id.clone();
        for l in &levels {
            let s = race(c, &[&p.id], course, *l, 1)?;
            let w = s.model.world();
            let d = Drivers::of(w, &Default::default(), false).ok_or("will not drive on the plane")?;
            let _ = write!(t, "\t{}\t{:.3}", w.cars.spec.rows[0].drivetrain.gear_count, d.cars[0].grip.launch);
        }
        Ok(t)
    })?;
    let mut t = String::from("car");
    levels.iter().for_each(|l| t.push_str(&format!("\tgears\t{}", l.key())));
    for (p, r) in pool.cars.iter().zip(rows) {
        t.push('\n');
        t.push_str(&r.unwrap_or_else(|e| format!("{}\t{e}", p.id)));
    }
    save(out, t + "\n")
}

/// `slow OUT.tsv CARS LEVELS COURSES`: three laps of each car (with commas; a field: its cars with +) with GT2's driver and with
/// the game's own: when it finished them, its best lap, how long it took to 100 km/h, how often it was put back; beside
/// it 0 to 100 by the pedals on a flat plane.
pub fn slow(c: &Ctx, out: &Path, cars: &str, levels: &str, courses: &str) -> Res<()> {
    let levels = named(levels)?;
    let mut work: Vec<(Vec<&str>, Level, &str, bool)> = Vec::new();
    for group in cars.split(',') {
        for course in courses.split(',') {
            for l in &levels {
                work.extend([false, true].map(|own| (group.split('+').collect(), *l, course, own)));
            }
        }
    }
    let rows = c.each(&work, |_, (ids, level, course, own)| -> Res<String> {
        let mut s = race(c, ids, course, *level, 3)?;
        Tests { own: own.then(|| "b".into()), ..Default::default() }.apply(&mut s);
        let n = ids.len();
        if s.model.cars().len() != n {
            return Err(format!("{} of {n} cars", s.model.cars().len()));
        }
        let at = |s: &RaceSession| -> Vec<[f64; 2]> {
            s.model.world().cars.body.rows.iter().map(|b| [f64::from(b.position.x.0) / 4096.0, f64::from(b.position.y.0) / 4096.0]).collect()
        };
        let (mut was, mut resets) = (at(&s), 0);
        let (mut lap, mut from, mut best) = (vec![1i16; n], vec![0.0; n], vec![f64::MAX; n]);
        let (mut home, mut hundred, mut back) = (vec![None::<f64>; n], vec![None::<f64>; n], vec![0u32; n]);
        while s.model.race().clock < 900.0 && home.iter().any(Option::is_none) {
            s.model.tick(&[physics::DriverInput::default()]);
            let (t, now, r) = (s.model.race().clock, at(&s), s.model.ai_resets());
            let w = s.model.world();
            for i in 0..n {
                back[i] += u32::from(r > resets && (now[i][0] - was[i][0]).hypot(now[i][1] - was[i][1]) > 5.0);
                if f64::from(w.cars.body.rows[i].speed.0) / 4096.0 >= KMH_100 {
                    hundred[i] = hundred[i].or(Some(t));
                }
                let l = w.cars.laps.rows[i].lap;
                if l > lap[i] && home[i].is_none() {
                    best[i] = best[i].min(t - from[i]);
                    (lap[i], from[i]) = (l, t);
                }
                if l > 3 || w.cars.laps.rows[i].finish_time.is_some() {
                    home[i] = home[i].or(Some(t));
                }
            }
            (was, resets) = (now, r);
        }
        let say = |x: Option<f64>| x.map_or("-".into(), |x| format!("{x:.1}"));
        let mut t = String::new();
        for i in 0..n {
            let _ = writeln!(
                t,
                "{}\t{}\t{course}\t{n}\t{}\t{}\t{}\t{}\t{}\t{}",
                ids[i], level.key(), if *own { "own" } else { "gt2" }, lap[i] - 1 + i16::from(home[i].is_some() && lap[i] < 4), say(home[i]),
                say(Some(best[i]).filter(|b| *b < f64::MAX)), say(hundred[i]), back[i]
            );
        }
        Ok(t)
    })?;
    let plane = std::sync::Arc::new(flat(0));
    let mut ids: Vec<&str> = cars.split([',', '+']).collect();
    ids.sort_unstable();
    ids.dedup();
    let by_hand: Vec<(&str, Level)> = ids.iter().flat_map(|id| levels.iter().map(move |l| (*id, *l))).collect();
    let foot = c.each(&by_hand, |_, (id, l)| -> Res<Option<f64>> {
        let v = pedals(c, id, *l, false, &plane, 0, |t, k| (t < 60.0 && k.speed < KMH_100).then_some((0.0, 1.0, 0.0)))?;
        Ok(v.last().is_some_and(|x| x.1.speed >= KMH_100).then(|| v.iter().map(|x| x.0).sum()))
    })?;
    let mut t = String::from("car\tlevel\tcourse\tcars\tdriver\tlaps\thome\tbest\tto_100\tput_back\n");
    for (w, r) in work.iter().zip(rows) {
        t.push_str(&r.unwrap_or_else(|e| format!("{}\t{}\t{}\t{e}\n", w.0.join("+"), w.1.key(), w.2)));
    }
    for ((id, l), f) in by_hand.iter().zip(foot) {
        let f = f.map_or_else(|e| e, |f| f.map_or("-".into(), |f| format!("{f:.1}")));
        let _ = writeln!(t, "{id}\t{}\tflat plane\t1\tpedals\t\t\t\t{f}", l.key());
    }
    save(out, t)
}

/// `same OUT.tsv LEVELS COURSES SEEDS SECONDS`: Arcade races of six, drawn as the game draws them, with the rule and without it, tick
/// beside tick: the first tick on which anything of the two worlds differs, and the cars in them that the rule is for.
pub fn same(c: &Ctx, out: &Path, levels: &str, courses: &str, seeds: u32, seconds: f64) -> Res<()> {
    let pool = Pool::read(&c.roots);
    let mut work: Vec<(Level, &str, u32, bool)> = Vec::new();
    for l in named(levels)? {
        for course in courses.split(',') {
            work.extend((1..=seeds).flat_map(|s| [(l, course, s, false), (l, course, s, true)]));
        }
    }
    let rows = c.each(&work, |m, (level, course, seed, own)| -> Res<String> {
        let picks: Vec<u16> = (0..5).map(|k| (seed * 31 + k * 17) as u16 % 200 + 1).collect();
        let d = game::mixed::draw_arcade(m, &pool, Some("gt2-dvpgn"), course, &picks, *seed, profile(*level))?;
        let ids: Vec<&str> = std::iter::once("gt2-dvpgn")
            .chain(d.field.iter().filter_map(|r| if let game::mixed::Rival::Car { id, .. } = r { Some(id.as_str()) } else { None }))
            .collect();
        let mut slow: Vec<String> = Vec::new();
        let mut build = |on: bool| -> Res<RaceSession> {
            let mut s = race(c, &ids, course, *level, 9)?;
            s.model.world_mut().race.slow_cars = on;
            Tests { own: own.then(|| "cbsa".into()), ..Default::default() }.apply(&mut s);
            let w = s.model.world_mut();
            if let Some(d) = computer_driver::drivers_of(&w.race.drivers) {
                slow.extend(d.cars.iter().zip(&ids).filter(|(d, _)| on && d.grip.launch < SLOW).map(|x| x.1.to_string()));
            }
            if slow.is_empty() && let Some(d) = computer_driver::drivers_of_mut(&mut w.race.drivers) {
                // (only measured with the rule, and read by nothing else)
                d.cars.iter_mut().for_each(|c| c.grip.launch = 9.0);
            }
            Ok(s)
        };
        let (mut a, mut b) = (build(false)?, build(true)?);
        let w = b.model.world();
        let one = w.cars.spec.rows.iter().zip(&ids).filter(|(s, _)| s.drivetrain.gear_count == 1);
        slow.extend(one.map(|x| x.1.to_string()));
        let (mut ticks, mut apart) = (0u32, None);
        while a.model.race().clock < seconds && apart.is_none() {
            a.model.tick(&[physics::DriverInput::default()]);
            b.model.tick(&[physics::DriverInput::default()]);
            ticks += 1;
            let (x, y) = (a.model.world(), b.model.world());
            let (r, q) = (&x.race, &y.race);
            let minds = computer_driver::drivers_of(&r.drivers).map(|d| (&d.cars, &d.seen))
                == computer_driver::drivers_of(&q.drivers).map(|d| (&d.cars, &d.seen));
            if x.cars != y.cars || r.modern != q.modern || r.clock != q.clock || r.rng != q.rng || r.pairs != q.pairs || !minds {
                apart = Some(ticks);
            }
        }
        // (and everything else there is, at the end)
        b.model.world_mut().race.slow_cars = false;
        let all = apart.is_some() || a.model.world() == b.model.world();
        let what = apart.map_or(if all { "same".into() } else { "differs at the end".into() }, |t| format!("differs from tick {t}"));
        Ok(format!("{}\t{course}\t{seed}\t{}\t{ticks}\t{what}\t{}\t{}", level.key(), if *own { "own" } else { "gt2" }, if slow.is_empty() { "-".into() } else { slow.join(",") }, ids.join(",")))
    })?;
    let mut t = String::from("level\tcourse\tseed\tdriver\tticks\tresult\tslow\tcars\n");
    for (w, r) in work.iter().zip(rows) {
        t.push_str(&r.unwrap_or_else(|e| format!("{}\t{}\t{}\t{e}", w.0.key(), w.1, w.2)));
        t.push('\n');
    }
    save(out, t)
}

/// `slopes OUT.tsv`: how steeply the road climbs under the first six grid places of every course an event is raced on, the way the cars
/// face, percent, the steepest first.
pub fn slopes(c: &Ctx, out: &Path) -> Res<()> {
    let book = game::events::book::Book::with(&c.roots, &game::events::programs::Programs::default());
    let raced = book.events.iter().flat_map(|e| &e.races).flat_map(|r| r.course.iter().chain(&r.courses));
    let ids: Vec<&String> = raced.collect::<std::collections::BTreeSet<_>>().into_iter().collect();
    let rows = c.each(&ids, |_, id| -> Res<Vec<f64>> {
        let s = race(c, &["gt2-dvpgn"], id, Level::Classic, 1)?;
        let co = s.model.world().race.course.clone().ok_or("no course")?;
        let h = f64::from(co.grid_heading) / 4096.0 * std::f64::consts::TAU;
        let at = |g: &[i32; 3], m: f64| {
            let d = m * 65536.0;
            let p = profile_classic::course::CoursePoint { x: g[0] + (h.sin() * d) as i32, y: g[1].saturating_add(2 << 16), z: g[2] - (h.cos() * d) as i32 };
            let y = co.probe(co.nearest_section(p), p).height;
            (y != 0x7FFF_FFFF).then(|| f64::from(y) / 65536.0)
        };
        let places = co.grid_slots.iter().take(6).filter(|g| **g != [0; 3]);
        Ok(places.filter_map(|g| Some((at(g, 2.0)? - at(g, -2.0)?) / 4.0 * 100.0)).collect())
    })?;
    let most = |v: &[f64]| v.iter().copied().fold(f64::MIN, f64::max);
    let mut all: Vec<(&String, Vec<f64>)> = Vec::new();
    for (id, r) in ids.into_iter().zip(rows) {
        match r {
            Ok(v) => all.push((id, v)),
            Err(e) => println!("{id}: {e}"),
        }
    }
    all.sort_by(|a, b| most(&b.1).total_cmp(&most(&a.1)));
    let mut t = String::from("course\tplaces\n");
    for (id, v) in all {
        let v: Vec<String> = v.iter().map(|x| format!("{x:.1}")).collect();
        let _ = writeln!(t, "{id}\t{}", v.join(" "));
    }
    save(out, t)
}

/// The steepest mean rise of the main line over `m` meters, percent.
fn steepest(road: &computer_driver::road::Road, m: f64) -> f64 {
    let (at, n) = (&road.at, road.at.len());
    let mut most = 0.0f64;
    for k in 0..n {
        let (mut j, mut far, mut up) = (k, 0.0, 0.0);
        while far < m {
            let next = if j + 1 < n { j + 1 } else if road.closed { 0 } else { break };
            let d = (at[next].p[0] - at[j].p[0]).hypot(at[next].p[1] - at[j].p[1]);
            (far, up, j) = (far + d, up + at[j].rise[0] * d, next);
        }
        if far >= m {
            most = most.max(up / far * 100.0);
        }
    }
    most
}

/// The lengths a course's climbs are read over, m.
const OVER: [f64; 8] = [20.0, 50.0, 100.0, 200.0, 300.0, 400.0, 600.0, 1000.0];

/// Every course an event is raced on and every imported one, with the steepest of its line over [`OVER`], percent.
fn climbs_of(c: &Ctx) -> Res<Vec<(String, Res<[f64; 8]>)>> {
    let book = game::events::book::Book::with(&c.roots, &game::events::programs::Programs::default());
    let raced = book.events.iter().flat_map(|e| &e.races).flat_map(|r| r.course.iter().chain(&r.courses)).cloned();
    let imported = crate::imported::records(c, None)?.into_iter().map(|r| r.0);
    let ids: Vec<String> = raced.chain(imported).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
    let rows = c.each(&ids, |_, id| -> Res<[f64; 8]> {
        let s = race(c, &["gt2-dvpgn"], id, Level::Classic, 1)?;
        let w = s.model.world();
        let (course, t) = (w.race.course.as_deref().ok_or("no course")?, w.race.classic_tables.as_deref().ok_or("no tables")?);
        let road = computer_driver::road::Road::of(course, &w.race.ai_lines, t).ok_or("no line")?;
        Ok(OVER.map(|m| steepest(&road, m)))
    })?;
    Ok(ids.into_iter().zip(rows).collect())
}

/// `steep OUT.tsv`: those figures.
pub fn steep(c: &Ctx, out: &Path) -> Res<()> {
    let mut t = format!("course\t{}\n", OVER.map(|m| m.to_string()).join("\t"));
    for (id, r) in climbs_of(c)? {
        let _ = writeln!(t, "{id}\t{}", r.map_or_else(|e| e, |v| v.map(|x| format!("{x:.1}")).join("\t")));
    }
    save(out, t)
}

/// `climbs OUT.tsv LAUNCHES.tsv`: the game's file of cars that cannot climb (systems/game/data/climbs.tsv), from what `launches` wrote for
/// all four levels and every course's steepest 100 m.
pub fn climbs(c: &Ctx, out: &Path, launches: &str) -> Res<()> {
    // (stronger cars and flatter courses than these can decide nothing)
    const WEAK: f64 = 2.5;
    const FLAT: f64 = 2.0;
    let all = std::fs::read_to_string(launches).map_err(|e| format!("{launches}: {e}"))?;
    let mut t = String::from(
        "# The cars that pull away weakly and how steep the courses are: numbers of our own, measured by tools/mixed-cars (climbs).\n\
         # The format: systems/game/src/mixed/climbs.rs.\nversion\t1\ntool\tmixed-cars\t2\n",
    );
    for line in all.lines().skip(1) {
        let w: Vec<&str> = line.split('\t').collect();
        let [id, gears, classic, _, amateur, _, professional, _, master] = w[..] else {
            println!("{line}");
            continue;
        };
        let n = |x: &str| x.parse::<f64>().map_err(|e| format!("{line}: {e}"));
        let (classic, modern) = (n(classic)?, n(amateur)?.min(n(professional)?).min(n(master)?));
        // (a one-speed car's clutch has a rule of its own, which this pull is not measured with)
        if gears != "1" && classic.min(modern) < WEAK {
            let _ = writeln!(t, "car\t{id}\t{classic:.3}\t{modern:.3}");
        }
    }
    for (id, r) in climbs_of(c)? {
        match r {
            Ok(v) if v[2] >= FLAT => drop(writeln!(t, "course\t{id}\t{:.1}", v[2])),
            Ok(_) => {}
            Err(e) => println!("{id}: {e}"),
        }
    }
    save(out, t)
}

/// `leftout OUT.tsv SEEDS [COURSE]`: the field of every event and of Arcade races on every steep course, drawn with the rule for cars that cannot
/// climb and without it: where the two differ, the cars that were left out. A field of nothing else is KEPT; one that differs without such a
/// car, or that was drawn again and still has one, is WRONG. COURSE: every event as if it were raced there. Printed too: where a car of the climbs file is drawn at all, and the steepest of its courses for it.
pub fn leftout(c: &Ctx, out: &Path, seeds: u32, there: Option<&str>) -> Res<()> {
    use game::mixed::{Rival, climbs, data::Profile, title, words};
    let with = Pool::read(&c.roots);
    let without = Pool { climbs: climbs::Climbs::default(), ..with.clone() };
    let mut book = game::events::book::Book::with(&c.roots, &game::events::programs::Programs::default());
    if let Some(id) = there {
        book.events.iter_mut().flat_map(|e| &mut e.races).for_each(|r| (r.course, r.courses) = (Some(id.into()), Vec::new()));
    }
    enum Of<'a> {
        Event(&'a ovol::models::records::event::Event),
        Arcade(String),
    }
    let events = book.events.iter().filter(|e| !e.races.is_empty()).map(Of::Event);
    let arcade = crate::imported::records(c, None)?.into_iter().map(|r| Of::Arcade(r.0));
    let work: Vec<(Of<'_>, Profile)> = events.chain(arcade).flat_map(|w| Profile::ALL.map(|p| (match &w { Of::Event(e) => Of::Event(e), Of::Arcade(id) => Of::Arcade(id.clone()) }, p))).collect();
    let rows = c.each(&work, |m, (of, p)| -> (u32, Vec<String>, std::collections::BTreeSet<String>) {
        let (mut n, mut lines, mut weak) = (0, Vec::new(), std::collections::BTreeSet::new());
        for seed in 1..=seeds {
            let mut draw = |pool: &Pool| match of {
                Of::Event(e) if game::events::title::is_title(&e.id) || game::events::programs::is_own(&e.id) => {
                    let count = usize::from(game::events::title::cars(&e.races[0])) - 1;
                    title::draw_on(m, &c.roots, pool, e, count, seed, *p, seed % 2 == 1).ok()
                }
                Of::Event(e) => {
                    let code = game::events::book::Book::code(e)?;
                    game::mixed::draw(m, &c.data, pool, e, &code.round(u8::from(e.races.len() > 1)), seed, *p).ok()
                }
                Of::Arcade(id) => {
                    let picks: Vec<u16> = (0..5).map(|k| (seed * 31 + k * 17) as u16 % 38 + 1).collect();
                    game::mixed::draw_arcade(m, pool, Some("gt2-dvpgn"), id, &picks, seed, *p).ok()
                }
            };
            let (Some(a), Some(b)) = (draw(&without), draw(&with)) else { continue };
            n += 1;
            let (name, courses) = match of {
                Of::Event(e) => (e.id.as_str(), climbs::courses_of(e)),
                Of::Arcade(id) => (id.as_str(), vec![id.as_str()]),
            };
            let cannot = |d: &game::mixed::Drawn| -> Vec<String> {
                let ids = d.field.iter().filter_map(|r| if let Rival::Car { id, .. } = r { Some(id.clone()) } else { None });
                ids.filter(|id| !with.climbs.gets_up(id, &courses, *p)).collect()
            };
            let (was, is) = (cannot(&a), cannot(&b));
            for r in &a.field {
                if let Rival::Car { id, .. } = r && !with.climbs.gets_up(id, &[with.climbs.steepest()], *p) {
                    weak.insert(format!("{name}: {id} {} on {}", p.name(), courses.join(" ")));
                }
            }
            if a.field != b.field || !was.is_empty() {
                let wrong = if was.is_empty() { "WRONG" } else if is.is_empty() { "" } else if a.field == b.field { "KEPT" } else { "WRONG" };
                lines.push(format!("{name}\t{}\t{seed}\t{}\t{}\t{}\t{wrong}", p.name(), was.join(","), words(&a.field), words(&b.field)));
            }
        }
        (n, lines, weak)
    })?;
    rows.iter().flat_map(|r| &r.2).for_each(|w| println!("weak: {w}"));
    let fields: u32 = rows.iter().map(|r| r.0).sum();
    let lines: Vec<String> = rows.into_iter().flat_map(|r| r.1).collect();
    let n = |w: &str| lines.iter().filter(|l| l.ends_with(w)).count();
    println!("{fields} fields, {} with such a car: {} drawn again, {} kept, {} wrong", lines.len(), n("\t"), n("KEPT"), n("WRONG"));
    save(out, format!("what\tprofile\tseed\tleft_out\twithout_the_rule\twith_it\t\n{}\n", lines.join("\n")))
}
