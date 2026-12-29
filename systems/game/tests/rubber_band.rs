//! The rubber band is off in every new race, whatever its event's bytes or its request ask for, and a recording from before still has
//! it. The roots: the shared install (`~/.cache/gt-legacy/ovol/gt1..gt4`).
//!
//! `cargo test --release -p game --test rubber_band -- --ignored --nocapture`.

use std::path::PathBuf;

use game::events::book::Book;
use game::events::programs::{OwnEvent, Programs};
use game::pad::Controls;
use game::race::{DriveRequest, EventCode, RaceMode};
use physics::PhysicsModel;

fn roots() -> Vec<PathBuf> {
    let shared = PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache/gt-legacy/ovol");
    ["gt1", "gt2", "gt3", "gt4"].iter().map(|t| shared.join(t)).collect()
}

/// The leagues' events, from the repository's `assets/`.
fn programs() -> Programs {
    game::events::shipped::set(assets::repository_program().expect("assets/leagues"));
    Programs::default()
}

const FIELD: &str = "gt3-mn0004:0,gt4-mbnz0018:0,gt4-mine0001:0,gt4-tvr-0005:11,gt2-buthn:110";

/// A race of every mode with opponents.
fn races(book: &Book) -> Vec<(&'static str, DriveRequest)> {
    let parse = |w: &str| DriveRequest::parse(&w.split(' ').collect::<Vec<_>>()).unwrap();
    let own = |id: &str, round: u8| {
        let e = book.events.iter().find(|e| e.id == id).unwrap_or_else(|| panic!("no event {id}"));
        DriveRequest {
            course: e.races[usize::from(round) - 1].course.clone(),
            car: Some("gt2-h2cnr".into()),
            mode: RaceMode::Event { code: EventCode::new(id).unwrap(), seed: 5, round },
            field: Some(game::mixed::parse(FIELD).unwrap()),
            own_event: Some(OwnEvent::new(e.clone())),
            ..DriveRequest::default()
        }
    };
    vec![
        ("Arcade", parse("laguna car gt2-h2cnr single 2 difficult 3")),
        ("split screen, catch-up asked for", parse("laguna car gt2-h2cnr split 2 4 normal 2 7 with - car gt2-t2t1n")),
        ("split screen, two alone", parse("laguna car gt2-h2cnr split 2 0 normal 2 7 with - car gt2-t2t1n")),
        ("a GT2 event, its own bytes", parse("gt2-tahiti_t car gt2-nr33n event SND0001 5")),
        ("a league's event", own("gtl-event-amateur-final", 1)),
        ("a Legacy Race", own("gt1-event-special-stage-city", 1)),
    ]
}

/// Whether the band is in the race built for `c`, and the furthest any car's time runs from 1 in its first 50 s (of 4096).
fn band(q: &DriveRequest, c: &Controls) -> (bool, i32) {
    let mut s = game::race::build(&roots(), q, c).unwrap_or_else(|e| panic!("{}: {e}", q.words()));
    s.model.set_autopilot(true);
    let on = s.model.world().race.rubber_band.enabled;
    let mut most = 0;
    while s.model.race().clock < 50.0 {
        s.model.tick(&[physics::DriverInput::default(); 2]);
        let far = s.model.world().cars.time_scale.rows.iter().map(|t| (t.0.0 - 4096).abs()).max();
        most = most.max(far.unwrap_or(0));
    }
    (on || s.model.world().race.split.catch_up.is_some(), most)
}

#[test]
#[ignore = "needs the installs"]
fn no_new_race_has_it_and_an_old_recording_does() {
    let book = Book::with(&roots(), &programs());
    let old = Controls::default().to_text().replace("rubber-band = off\n", "").replace(&format!("computer-driver = {}\n", computer_driver::DRIVER), "");
    let old = Controls::from_text(&old).unwrap();
    for (what, q) in races(&book) {
        let (now, was) = (band(&q, &Controls::default()), band(&q, &old));
        eprintln!("{what}: now {now:?}, before {was:?}");
        assert_eq!(now, (false, 0), "{what}");
        assert!(was.0 && (was.1 > 0 || what == "a Legacy Race"), "{what}: {was:?}");
    }
}

/// Cars on grid in another title's event and in a league's: the event's own field in front, the new cars behind, the player last.
#[test]
#[ignore = "needs the installs"]
fn an_events_new_cars_stand_behind_its_own() {
    let book = Book::with(&roots(), &programs());
    const MORE: &str = "gt2-h2cnr:0,gt2-t2t1n:0,gt2-nr33n:0,gt2-dvpgn:0,gt3-mn0004:0";
    for (what, mut q) in races(&book).into_iter().filter(|(_, q)| q.own_event.is_some()) {
        for (field, want) in [(FIELD.to_string(), vec![5, 4, 3, 2, 1, 0]), (format!("{FIELD},{MORE}"), vec![10, 4, 3, 2, 1, 0, 5, 6, 7, 8, 9])] {
            q.field = Some(game::mixed::parse(&field).unwrap());
            let s = game::race::build(&roots(), &q, &Controls::default()).unwrap_or_else(|e| panic!("{}: {e}", q.words()));
            let got: Vec<u8> = s.model.world().cars.entrant.rows.iter().map(|e| e.grid.0).collect();
            assert_eq!(got, want, "{what}");
        }
    }
}
