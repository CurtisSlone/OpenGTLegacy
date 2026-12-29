//! Tests of the time trial ghost: no effect on the state, tied to its physics, and its size as bytes.

use super::support::{installed_gt2, layout, modern_controls, quiet, state_part};
use crate::script::{Options, Run};
use crate::{Game, GameState, Session};

/// A time trial on GT2's Super Speedway driven by the classic AI for `seconds` (a whole number of sixths),
/// the Ghost chip at `show`; left in the race.
fn ghost_trial(hz: u64, show: &str, controls: crate::pad::Controls, seconds: u32) -> Run {
    let session = Session {
        roots: vec![installed_gt2()],
        titles: Vec::new(),
        skip_title: true,
        controls,
        ..Default::default()
    };
    let o = Options {
        display_hz: hz,
        size: (1920, 1080),
        out: std::env::temp_dir(),
    };
    let mut r = Run::new(Game::new(session, layout()), None, &o, quiet);
    r.script(&format!(
        "arcade ghost {show}\ndrive gt2-s_speed car gt2-afc7n time\nwait 6\nautopilot on\nwait {seconds}\n"
    ))
    .unwrap();
    r
}

/// Quit race from the pause menu (inputs at whole sixths): a time trial with a lap done goes to Results.
const GHOST_QUIT: &str = "key escape\nwait 0.5\nkey up\nwait 0.5\nkey enter\nwait 1\n";

/// The ghost's gate for one physics model: with the ghost on and off, at 30, 60 and 144 Hz, the state dumps and every
/// tick's hash are equal; the ghost was shown in the runs it is on in and in none of the others.
fn ghost_gate(controls: fn() -> crate::pad::Controls, name: &str) {
    const SECONDS: u32 = 110;
    let mut base: Option<String> = None;
    for hz in [30, 60, 144] {
        for show in ["best", "off"] {
            let mut r = ghost_trial(hz, show, controls(), SECONDS);
            let g = &r.game.race.as_ref().expect("in the race").ghost;
            let (laps, shown, best) = (g.laps.clone(), g.shown, g.best().map(|b| b.lap_ms));
            assert!(
                laps.iter().any(|l| l.1),
                "{name} {hz} Hz {show}: no valid lap in {SECONDS} s: {laps:?}"
            );
            if show == "best" {
                assert!(shown > 300, "{name} {hz} Hz: the ghost was shown in {shown} ticks");
            } else {
                assert_eq!(shown, 0, "{name} {hz} Hz: off shows no ghost");
            }
            r.script(GHOST_QUIT).unwrap();
            assert_eq!(r.game.state, GameState::Results, "Quit race with laps done: Results");
            assert_eq!(r.game.ghosts.len(), 1, "the session keeps the best lap");
            let part = state_part(&r);
            println!(
                "{name} time trial, {hz} Hz, ghost {show}: {} ticks, final hash {:016x}, laps {laps:?}, \
                best {best:?} ms, ghost shown in {shown} ticks",
                r.hashes.len(),
                r.hashes.last().copied().unwrap_or(0)
            );
            match &base {
                None => base = Some(part),
                Some(b) => assert!(*b == part, "{name} {hz} Hz ghost {show}: the state differs"),
            }
        }
    }
}

#[test]
#[ignore = "needs the installed GT2 OVol (GT2_INSTALLED)"]
fn ghost_on_and_off_give_the_same_state_at_30_60_and_144_hz() {
    ghost_gate(Default::default, "classic");
}

#[test]
#[ignore = "needs the installed GT2 OVol (GT2_INSTALLED)"]
fn ghost_on_and_off_give_the_same_state_at_30_60_and_144_hz_modern() {
    ghost_gate(modern_controls, "modern");
}

/// A ghost of one physics model is never shown under the other; a restart keeps the session's ghost and
/// shows it from the first line.
#[test]
#[ignore = "needs the installed GT2 OVol (GT2_INSTALLED)"]
fn a_ghost_stays_with_its_physics_and_lasts_past_a_restart() {
    let mut r = ghost_trial(30, "best", Default::default(), 60);
    let best = r
        .game
        .race
        .as_ref()
        .unwrap()
        .ghost
        .best()
        .expect("a lap in 60 s")
        .lap_ms;
    // Restart (the pause menu's second row): the same ghost, shown again once the lap clock runs
    r.script("key escape\nwait 0.5\nkey down\nwait 0.5\nkey enter\nwait 6\nautopilot on\nwait 20\n")
        .unwrap();
    let g = &r.game.race.as_ref().expect("restarted").ghost;
    assert_eq!(g.best().map(|b| b.lap_ms), Some(best));
    assert!(g.laps.is_empty() && g.shown > 100, "shown {} ticks", g.shown);
    assert!(!g.key().unwrap().modern);
    // the physics switch (the pause menu's third row, Right on it): a modern drive, no ghost
    r.script(
        "key escape\nwait 0.5\nkey down\nwait 0.5\nkey down\nwait 0.5\nkey enter\nwait 0.5\nkey right\nwait 0.5\n\
        key escape\nwait 0.5\nkey down\nwait 0.5\nkey enter\nwait 6\nautopilot on\nwait 20\n",
    )
    .unwrap();
    let s = r.game.race.as_ref().expect("restarted in modern");
    assert_eq!(physics::Physics::kind(&s.model), physics::ModelKind::Modern);
    assert!(s.ghost.key().unwrap().modern);
    assert!(s.ghost.best().is_none() && s.ghost.shown == 0);
    assert_eq!(r.game.ghosts.len(), 1);
}

/// A measurement: a driven lap's size and what the encoding costs. Each tick's draw pose against the sample
/// the track keeps of it, then the lap's ghost as bytes and back.
#[test]
#[ignore = "needs the installed GT2 OVol (GT2_INSTALLED)"]
fn a_driven_laps_ghost_size_and_error() {
    use physics::PhysicsModel;
    for (name, controls) in [
        ("classic", crate::pad::Controls::default()),
        ("modern", modern_controls()),
    ] {
        let mut r = ghost_trial(30, "best", controls, 0);
        let mut mine = replay::Track::new(crate::ghost::RATE, [[0.3, 0.2, 0.1]; 2]);
        let (mut pos, mut rot, mut place) = (0.0f64, 0.0f64, 0.0f64);
        let mut ghost = None;
        for _ in 0..30 * 150 {
            r.line("wait 0.034").unwrap();
            let Some(s) = r.game.race.as_ref() else { continue };
            let f = crate::ghost::frame_of(&s.model.cars()[0]);
            assert!(mine.push(&f));
            let q = mine.frame(mine.len() - 1).unwrap();
            let d = |a: [f64; 3], b: [f64; 3]| (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt();
            pos = pos.max(d(f.position, q.position));
            for k in 0..3 {
                rot = rot.max(d(f.rotation[k], q.rotation[k]));
            }
            for k in 0..4 {
                place = place.max(d(f.wheels[k].place, q.wheels[k].place));
            }
            if let Some(g) = s.ghost.best() {
                ghost = Some(g.clone());
                break;
            }
        }
        let g = ghost.expect("a lap in 150 s");
        let full = g.track.encode();
        let lean = g.track.without_wheel_turn().encode();
        let back = replay::Track::decode(&full).unwrap();
        assert_eq!(back, g.track);
        let minutes = f64::from(g.lap_ms) / 60_000.0;
        println!(
            "{name}: lap {:.3} s, {} samples; {} bytes with the wheels' turn ({:.0} a minute, {:.1} a sample), \
            {} without ({:.0} a minute); worst error over {} driven ticks: position {:.3} mm, \
            rotation matrix row {:.2e}, wheel place {:.3} mm",
            f64::from(g.lap_ms) / 1000.0,
            g.track.len(),
            full.len(),
            full.len() as f64 / minutes,
            full.len() as f64 / g.track.len() as f64,
            lean.len(),
            lean.len() as f64 / minutes,
            mine.len(),
            pos * 1000.0,
            rot,
            place * 1000.0
        );
        assert!(pos < 1e-3 && place < 3e-4, "{pos} {place}");
    }
}
