//! Tests of the pause menu in a race: restart, the physics switch, the pad, and a race that cannot be shown.

use menu::Layout;

use super::support::{LAYOUT, PAUSE_RESTART, game, installed_gt2, layout, modern_controls, quiet, run_at_30};
use crate::script::{Options, Run};
use crate::{Game, GameState, Session, TickInput};

fn pause_run(dir: Option<&std::path::Path>) -> Run {
    let session = Session {
        roots: vec![installed_gt2()],
        titles: Vec::new(),
        skip_title: true,
        controls: Default::default(),
        ..Default::default()
    };
    let o = Options {
        display_hz: 60,
        size: (1920, 1080),
        out: std::env::temp_dir(),
    };
    let mut r = Run::new(Game::new(session, layout()), None, &o, quiet);
    if let Some(d) = dir {
        let layout_text = LAYOUT;
        r.recorder = Some(crate::record::Recorder::create(d, &r.game.session, layout_text, &[]).unwrap());
    }
    r.script(PAUSE_RESTART).unwrap();
    r
}

#[test]
#[ignore = "needs the installed GT2 OVol (GT2_INSTALLED)"]
fn a_drive_with_pause_restart_and_the_physics_switch_replays_exact() {
    let a = pause_run(None);
    assert_eq!(a.game.state, GameState::Menu, "Quit race, back to the menu");
    assert_eq!(
        a.game.session.controls.units,
        hud::Units::Kmh,
        "the Settings page set km/h"
    );
    assert_eq!(
        a.game.session.controls.physics.model,
        physics::ModelKind::Modern,
        "the physics switch"
    );
    assert_eq!(a.dump(), pause_run(None).dump(), "the same run twice");
    let dir = std::env::temp_dir().join(format!("gtl-game-pause-{}", std::process::id()));
    let mut r = pause_run(Some(&dir));
    let path = r.recorder.as_ref().unwrap().path().to_path_buf();
    r.recorder.take().unwrap().end().unwrap();
    let rec = crate::record::Recording::read(&path).unwrap();
    let layout = Layout::from_json(&std::fs::read_to_string(&rec.layout).unwrap()).unwrap();
    let rep = crate::record::replay(&rec, Game::new(rec.session(None), layout), &mut []);
    assert!(rep.exact(), "{:?}", rep.diverged);
    assert!(r.dump().starts_with(&rep.dump()), "the replay's dump differs");
    println!(
        "pause, restart, physics switch: {} ticks, {} hashes checked, EXACT, final hash {:016x}",
        rec.ticks(),
        rep.checked,
        a.hashes.last().copied().unwrap_or(0)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// One race tick as the restart test compares it: the state, the physics gear, the HUD's gear, the speed and the
/// model's whole dump.
type RaceTick = (GameState, u8, hud::Gear, f64, String);

/// `n` race ticks from the race's first (Loading's ticks skipped).
fn race_ticks(r: &mut Run, n: usize) -> Vec<RaceTick> {
    use physics::PhysicsModel;
    let mut out = Vec::new();
    for _ in 0..n + 600 {
        if out.len() == n {
            break;
        }
        r.line("wait 0.034").unwrap();
        let (GameState::Race(_), Some(s)) = (&r.game.state, r.game.race.as_ref()) else {
            continue;
        };
        let car = s.model.cars()[0];
        let h = s.hud(&r.game.session.controls);
        out.push((r.game.state, car.gear, h.state.gear, car.speed, s.model.dump()));
    }
    assert_eq!(out.len(), n, "the race did not start");
    out
}

/// Restart and the physics switch into modern start the drive exactly as a fresh modern start does (the
/// model's whole dump equal at every tick), and the HUD shows the model's gear. On Laguna's grid the car rolls back
/// once the hold ends and GT2's automatic box picks reverse (no throttle, rolling back past 1138 / 4096 m/s), on a
/// fresh start too and under classic too: the R the HUD shows there is GT2's own.
#[test]
#[ignore = "needs the installed GT2 OVol (GT2_INSTALLED)"]
fn a_restart_into_modern_starts_like_a_fresh_modern_drive() {
    const DRIVE: &str = "drive gt2-laguna car gt2-afc7n";
    const N: usize = 240;
    let mut fresh = run_at_30(modern_controls());
    fresh.line(DRIVE).unwrap();
    let fresh = race_ticks(&mut fresh, N);
    // the physics switch from classic (Continue, Restart, Settings, Physics): the next level, Amateur
    let amateur = crate::pad::Controls { physics: profiles::choice(physics::Level::Amateur), ..Default::default() };
    let mut fresh_amateur = run_at_30(amateur);
    fresh_amateur.line(DRIVE).unwrap();
    let fresh_amateur = race_ticks(&mut fresh_amateur, N);
    let mut switch = run_at_30(Default::default());
    switch
        .script(&format!(
            "{DRIVE}\nwait 4.5\ndrive-key throttle down\nwait 2\ndrive-key throttle up\nkey escape\nwait 0.3\n\
            key down\nkey down\nkey down\nwait 0.2\nkey enter\n"
        ))
        .unwrap();
    assert_eq!(switch.game.session.controls.physics, profiles::choice(physics::Level::Amateur));
    let switch = race_ticks(&mut switch, N);
    // Restart under modern
    let mut restart = run_at_30(modern_controls());
    restart
        .script(&format!(
            "{DRIVE}\nwait 4.5\ndrive-key throttle down\nwait 2\ndrive-key throttle up\nkey escape\nwait 0.3\n\
            key down\nwait 0.2\nkey enter\n"
        ))
        .unwrap();
    let restart = race_ticks(&mut restart, N);
    for i in 0..N {
        let f = &fresh[i];
        for (name, t, f) in [("physics switch", &switch[i], &fresh_amateur[i]), ("restart", &restart[i], f)] {
            assert_eq!((&t.0, t.1, t.2), (&f.0, f.1, f.2), "{name}: race tick {i}");
            assert!(
                t.4 == f.4,
                "{name}: race tick {i}: the model differs from a fresh start"
            );
        }
        let shown = if f.1 == 0 {
            hud::Gear::Reverse
        } else {
            hud::Gear::Forward(f.1)
        };
        assert_eq!(f.2, shown, "race tick {i}: the HUD shows the model's gear");
    }
    // the start: first gear at rest through the hold
    assert_eq!((fresh[0].1, fresh[0].3), (1, 0.0));
    // reverse only after rolling back, as GT2's box picks it
    let r = fresh.iter().position(|t| t.1 == 0).expect("Laguna's grid rolls back");
    assert!(fresh[r].3 < -1138.0 / 4096.0, "reverse at {} m/s", fresh[r].3);
    assert!(fresh[..r].iter().all(|t| t.1 == 1));
    // classic does the same from a fresh start
    let mut classic = run_at_30(Default::default());
    classic.line(DRIVE).unwrap();
    let classic = race_ticks(&mut classic, N);
    let c = classic.iter().position(|t| t.1 == 0).expect("classic rolls back too");
    assert!(classic[c].3 < 0.0);
    println!("restart into modern: {N} race ticks equal to a fresh start; reverse at race tick {r} (classic {c})");
}

/// The pad in the race: Start pauses and Start continues (no second pause from the held Start); in the pause
/// menu Circle leaves Settings, then the pause; while driving Select (the music's) leaves the HUD as it is and the H
/// key hides it. Replays EXACT.
const PAD_PAUSE: &str =
    "connect 0\ndrive - 59\nwait 4.5\npad start\nwait 0.3\npad start\nwait 0.5\npad start\nwait 0.3\npad down\n\
    wait 0.2\npad down\nwait 0.2\npad a\nwait 0.3\npad b\nwait 0.3\npad b\nwait 0.5\npadstate back 0.1\nwait 0.3\n\
    drive-key hud down\nwait 0.1\ndrive-key hud up\nwait 0.3\npad start\nwait 0.3\npad up\nwait 0.2\npad a\nwait 0.5\n";

#[test]
#[ignore = "needs the installed GT2 OVol (GT2_INSTALLED)"]
fn the_pads_start_and_back_work_the_pause_and_the_hud() {
    use crate::pause::PausePage;
    use crate::state::RaceStep;
    let at = |n: usize| -> Run {
        let mut r = run_at_30(Default::default());
        for l in PAD_PAUSE.lines().take(n) {
            r.line(l).unwrap();
        }
        r
    };
    let step = |r: &Run| r.game.state;
    let page = |r: &Run| r.game.race.as_ref().map(|s| s.pause.page);
    let hidden = |r: &Run| r.game.race.as_ref().map(|s| s.model.hud().hidden);
    // lines: 4 Start pauses, 6 Start continues and stays out, 8 Start pauses again
    assert_eq!(step(&at(4)), GameState::Race(RaceStep::Paused));
    assert_eq!(
        step(&at(7)),
        GameState::Race(RaceStep::Racing),
        "Start continues, held Start does not pause again"
    );
    assert_eq!(step(&at(9)), GameState::Race(RaceStep::Paused));
    // Settings (line 14), Circle to the first page (16), Circle out of the pause (18), the HUD untouched
    assert_eq!(page(&at(15)), Some(PausePage::Settings));
    let r = at(17);
    assert_eq!(
        (step(&r), page(&r)),
        (GameState::Race(RaceStep::Paused), Some(PausePage::Main))
    );
    let r = at(19);
    assert_eq!((step(&r), hidden(&r)), (GameState::Race(RaceStep::Racing), Some(false)));
    // driving: Select leaves the HUD alone (21), H hides it (25)
    assert_eq!(hidden(&at(21)), Some(false));
    assert_eq!(hidden(&at(25)), Some(true));
    // Start, up to Quit race, A: back to the menu
    assert_eq!(step(&at(usize::MAX)), GameState::Menu);
    // recorded, it replays EXACT
    let dir = std::env::temp_dir().join(format!("gtl-game-padpause-{}", std::process::id()));
    let mut rec_run = run_at_30(Default::default());
    let layout_text = LAYOUT;
    rec_run.recorder = Some(crate::record::Recorder::create(&dir, &rec_run.game.session, layout_text, &[]).unwrap());
    rec_run.script(PAD_PAUSE).unwrap();
    let path = rec_run.recorder.as_ref().unwrap().path().to_path_buf();
    rec_run.recorder.take().unwrap().end().unwrap();
    let rec = crate::record::Recording::read(&path).unwrap();
    let layout = Layout::from_json(&std::fs::read_to_string(&rec.layout).unwrap()).unwrap();
    let rep = crate::record::replay(&rec, Game::new(rec.session(None), layout), &mut []);
    assert!(rep.exact(), "{:?}", rep.diverged);
    assert!(rec_run.dump().starts_with(&rep.dump()), "the replay's dump differs");
    println!(
        "pad pause: {} ticks, {} hashes checked, EXACT",
        rec.ticks(),
        rep.checked
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A race whose picture fails is left for the menu with a note; outside a race the command does nothing.
#[test]
fn a_race_that_cannot_be_shown_is_left_for_the_menu() {
    let leave = |g: &mut Game| {
        let mut i = TickInput::default();
        i.command(crate::GameCommand::LeaveRace("the race cannot be shown: no such record".into()));
        g.tick(i, &mut []);
    };
    let mut g = game(true);
    g.tick(TickInput::default(), &mut []);
    leave(&mut g);
    assert!(g.menu.menu.notes.is_empty());
    g.state = GameState::Race(crate::RaceStep::Racing);
    leave(&mut g);
    assert_eq!(g.state, GameState::Menu);
    assert!(g.menu.menu.notes[0].text.contains("cannot be shown"), "{:?}", g.menu.menu.notes);
}
