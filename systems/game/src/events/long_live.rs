//! A long race kept in the middle and taken up by the same race built again, on the installed roots.

use physics::{DriverInput, PhysicsModel};

use crate::tests::support::roots;
use crate::pad::Controls;
use crate::race::{DriveRequest, RaceMode, RaceSession, TireChoice, build};

/// The state as text without the camera, which a race taken up begins anew.
fn seen(s: &RaceSession) -> String {
    let d = s.model.dump();
    d.lines().filter(|l| !l.starts_with("camera")).collect::<Vec<_>>().join("\n")
}

/// The first line of two texts that differs, cut short round the place.
pub(crate) fn apart(a: &str, b: &str) -> String {
    for (x, y) in a.lines().zip(b.lines()) {
        if x != y {
            let at = x.bytes().zip(y.bytes()).take_while(|(p, q)| p == q).count().saturating_sub(60);
            let cut = |s: &str| String::from_utf8_lossy(&s.as_bytes()[at.min(s.len())..(at + 160).min(s.len())]).into_owned();
            return format!("\n  {}\n  {}", cut(x), cut(y));
        }
    }
    format!("{} and {} bytes", a.len(), b.len())
}

/// When a race is kept.
#[derive(Clone, Copy, Debug, PartialEq)]
enum At {
    MidLap,
    Touching,
    PlayerStops,
    OtherInBox,
    PutBack,
    LapLine,
    /// The fourth car gets away from its place or its box, slower than 1.6 m/s.
    SlowLaunch,
}

/// What the race keeps now.
fn state(s: &RaceSession) -> Vec<u8> {
    s.model.keep().expect("a race that can be kept")
}

struct Follower {
    at: At,
    s: RaceSession,
    ticks: u32,
}

/// Drives one race, keeps it at each [`At`], and lets every race taken up go on beside it with the same inputs, compared
/// every tick. The moments seen, or what went another way.
fn alike(course: &str, physics: &str, wear: TireChoice, skip: Option<&[u8]>) -> Result<Vec<At>, String> {
    let mut c = Controls::default();
    c.set("physics", physics).unwrap();
    let level = race::field::Level::Normal;
    let req = DriveRequest { course: Some(course.into()), mode: RaceMode::Single { laps: 99, level, seed: 5 }, tires: wear, ..Default::default() };
    alike_in(&req, &c, skip)
}

fn alike_in(req: &DriveRequest, c: &Controls, skip: Option<&[u8]>) -> Result<Vec<At>, String> {
    let wear = req.tires;
    let new = || build(&roots(), req, c);
    let mut s = new()?;
    s.model.set_autopilot(true);
    let cars = s.model.world().car_count();
    let mut beside: Vec<Follower> = Vec::new();
    let mut met: Vec<At> = Vec::new();
    let mut timer = vec![0u16; cars];
    let (mut lap, mut after, mut tick) = (0, 0u32, 0u32);
    // three laps after the last moment, and no more than 25 minutes
    while after < 3 && tick < 25 * 60 * 30 {
        tick += 1;
        // (the player's own hands for a while: every kind of input goes the same way too)
        let by_hand = tick % 1800 >= 1500;
        if tick % 1800 == 1500 || tick.is_multiple_of(1800) {
            s.model.set_autopilot(!by_hand);
            beside.iter_mut().for_each(|f| f.s.model.set_autopilot(!by_hand));
        }
        let input = DriverInput {
            steer: if by_hand { ((tick as f32) / 37.0).sin() * 0.2 } else { 0.0 },
            throttle: if by_hand { 0.6 } else { 0.0 },
            brake: if by_hand && tick % 90 < 12 { 0.7 } else { 0.0 },
            shift_up: by_hand && tick.is_multiple_of(70),
            ..Default::default()
        };
        s.model.tick(&[input]);
        let (whole, text) = if beside.is_empty() { (vec![], String::new()) } else { (state(&s), seen(&s)) };
        for f in &mut beside {
            f.s.model.tick(&[input]);
            f.ticks += 1;
            let (b, t) = (state(&f.s), seen(&f.s));
            if b != whole || t != text {
                return Err(format!("{:?}, tick {} after it:{}", f.at, f.ticks, apart(&text, &t)));
            }
        }
        // worn tires now and not in an hour: the first and the third car ask for new ones; and two cars set against each other
        // (moved from outside, which modern has to see the same way too)
        let push = |s: &mut RaceSession| {
            let c = &mut s.model.world_mut().cars;
            match tick {
                900 | 1300 | 1350 if wear != TireChoice::Off => {
                    let i = [0, 2, 3][[900, 1300, 1350].iter().position(|t| *t == tick).unwrap_or(0)];
                    c.tires.rows[i].low_grip = true;
                    c.race_state.rows[i].pit_request = true;
                }
                1100 => {
                    let mut at = c.body.rows[4];
                    at.position.x.0 += 4096;
                    at.position.y.0 += 4096;
                    (c.body.rows[5], c.ground.rows[5], c.progress.rows[5]) = (at, c.ground.rows[4], c.progress.rows[4]);
                }
                _ => {}
            }
        };
        push(&mut s);
        beside.iter_mut().for_each(|f| push(&mut f.s));
        let w = s.model.world();
        let stops: Vec<bool> = (0..cars).map(|i| timer[i] == 0 && w.cars.race_state.rows[i].pit_timer > 0).collect();
        let others = (1..cars).any(|i| w.cars.race_state.rows[i].pit_timer > 20);
        timer = (0..cars).map(|i| w.cars.race_state.rows[i].pit_timer).collect();
        // (classic has taken the mark off again by the end of its tick: the two cars are in one another then)
        let [p, q] = [w.cars.body.rows[4].position, w.cars.body.rows[5].position];
        let near = (p.x.0 - q.x.0).abs() < 8192 && (p.y.0 - q.y.0).abs() < 8192;
        let touching = w.cars.contacts.rows.iter().filter(|c| c.car).count() > 1 || (w.race.modern.is_none() && near);
        let over = w.cars.laps.rows[0].lap > lap;
        lap = w.cars.laps.rows[0].lap;
        let mut now = None;
        let mut want = |at: At, is: bool| {
            if is && now.is_none() && !met.contains(&at) {
                now = Some(at);
            }
        };
        let (slow, free) = (w.cars.body.rows[3].speed.0, w.cars.race_state.rows[3].pit_timer == 0 && w.race.hold.fields_left.0 == 0);
        want(At::SlowLaunch, free && (800..6500).contains(&slow));
        want(At::PlayerStops, stops[0]);
        want(At::OtherInBox, others);
        want(At::Touching, touching);
        want(At::LapLine, over && lap > 1);
        want(At::MidLap, tick == 700);
        // (classic on GT2's own courses has no rescue)
        let rescued = w.race.modern.is_some() || w.race.own_ai.is_some();
        if tick == 2400 && rescued && beside.iter().all(|f| f.at != At::PutBack) {
            // (a rescue moves a car outside the models' tick: only the new race's followers see it)
            let mut other = new()?;
            let kept = state(&s);
            other.model.take_up(&kept).map_err(|e| format!("{e:?}"))?;
            if super::live::put_back(&mut other, 3) {
                let kept = state(&other);
                let mut third = new()?;
                third.model.take_up(&kept).map_err(|e| format!("{e:?}"))?;
                for k in 0..1800 {
                    other.model.tick(&[DriverInput::default()]);
                    third.model.tick(&[DriverInput::default()]);
                    if state(&other) != state(&third) || seen(&other) != seen(&third) {
                        return Err(format!("PutBack, tick {k} after it:{}", apart(&seen(&other), &seen(&third))));
                    }
                }
                met.push(At::PutBack);
            }
        }
        if let Some(at) = now {
            let kept = match skip {
                Some(name) => renamed(&state(&s), name),
                None => state(&s),
            };
            let mut f = new()?;
            let notes = f.model.take_up(&kept).map_err(|e| format!("{at:?}: {e:?}"))?;
            if skip.is_none() && notes != Default::default() {
                return Err(format!("{at:?}: {notes:?}"));
            }
            met.push(at);
            beside.push(Follower { at, s: f, ticks: 0 });
            after = 0;
        } else if over {
            after += 1;
        }
        if s.model.race().phase == physics::model::RacePhase::Ended {
            return Err("the race ended".into());
        }
    }
    Ok(met)
}

/// The kept bytes with one field's name changed, as a build that does not know it would meet them: the field is not read.
fn renamed(b: &[u8], name: &[u8]) -> Vec<u8> {
    let at: Vec<usize> = (2..b.len().saturating_sub(name.len()))
        .filter(|&k| &b[k..k + name.len()] == name && usize::from(b[k - 1]) == name.len())
        .collect();
    assert_eq!(at.len(), 1, "{}", String::from_utf8_lossy(name));
    let mut b = b.to_vec();
    b[at[0]] = b'X';
    b
}

/// A race with tire wear on `course` may stop.
fn pit_lane(course: &str) -> bool {
    let mode = RaceMode::Single { laps: 99, level: race::field::Level::Normal, seed: 5 };
    let req = DriveRequest { course: Some(course.into()), mode, tires: TireChoice::On, ..Default::default() };
    let s = build(&roots(), &req, &Controls::default()).unwrap();
    s.model.world().race.ai_lines.lines[4].is_some()
}

/// `LONG_COURSES` and `LONG_PHYSICS` (words with commas) race others than these.
pub(super) fn words(key: &str, or: &str) -> Vec<String> {
    std::env::var(key).unwrap_or(or.into()).split(',').map(str::to_string).collect()
}

/// The race goes on the same to the last bit after it was kept and taken up, at any moment, on every level.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn a_race_taken_up_goes_on_the_same() {
    let mut wrong = Vec::new();
    for course in words("LONG_COURSES", "gt2-laguna,gt3-l-circle100-wet1,gt4-tsukuba-wet") {
        let stops = [At::PlayerStops, At::OtherInBox];
        let pits = pit_lane(&course);
        for physics in words("LONG_PHYSICS", "classic,amateur,professional,master") {
            for wear in [TireChoice::On, TireChoice::Off] {
                let at = std::time::Instant::now();
                match alike(&course, &physics, wear, None) {
                    Ok(met) if !met.contains(&At::Touching) || (pits && wear == TireChoice::On && !stops.iter().all(|a| met.contains(a))) => wrong.push(format!("{course} {physics} {wear:?}: only {met:?}")),
                    Ok(met) => println!("{course} {physics} wear {wear:?}: the same, kept at {met:?}, {:.0?}", at.elapsed()),
                    Err(e) => {
                        println!("{course} {physics} wear {wear:?}: WRONG {e}");
                        wrong.push(format!("{course} {physics} {wear:?}"));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// The same with sixteen cars and a rolling start, the fourth of them with one speed (it gets away slowly);
/// and with six from the grid.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn a_race_with_a_slow_car_goes_on_the_same() {
    for (physics, cars, start) in [("classic", "16", "rolling"), ("master", "16", "rolling"), ("classic", "standard", "standing"), ("master", "standard", "standing")] {
        let (req, c) = with_a_slow_car(physics, cars, start);
        let met = alike_in(&req, &c, None).unwrap_or_else(|e| panic!("{physics} {cars} {start}: WRONG {e}"));
        println!("{physics}, grid {cars}, {start}, a one-speed car: the same, kept at {met:?}");
        assert!([At::SlowLaunch, At::OtherInBox, At::PlayerStops].iter().all(|a| met.contains(a)), "{met:?}");
    }
    let (req, c) = with_a_slow_car("master", "standard", "standing");
    let e = alike_in(&req, &c, Some(b"got")).expect_err("it goes another way");
    println!("without `got`: {e}");
}

/// A race whose fourth car has one speed.
fn with_a_slow_car(physics: &str, cars: &str, start: &str) -> (DriveRequest, Controls) {
    let mut c = Controls::default();
    for (k, v) in [("physics", physics), ("debug-grid", cars), ("debug-start", start)] {
        c.set(k, v).unwrap();
    }
    let mode = RaceMode::Single { laps: 99, level: race::field::Level::Normal, seed: 5 };
    let req = DriveRequest { course: Some("gt2-laguna".into()), mode, tires: TireChoice::On, ..Default::default() };
    // (its field as drawn, with that car in it)
    let s = build(&roots(), &req, &c).unwrap();
    let mut field = s.request.field.clone().expect("a drawn field");
    field[2] = crate::mixed::Rival::car("gt4-toyt0008", None);
    let req = DriveRequest { field: Some(field), ..req };
    let s = build(&roots(), &req, &c).unwrap();
    let w = s.model.world();
    assert_eq!(w.cars.spec.rows[3].drivetrain.gear_count, 1);
    assert!(if cars == "16" { w.car_count() == 16 } else { w.car_count() == 6 } && w.race.rolling.is_some() == (start == "rolling"));
    (req, c)
}

/// The test above sees a field that is missing: without `written` modern takes every car over from GT2's rounded numbers.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn a_field_left_out_is_seen() {
    let e = alike("gt2-laguna", "master", TireChoice::On, Some(b"written")).expect_err("it goes another way");
    println!("without `written`: {e}");
    assert!(e.contains("after it"), "{e}");
}

/// On each of the eight sets of installs with GT2 the Endurance League has its 14 events: a course with a pit lane and wear, a
/// full field of cars that may enter, without the player's own where enough others are installed, and a prize car. Every
/// course the file names has its lane, whatever is installed. Which prize cars may not enter their own event is named here.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn the_endurance_league_on_every_install() {
    use crate::events::programs::Programs;
    use crate::mixed::data::{Pool, Profile};
    use menu::events::Hall;
    let programs = Programs::default();
    for c in programs.courses_of(Hall::LongRaces) {
        assert!(pit_lane(c), "{c}");
    }
    let mut outside = std::collections::BTreeSet::new();
    for titles in [
        &["gt2"][..],
        &["gt2", "gt1"],
        &["gt2", "gt3"],
        &["gt2", "gt4"],
        &["gt2", "gt1", "gt3"],
        &["gt2", "gt1", "gt4"],
        &["gt2", "gt3", "gt4"],
        &["gt2", "gt1", "gt3", "gt4"],
    ] {
        let mut r = super::live::game_on(titles, "professional", "gt2-t2g8r");
        r.script("connect 0\nwait 1\nevents open long\nwait 0.3\n").unwrap();
        let m = &r.game.menu.events.model;
        assert_eq!((m.physics.as_str(), m.tabs.len()), ("Master", 3), "{titles:?}");
        let rows: Vec<_> = m.tabs.iter().flat_map(|t| &t.rows).cloned().collect();
        assert_eq!(rows.len(), 14, "{titles:?}");
        for x in &rows {
            assert!(x.license.is_empty() && x.cars.len() == 1, "{titles:?} {}", x.id);
            assert!(!x.refused.as_deref().is_some_and(|w| w.contains("License") || w.contains("Not yet")), "{titles:?} {}: {:?}", x.id, x.refused);
        }
        let on = r.game.session.roots.clone();
        let (o, classic) = crate::mixed::classic_of(&on).unwrap();
        let pool = Pool::read(&on);
        let maker = &mut crate::mixed::entry::Maker::new(&on, &o, &classic).unwrap();
        let book = r.game.event_book.as_ref().unwrap();
        for e in rows.iter().map(|x| book.event(&x.id).unwrap()) {
            let count = usize::from(crate::events::title::cars(&e.races[0])) - 1;
            let want = crate::mixed::pick::Wants::of_title(e, &pool).unwrap();
            let may: Vec<_> = pool.cars.iter().filter(|c| want.admits(c) && c.pace[Profile::Modern as usize].is_some()).collect();
            let own = may[may.len() / 2];
            let names: std::collections::BTreeSet<_> = may.iter().map(|c| (&c.maker, &c.model)).collect();
            for seed in 0..6 {
                let d = crate::mixed::title::draw_on_for(maker, &on, &pool, e, count, seed, Profile::Modern, true, Some(&own.id)).unwrap();
                assert_eq!(d.field.len(), count, "{titles:?} {}", e.id);
                let twin = d.field.iter().any(|f| {
                    let crate::mixed::Rival::Car { id, .. } = f else { panic!("{}: a car of the pool", e.id) };
                    pool.cars.iter().any(|c| c.id == *id && (&c.maker, &c.model) == (&own.maker, &own.model))
                });
                assert!(names.len() <= count + 3 || !twin, "{titles:?} {}: {}", e.id, own.id);
            }
            let prize = &e.rewards.prizes[0].car;
            if pool.cars.iter().find(|c| c.id == *prize).is_none_or(|c| !want.admits(c)) {
                outside.insert((e.id.trim_start_matches("gtl-event-end-").to_string(), prize.clone()));
            }
            println!("{titles:?} {} on {:?}: {} cars of {} names may enter, {prize}", e.id, e.races[0].course, may.len(), names.len());
        }
    }
    println!("{outside:?}");
    let named = outside.iter().map(|(e, c)| (e.as_str(), c.as_str())).collect::<Vec<_>>();
    // (rewards of another class: a road car, a race car or a tuned race car)
    assert_eq!(named, [("motegi", "gt4-hond0061"), ("roadster", "gt4-mazd0075"), ("route5", "gt2-a2l7r"), ("trial", "gt2-uf40n")]);
}

/// A race by the clock ends at lap 999 whatever the clock says: no course of one is short enough for a car to get there at
/// 200 km/h all the race, stops included (prototypes come to 140 to 170 on the courses used).
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn a_race_by_the_clock_ends_by_the_clock() {
    let programs = crate::events::programs::Programs::default();
    let of = programs.by_the_clock();
    assert_eq!(of.len(), 20);
    for (c, minutes) in of {
        let mode = RaceMode::Single { laps: 9, level: race::field::Level::Normal, seed: 5 };
        let s = build(&roots(), &DriveRequest { course: Some(c.into()), mode, ..Default::default() }, &Controls::default()).unwrap();
        // (an imported course is measured in units a fifth shorter than GT2's own)
        let units = if c.starts_with("gt2-") { 65536.0 } else { 65536.0 * 1.2 };
        let lap = f64::from(s.model.world().race.course.as_ref().unwrap().length) / units;
        let laps = f64::from(minutes) * 60.0 * 200.0 / 3.6 / lap;
        println!("{c}: {lap:.0} m, at most {laps:.0} laps in {minutes} minutes");
        assert!(laps < 999.0, "{c}: {laps:.0} laps");
    }
}

/// Every course of the long races has a pit lane the cars can use: with tires that wear fast a car on worn tires stops,
/// is away again on new ones and does not come back at once, and none is left standing. LONG_COURSES: these courses in
/// their place, only told.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn every_stand_in_has_a_lane_that_works() {
    let programs = crate::events::programs::Programs::default();
    let asked: Vec<String> = words("LONG_COURSES", "").into_iter().filter(|c| !c.is_empty()).collect();
    let of = if asked.is_empty() {
        let all: std::collections::BTreeSet<String> = programs.courses_of(menu::events::Hall::LongRaces).into_iter().map(Into::into).collect();
        all.into_iter().collect()
    } else {
        asked.clone()
    };
    let mut wrong = Vec::new();
    for c in of {
        let mode = RaceMode::Single { laps: 255, level: race::field::Level::Normal, seed: 5 };
        let req = DriveRequest { course: Some(c.clone()), mode, tires: TireChoice::On, ..Default::default() };
        let mut k = Controls::default();
        k.set("physics", "master").unwrap();
        k.physics.modern.set += ",wear_scale=1";
        let mut s = match build(&roots(), &req, &k) {
            Ok(s) => s,
            Err(e) if !asked.is_empty() => {
                println!("{c}: {e}");
                continue;
            }
            Err(e) => panic!("{c}: {e}"),
        };
        s.model.set_autopilot(true);
        let n = s.model.world().car_count();
        let rate = s.model.world().race.tick_rate.0 as usize;
        let mut was = vec![false; n];
        let mut stops: Vec<Vec<u16>> = vec![Vec::new(); n];
        let (mut still, mut longest, mut least) = (vec![0; n], 0, 4096);
        for _ in 0..200 * 60 * rate {
            s.model.tick(&[DriverInput::default()]);
            let w = s.model.world();
            for i in 0..n {
                let r = &w.cars.race_state.rows[i];
                let stands = w.cars.body.rows[i].speed.0.abs() < 4096 && r.pit_timer == 0;
                still[i] = if stands { still[i] + 1 } else { 0 };
                longest = longest.max(still[i]);
                if r.pit_timer > 0 && !was[i] {
                    least = least.min(w.cars.tires.rows[i].wear_grip.0.iter().map(|g| g.0).min().unwrap_or(0));
                    stops[i].push(w.cars.laps.rows[i].lap as u16);
                }
                was[i] = r.pit_timer > 0;
            }
            if stops.iter().all(|x| x.len() > 1) {
                break;
            }
        }
        let close = stops.iter().flat_map(|x| x.windows(2)).filter(|x| x[1] < x[0] + 3).count();
        // (GT3's Test Course is so easy on its tires that 200 minutes do not wear out two sets)
        let w = s.model.world();
        let due = (0..n).filter(|&i| stops[i].len() < 2 && w.cars.tires.rows[i].wear_grip.0.iter().any(|g| g.0 < 3600)).count();
        let any = stops.iter().any(|x| !x.is_empty());
        let good = close == 0 && due == 0 && any && longest < 15 * rate && least > 3480;
        println!("{c}: {:.0} units, {} after {:.0} s, stops {stops:?}, stood {} s at most, least grip {:.3}", f64::from(s.model.world().race.course.as_ref().unwrap().length) / 65536.0, if good { "works" } else { "WRONG" }, s.model.race().clock, longest / rate, f64::from(least) / 4096.0);
        if !good {
            wrong.push(c);
        }
    }
    assert!(!asked.is_empty() || wrong.is_empty(), "{wrong:?}");
}
