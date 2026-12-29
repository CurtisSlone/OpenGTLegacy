//! Tests that each league's events run on the league's physics level, and that their recordings replay.

use physics::{Level, PhysicsModel};

use super::{PADS, another, driven, in_league};
use crate::events::programs;
use crate::record::{Recording, replay};
use crate::script::Run;
use crate::tests::support::roots;
use crate::Game;

const LEAGUES: [(&str, Level); 5] = [
    ("open", Level::Classic),
    ("amateur", Level::Amateur),
    ("professional", Level::Professional),
    ("master", Level::Master),
    ("long", Level::Master),
];

/// The knobs league `hall` sets: its level's, and the Endurance League's own wear.
fn choice_of(hall: &str) -> physics::PhysicsChoice {
    let h = menu::events::Hall::LEAGUES[LEAGUES.iter().position(|l| l.0 == hall).unwrap()];
    crate::events::leagues::SetPhysics::of(h, &crate::pad::Controls::default()).unwrap().choice
}

/// Each league's event runs on the league's level with any setting of the player's, which stays as it is; it is the
/// same race, its opponents too, as with that level set in Options (the Endurance League's tires wear faster than its
/// level's). In the event's own hall, and with "My setting", it runs on the player's.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn each_league_runs_on_its_own_level() {
    for (hall, level) in LEAGUES {
        let own = another(level);
        let (mut a, id) = in_league(own, "league", hall, None, None);
        let (mut b, _) = in_league(level.key(), "own", hall, Some(&id), None);
        assert_eq!(a.game.menu.events.model.physics, level.name(), "the page says so");
        assert_eq!(b.game.menu.events.model.physics, level.name());
        let field = |r: &Run| r.game.race.as_ref().unwrap().request.field.clone();
        assert_eq!(field(&a), field(&b), "{hall} {id}: the opponents");
        for k in 0..if hall == "long" { 0 } else { 20 } {
            let (x, y) = [&mut a, &mut b].map(|r| {
                r.script(if k % 4 == 3 { "padstate a,lx=-9000 1\n" } else { "padstate a 1\n" }).unwrap();
                r.game.race.as_ref().unwrap().model.dump()
            }).into();
            assert!(x == y, "{hall} {id}: {k} s");
        }
        // the pause menu says it and has no row for it; started again it is the same
        a.script("key escape\nwait 0.2\n").unwrap();
        let shot = a.game.snapshot().race.as_ref().unwrap().hud.pause.clone().expect("paused");
        let fixed = shot.fixed.expect("the league's physics");
        assert_eq!((fixed.value.as_str(), shot.rows.len()), (level.name(), 4));
        println!("{hall} {id}: {} on {}, {}", own, level.name(), fixed.why);
        a.script("key down\nkey enter\nwait 1\n").unwrap();
        let s = a.game.race.as_ref().unwrap();
        assert_eq!((&s.controls.physics, &s.request.league.as_ref().unwrap().level), (&choice_of(hall), &level));
        a.script("key escape\nwait 0.2\nkey up\nkey enter\nwait 0.5\n").unwrap();
        assert!(a.game.race.is_none() && a.game.menu.events.is_open());
        assert_eq!(profiles::key(&a.game.session.controls.physics), own, "the player's setting");
        // "My setting"
        let (c, _) = in_league(own, "own", hall, Some(&id), None);
        let s = c.game.race.as_ref().unwrap();
        assert_eq!((profiles::key(&s.controls.physics), s.request.league.is_none()), (own, true));
        assert_eq!(c.game.menu.events.model.physics, if own == "classic" { "Classic" } else { "Professional" });
        // the same event in its game's own hall
        if !programs::is_own(&id) {
            let book = crate::events::book::Book::read(&roots());
            let home = crate::events::book::Book::hall_of(book.event(&id).unwrap()).unwrap();
            let home = home.screen().trim_start_matches("events-");
            let (c, _) = in_league(own, "league", home, Some(&id), None);
            assert_eq!(profiles::key(&c.game.race.as_ref().unwrap().controls.physics), own, "{id} in {home}");
        }
    }
}

/// A championship goes on to its second race on the league's level.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn every_round_is_on_the_leagues_level() {
    for (hall, id, level) in [
        ("open", "gtl-event-open-sunday", Level::Classic),
        ("amateur", "gtl-event-amateur-4wd", Level::Amateur),
        ("professional", "gtl-event-pro-gtr", Level::Professional),
        ("master", "gtl-event-master-dream", Level::Master),
    ] {
        let (mut r, _) = in_league(another(level), "league", hall, Some(id), None);
        driven(&mut r);
        r.script("key enter\nwait 3\n").unwrap();
        assert_eq!(r.game.running.as_ref().map(|x| x.round), Some(2), "{id}");
        assert_eq!(r.game.race.as_ref().unwrap().controls.physics, profiles::choice(level), "{id}");
    }
}

/// An event of each league, driven by the pad and recorded with another setting of the player's, replays exactly.
/// (`LEAGUE_KEEP`: the folder the recordings stay in.)
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn each_leagues_recording_replays_exact() {
    let keep = std::env::var_os("LEAGUE_KEEP").map(std::path::PathBuf::from);
    for (hall, level) in LEAGUES {
        let name = format!("gtl-level-{hall}-{}", std::process::id());
        let dir = keep.clone().unwrap_or_else(std::env::temp_dir).join(name);
        let (mut r, id) = in_league(another(level), "league", hall, None, Some(&dir));
        r.script(PADS).unwrap();
        // started again, and driven on
        r.script("key escape\nwait 0.2\nkey down\nkey enter\nwait 1\n").unwrap();
        r.script(PADS).unwrap();
        assert_eq!(r.game.race.as_ref().unwrap().controls.physics, choice_of(hall));
        let path = r.recorder.as_ref().unwrap().path().to_path_buf();
        r.recorder.take().unwrap().end().unwrap();
        let rec = Recording::read(&path).unwrap();
        assert_eq!(profiles::key(&rec.controls.physics), another(level), "the start file has the player's");
        let layout = menu::Layout::from_json(&std::fs::read_to_string(&rec.layout).unwrap()).unwrap();
        let rep = replay(&rec, Game::new(rec.session(None), layout), &mut []);
        assert!(rep.exact(), "{hall} {id}: {:?}", rep.diverged);
        println!("{hall} {id} on {}: {} ticks, {} hashes, EXACT", level.name(), rec.ticks(), rep.checked);
        if keep.is_none() {
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}
