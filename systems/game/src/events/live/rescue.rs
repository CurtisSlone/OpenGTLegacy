//! Tests of putting a standing car back on its line, and of which races end by the clock.

use super::put_back;
use crate::tests::support::roots;

/// An opponent put back stands on a road, and its course distance is that of the place it was put at, no further on
/// than where it stood; in a recording from before (generation 4) it got another place's on these courses, or no road
/// under it.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn a_rescue_gives_a_car_its_own_place() {
    use physics::PhysicsModel;
    let level = race::field::Level::Normal;
    // (the course, the physics, where the car stood, m; and whether generation 4 left it without a road)
    for (course, physics, at, no_road) in [
        ("gt2-seattle", "modern", 3657, true),
        ("gt2-seattle", "modern", 3770, true),
        ("gt2-autumn", "modern", 1851, false),
        ("gt2-tahiti_d_new_rev", "modern", 2237, true),
        ("gt4-r-paris-rally", "modern", 2176, false),
        ("gt4-r-paris-rally", "classic", 2176, false),
    ] {
        for generation in [4, crate::pad::GENERATION] {
            let mut c = crate::pad::Controls::default();
            c.set("physics", physics).unwrap();
            c.generation = generation;
            let req = crate::race::DriveRequest {
                course: Some(course.trim_start_matches("gt2-").into()),
                mode: crate::race::RaceMode::Single { laps: 2, level, seed: 1 },
                ..Default::default()
            };
            let mut s = crate::race::build(&roots(), &req, &c).unwrap();
            s.model.set_autopilot(true);
            for _ in 0..12 * 30 {
                s.model.tick(&[physics::DriverInput::default()]);
            }
            s.model.world_mut().cars.progress.rows[1].distance.0 = at << 16;
            let flag = s.model.world().cars.laps.rows[1].backward_over_line;
            assert!(put_back(&mut s, 1), "{course}");
            let w = s.model.world();
            let back = f64::from(at) - f64::from(w.cars.progress.rows[1].distance.0) / 65536.0;
            let under = f64::from(w.cars.body.rows[1].position.z.0) / 4096.0 < -1e5;
            println!(
                "{course} {physics}, generation {generation}: put back from {at} m, {back:.0} m behind, no road {under}"
            );
            if generation == 4 {
                assert!(
                    under == no_road && (under || !(0.0..80.0).contains(&back)),
                    "{course} {physics}: as it was driven"
                );
            } else {
                assert!(!under && (0.0..80.0).contains(&back), "{course} {physics}");
                assert_eq!(
                    w.cars.laps.rows[1].backward_over_line,
                    flag,
                    "{course} {physics}: it did not go back over the line"
                );
            }
        }
    }
}

/// An opponent put back when it is just over the lap line keeps its laps, also when it is put back again at once where
/// it then stands; in a recording from before (generation 3) it won one on Rome reversed, as its race was driven.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn a_rescue_at_the_lap_line_wins_no_lap() {
    use physics::PhysicsModel;
    let level = race::field::Level::Normal;
    for (physics, generation, twice) in
        [3, 4, 5]
            .into_iter()
            .flat_map(|g| [("modern", g, false), ("classic", g, false), ("modern", g, true), ("classic", g, true)])
    {
        if generation == 3 && twice {
            continue;
        }
        let mut c = crate::pad::Controls::default();
        c.set("physics", physics).unwrap();
        c.generation = generation;
        let req = crate::race::DriveRequest {
            course: Some("gt3-r-rome".into()),
            mode: crate::race::RaceMode::Single { laps: 3, level, seed: 1 },
            ..Default::default()
        };
        let mut s = crate::race::build(&roots(), &req, &c).unwrap();
        s.model.set_autopilot(true);
        let m = |s: &crate::race::RaceSession, i: usize| {
            f64::from(s.model.world().cars.progress.rows[i].distance.0) / 65536.0
        };
        // the first opponent to be within 1.9 m past the line on a lap of its own, and put back there
        let (i, lap) = loop {
            s.model.tick(&[physics::DriverInput::default()]);
            assert!(s.model.race().clock < 600.0, "{physics}");
            let laps = &s.model.world().cars.laps.rows;
            let Some((i, lap)) = (1..6).map(|i| (i, laps[i].lap)).find(|&(i, l)| l > 0 && m(&s, i) < 1.9) else {
                continue;
            };
            if put_back(&mut s, i) {
                break (i, lap);
            }
        };
        if twice {
            assert!(put_back(&mut s, i), "{physics}: again");
        }
        while !(50.0..200.0).contains(&m(&s, i)) {
            s.model.tick(&[physics::DriverInput::default()]);
            assert!(s.model.race().clock < 700.0, "{physics}: it drives on");
        }
        let won = s.model.world().cars.laps.rows[i].lap - lap;
        assert_eq!(won, i16::from(generation == 3), "{physics}, generation {generation}, twice {twice}");
        println!("{physics}, generation {generation}, twice {twice}: car {i}, {won} laps won");
    }
}

/// A car that stands is put back on the other titles' courses only, and not in a recording from before (no `ai-lines`).
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn the_reset_is_for_imported_courses_only() {
    let level = race::field::Level::Normal;
    for physics in ["classic", "modern"] {
        for (course, on) in
            [("gt1-autumn", true), ("gt3-rome", true), ("gt4-seoul", true), ("autumn", false), ("laguna", false)]
        {
            for now in [true, false] {
                let mut c = crate::pad::Controls::default();
                c.set("physics", physics).unwrap();
                c.ai_lines = now;
                let req = crate::race::DriveRequest {
                    course: Some(course.into()),
                    mode: crate::race::RaceMode::Single { laps: 1, level, seed: 1 },
                    ..Default::default()
                };
                let mut s = crate::race::build(&roots(), &req, &c).unwrap();
                assert_eq!(s.model.own_ai().is_some(), on && now, "{course} {physics} ai-lines {now}");
                assert!(s.model.own_ai().is_none_or(|a| a.brake_two), "{course}");
                c.early_braking = false;
                let mut s = crate::race::build(&roots(), &req, &c).unwrap();
                assert!(s.model.own_ai().is_none_or(|a| !a.brake_two), "{course}");
            }
        }
    }
}

/// GT2 ends every race of 99 laps after 2 hours. Here only those that are by the clock: GT2's and GT3's 2-hour races,
/// and not GT4's 1000 Miles nor a Single Race of 99 laps. A recording from before ends them all (no `full-distance`).
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn only_a_race_by_the_clock_ends_after_two_hours() {
    use crate::race::{DriveRequest, EventCode, RaceMode, build};
    let mut races: Vec<(String, RaceMode, usize, Option<String>, bool)> = Vec::new();
    for e in &crate::events::book::Book::read(&roots()).events {
        for (k, r) in e.races.iter().enumerate() {
            let timed = crate::events::title::minutes(r);
            if crate::events::title::not_yet(e).is_some() || !(r.laps == Some(99) || timed == Some(120)) {
                continue;
            }
            let own = e.id.strip_prefix("gt2-event-").map(str::to_uppercase);
            let code = EventCode::new(own.as_deref().unwrap_or(&e.id)).unwrap();
            let round = if e.races.len() > 1 { k as u8 + 1 } else { 0 };
            let cars = if own.is_some() { 1 } else { usize::from(crate::events::title::cars(r)) };
            let mode = RaceMode::Event { code, seed: 1, round };
            races.push((e.id.clone(), mode, cars, r.course.clone(), own.is_some() || timed.is_some()));
        }
    }
    let level = race::field::Level::Normal;
    races.push(("single".into(), RaceMode::Single { laps: 99, level, seed: 1 }, 1, Some("autumn".into()), false));
    let (mut ends, mut whole) = (Vec::new(), Vec::new());
    for (id, mode, cars, course, by_the_clock) in races {
        let field = vec![crate::mixed::Rival::car("gt2-nr33n", Some(0)); cars - 1];
        let field = (!field.is_empty()).then_some(field);
        let req = DriveRequest { course, car: Some("gt2-nr33n".into()), mode, field, ..Default::default() };
        for now in [true, false] {
            let c = crate::pad::Controls { full_distance: now, ..Default::default() };
            let s = build(&roots(), &req, &c).unwrap_or_else(|e| panic!("{id}: {e}"));
            let w = s.model.world();
            assert_eq!(w.race.setup.laps, 99, "{id}");
            assert_eq!(w.race.clock.time_limit_armed, by_the_clock || !now, "{id}: full-distance {now}");
        }
        if by_the_clock { ends.push(id) } else { whole.push(id) }
    }
    println!("after 2 hours: {ends:?}\nto the last lap: {whole:?}");
    assert_eq!((ends.len(), whole.len()), (3, 2));
}
