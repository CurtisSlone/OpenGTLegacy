//! Every installed imported course's start: each car of a race of six, and one alone, stands on the road
//! with all four wheels, its nose at its grid place, and stays on it for the first three seconds. The same for the bigger grids and the
//! rolling start, whose cars also stand clear of each other.
//!
//! `cargo test --release -p game --test starts -- --ignored --nocapture`. `GTL_OVOL_ROOT`: the folder with `gt1` to `gt4` (default
//! `~/.cache/gt-legacy/ovol`, read only). `GTL_COURSES`: only the courses with one of these words in their ID.

use std::path::PathBuf;

use course::course::CoursePoint;
use game::pad::Controls;
use game::race::{DriveRequest, RaceMode, RaceSession, build_on};
use ovol::io::Ovol;
use ovol::models::container::{key::Key, kind::Kind};
use ovol::models::records::catalog::{CATALOG_ID, Catalog};
use profile_classic::load::ClassicData;
use race::grid::GT2;
use physics::{DriverInput, PhysicsModel};

/// GT4's photo stages: the ground of some ends at the cars (Tsumago's last place has none behind it) or a few meters on, so only where
/// the cars stand is looked at.
const PHOTO_STAGE: &str = "gt4-ss-";
/// Roads with cracks of a few cm (`mixed-cars holes`) near the grid, a license section Arcade does not offer and GT4's test ring: a
/// wheel on one for a moment is no fault of a bigger grid's or a rolling start's.
const CRACKED: [&str; 2] = ["gt3-l-laguna1", "gt4-20r60r"];

/// The wheels of each car now on no road.
fn off(s: &RaceSession) -> Vec<usize> {
    let w = s.model.world();
    let c = w.race.course.as_deref().expect("a course");
    (0..w.car_count())
        .map(|i| {
            let (b, hint) = (&w.cars.body.rows[i], w.cars.ground.rows[i].section_hint.max(0) as u16);
            let wheels = w.cars.suspension.rows[i].offset.0.iter();
            wheels
                .filter(|o| {
                    let p = CoursePoint {
                        x: b.position.x.0.wrapping_add(o.x.0) << 4,
                        y: b.position.z.0.wrapping_add(o.z.0) << 4,
                        z: (b.position.y.0.wrapping_add(o.y.0) << 4).wrapping_neg(),
                    };
                    let none = |x: i32, z: i32| c.probe(hint, CoursePoint { x: p.x + x, z: p.z + z, ..p }).height == 0x7FFF_FFFF;
                    // (a crack of a few cm in the road, with road on both sides of it, is no edge)
                    const CRACK: i32 = 65536 / 20;
                    let crack = [(CRACK, 0), (0, CRACK), (CRACK, CRACK), (CRACK, -CRACK)].iter().any(|&(x, z)| !none(x, z) && !none(-x, -z));
                    none(0, 0) && !crack
                })
                .count()
        })
        .collect()
}

/// How far each car stands to the side of its place, m.
fn aside(s: &RaceSession) -> Vec<f64> {
    let w = s.model.world();
    let c = w.race.course.as_deref().expect("a course");
    let h = f64::from(c.grid_heading) / 4096.0 * std::f64::consts::TAU;
    (0..w.car_count())
        // (the places past the sixth, and from the first in another's on, are made from the road: physics::grid)
        .filter(|i| usize::from(w.cars.entrant.rows[*i].grid.0) < physics::grid::clear_places(c, GT2))
        .map(|i| {
            let (b, g) = (&w.cars.body.rows[i].position, c.grid_slots[usize::from(w.cars.entrant.rows[i].grid.0)]);
            let d = [f64::from(b.x.0) / 4096.0 - f64::from(g[0]) / 65536.0, -f64::from(b.y.0) / 4096.0 - f64::from(g[2]) / 65536.0];
            d[0] * h.cos() + d[1] * h.sin()
        })
        .collect()
}

/// Two cars with their middles less than a car's length along and its width across from each other: how far, m.
fn in_one(s: &RaceSession) -> Option<[f64; 2]> {
    let rows = &s.model.world().cars.body.rows;
    (0..rows.len()).flat_map(|i| (0..i).map(move |j| (i, j))).find_map(|(i, j)| {
        let (a, b) = (&rows[i], &rows[j]);
        let d = [f64::from(a.position.x.0 - b.position.x.0) / 4096.0, f64::from(a.position.y.0 - b.position.y.0) / 4096.0];
        let h = f64::from(b.heading.0) / 4096.0 * std::f64::consts::TAU;
        // (a car faces (-sin h, cos h))
        let (along, across) = ((d[1] * h.cos() - d[0] * h.sin()).abs(), (d[0] * h.cos() + d[1] * h.sin()).abs());
        (along < 4.6 && across < 1.9).then_some([along, across])
    })
}

/// What was found.
#[derive(Default)]
struct Found {
    drives: usize,
    wrong: Vec<String>,
    /// Grids with fewer cars than asked for, courses with two of their own six places in one, and standing starts where a rolling one
    /// was asked for.
    fewer: Vec<String>,
    repeat: Vec<String>,
    /// (the course and the physics of each)
    standing: Vec<(String, bool, &'static str)>,
}

/// (race or alone, modern, cars on the grid, rolling)
type Case = (bool, bool, &'static str, bool);

/// Every case on course `id`.
fn starts(roots: &[PathBuf], gt2: &Ovol, data: &ClassicData, id: &str, cases: &[Case], o: &mut Found) {
    for &(race, modern, cars, rolling) in cases {
        let physics = if modern { physics::PhysicsChoice::modern() } else { physics::PhysicsChoice::classic() };
        let mut controls = Controls { physics, ..Controls::default() };
        controls.set("debug-grid", cars).unwrap();
        controls.set("debug-start", if rolling { "rolling" } else { "standing" }).unwrap();
        let single = RaceMode::Single { laps: 1, level: race::field::Level::Normal, seed: 1 };
        let mode = if race { single } else { RaceMode::Free };
        let req = DriveRequest { course: Some(id.to_string()), car: Some("gt2-dvpgn".into()), mode, ..DriveRequest::default() };
        // (a license's or a stage's course has no line for rivals, and some are refused)
        let Ok(mut s) = build_on(roots, &roots[0], gt2, data, &req, &controls) else { continue };
        o.drives += 1;
        let what = format!("{id} modern {modern} cars {cars} rolling {rolling}");
        let n = s.model.world().car_count();
        if cars.parse().is_ok_and(|c: usize| n < c) {
            o.fewer.push(format!("{id}: {n} of {cars}"));
        }
        let rolls = s.model.world().race.rolling.is_some();
        if rolling && !rolls {
            o.standing.push((id.to_string(), modern, cars));
        }
        let side = aside(&s).into_iter().fold(0.0f64, |a, b| a.max(b.abs()));
        if side > 0.05 && !rolls {
            o.wrong.push(format!("{what}: a car {side:.2} m beside its place"));
        }
        let c = s.model.world().race.course.as_deref().expect("a course");
        if race && physics::grid::clear_places(c, GT2) < GT2 {
            o.repeat.push(id.to_string());
        }
        // (a photo stage is not raced and has little room: its own six places only)
        let looked = !id.starts_with(PHOTO_STAGE) || (n <= GT2 && !rolls);
        if let Some([along, across]) = in_one(&s).filter(|_| looked) {
            o.wrong.push(format!("{what}: two cars {along:.2} m along and {across:.2} m across from each other"));
        }
        if id.starts_with(PHOTO_STAGE) {
            continue;
        }
        s.model.set_autopilot(true);
        for _ in 0..2_000 {
            if let Some(i) = off(&s).iter().position(|n| *n > 0).filter(|_| !CRACKED.contains(&id) || (n <= GT2 && !rolls)) {
                o.wrong.push(format!("{what}: car {i} has a wheel on no road at {:.2} s", s.model.race().clock));
                break;
            }
            if s.model.race().clock >= 3.0 {
                break;
            }
            s.model.tick(&[DriverInput::default()]);
        }
    }
}

#[test]
#[ignore = "needs GT_Legacy's installed OVols; a minute or two"]
fn every_car_starts_on_the_road() {
    let base = std::env::var_os("GTL_OVOL_ROOT").map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache/gt-legacy/ovol")
    });
    let roots = ["gt2", "gt1", "gt3", "gt4"].map(|t| base.join(t)).to_vec();
    let (gt2, data) = game::mixed::classic_of(&roots).expect("GT2's data");
    let mut ids = Vec::new();
    for r in &roots[1..] {
        let o = Ovol::open(r).expect("a title's OVol");
        let key = Key { id: CATALOG_ID.into(), kind: Kind::Catalog.tag(), sub: 0 };
        for (_, c) in o.read_each::<Catalog>(&key) {
            ids.extend(c.expect("a catalog").courses.into_iter().map(|l| l.id));
        }
    }
    ids.sort();
    ids.dedup();
    if let Ok(words) = std::env::var("GTL_COURSES") {
        ids.retain(|i| words.split(',').any(|w| i.contains(w)));
    }
    assert!(std::env::var_os("GTL_COURSES").is_some() || ids.iter().any(|i| i == "gt4-nurburgring"));
    let mut cases: Vec<Case> = vec![(true, false, "standard", false), (false, false, "standard", false), (true, true, "standard", false), (false, true, "standard", false)];
    cases.extend(["8", "10", "12", "16"].map(|n| (true, false, n, false)));
    cases.extend([(true, true, "16", false), (true, true, "standard", true), (true, false, "standard", true), (true, true, "16", true)]);
    // (three courses at a time)
    let next = std::sync::atomic::AtomicUsize::new(0);
    let work = || {
        let mut o = Found::default();
        while let Some(id) = ids.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
            starts(&roots, &gt2, &data, id, &cases, &mut o);
        }
        o
    };
    let mut all = Found::default();
    std::thread::scope(|s| {
        let threads: Vec<_> = (0..3).map(|_| s.spawn(work)).collect();
        for t in threads {
            let o = t.join().expect("a thread's courses");
            all.drives += o.drives;
            all.standing.extend(o.standing);
            all.wrong.extend(o.wrong);
            all.fewer.extend(o.fewer);
            all.repeat.extend(o.repeat);
        }
    });
    let Found { drives, mut wrong, fewer, mut repeat, standing } = all;
    wrong.sort();
    repeat.sort();
    repeat.dedup();
    println!("fewer cars: {fewer:?}\ntwo of the six places in one: {repeat:?}\nrolling asked, standing start: {}", standing.len());
    println!("{} courses, {drives} starts, {} wrong", ids.len(), wrong.len());
    assert!(wrong.is_empty(), "{wrong:#?}");
    // a rolling start is the course's matter, not the physics'
    let on = |modern: bool| -> std::collections::BTreeSet<&String> {
        standing.iter().filter(|(_, m, cars)| *m == modern && *cars == "standard").map(|(id, ..)| id).collect()
    };
    assert_eq!(on(false), on(true), "a standing start on one physics only");
    assert!(on(true).len() * 4 < ids.len(), "{standing:?}");
}
