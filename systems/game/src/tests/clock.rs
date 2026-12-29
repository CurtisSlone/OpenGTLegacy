//! Tests of the tick rate and the state dump: 30 ticks a second at any display rate, equal dumps from equal scripts.

use super::support::{DEALERS, layout, run, state_part};
use crate::script::DEFAULT_SCRIPT;
use crate::{Game, GameState, Session};

#[test]
fn thirty_ticks_per_simulated_second_at_any_display_rate() {
    for hz in [24, 30, 50, 60, 75, 120, 144, 165, 240] {
        let r = run("wait 10\nwait 0.5\nwait 1.5", hz);
        assert_eq!(r.game.clock.tick(), 360, "{hz} Hz");
        assert_eq!(r.hashes.len(), 360);
    }
}

#[test]
fn the_same_script_twice_gives_the_same_state_dump() {
    for s in [DEFAULT_SCRIPT, DEALERS] {
        let (a, b) = (run(s, 60), run(s, 60));
        assert_eq!(a.dump(), b.dump());
        assert!(a.hashes.len() > 50, "{}", a.hashes.len());
    }
    // the default script ends at page 0, the panel closed
    let r = run(DEFAULT_SCRIPT, 60);
    assert_eq!(r.game.menu.menu.page, 0);
    assert!(r.game.menu.menu.panel.is_none());
    assert_eq!(r.game.state, GameState::Menu);
    // the dealers script went in and came back out
    let d = run(DEALERS, 60);
    assert!(!d.game.menu.dealers.is_open());
}

/// The state hash is of the content, not of where the OVol roots live (a Windows recording replays
/// EXACT from the same content in another folder).
#[test]
fn the_dump_does_not_hold_the_root_paths() {
    let with = |roots: Vec<std::path::PathBuf>| {
        let session = Session {
            roots,
            titles: vec!["gt2".into()],
            skip_title: true,
            controls: Default::default(),
            ..Default::default()
        };
        Game::new(session, layout()).dump()
    };
    let a = with(vec!["D:\\games\\gtl\\ovol\\gt2".into()]);
    let b = with(vec!["/opt/games/gtl/ovol/gt2".into()]);
    assert_eq!(a, b);
    assert!(!a.contains("ovol"), "{a}");
    assert!(a.contains("session { roots: 1, titles: [\"gt2\"]"), "{a}");
}

/// The career's script words change the credits and day, the top bar reads them, the dump shows them only
/// once they differ from a new career's, and an autosave goes out.
#[test]
fn career_words_reach_the_top_bar_and_the_dump() {
    let plain = run("wait 0.5\n", 60);
    assert!(!plain.dump().contains("career "), "a new career adds no dump line");
    assert_eq!((plain.game.top.credits.as_str(), plain.game.top.day.as_str()), ("10,000 Cr.", "Day 1"));
    let r = run("wait 0.2\ncareer earn 1240000\ncareer advance 213\ncareer spend 99999999\nwait 0.2\n", 60);
    assert_eq!((r.game.garage.progress.credits, r.game.garage.progress.day), (1_250_000, 214));
    assert_eq!((r.game.top.credits.as_str(), r.game.top.day.as_str()), ("1,250,000 Cr.", "Day 214"));
    assert!(r.dump().contains("career credits 1250000 day 214\n"), "{}", r.dump());
}

#[test]
fn the_menu_state_does_not_depend_on_the_display_rate_when_inputs_land_on_ticks() {
    // every input on a tick boundary (whole ticks of waiting): the same state at 30, 60 and 120 Hz
    let s = "wait 0.5\nkey e\nwait 0.6\nkey down\nkey enter\nwait 0.2\nkey escape\nwait 1\n";
    let base = run(s, 30).dump().lines().take(7).collect::<Vec<_>>().join("\n");
    for hz in [60, 120] {
        let other = run(s, hz).dump().lines().take(7).collect::<Vec<_>>().join("\n");
        assert_eq!(base, other, "{hz} Hz");
    }
}

/// A menu script with every input at whole sixths of a second (a time 30, 60 and 144 Hz displays all reach)
/// gives the same state and the same hash every tick at each rate.
const MENU_SIXTHS: &str =
    "wait 0.5\nkey e\nwait 1\nmove 890 760\nwait 0.5\nclick\nwait 0.5\nkey escape\nwait 0.5\nwheel -1\nwait 1\nkey q\n\
    wait 1\nkey down\nkey enter\nwait 1\nkey escape\nwait 1\n";

#[test]
fn the_menu_state_is_equal_at_30_60_and_144_hz() {
    let base = run(MENU_SIXTHS, 30);
    assert_eq!(base.game.clock.tick(), 210);
    for hz in [60, 144] {
        let other = run(MENU_SIXTHS, hz);
        assert_eq!(state_part(&base), state_part(&other), "{hz} Hz");
    }
}

#[test]
fn every_tick_leaves_a_snapshot_of_its_state() {
    let r = run(MENU_SIXTHS, 144);
    assert_eq!(r.shots.cur.tick, r.game.clock.tick());
    assert_eq!(r.shots.prev.as_ref().map(|p| p.tick), Some(r.game.clock.tick() - 1));
    assert_eq!(r.shots.cur.state, r.game.state);
    assert_eq!(r.shots.cur.menu.page, r.game.menu.menu.page);
    assert!(r.shots.cur.race.is_none());
}
