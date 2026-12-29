//! Tests of the other titles' events in the running game: a championship to its prize, sets to their cars, recordings.

use super::{FAST, RALLY_CAR, driven, enter};
use crate::garage::{Came, file};
use crate::mixed::live::game_with;
use crate::record::{Recorder, Recording, replay};
use crate::tests::support::LAYOUT;
use crate::{Game, state::GameState};

#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn a_gt1_championship_from_start_to_prize() {
    for physics in ["classic", "modern"] {
        // (a faster car than [`FAST`], which wins these three short races only against some of the fields drawn)
        let mut r = game_with(physics, "on", &["gt2-t2g8r"]);
        r.script("connect 0\nwait 1\n").unwrap();
        let id = "gt1-event-00";
        let before = r.game.garage.progress;
        r.script(&enter("league", id)).unwrap();
        let field = r.game.running.as_ref().and_then(|x| x.field.clone()).expect("a drawn field");
        let mut courses = Vec::new();
        for round in 1..=3 {
            let run = r.game.running.as_ref().expect("the event");
            assert_eq!((run.round, run.rounds, run.field.as_ref()), (round, 3, Some(&field)), "{physics}");
            courses.push(r.game.race.as_ref().unwrap().course_stem.clone());
            driven(&mut r);
            r.script("key enter\nwait 3\n").unwrap();
        }
        println!("{physics}: {courses:?}");
        courses.dedup();
        assert_eq!(courses.len(), 3, "each round on its own course");
        // back in the hall: the title, its bonus and one of its cars
        assert_eq!(r.game.state, GameState::Menu);
        assert!(r.game.running.is_none() && r.game.menu.events.is_open());
        assert_eq!((r.game.garage.events.best(id), r.game.garage.events.wins(id)), (Some(1), 1));
        let g = &r.game.garage;
        assert_eq!((g.cars.len(), g.cars[1].came), (2, Came::Prize));
        assert!(g.progress.credits > before.credits && g.progress.day > before.day);
        assert_eq!(&file::decode(&file::encode(g)).unwrap(), g, "the save");
        let row = r.game.menu.events.row().expect("the event").clone();
        assert_eq!((row.id.as_str(), row.won), (id, true));
        assert_eq!(row.cars.iter().filter(|c| c.given).count(), 1);
    }
}

#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn a_gt3_set_gives_its_car_with_the_last_win() {
    let mut r = game_with("classic", "on", &[FAST]);
    // (the AI drives it, and this is about what a win gives: the opponents it clearly beats)
    r.game.session.controls.difficulty = Some(crate::difficulty::Difficulty::Easy);
    r.script("connect 0\nwait 1\n").unwrap();
    for (k, cars) in [(1, 1), (3, 1), (2, 2), (2, 2)] {
        let id = format!("gt3-event-gclubman-e-000{k}");
        r.script(&enter("league", &id)).unwrap();
        let said = driven(&mut r);
        assert_eq!(r.game.garage.events.best(&id), Some(1));
        assert_eq!(r.game.garage.cars.len(), cars, "after race {k}");
        assert_eq!(said.iter().any(|l| l.contains("whole set")), cars == 2 && r.game.garage.events.wins(&id) == 1);
        r.script("key enter\nwait 3\n").unwrap();
    }
    let g = &r.game.garage;
    assert_eq!(g.events.results["gt3-award-gclubman-e"].given, [g.cars[1].id.clone()]);
    assert_eq!(&file::decode(&file::encode(g)).unwrap(), g, "the save");
}

/// A rally set on dirt and one on snow: refused without the tires, which GT Auto sells the rally car (its record does
/// not), then one rival on the road on dirt tires as well, every win paid, and the set's car with the last.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn a_rally_set_gives_its_car_with_the_last_win() {
    for (physics, set, rounds) in [
        ("classic", "gt3-event-dsmokymt", 3),
        ("modern", "gt3-event-dsmokymt", 3),
        ("classic", "gt4-event-rh-nursnow-e", 2),
        ("modern", "gt4-event-rh-nursnow-e", 2),
    ] {
        // (the AI drives it, and this is about what a win gives: on the snow a car that is clearly faster)
        let car = if set.ends_with("nursnow-e") { "gt4-peug0001" } else { RALLY_CAR };
        let mut r = game_with(physics, "on", &[car]);
        r.game.garage.progress.credits = 13_000;
        r.script("connect 0\nwait 1\n").unwrap();
        let first = format!("{set}-0001");
        r.script(&enter("rally", &first)).unwrap();
        let row = r.game.menu.events.row().expect("still in the hall").clone();
        assert!(r.game.race.is_none() && row.id == first, "{}", row.id);
        assert!(row.refused.as_deref().is_some_and(|w| w.contains("needs dirt tires")), "{:?}", row.refused);
        r.script("key escape\nwait 0.5\ngarage part roll PK tires 7\n").unwrap();
        assert_eq!(r.game.garage.cars[0].parts.len(), 1);
        for k in 1..=rounds {
            let id = format!("{set}-000{k}");
            let before = r.game.garage.progress.credits;
            r.script(&enter("rally", &id)).unwrap();
            let s = r.game.race.as_ref().expect("a race");
            assert_eq!((s.field.len(), s.draw.field.len()), (2, 1), "one rival on the road");
            let said = driven(&mut r);
            assert_eq!(r.game.garage.events.best(&id), Some(1), "{physics} {id}: {said:?}");
            assert!(r.game.garage.progress.credits > before, "{said:?}");
            assert_eq!(r.game.garage.cars.len(), if k == rounds { 2 } else { 1 }, "{id}: {said:?}");
            r.script("key enter\nwait 3\n").unwrap();
        }
        let g = &r.game.garage;
        let award = set.replace("-event-", "-award-");
        println!("{physics} {set}: {} credits, {}", g.progress.credits, g.cars[1].id);
        assert_eq!(g.events.results[&award].given, [g.cars[1].id.clone()]);
        assert_eq!(&file::decode(&file::encode(g)).unwrap(), g, "the save");
    }
}

/// Entered, driven by the pad and left, with mixed fields on and off, on both physics: the recording names the event
/// and its field, and replays.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn recordings_of_title_events_replay_exact() {
    for (hall, id, car) in [
        ("league", "gt1-event-02", "gt4-cizt0001"),
        ("league", "gt3-event-gclubman-e-0001", "gt4-cizt0001"),
        ("special", "gt4-event-jp-mazda-rotary-0001", "gt4-mazd0007"),
        // rallies: on dirt, on snow and on a paved course
        ("rally", "gt3-event-dtahitimaze-0001", RALLY_CAR),
        ("rally", "gt4-event-rh-nursnow-h-0001", RALLY_CAR),
        ("rally", "gt4-event-rh-tsukuba-wet-n-0001", RALLY_CAR),
    ] {
        for (physics, mixed) in [("classic", "on"), ("classic", "off"), ("modern", "on"), ("modern", "off")] {
            let dir = std::env::temp_dir().join(format!("gtl-title-{id}-{physics}-{mixed}-{}", std::process::id()));
            let mut r = game_with(physics, mixed, &[car]);
            // (more than the dirt tires cost)
            r.game.garage.progress.credits = 13_000;
            r.game.session.garage = r.game.garage.clone();
            r.recorder = Some(Recorder::create(&dir, &r.game.session, LAYOUT, &[]).unwrap());
            r.script("connect 0\nwait 1\n").unwrap();
            if hall == "rally" {
                r.script("garage part roll PK tires 7\n").unwrap();
            }
            r.script(&enter(hall, id)).unwrap();
            let cars = |g: &Game| -> Vec<Option<String>> {
                g.race.as_ref().expect("a race").field.iter().map(|e| e.id.clone()).collect()
            };
            let raced = cars(&r.game);
            r.script("padstate a 12\npadstate a,lx=-9000 5\npadstate b 2\n").unwrap();
            let dump = r.dump();
            assert!(dump.contains(id), "{dump}");
            let path = r.recorder.as_ref().unwrap().path().to_path_buf();
            r.recorder.take().unwrap().end().unwrap();
            let rec = Recording::read(&path).unwrap();
            assert_eq!(rec.fields.len(), 1, "recorded with mixed fields {mixed} too");
            let layout = menu::Layout::from_json(&std::fs::read_to_string(&rec.layout).unwrap()).unwrap();
            let rep = replay(&rec, Game::new(rec.session(None), layout), &mut []);
            assert!(rep.exact(), "{id} {physics} {mixed}: {:?}", rep.diverged);
            assert_eq!(cars(&rep.game), raced);
            let own = id.split_inclusive('-').next().unwrap();
            let all_own = raced.iter().skip(1).flatten().all(|c| c.starts_with(own));
            assert!(mixed == "on" || all_own, "{raced:?}");
            println!("{id} {physics} mixed {mixed}: {} ticks, {} hashes, EXACT, {raced:?}", rec.ticks(), rep.checked);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}
