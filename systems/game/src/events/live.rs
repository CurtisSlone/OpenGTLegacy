//! Tests of events in the running game, on the installed roots (`GTL_INSTALLED`, default `~/.cache/gt-legacy/ovol`).
//! This file holds the set-up the topics below share, and what other test modules use of it.

use physics::Level;

use crate::mixed::live::game_with;
use crate::record::Recorder;
use crate::script::Run;
use crate::tests::support::{LAYOUT, roots};
use crate::Game;

mod entry;
mod halls;
mod installs;
mod levels;
mod own;
mod pits;
mod rescue;
mod titles;

/// A car these events' AI drives to the win (GT4's Skyline pace car).
pub(crate) const FAST: &str = "gt4-niss0088";

/// A rally car whose record sells it no dirt tires (GT4's 206, as every GT4 rally car).
const RALLY_CAR: &str = "gt4-peug0002";

const DRIVE: &str = "autopilot on\nresults\nwait 1\n";

fn enter(hall: &str, id: &str) -> String {
    format!("events open {hall}\nwait 0.5\nevents enter {id}\nwait 1\n")
}

/// Drives the race that is loaded to its results and says what they were.
fn driven(r: &mut Run) -> Vec<String> {
    r.script(DRIVE).unwrap();
    let s = r.game.race.as_ref().expect("a race");
    println!("{}: {:?} {:?}", s.event_name, s.finished(), s.settled);
    s.settled.clone()
}

/// Car `i` put back on its line now, as one that has stood for 15 s is. False: every spot behind it is taken.
pub(super) fn put_back(s: &mut crate::race::RaceSession, i: usize) -> bool {
    use physics::PhysicsModel;
    let was = s.model.ai_resets();
    let w = s.model.world_mut();
    let mark = Some(classic_core::units::CourseDistanceQ(w.cars.progress.rows[i].distance.0 + 1));
    let f = profile_classic::ai::recovery_fix::FixCar { mark, stuck_s: 1000.0, ..Default::default() };
    match (modern_core::state::modern_of_mut(&mut w.race.modern), w.race.own_ai.as_deref_mut()) {
        (Some(m), _) => {
            m.ai_fix.resize(6, Default::default());
            m.ai_fix[i] = f;
        }
        (None, Some(a)) => {
            a.cars.resize(6, Default::default());
            a.cars[i].0 = f;
        }
        _ => panic!("no rescue"),
    }
    s.model.tick(&[physics::DriverInput::default()]);
    s.model.ai_resets() > was
}

/// A session whose own setting is `own`, with the leagues' physics `leagues` (`league` or `own`), at the first event of
/// `hall` its car may enter, or `id`: entered.
pub(crate) fn in_league(
    own: &str,
    leagues: &str,
    hall: &str,
    id: Option<&str>,
    dir: Option<&std::path::Path>,
) -> (Run, String) {
    let car = if hall == "open" { "gt4-niss0020" } else if hall == "amateur" { "gt2-nr33n" } else { FAST };
    in_league_with(car, own, leagues, hall, id, dir)
}

/// [`in_league`] with the car `car`.
pub(crate) fn in_league_with(
    car: &str,
    own: &str,
    leagues: &str,
    hall: &str,
    id: Option<&str>,
    dir: Option<&std::path::Path>,
) -> (Run, String) {
    let mut r = game_with(own, "on", &[car]);
    r.game.session.controls.set("league-physics", leagues).unwrap();
    // (every game's licenses, and the wins an event asks for: its own hall does)
    let book = crate::events::book::Book::read(&roots());
    for t in book.licenses.iter().flat_map(|l| &l.tests) {
        let passed = career::license::TestResult { grade: Some(0), best: Some((60_000, 100)), near_misses: 0 };
        r.game.garage.events.tests.insert(t.clone(), passed);
    }
    for won in id.and_then(|id| book.event(id)).iter().flat_map(|e| &e.requires) {
        r.game.garage.events.finished(won, 1, &[]);
    }
    r.game.session.garage = r.game.garage.clone();
    r.recorder = dir.map(|d| Recorder::create(d, &r.game.session, LAYOUT, &[]).unwrap());
    r.script(&format!("connect 0\nwait 1\nevents open {hall}\nwait 0.5\n")).unwrap();
    let m = r.game.menu.events.model.clone();
    let mut may = m.tabs.iter().flat_map(|t| &t.rows).filter(|x| x.refused.is_none()).map(|x| x.id.clone());
    let id = id.map(str::to_string).or_else(|| may.next()).expect("an event the car may enter");
    r.script(&format!("events enter {id}\nwait 1\n")).unwrap();
    assert!(r.game.race.is_some(), "{hall} {id}");
    (r, id)
}

/// A player's setting that is not `l`.
fn another(l: Level) -> &'static str {
    if l == Level::Professional { "classic" } else { "professional" }
}

const PADS: &str = "padstate a 12\npadstate a,lx=-9000 5\npadstate b 2\n";

/// A game on the installs `titles` only (`gt2` first), with car `car`.
pub(crate) fn game_on(titles: &[&str], physics: &str, car: &str) -> Run {
    let on: Vec<std::path::PathBuf> = roots().into_iter().filter(|r| titles.iter().any(|t| r.ends_with(t))).collect();
    let mut controls = crate::pad::Controls::default();
    controls.set("physics", physics).unwrap();
    let garage = crate::garage::Garage::test(&[car]);
    let session = crate::Session { roots: on, skip_title: true, controls, garage, ..Default::default() };
    let layout = menu::Layout::from_json(LAYOUT).unwrap();
    let o = crate::script::Options { display_hz: 30, size: (1920, 1080), out: std::env::temp_dir() };
    Run::new(Game::new(session, layout), None, &o, |_| {})
}
