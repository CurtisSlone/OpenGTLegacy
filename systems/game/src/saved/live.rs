//! A long race saved at a stop and gone on with in the running game, on the installed roots.

use physics::PhysicsModel;

use super::*;
use crate::events::live::FAST;
use crate::events::long_live::apart;
use crate::garage::OwnedCar;
use crate::mixed::live::game_with;
use crate::record::{Recorder, Recording, replay};
use crate::script::Run;
use crate::tests::support::{LAYOUT, roots};
use crate::state::GameState;
use crate::{Game, Session};

const CAR: &str = FAST;

fn race(r: &Run) -> &RaceSession {
    r.game.race.as_ref().expect("a race")
}

/// The two are the same.
fn same(got: &str, want: &str, what: &str) {
    assert!(got == want, "{what} goes another way:{}", apart(got, want));
}

/// The race's ticks, and all of it as text but the camera and the count of frames, which a pause adds to.
fn now(r: &Run) -> (u64, String) {
    let d = race(r).model.dump();
    let t = d.split_whitespace().skip_while(|w| *w != "ticks").nth(1).and_then(|t| t.parse().ok()).expect("ticks");
    (t, d.lines().filter(|l| !l.starts_with("camera") && !l.starts_with("frames")).collect::<Vec<_>>().join("\n"))
}

fn step(r: &mut Run) {
    r.script("wait 0.0333").unwrap();
}

/// Drives on to the race's tick `t`.
fn to(r: &mut Run, t: u64) -> String {
    loop {
        let (n, d) = now(r);
        assert!(n <= t, "{n} is past {t}");
        if n == t {
            return d;
        }
        step(r);
    }
}

/// The player's car asks for new tires, as one that has worn them.
fn worn(r: &mut Run) {
    let c = &mut r.game.race.as_mut().unwrap().model.world_mut().cars;
    c.tires.rows[0].low_grip = true;
    c.race_state.rows[0].pit_request = true;
}

/// Drives until `is`.
fn until(r: &mut Run, what: &str, is: impl Fn(&Run) -> bool) {
    for _ in 0..30 * 900 {
        if is(r) {
            return;
        }
        step(r);
    }
    panic!("not in 15 minutes: {what}");
}

/// Enters `id` of the endurance hall and drives to the player's stop.
fn at_a_stop(physics: &str, id: &str) -> Run {
    stopped(game_with(physics, "on", &[CAR]), id)
}

fn stopped(mut r: Run, id: &str) -> Run {
    r.game.garage.progress.credits = 5;
    r.script(&format!("connect 0\nwait 1\nevents open endurance\nwait 0.5\nevents enter {id}\nwait 1\n")).unwrap();
    assert!(r.game.race.is_some(), "{id}: {:?}", r.game.menu.events.row().map(|x| x.refused.clone()));
    r.script("autopilot on\nwait 20\n").unwrap();
    assert!(r.game.saved.is_none() && !r.dump().contains("\nsaved at"));
    assert_eq!(pause(&mut r), ["Restart ", "Quit race Not saved"]);
    worn(&mut r);
    until(&mut r, "the stop", |r| r.game.saved.is_some());
    assert!(race(&r).model.world().cars.race_state.rows[0].pit_timer > 0);
    r
}

/// With `LONG_SAVE` the career and its race, to run the game by hand from, in the folder `name` there.
fn by_hand(g: &Game, name: &str) {
    let Some(dir) = std::env::var_os("LONG_SAVE").map(|d| PathBuf::from(d).join(name)) else { return };
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(crate::garage::file::FILE), crate::garage::file::encode(&g.garage)).unwrap();
    if let Some(s) = &g.saved {
        std::fs::write(dir.join(file_name(1)), s.encode().unwrap().0).unwrap();
    }
}

/// The pause menu's two rows that a save changes.
fn pause(r: &mut Run) -> Vec<String> {
    r.script("key escape\nwait 0.2\n").unwrap();
    let shot = r.game.snapshot().race.as_ref().unwrap().hud.pause.clone().expect("paused");
    r.script("key escape\nwait 0.2\n").unwrap();
    let rows = shot.rows.iter().filter(|x| ["Restart", "Quit race"].contains(&x.label.as_str()));
    rows.map(|x| format!("{} {}", x.label, x.value.clone().unwrap_or_default())).collect()
}

fn quit(r: &mut Run) {
    r.script("key escape\nwait 0.2\nkey up\nkey enter\nwait 1\n").unwrap();
    assert!(r.game.race.is_none() && r.game.state == GameState::Menu);
}

/// The game of another start, with `g`'s garage and the race read back from its bytes.
fn again(g: &Game, physics: &str) -> Run {
    let saved = SavedRace::decode(&g.saved.as_ref().unwrap().encode().unwrap().0).unwrap();
    with(g, saved, physics)
}

fn with(g: &Game, saved: SavedRace, physics: &str) -> Run {
    let mut r = begun(g, saved, physics);
    r.script("connect 0\nwait 1\n").unwrap();
    r
}

/// Before its first tick.
fn begun(g: &Game, saved: SavedRace, physics: &str) -> Run {
    begun_on(g, saved, physics, Default::default())
}

fn begun_on(g: &Game, saved: SavedRace, physics: &str, mut controls: crate::pad::Controls) -> Run {
    controls.set("physics", physics).unwrap();
    controls.set("league-physics", "own").unwrap();
    let s = Session { roots: roots(), skip_title: true, controls, garage: g.garage.clone(), saved: Some(saved), ..Default::default() };
    let o = crate::script::Options { display_hz: 30, size: (1920, 1080), out: std::env::temp_dir() };
    Run::new(Game::new(s, menu::Layout::from_json(LAYOUT).unwrap()), None, &o, |_| {})
}

const ON: &str = "events open endurance\nwait 0.5\nevents enter saved\nwait 1\n";

/// On its last lap, so that the next line is the finish.
fn last_lap(r: &mut Run) {
    let w = r.game.race.as_mut().unwrap().model.world_mut();
    let laps = w.race.setup.laps as i16;
    for l in &mut w.cars.laps.rows {
        l.lap = laps.max(l.lap);
    }
}

/// Events with a pit lane: the box is past the lap line in the first two, before it in the third.
fn events() -> Vec<String> {
    let w = std::env::var("LONG_EVENTS").unwrap_or("gt3-event-eseattle100-n-0001,gt1-event-19,gt2-event-es50001".into());
    w.split(',').map(str::to_string).collect()
}

/// Saved at the stop; gone on with after Restart, after Quit and at another start of the game, to the last bit; left there by
/// another race's finish and taken away by its own, which pays once.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn a_long_race_in_several_sittings() {
    for (id, physics, other) in events().iter().flat_map(|e| [(e, "classic", "master"), (e, "master", "classic")]) {
        let mut r = at_a_stop(physics, id);
        by_hand(&r.game, &format!("{id}-{physics}"));
        let day = r.game.garage.progress.day;
        let s = r.game.saved.clone().unwrap();
        let b = s.encode().unwrap();
        println!("{id} {physics}: {}: {}; {} bytes", s.name, s.said, b.0.len());
        assert!(r.dump().contains(&format!("saved at tick {}: ", s.tick)));
        assert_eq!(SavedRace { tick: s.tick, ..SavedRace::decode(&b.0).unwrap() }, s, "read back");
        let at = now(&r).0;
        assert_eq!(pause(&mut r), [format!("Restart Lap {}", s.lap), format!("Quit race Saved at lap {}", s.lap)]);
        let want = to(&mut r, at + 900);
        // Restart: at the stop again
        r.script("key escape\nwait 0.2\nkey down\nkey enter\nwait 1\n").unwrap();
        same(&to(&mut r, at + 900), &want, &format!("{id} {physics}: Restart"));
        quit(&mut r);
        let row = r.game.menu.events.model.tabs[0].rows[0].clone();
        assert_eq!((row.id.as_str(), row.refused.clone()), (SAVED, None));
        assert_eq!(row.sub, s.said);
        // and first on every page of the Endurance League, which opens again on the page it was left on
        r.script("key escape\nwait 0.3\nevents open long\nwait 0.3\n").unwrap();
        let tabs = &r.game.menu.events.model.tabs;
        assert_eq!(tabs.len(), 3);
        assert!(tabs.iter().all(|t| t.rows[0] == row && t.rows[1..].iter().all(|x| x.id != SAVED)));
        assert_eq!(r.game.menu.events.row().map(|x| x.id.clone()).as_deref(), Some(SAVED));
        r.script("key escape\nwait 0.3\n").unwrap();
        r.script(ON).unwrap();
        same(&to(&mut r, at + 900), &want, &format!("{id} {physics}: Continue"));
        quit(&mut r);
        assert_eq!(r.game.garage.progress.day, day, "no day for it");
        // another start, another setting of the player's, the car sold and another in its place
        let mut r = again(&r.game, other);
        r.game.garage.cars.insert(0, OwnedCar::stock("gt2-afc7n", crate::garage::Came::Test));
        r.script(ON).unwrap();
        assert_eq!(r.game.driving, Some(1), "its car is found again");
        same(&to(&mut r, at + 900), &want, &format!("{id} {physics}: another start"));
        quit(&mut r);
        // a stop in a race that is no endurance event's saves nothing, and its finish, with that of an endurance race that
        // never stopped, leaves the saved one there
        let there = r.game.saved.clone();
        let none = events().into_iter().find(|e| e != id).expect("another event");
        r.script(&format!("events open endurance\nwait 0.5\nevents enter {none}\nwait 1\n")).unwrap();
        last_lap(&mut r);
        r.script("autopilot on\nresults\nwait 1\nkey enter\nwait 3\n").unwrap();
        assert!(r.game.saved == there, "a race without a stop");
        r.script("events open league\nwait 0.5\nevents enter gt3-event-gclubman-e-0001\nwait 1\n").unwrap();
        r.game.race.as_mut().unwrap().model.world_mut().cars.race_state.rows[0].pit_timer = 30;
        r.script("wait 0.5\n").unwrap();
        r.script("autopilot on\nresults\nwait 1\nkey enter\nwait 3\n").unwrap();
        assert!(r.game.saved == there, "another race's finish");
        // its own takes it away, also when the car was sold
        r.game.garage.cars.retain(|c| c.id != CAR);
        let before = r.game.garage.progress.credits;
        r.script(ON).unwrap();
        assert!(r.game.driving.is_none());
        last_lap(&mut r);
        r.script("autopilot on\nresults\nwait 1\n").unwrap();
        let said = race(&r).settled.clone();
        println!("{id} {physics}: {:?} {said:?}", race(&r).finished());
        assert!(r.game.saved.is_none() && !said.is_empty());
        let paid = r.game.garage.progress.credits - before;
        r.script("key enter\nwait 3\n").unwrap();
        assert_eq!(r.game.garage.progress.credits - before, paid, "paid once");
        assert!(r.game.menu.events.model.tabs[0].rows.iter().all(|x| x.id != SAVED), "the row is gone");
        assert!(!r.dump().contains("\nsaved at"));
    }
}

/// Each sitting's recording replays exact: one that begins with the saved race, has a stop of its own and a Restart to it. Also
/// when the saved race was written by a build with a field this one does not know and without one it has.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn a_sittings_recording_replays_exact() {
    for physics in ["classic", "master"] {
        let mut r = game_with(physics, "on", &[CAR]);
        r.script(&format!("connect 0\nwait 1\nevents open endurance\nwait 0.5\nevents enter {}\nwait 1\n", events()[0])).unwrap();
        r.script("autopilot on\nwait 20\n").unwrap();
        worn(&mut r);
        // just before the stop: the game drives the car there, so the recording needs no hands
        until(&mut r, "the pit lane", |r| {
            race(r).model.world().cars.race_state.rows[0].state == race::components::RaceState::PitLane
        });
        r.script("autopilot off\n").unwrap();
        let s = SavedRace::of(race(&r), Hall::Endurance, Some((0, CAR.into())), 0).unwrap();
        r.game.saved = Some(s.clone());
        by_hand(&r.game, &format!("before-a-stop-{physics}"));
        for changed in [false, true] {
            let s = if changed { s.with_state(|b| renamed(b, b"pad_rumble")) } else { s.clone() };
            let dir = std::env::temp_dir().join(format!("gtl-sitting-{physics}-{changed}-{}", std::process::id()));
            let mut b = begun(&r.game, s, physics);
            b.recorder = Some(Recorder::create(&dir, &b.game.session, LAYOUT, &[]).unwrap());
            b.script("connect 0\nwait 1\n").unwrap();
            b.script(ON).unwrap();
            b.script("padstate a 14\npadstate a,lx=-9000 3\nkey escape\nwait 0.2\nkey down\nkey enter\nwait 2\npadstate a 8\n").unwrap();
            assert!(b.game.saved.as_ref().is_some_and(|s| s.tick > 0), "a stop of its own");
            let path = b.recorder.as_ref().unwrap().path().to_path_buf();
            b.recorder.take().unwrap().end().unwrap();
            let rec = Recording::read(&path).unwrap();
            assert!(rec.saved.is_some());
            let layout = menu::Layout::from_json(&std::fs::read_to_string(&rec.layout).unwrap()).unwrap();
            let rep = replay(&rec, Game::new(rec.session(None), layout), &mut []);
            assert!(rep.exact(), "{physics}: {:?}", rep.diverged);
            println!("{physics}, changed {changed}: {} ticks, {} hashes, EXACT", rec.ticks(), rep.checked);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

/// The same event entered anew on the same day, after the career went back to its backup, begins at its start; from its own stop
/// on a Restart goes back to that one.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn an_entry_after_going_back_a_day_begins_anew() {
    let id = &events()[0];
    let mut r = game_with("classic", "on", &[CAR]);
    let before = r.game.garage.clone();
    let enter = format!("events open endurance\nwait 0.5\nevents enter {id}\nwait 1\n");
    r.script(&format!("connect 0\nwait 1\n{enter}autopilot on\nwait 20\n")).unwrap();
    worn(&mut r);
    until(&mut r, "the stop", |r| r.game.saved.is_some());
    let s = SavedRace { tick: 0, ..r.game.saved.clone().unwrap() };
    // (left through the pause menu, the highlight is on Continue)
    quit(&mut r);
    assert_eq!(r.game.menu.events.row().map(|x| x.id.clone()).as_deref(), Some(SAVED));
    r.game.garage = before;
    let mut b = with(&r.game, s.clone(), "classic");
    b.script(&enter).unwrap();
    assert!(s.is_of(&race(&b).request), "the same seed");
    assert!(now(&b).0 < 300, "from the start, at tick {}", now(&b).0);
    b.script("autopilot on\nwait 20\n").unwrap();
    worn(&mut b);
    until(&mut b, "its own stop", |r| r.game.saved.as_ref().is_some_and(|s| s.tick > 0));
    let at = now(&b).0;
    b.script("wait 3\nkey escape\nwait 0.2\nkey down\nkey enter\nwait 1\n").unwrap();
    assert!((at..at + 60).contains(&now(&b).0), "at its own stop, not {}", now(&b).0);
}

/// `r` with Options' Cars on grid and Start at these.
fn debug(mut r: Run, cars: &str, start: &str) -> Run {
    r.game.session.controls.set("debug-grid", cars).unwrap();
    r.game.session.controls.set("debug-start", start).unwrap();
    r
}

/// A part of one of its makers, with bonuses, of every kind the player's car is offered.
fn made(r: &mut Run) -> usize {
    use crate::garage::parts::{Origin, Part};
    use career::parts::{makers, vendor};
    let shop = crate::garage::shop::Shop::open(&roots()).unwrap().engine_vendors(true).part_kinds(true).part_makers(true);
    let g = &mut r.game.garage;
    let mut kinds: std::collections::BTreeMap<&str, u8> = Default::default();
    for o in shop.offers(CAR).unwrap() {
        let top = kinds.entry(o.item.kind().id).or_default();
        *top = o.item.stage().max(*top);
    }
    let was = shop.work(&g.cars[0]).unwrap().spec(&shop, &g.cars[0]).unwrap();
    let mut n = 0;
    for (kind, stage) in kinds {
        let Some(make) = makers::makers(kind, stage).last().and_then(|b| vendor::of_bonuses(b, kind, stage, "")) else { continue };
        g.parts_made += 1;
        g.cars[0].parts.push(Part { id: g.parts_made, kind: kind.into(), stage, make: Some(make), origin: Origin::Prize, paid: None });
        n += usize::from(g.fit_graded(&shop, 0, g.parts_made).is_ok());
    }
    assert!(shop.work(&g.cars[0]).unwrap().spec(&shop, &g.cars[0]).unwrap() != was, "they change the car");
    n
}

/// A race with a rolling start, more cars than GT2's six and the player's car full of the makers' parts goes on to the last bit in a
/// game where Cars on grid and Start are at their first values; and one saved with six where they are not. With mixed fields off
/// the number of cars is nowhere in the request.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn a_bigger_grid_with_a_rolling_start_goes_on_the_same() {
    let all = [("gt3-event-eseattle100-n-0001", "on"), ("gt3-event-eseattle100-n-0001", "off"), ("gt2-event-es50001", "on"), ("gt2-event-es50001", "off")];
    for (id, mixed, physics, big) in all.iter().flat_map(|(e, m)| [(e, m, "classic", true), (e, m, "master", true), (e, m, "master", false)]) {
        let (then, today) = if big { (("16", "rolling"), ("standard", "standing")) } else { (("standard", "standing"), ("16", "rolling")) };
        let mut r = debug(game_with(physics, mixed, &[CAR]), then.0, then.1);
        let parts = made(&mut r);
        let mut r = stopped(r, id);
        assert_eq!(race(&r).notes.iter().any(|n| n.starts_with("rolling start")), big, "{:?}", race(&r).notes);
        let cars = race(&r).model.world().car_count();
        assert!(if big { cars > 6 } else { cars == 6 }, "{cars} cars");
        let at = now(&r).0;
        let want = to(&mut r, at + 1800);
        // Restart: at the stop again
        r.script("key escape\nwait 0.2\nkey down\nkey enter\nwait 1\n").unwrap();
        same(&to(&mut r, at + 1800), &want, &format!("{id} {physics}: Restart"));
        let saved = SavedRace::decode(&r.game.saved.as_ref().unwrap().encode().unwrap().0).unwrap();
        let mut controls = crate::pad::Controls::default();
        controls.set("mixed-fields", mixed).unwrap();
        let mut b = debug(begun_on(&r.game, saved, physics, controls), today.0, today.1);
        b.script("connect 0\nwait 1\n").unwrap();
        b.script(ON).unwrap();
        assert!(b.game.race.is_some(), "it goes on");
        same(&to(&mut b, at + 1800), &want, &format!("{id} {physics}: Continue"));
        println!("{id} mixed {mixed} {physics}: {cars} cars, {parts} makers' parts, start {}: the same after 1800 ticks", then.1);
    }
}

/// Opponents close together just past the lap line, or just before it, all find a place when the race is set down.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn no_car_without_a_place_refuses_the_race() {
    for grid in ["standard", "16"] {
        packed(stopped(debug(game_with("master", "on", &[CAR]), grid, "standing"), &events()[0]));
    }
}

fn packed(mut r: Run) {
    let length = race(&r).model.world().race.course.as_ref().unwrap().length;
    let cars = race(&r).model.world().car_count();
    for from in [5.0, f64::from(length) / 65536.0 - 30.0] {
        let w = r.game.race.as_mut().unwrap().model.world_mut();
        for k in 1..cars {
            w.cars.progress.rows[k].distance.0 = ((from + 5.0 * (k - 1) as f64) * 65536.0) as i32;
        }
        let laps: Vec<i16> = w.cars.laps.rows.iter().map(|l| l.lap).collect();
        let s = SavedRace::of(race(&r), Hall::Endurance, None, 0).unwrap().with_state(|b| [&[b[0] ^ 0xFF], &b[1..]].concat());
        let mut b = crate::race::build(&roots(), &s.request, &race(&r).controls).unwrap();
        assert!(s.restore(&mut b).unwrap().1.is_some());
        let w = b.model.world();
        assert_eq!(w.cars.laps.rows.iter().map(|l| l.lap).collect::<Vec<_>>(), laps);
        for k in 0..cars {
            for o in 0..k {
                let (p, q) = (&w.cars.body.rows[k].position, &w.cars.body.rows[o].position);
                let gap = (f64::from(p.x.0 - q.x.0) / 4096.0).hypot(f64::from(p.y.0 - q.y.0) / 4096.0);
                assert!(gap > 4.0 && (o == 0 || gap > 11.0), "cars {o} and {k}: {gap:.1} m");
            }
        }
        let at: Vec<i32> = w.cars.progress.rows.iter().map(|p| p.distance.0 >> 16).collect();
        println!("from {from:.0} m: {at:?}");
    }
}

/// Of another version, the cars are set down: laps, clock and order kept, the player in his box, all round the next lap.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn a_race_of_another_version_is_set_down() {
    let mut sides = [0; 2];
    for (n, (id, physics)) in events().iter().flat_map(|e| [(e, "classic"), (e, "master")]).enumerate() {
        let r = at_a_stop(physics, id);
        // what makes it another version's: the state's number, a course 0.5 percent longer now, a car with another spec
        let long = n % 3 == 1;
        let other = r.game.saved.clone().unwrap().with_state(|b| {
            let mut b = b.to_vec();
            // (after the names: the six parts, `course` a u64, `length` an i32, `specs` a list of structs)
            let top = b.windows(6).position(|w| w == b"{\x06\0\0\08").expect("the parts") + 6;
            let length = top + 8 + 3;
            match n % 3 {
                0 => b[0] ^= 0xFF,
                1 => {
                    b[top] ^= 0xFF;
                    let l = i32::from_le_bytes(b[length..length + 4].try_into().unwrap());
                    b[length..length + 4].copy_from_slice(&(l - l / 200).to_le_bytes());
                }
                _ => {
                    let mut at = length + 4 + 2 + 5;
                    while b[at] == b'{' {
                        at += 5;
                    }
                    b[at + 1] ^= 1;
                }
            }
            b
        });
        let w = race(&r).model.world();
        let was: Vec<(i16, f64)> =
            w.cars.laps.rows.iter().zip(&w.cars.progress.rows).map(|(l, p)| (l.lap, f64::from(p.distance.0) / 65536.0)).collect();
        let (order, clock) = (w.race.order.order.clone(), w.race.clock.units);
        let length = f64::from(w.race.course.as_ref().unwrap().length) / 65536.0;
        sides[usize::from(was[0].1 > length / 2.0)] += 1;
        let mut b = with(&r.game, other, physics);
        b.script("events open endurance\nwait 0.5\nevents enter saved\n").unwrap();
        until(&mut b, "the race", |r| r.game.race.is_some());
        assert!(b.game.snapshot().race.as_ref().unwrap().hud.message.is_some_and(|m| m.starts_with("From another version")));
        let w = race(&b).model.world();
        assert!(w.race.order.order == order && w.race.clock.units.0 - clock.0 < 3000, "{id} {physics}");
        assert!(w.cars.race_state.rows[0].pit_timer > 0, "in his box");
        for (k, (lap, d)) in was.iter().enumerate() {
            let (l, at) = (w.cars.laps.rows[k].lap, f64::from(w.cars.progress.rows[k].distance.0) / 65536.0);
            let d = if long { d * 200.0 / 199.0 } else { *d };
            let back = (d - at).rem_euclid(length);
            println!("{id} {physics}: car {k} lap {lap} -> {l}, {d:.0} -> {at:.0} m");
            // (the player is in his box, wherever that is now)
            assert!(l == *lap && (k == 0 || !(60.0..length - 2.0).contains(&back)), "{id} {physics}: car {k}");
        }
        b.script("autopilot on\n").unwrap();
        let start: Vec<i16> = was.iter().map(|x| x.0).collect();
        until(&mut b, "all cars round", |r| race(r).model.world().cars.laps.rows.iter().zip(&start).all(|(l, was)| l.lap > *was + 1));
        // the player's first line came after no more than the rest of his lap, so he lost none
        let laps: Vec<i16> = race(&b).model.world().cars.laps.rows.iter().map(|l| l.lap).collect();
        println!("{id} {physics}: {start:?} -> {laps:?}");
    }
    println!("his box behind the line, before it: {sides:?}");
}

/// The first of GT4's Mazdas that may enter `id`.
fn roadster(id: &str) -> String {
    let mut cars: Vec<String> = std::fs::read_dir(roots()[3].join("gt4/cars"))
        .unwrap()
        .filter_map(|f| f.ok()?.file_name().to_str()?.strip_suffix(".ovf").map(str::to_string))
        .filter(|n| n.starts_with("gt4-mazd"))
        .collect();
    cars.sort();
    let all: Vec<&str> = cars.iter().map(String::as_str).collect();
    let mut r = game_with("classic", "on", &all);
    r.script("connect 0\nwait 1\n").unwrap();
    for (k, car) in cars.iter().enumerate() {
        r.game.garage.current = Some(k);
        r.script("events open endurance\nwait 0.1\n").unwrap();
        let m = &r.game.menu.events.model;
        let row = m.tabs.iter().flat_map(|t| &t.rows).find(|x| x.id == id).expect("its row");
        if row.refused.as_ref().is_none_or(|w| w.contains("license")) {
            return car.clone();
        }
    }
    panic!("no car for {id}")
}

/// GT4's endurance races by the clock, 3 minutes of each: they may be entered from Legacy Races, every car ends at its first
/// line after the time, and a race taken up when two have finished ends the same.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn a_race_by_the_clock_ends_at_the_first_line_after_it() {
    use ovol::models::records::event::{Event, EventKind};
    use race::components::FinishState;
    let events = crate::events::book::Book::read(&roots()).events;
    let timed = |e: &Event| e.races.iter().any(|r| crate::events::title::minutes(r).is_some());
    let by_the_clock = |e: &&Event| e.kind == EventKind::Endurance && e.id.starts_with("gt4") && timed(e);
    let ids: Vec<String> = events.iter().filter(by_the_clock).map(|e| e.id.clone()).collect();
    assert_eq!(ids.len(), 8, "{ids:?}");
    let only = std::env::var("CLOCK_EVENTS").unwrap_or_default();
    for (id, physics) in ids.iter().filter(|i| i.contains(&only)).flat_map(|e| [(e, "classic"), (e, "master")]) {
        let car = if id.contains("roadster") { roadster(id) } else { FAST.into() };
        let (mut r, _) = crate::events::live::in_league_with(&car, physics, "own", "endurance", Some(id), None);
        by_hand(&r.game, &format!("{id}-{physics}"));
        r.script("autopilot on\n").unwrap();
        let limit = Some(race::clock::minutes(3));
        let w = r.game.race.as_mut().unwrap().model.world_mut();
        assert!(w.race.clock.time_limit_armed && w.race.time_limit.is_some() && w.race.setup.laps == 999, "{id}");
        w.race.time_limit = limit;
        let hud = r.game.snapshot().race.as_ref().unwrap().hud.state.left_ms;
        assert!(hud.is_some(), "{id}: the time left");
        let cars = race(&r).model.world().car_count();
        let mut laps = vec![0; cars];
        let mut done = vec![false; cars];
        let mut beside: Option<RaceSession> = None;
        for _ in 0..30 * 60 * 25 {
            step(&mut r);
            if let Some(b) = &mut beside {
                b.model.tick(&[Default::default()]);
                let (x, y) = (race(&r).model.keep().unwrap(), b.model.keep().unwrap());
                assert!(x == y, "{id} {physics}: taken up with two finished:{}", apart(&race(&r).model.dump(), &b.model.dump()));
            }
            let s = race(&r);
            let w = s.model.world();
            for k in 0..cars {
                let l = &w.cars.laps.rows[k];
                let ends = l.finish != FinishState::Racing;
                let past = w.race.clock.past_time_limit(limit);
                assert!(past || !ends, "{id} {physics}: car {k} ended before the time");
                assert!(!past || ends || l.lap == laps[k] || laps[k] == 0, "{id} {physics}: car {k} went over the line after the time");
                (laps[k], done[k]) = (l.lap, ends);
            }
            if beside.is_none() && !done[0] && done.iter().filter(|d| **d).count() >= 2 {
                let mut b = crate::race::build(&roots(), &s.request, &s.controls).unwrap();
                b.model.world_mut().race.time_limit = limit;
                assert_eq!(b.model.take_up(&s.model.keep().unwrap()).unwrap(), Default::default());
                beside = Some(b);
            }
            if done[0] {
                break;
            }
        }
        println!("{id} {physics}: {} laps {laps:?}, finished {done:?}, taken up at the end: {}", race(&r).request.course.clone().unwrap_or_default(), beside.is_some());
        assert!(done[0], "{id} {physics}: no end");
    }
}

/// [`crate::events`]' way to take one field out and put one unknown in: its name changed.
fn renamed(b: &[u8], name: &[u8]) -> Vec<u8> {
    let mut b = b.to_vec();
    let at = (3..b.len() - name.len()).find(|&k| &b[k..k + name.len()] == name && usize::from(b[k - 1]) == name.len());
    b[at.expect("the field's name")] = b'X';
    b
}

/// An endurance race started from the page: quit before a stop it is the page, with no save made or touched; quit after its
/// stop it is the hall with Continue, as ever, and the save is the stop's. A race gone on with has no page.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn quit_to_the_page_leaves_the_save_alone() {
    let id = &events()[0];
    let mut r = game_with("classic", "on", &[CAR]);
    let from_the_hall = format!("events open endurance\nwait 0.5\nevents show {id}\nkey enter\nwait 1\n");
    r.script(&format!("connect 0\nwait 1\n{from_the_hall}")).unwrap();
    assert_eq!(r.game.state, GameState::PreRace);
    let press = "key escape\nwait 0.2\nkey up\nkey enter\nwait 1\n";
    r.script("pad start\nwait 0.2\nwait 1\n").unwrap();
    let day = r.game.garage.progress.day;
    r.script(press).unwrap();
    assert!(r.game.state == GameState::PreRace && r.game.saved.is_none());
    // the same entry again, to its stop
    r.script("pad start\nwait 0.2\nwait 1\nautopilot on\nwait 20\n").unwrap();
    worn(&mut r);
    until(&mut r, "the stop", |r| r.game.saved.is_some());
    let s = r.game.saved.clone().unwrap();
    quit(&mut r);
    assert!(r.game.pre.is_none() && r.game.waiting.is_none());
    assert_eq!(r.game.menu.events.row().map(|x| x.id.clone()).as_deref(), Some(SAVED));
    assert_eq!((r.game.saved.as_ref(), r.game.garage.progress.day), (Some(&s), day));
    r.script("key enter\nwait 1\n").unwrap();
    assert!(r.game.race.is_some());
    quit(&mut r);
    assert_eq!(r.game.saved.as_ref(), Some(&s));
    // another race from the page, quit before a stop: the saved one stays
    r.script("key escape\nwait 0.3\n").unwrap();
    r.script(&from_the_hall).unwrap();
    assert_eq!(r.game.state, GameState::PreRace);
    r.script("pad start\nwait 0.2\nwait 1\n").unwrap();
    r.script(press).unwrap();
    assert!(r.game.state == GameState::PreRace && r.game.saved.as_ref() == Some(&s));
    r.script("key escape\nwait 0.5\n").unwrap();
    assert!(r.game.state == GameState::Menu && r.game.saved.as_ref() == Some(&s));
}
