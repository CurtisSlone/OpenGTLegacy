//! Tests of a free drive on the installed GT2, on classic and modern physics: equal runs, replays, views, sound.

use menu::Layout;

use super::support::{
    LAYOUT, drive_at, drive_at_with, drive_run, drive_run_with, installed_gt2, layout, modern_controls, quiet,
    state_part,
};
use crate::script::{Options, Run};
use crate::{Game, GameState, Session};

/// A driven car's snapshot carries its sound inputs (rpm, the engine mix levels), and the throttle raises
/// the exhaust level; the snapshot only reads them (the free drive hashes are the gate that nothing moved).
#[test]
#[ignore = "needs the installed GT2 OVol (GT2_INSTALLED)"]
fn a_driven_car_s_snapshot_carries_its_sound_inputs() {
    let session = Session {
        roots: vec![installed_gt2()],
        titles: Vec::new(),
        skip_title: true,
        controls: Default::default(),
        ..Default::default()
    };
    let o = Options {
        display_hz: 30,
        size: (1920, 1080),
        out: std::env::temp_dir(),
    };
    let mut r = Run::new(Game::new(session, layout()), None, &o, quiet);
    r.script("drive - 59\nwait 1\nwait 4.5\n").unwrap();
    let idle = r.game.snapshot().race.as_ref().expect("a race").sound;
    r.script("drive-key throttle down\nwait 2\n").unwrap();
    let on = r.game.snapshot().race.as_ref().expect("a race").sound;
    assert!(idle.car && on.car);
    assert!(idle.rpm > 0.0 && on.rpm > idle.rpm, "{idle:?} {on:?}");
    assert!(on.mix_throttle > idle.mix_throttle, "{idle:?} {on:?}");
    println!("sound inputs: idle {idle:?}, throttle {on:?}");
}

/// The view change (V, GT2's R1) cycles chase near, chase far, the hood view (GT2's in-car view: the in-car
/// engine mix on, GT2's rear-view mirror wanted) and back; the drive replays EXACT with its presses, and the
/// physics' dump is the same as the drive's without them (the camera's own dump is apart from it).
const HOOD_DRIVE: &str = "drive - 59\nwait 1\nwait 4.5\ndrive-key throttle down\nwait 1\n";
const VIEW_PRESS: &str = "drive-key view down\nwait 0.2\ndrive-key view up\nwait 0.3\n";

/// What the hood test reads after each step: hood, inside, GT2's player view, GT2's rear-view mirror.
type HoodLook = (bool, bool, u8, bool);

fn hood_run(presses: usize, dir: Option<&std::path::Path>) -> (Run, Vec<HoodLook>, String) {
    let session = Session {
        roots: vec![installed_gt2()],
        titles: Vec::new(),
        skip_title: true,
        controls: Default::default(),
        ..Default::default()
    };
    let o = Options {
        display_hz: 30,
        size: (1920, 1080),
        out: std::env::temp_dir(),
    };
    let mut r = Run::new(Game::new(session, layout()), None, &o, quiet);
    if let Some(d) = dir {
        let layout_text = LAYOUT;
        r.recorder = Some(crate::record::Recorder::create(d, &r.game.session, layout_text, &[]).unwrap());
    }
    r.script(HOOD_DRIVE).unwrap();
    let mut seen = Vec::new();
    let look = |r: &Run| {
        let race = r.game.snapshot().race.as_ref().expect("a race");
        let c = race.views[0].camera.expect("a camera");
        (c.mode.hood, race.sound.inside, c.mode.player_view, c.mirror.is_some())
    };
    seen.push(look(&r));
    for k in 0..4 {
        if k < presses {
            r.script(VIEW_PRESS).unwrap();
        } else {
            r.script("wait 0.5\n").unwrap();
        }
        seen.push(look(&r));
    }
    // the physics' dump (the camera has its own, next to it in the game's)
    let physics = {
        use physics::PhysicsModel;
        r.game.race.as_ref().expect("a race").model.dump()
    };
    r.script("drive-key throttle up\nkey escape\nwait 0.5\nkey up\nwait 0.5\nkey enter\nwait 1\n")
        .unwrap();
    (r, seen, physics)
}

#[test]
#[ignore = "needs the installed GT2 OVol (GT2_INSTALLED)"]
fn the_view_change_cycles_to_the_hood_view_and_replays_exact() {
    let dir = std::env::temp_dir().join(format!("gtl-game-hood-{}", std::process::id()));
    let (mut r, seen, physics) = hood_run(4, Some(&dir));
    // (hood, inside, GT2's player view, GT2's rear-view mirror): near, far, hood (in-car, with the mirror),
    // near, far
    assert_eq!(
        seen,
        vec![
            (false, false, 1, false),
            (false, false, 2, false),
            (true, true, 0, true),
            (false, false, 1, false),
            (false, false, 2, false)
        ]
    );
    let path = r.recorder.as_ref().unwrap().path().to_path_buf();
    r.recorder.take().unwrap().end().unwrap();
    let rec = crate::record::Recording::read(&path).unwrap();
    let layout = Layout::from_json(&std::fs::read_to_string(&rec.layout).unwrap()).unwrap();
    let rep = crate::record::replay(&rec, Game::new(rec.session(None), layout), &mut []);
    assert!(rep.exact(), "{:?}", rep.diverged);
    assert!(r.dump().starts_with(&rep.dump()), "the replay's dump differs");
    // the physics without the presses: equal
    let (_, _, plain) = hood_run(0, None);
    assert!(physics.len() > 1000);
    assert_eq!(physics, plain, "the views changed the physics");
    println!(
        "hood view drive: {} ticks, {} hashes checked, EXACT",
        rec.ticks(),
        rep.checked
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Under modern physics the tire squeal follows modern's own slides. The squeal bytes come from GT2's emitter on the
/// slip that modern projects: silent while the car runs straight, on while it slides in a hard turn. The snapshot
/// only reads them (the free drive hashes are the gate that nothing moved).
#[test]
#[ignore = "needs the installed GT2 OVol (GT2_INSTALLED)"]
fn a_modern_slide_squeals_and_a_straight_does_not() {
    let session = Session {
        roots: vec![installed_gt2()],
        titles: Vec::new(),
        skip_title: true,
        controls: modern_controls(),
        ..Default::default()
    };
    let o = Options {
        display_hz: 30,
        size: (1920, 1080),
        out: std::env::temp_dir(),
    };
    let mut r = Run::new(Game::new(session, layout()), None, &o, quiet);
    let squeal = |r: &Run| r.game.snapshot().race.as_ref().expect("a race").sound.squeal;
    r.script("drive tahiti_t car gt2-q2sgr\nwait 4.5\ndrive-key throttle down\nwait 3\n")
        .unwrap();
    let mut straight = Vec::new();
    for _ in 0..8 {
        r.script("wait 0.25\n").unwrap();
        straight.push(squeal(&r));
    }
    r.script("drive-key right down\nwait 0.5\n").unwrap();
    let mut turn = Vec::new();
    for _ in 0..8 {
        r.script("wait 0.125\n").unwrap();
        turn.push(squeal(&r));
    }
    assert!(straight.iter().all(|&s| s == 0), "straight: {straight:?}");
    assert!(turn.iter().filter(|&&s| s > 0).count() >= 4, "turn: {turn:?}");
    println!("modern squeal: straight {straight:?}, turn {turn:?}");
}

#[test]
#[ignore = "needs the installed GT2 OVol (GT2_INSTALLED)"]
fn a_free_drive_is_equal_at_30_60_and_144_hz() {
    let base = drive_at(30);
    assert_eq!(base.game.state, GameState::Menu, "Quit race, back to the menu");
    for hz in [60, 144] {
        let other = drive_at(hz);
        assert_eq!(state_part(&base), state_part(&other), "{hz} Hz");
    }
    println!(
        "free drive at 30, 60, 144 Hz: {} ticks, final hash {:016x}",
        base.hashes.len(),
        base.hashes.last().copied().unwrap_or(0)
    );
}

#[test]
#[ignore = "needs the installed GT2 OVol (GT2_INSTALLED)"]
fn a_free_drive_runs_twice_equal_and_replays_exact() {
    let (a, b) = (drive_run(None), drive_run(None));
    assert_eq!(a.dump(), b.dump(), "the same free drive twice");
    assert_eq!(a.game.state, GameState::Menu, "Quit race, back to the menu");
    assert!(a.hashes.len() > 300);
    let dir = std::env::temp_dir().join(format!("gtl-game-drive-{}", std::process::id()));
    let mut r = drive_run(Some(&dir));
    let path = r.recorder.as_ref().unwrap().path().to_path_buf();
    r.recorder.take().unwrap().end().unwrap();
    let rec = crate::record::Recording::read(&path).unwrap();
    let layout = Layout::from_json(&std::fs::read_to_string(&rec.layout).unwrap()).unwrap();
    let rep = crate::record::replay(&rec, Game::new(rec.session(None), layout), &mut []);
    assert!(rep.exact(), "{:?}", rep.diverged);
    assert!(r.dump().starts_with(&rep.dump()), "the replay's dump differs");
    println!(
        "free drive: {} ticks, {} hashes checked, EXACT",
        rec.ticks(),
        rep.checked
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "needs the installed GT2 OVol (GT2_INSTALLED)"]
fn a_modern_free_drive_is_equal_at_30_60_and_144_hz() {
    let base = drive_at_with(30, modern_controls());
    assert_eq!(base.game.state, GameState::Menu, "Quit race, back to the menu");
    assert_ne!(
        state_part(&base),
        state_part(&drive_at(30)),
        "the race ran modern, not classic"
    );
    for hz in [60, 144] {
        let other = drive_at_with(hz, modern_controls());
        assert_eq!(state_part(&base), state_part(&other), "{hz} Hz");
    }
    println!(
        "modern free drive at 30, 60, 144 Hz: {} ticks, final hash {:016x}",
        base.hashes.len(),
        base.hashes.last().copied().unwrap_or(0)
    );
}

#[test]
#[ignore = "needs the installed GT2 OVol (GT2_INSTALLED)"]
fn a_modern_free_drive_runs_twice_equal_and_replays_exact() {
    let (a, b) = (
        drive_run_with(None, modern_controls()),
        drive_run_with(None, modern_controls()),
    );
    assert_eq!(a.dump(), b.dump(), "the same modern free drive twice");
    assert_eq!(a.game.state, GameState::Menu, "Quit race, back to the menu");
    let dir = std::env::temp_dir().join(format!("gtl-game-modern-{}", std::process::id()));
    let mut r = drive_run_with(Some(&dir), modern_controls());
    let path = r.recorder.as_ref().unwrap().path().to_path_buf();
    r.recorder.take().unwrap().end().unwrap();
    let rec = crate::record::Recording::read(&path).unwrap();
    assert_eq!(
        rec.controls.physics,
        physics::PhysicsChoice::modern(),
        "the recording keeps the physics"
    );
    let layout = Layout::from_json(&std::fs::read_to_string(&rec.layout).unwrap()).unwrap();
    let rep = crate::record::replay(&rec, Game::new(rec.session(None), layout), &mut []);
    assert!(rep.exact(), "{:?}", rep.diverged);
    assert!(r.dump().starts_with(&rep.dump()), "the replay's dump differs");
    println!(
        "modern free drive: {} ticks, {} hashes checked, EXACT, final hash {:016x}",
        rec.ticks(),
        rep.checked,
        a.hashes.last().copied().unwrap_or(0)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The turbo's blow-off on both physics: the R34 V-spec's upshifts and a lift each blow off once, and nothing blows
/// while the throttle stays down.
#[test]
#[ignore = "needs the installed GT2 OVol (GT2_INSTALLED)"]
fn a_turbo_blows_off_at_each_shift_and_lift_on_both_physics() {
    for model in ["classic", "modern"] {
        let mut c = crate::pad::Controls::default();
        c.set("physics", model).unwrap();
        let session = Session {
            roots: vec![installed_gt2()],
            titles: Vec::new(),
            skip_title: true,
            controls: c,
            ..Default::default()
        };
        let o = Options { display_hz: 30, size: (1920, 1080), out: std::env::temp_dir() };
        let mut r = Run::new(Game::new(session, layout()), None, &o, quiet);
        r.script("drive gt2-s_speed car gt2-n24vn\nwait 5.5\ndrive-key throttle down\n").unwrap();
        let (mut shifts, mut gear, mut blows) = (0, None, Vec::new());
        let mut before = 0;
        for t in 0..300 {
            match t {
                200 => r.script("drive-key throttle up\n").unwrap(),
                240 => r.script("drive-key throttle down\n").unwrap(),
                _ => {}
            }
            r.script("wait 0.0333\n").unwrap();
            let race = r.game.snapshot().race.clone().expect("a race");
            let g = race.hud.state.gear;
            if gear.is_some_and(|was| was != g) {
                shifts += 1;
            }
            gear = Some(g);
            if race.sound.blow_offs != before {
                blows.push((t, race.sound.blow_off));
                before = race.sound.blow_offs;
            }
        }
        println!("{model}: {shifts} shifts, blow-offs (tick, strength) {blows:?}");
        assert!(shifts >= 2, "{model}");
        assert_eq!(blows.len(), shifts + 1, "{model}: one a shift and one for the lift");
        assert!(blows.iter().all(|b| b.1 > 500), "{model}: heard at full boost");
    }
}
