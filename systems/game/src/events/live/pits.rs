//! Tests of pit stops driven by the pad on imported courses, and the pit lane of the Master level.

use physics::{Level, PhysicsModel};
use race::components::RaceState;

use super::{FAST, PADS, RALLY_CAR, enter};
use crate::mixed::live::game_with;
use crate::record::{Recorder, Recording, replay};
use crate::script::Run;
use crate::tests::support::{LAYOUT, roots};
use crate::Game;

/// One lap on the racing line and into the pits, every input a pad state worked out from where the car is: GT2 takes
/// the car over in the lane, stops it at its box, changes its tires and gives it back on the road. Returns what
/// happened, the clock with each state.
fn pit_by_pad(r: &mut Run) -> Vec<(f64, RaceState)> {
    pit_by_pad_from(r, 1)
}

/// [`pit_by_pad`], into the pits at the end of lap `from` (1: the first); it ends too when the car has finished.
fn pit_by_pad_from(r: &mut Run, from: i16) -> Vec<(f64, RaceState)> {
    use profile_classic::components::race::AiLine;
    const NODE: f64 = 4096.0;
    const M: f64 = 65536.0;
    let mut seen = vec![(0.0, RaceState::Racing)];
    let (mut still, mut back_off) = (0, 0);
    for _ in 0..30 * 1500 {
        let Some(s) = r.game.race.as_ref() else { break };
        if from > 1 && s.model.world().cars.laps.rows[0].finish_time.is_some() {
            break;
        }
        let (w, clock) = (s.model.world(), s.model.race().clock);
        let (body, state) = (&w.cars.body.rows[0], w.cars.race_state.rows[0].state);
        if seen.last().unwrap().1 != state {
            seen.push((clock, state));
        }
        let back = seen.len() > 3 && state == RaceState::Racing;
        if back && clock - seen.last().unwrap().0 > 8.0 {
            break;
        }
        let (lines, t) = (&w.race.ai_lines, w.race.classic_tables.as_ref().unwrap());
        let d = f64::from(w.cars.progress.rows[0].distance.0) / M;
        let marks = &lines.get(AiLine::PitLane).expect("a pit lane").nodes;
        let mark = |k: usize| f64::from(marks[k].distance.0) / M;
        let pit = w.cars.laps.rows[0].lap >= from && !back && d > mark(0);
        let (line, kmh) = if pit { (AiLine::PitLine, 75.0) } else { (AiLine::Main, 80.0) };
        let speed = f64::from(body.speed.0) / NODE * 3.6;
        let ahead = ((d + if pit { 8.0 } else { 25.0 } + speed * 0.12) * M) as i32;
        // stopped against a wall (the end of the Nürburgring's pit wall, next to the grid): two seconds backwards
        still = if speed < 3.0 && clock > 8.0 && state == RaceState::Racing { still + 1 } else { 0 };
        back_off = if still > 60 { 60 } else { (back_off - 1).max(0) };
        let spec = match lines.point(t, line, 0, ahead) {
            _ if back_off > 0 => "y".into(),
            Some((x, z)) if state == RaceState::Racing => {
                let (dx, dz) = (f64::from(x - body.position.x.0), f64::from(z - body.position.y.0));
                let turn = std::f64::consts::TAU / 4096.0;
                let off = (-dx).atan2(dz) / turn - f64::from(body.heading.0);
                let off = (off + 2048.0).rem_euclid(4096.0) - 2048.0;
                let lx = (off * -120.0).clamp(-32000.0, 32000.0) as i32;
                let go = speed < kmh && (speed < 20.0 || off.abs() < 200.0);
                let pedal = if speed > kmh + 8.0 { ",x" } else if go { ",a" } else { "" };
                format!("lx={lx}{pedal}")
            }
            _ => "-".into(),
        };
        r.script(&format!("padset {spec}\nwait 0.03333334\n")).unwrap();
    }
    r.script("padset -\nwait 0.5\n").unwrap();
    if seen.len() == 1 && r.game.race.is_some() {
        let w = r.game.race.as_ref().expect("a race").model.world();
        let d = f64::from(w.cars.progress.rows[0].distance.0) / M;
        println!("never in the pits: lap {}, {d:.0} m, {:?}", w.cars.laps.rows[0].lap, w.cars.body.rows[0]);
    }
    seen
}

/// The player drives into the pits of imported courses: the stop, the tires, the way back, and the recording of it
/// replays (`PIT_EVENTS`: the events, with commas; a course's ID: a free drive there with tire wear. `PIT_KEEP`: the
/// folder the recordings stay in, to draw pictures from).
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn a_player_stops_in_the_pits_and_it_replays_exact() {
    let only = std::env::var("PIT_EVENTS").unwrap_or("gt3-event-eseattle100-n-0001,gt1-event-19".into());
    let mut wrong = Vec::new();
    let keep = std::env::var_os("PIT_KEEP").map(std::path::PathBuf::from);
    for id in only.split(',') {
        for physics in ["classic", "modern"] {
            let dir = keep.clone().unwrap_or_else(std::env::temp_dir);
            let dir = dir.join(format!("gtl-pits-{id}-{physics}-{}", std::process::id()));
            let mut r = game_with(physics, "on", &[FAST]);
            r.recorder = Some(Recorder::create(&dir, &r.game.session, LAYOUT, &[]).unwrap());
            r.script("connect 0\nwait 1\n").unwrap();
            let start = match id.contains("-event-") {
                true => enter("endurance", id),
                false => format!("drive {id} car {RALLY_CAR} wear on\nwait 1\n"),
            };
            r.script(&start).unwrap();
            if r.game.race.is_none() {
                wrong.push(format!("{id} {physics}: no race, the car may not enter"));
                continue;
            }
            let seen = pit_by_pad(&mut r);
            let states: Vec<RaceState> = seen.iter().map(|s| s.1).collect();
            println!("{id} {physics}: {seen:?}");
            use RaceState::{PitEntry, PitExit, PitLane, Racing};
            if states != [Racing, PitEntry, PitLane, PitExit, Racing] {
                wrong.push(format!("{id} {physics}: {states:?}"));
            }
            let path = r.recorder.as_ref().unwrap().path().to_path_buf();
            r.recorder.take().unwrap().end().unwrap();
            let rec = Recording::read(&path).unwrap();
            let layout = menu::Layout::from_json(&std::fs::read_to_string(&rec.layout).unwrap()).unwrap();
            let rep = replay(&rec, Game::new(rec.session(None), layout), &mut []);
            assert!(rep.exact(), "{id} {physics}: {:?}", rep.diverged);
            println!("{id} {physics}: {} ticks, {} hashes, EXACT", rec.ticks(), rep.checked);
            if keep.is_none() {
                let _ = std::fs::remove_dir_all(&dir);
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The first line of `notes` about a pit lane.
fn lane_note(notes: &[String]) -> Option<&str> {
    notes.iter().map(String::as_str).find(|n| n.contains("pit lane"))
}

/// On the Master level every race on an imported course has its pit lane (`pits-open`): a Single Race and a split
/// screen race with the player's own setting, a round of the Master League with another setting. Not on another level,
/// not in a time trial, and not with the start file of a recording from before. A course without a pit road is raced
/// without, and its notes say why.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn the_master_level_has_the_pit_lane_in_every_race() {
    use crate::race::{DriveRequest, build};
    let level = |l: &str, open: bool| {
        let mut c = crate::pad::Controls::default();
        c.set("physics", l).unwrap();
        c.pits_open = open;
        c
    };
    for words in [
        &["gt4-suzuka", "car", FAST, "single", "2"][..],
        &["gt4-suzuka", "car", FAST, "split", "with", "-", "car", "gt2-nr33n"],
    ] {
        let req = DriveRequest::parse(words).unwrap();
        let s = build(&roots(), &req, &level("master", true)).unwrap();
        let said = lane_note(&s.notes).unwrap_or_else(|| panic!("{words:?}: {:?}", s.notes));
        assert!(said.contains("pit lane from"), "{words:?}: {said}");
        println!("{words:?}: {said}");
        for (l, open) in [("master", false), ("professional", true), ("classic", true)] {
            let s = build(&roots(), &req, &level(l, open)).unwrap();
            assert_eq!(lane_note(&s.notes), None, "{words:?} on {l}, pits-open {open}");
        }
    }
    let trial = DriveRequest::parse(&["gt4-suzuka", "car", FAST, "time"]).unwrap();
    assert_eq!(lane_note(&build(&roots(), &trial, &level("master", true)).unwrap().notes), None);
    // a course whose record has no pit road
    let req = DriveRequest::parse(&["gt1-autumn", "car", FAST, "single", "2"]).unwrap();
    let s = build(&roots(), &req, &level("master", true)).unwrap();
    let said = lane_note(&s.notes).expect("a note");
    assert!(said.contains("no pit lane ("), "{said}");
    println!("gt1-autumn: {said}");
    // a round of the Master League, the player's own setting another
    let mut r = game_with("professional", "on", &["gt4-niss0024"]);
    r.game.session.controls.set("league-physics", "league").unwrap();
    r.script("connect 0\nwait 1\n").unwrap();
    r.script(&enter("master", "gtl-event-master-gt500")).unwrap();
    let s = r.game.race.as_ref().expect("the first round");
    assert_eq!((s.course_stem.as_str(), &s.controls.physics), ("gt4-suzuka", &profiles::choice(Level::Master)));
    assert!(lane_note(&s.notes).is_some_and(|n| n.contains("pit lane from")), "{:?}", s.notes);
}

/// The player drives into the pits in three rounds of the Master League on imported courses: taken over, new tires,
/// given back, and the recording replays. And a round recorded with `pits-open` off in its start file has no lane and
/// replays. (`MASTER_PITS`: the events, with commas.)
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn a_player_stops_in_the_pits_of_a_master_round() {
    use RaceState::{PitEntry, PitExit, PitLane, Racing};
    const ROUNDS: [(&str, &str, &str); 3] = [
        ("gtl-event-master-gt500", "gt4-niss0024", "gt4-suzuka"),
        ("gtl-event-master-groupc", "gt4-mazd0013", "gt4-fisco"),
        ("gtl-event-master-american", "gt4-chev0008", "gt4-laguna"),
    ];
    let only = std::env::var("MASTER_PITS").ok();
    let mut wrong = Vec::new();
    for (k, (id, car, course)) in ROUNDS.into_iter().enumerate() {
        if only.as_ref().is_some_and(|o| !o.split(',').any(|w| w == id)) {
            continue;
        }
        // (the last of them once more, as a recording from before the lanes were open)
        for open in if k == 2 { vec![true, false] } else { vec![true] } {
            let dir = std::env::temp_dir().join(format!("gtl-master-pits-{k}-{open}-{}", std::process::id()));
            let mut r = game_with("professional", "on", &[car]);
            r.game.session.controls.set("league-physics", "league").unwrap();
            r.game.session.controls.pits_open = open;
            r.recorder = Some(Recorder::create(&dir, &r.game.session, LAYOUT, &[]).unwrap());
            r.script("connect 0\nwait 1\n").unwrap();
            r.script(&enter("master", id)).unwrap();
            let s = r.game.race.as_ref().expect("the round");
            let master = profiles::choice(Level::Master);
            assert_eq!((s.course_stem.as_str(), &s.controls.physics), (course, &master), "{id}");
            assert_eq!(lane_note(&s.notes).is_some(), open, "{id}: {:?}", s.notes);
            if open {
                let seen = pit_by_pad(&mut r);
                let states: Vec<RaceState> = seen.iter().map(|s| s.1).collect();
                println!("{id} on {course}: {seen:?}");
                if states != [Racing, PitEntry, PitLane, PitExit, Racing] {
                    wrong.push(format!("{id} on {course}: {states:?}"));
                }
                let w = r.game.race.as_ref().unwrap().model.world();
                println!("{id}: tire wear after the stop {:?}", w.cars.tires.rows[0].wear.0);
            } else {
                r.script(PADS).unwrap();
            }
            let path = r.recorder.as_ref().unwrap().path().to_path_buf();
            r.recorder.take().unwrap().end().unwrap();
            let rec = Recording::read(&path).unwrap();
            assert_eq!(rec.controls.pits_open, open, "{id}: the start file");
            let layout = menu::Layout::from_json(&std::fs::read_to_string(&rec.layout).unwrap()).unwrap();
            let rep = replay(&rec, Game::new(rec.session(None), layout), &mut []);
            assert!(rep.exact(), "{id} pits-open {open}: {:?}", rep.diverged);
            println!("{id} pits-open {open}: {} ticks, {} hashes, EXACT", rec.ticks(), rep.checked);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A Master round at Suzuka in the GT500 Championship, three laps, the player's box past the lap line, recorded in
/// `dir`.
fn suzuka_round(dir: &std::path::Path) -> Run {
    let mut r = game_with("professional", "on", &["gt4-niss0024"]);
    r.game.session.controls.set("league-physics", "league").unwrap();
    r.recorder = Some(Recorder::create(dir, &r.game.session, LAYOUT, &[]).unwrap());
    r.script("connect 0\nwait 1\n").unwrap();
    r.script(&enter("master", "gtl-event-master-gt500")).unwrap();
    let s = r.game.race.as_ref().expect("the round");
    assert_eq!((s.course_stem.as_str(), s.model.world().race.setup.laps), ("gt4-suzuka", 3));
    r
}

/// The last-lap test of a pit stop reads the car's own distance (the pits' second version, with `pits-open`): at Suzuka
/// the player's box is past the lap line, and a stop at the end of the lap before the last is served, with new tires,
/// and replays. On the true last lap there is no stop: the car is sent through the lane.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn a_stop_on_the_lap_before_the_last_is_served() {
    use RaceState::{PitEntry, PitExit, PitLane, Racing};
    for (from, served) in [(2, true), (3, false)] {
        let dir = std::env::temp_dir().join(format!("gtl-master-pits-lap{from}-{}", std::process::id()));
        let mut r = suzuka_round(&dir);
        let seen = pit_by_pad_from(&mut r, from);
        let states: Vec<RaceState> = seen.iter().map(|s| s.1).collect();
        println!("into the pits at the end of lap {from} of 3: {seen:?}");
        if served {
            assert_eq!(states, [Racing, PitEntry, PitLane, PitExit, Racing]);
            let w = r.game.race.as_ref().unwrap().model.world();
            assert_eq!(w.cars.laps.rows[0].lap, 3, "the stop was over the lap line");
        } else {
            // (taken over and sent on in the same tick: no stop)
            assert!(states.contains(&PitExit) && !states.contains(&PitLane), "{states:?}");
        }
        let path = r.recorder.as_ref().unwrap().path().to_path_buf();
        r.recorder.take().unwrap().end().unwrap();
        let rec = Recording::read(&path).unwrap();
        let layout = menu::Layout::from_json(&std::fs::read_to_string(&rec.layout).unwrap()).unwrap();
        let rep = replay(&rec, Game::new(rec.session(None), layout), &mut []);
        assert!(rep.exact(), "lap {from}: {:?}", rep.diverged);
        println!("lap {from}: {} ticks, {} hashes, EXACT", rec.ticks(), rep.checked);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// A player's car that stands on its way into the pits, where the game drives it and the pad does nothing, is put back
/// on the circuit after the limit, as an AI car is (the pits' second version): racing again, with the pad, the pit's
/// message gone. The car is held in place here, as against a wall, in a free drive with tire wear at Suzuka.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn a_players_car_standing_in_the_pits_is_put_back() {
    // (on classic physics: modern takes a car moved from outside over anew and starts its clocks again; the rescue is
    // the same code on both)
    let mut r = game_with("classic", "on", &[FAST]);
    r.script(&format!("connect 0\nwait 1\ndrive gt4-suzuka car {RALLY_CAR} wear on\nwait 1\n")).unwrap();
    assert!(r.game.race.as_ref().expect("the drive").controls.pits_open);
    let seen = pit_by_pad_until(&mut r, RaceState::PitEntry);
    assert_eq!(seen, Some(RaceState::PitEntry));
    let held = r.game.race.as_ref().unwrap().model.world().cars.body.rows[0];
    let clock = |r: &Run| r.game.race.as_ref().unwrap().model.race().clock;
    let from = clock(&r);
    let mut state = RaceState::PitEntry;
    while state == RaceState::PitEntry && clock(&r) - from < 40.0 {
        let w = r.game.race.as_mut().unwrap().model.world_mut();
        w.cars.body.rows[0] = held;
        r.script("padset -\nwait 0.03333334\n").unwrap();
        state = r.game.race.as_ref().unwrap().model.world().cars.race_state.rows[0].state;
    }
    let after = clock(&r) - from;
    println!("held in the pit entry: {state:?} after {after:.1} s");
    assert_eq!(state, RaceState::Racing);
    assert!((14.0..25.0).contains(&after), "{after}");
    let w = r.game.race.as_ref().unwrap().model.world();
    assert_eq!(w.cars.hud_message.rows[0].kind, 0, "the pit's message");
    assert!(!w.cars.ground.rows[0].in_pit_lane, "on the circuit");
    // the pad has the car: it pulls away
    r.script("padset a\nwait 4\npadset -\n").unwrap();
    let w = r.game.race.as_ref().unwrap().model.world();
    let kmh = f64::from(w.cars.body.rows[0].speed.0) / 4096.0 * 3.6;
    assert!(w.cars.race_state.rows[0].state == RaceState::Racing && kmh > 30.0, "{kmh}");
}

/// [`pit_by_pad`] until the car is in `state` (None: it never was).
fn pit_by_pad_until(r: &mut Run, state: RaceState) -> Option<RaceState> {
    // (the helper drives whole stops: here by its steps, a short script each, until the state shows)
    use profile_classic::components::race::AiLine;
    const M: f64 = 65536.0;
    for _ in 0..30 * 600 {
        let s = r.game.race.as_ref()?;
        let w = s.model.world();
        let (body, now) = (&w.cars.body.rows[0], w.cars.race_state.rows[0].state);
        if now == state {
            return Some(now);
        }
        let (lines, t) = (&w.race.ai_lines, w.race.classic_tables.as_ref()?);
        let d = f64::from(w.cars.progress.rows[0].distance.0) / M;
        let mark0 = f64::from(lines.get(AiLine::PitLane)?.nodes[0].distance.0) / M;
        let pit = w.cars.laps.rows[0].lap >= 1 && d > mark0;
        let (line, kmh) = if pit { (AiLine::PitLine, 75.0) } else { (AiLine::Main, 80.0) };
        let speed = f64::from(body.speed.0) / 4096.0 * 3.6;
        let ahead = ((d + if pit { 8.0 } else { 25.0 } + speed * 0.12) * M) as i32;
        let spec = match lines.point(t, line, 0, ahead) {
            Some((x, z)) => {
                let (dx, dz) = (f64::from(x - body.position.x.0), f64::from(z - body.position.y.0));
                let off = (-dx).atan2(dz) / (std::f64::consts::TAU / 4096.0) - f64::from(body.heading.0);
                let off = (off + 2048.0).rem_euclid(4096.0) - 2048.0;
                let lx = (off * -120.0).clamp(-32000.0, 32000.0) as i32;
                let go = speed < kmh && (speed < 20.0 || off.abs() < 200.0);
                let pedal = if speed > kmh + 8.0 { ",x" } else if go { ",a" } else { "" };
                format!("lx={lx}{pedal}")
            }
            None => "-".into(),
        };
        r.script(&format!("padset {spec}\nwait 0.03333334\n")).unwrap();
    }
    None
}
