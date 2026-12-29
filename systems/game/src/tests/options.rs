//! Tests of the Options page: physics, buttons, vibration, players, transmission and menu skips.

use super::support::{game, installed_gt2, layout, quiet, run};
use crate::script::{Options, Run};
use crate::{Game, GameState, Session};

/// To the Options page: the left column, its Options item, into the page.
const TO_OPTIONS: &str =
    "connect 0\nwait 0.3\npad left\nwait 0.2\npad down\nwait 0.2\npad down\nwait 0.2\npad down\nwait 0.2\npad right\n\
    wait 0.2\n";

#[test]
fn options_sets_the_physics_and_a_button() {
    use crate::pad::bind::Input;
    let mut r = run("wait 0.1\n", 60);
    r.script(TO_OPTIONS).unwrap();
    assert!(r.game.menu.options.is_open(), "{}", r.dump());
    assert!(r.dump().contains("\noptions open true"));
    // the first row is the physics: A is the other, A again back
    r.script("pad a\nwait 0.2\n").unwrap();
    assert_eq!(r.game.session.controls.physics.model, physics::ModelKind::Modern);
    // Left of the last value, then held at the first: one change, one refusal (the sounds)
    let n = r.game.cues.0;
    r.script("pad left\nwait 0.2\npad left\nwait 0.2\n").unwrap();
    assert_eq!(r.game.session.controls.physics.model, physics::ModelKind::Classic);
    assert_eq!(r.game.cues, (n + 2, Some(menu::cue::Cue::Refuse)));
    // Controllers, player 1: the throttle's row (past the transmission's), RT; the shift it had gets A
    r.script(&("pad rb\nwait 0.2\n".to_string() + &"pad down\nwait 0.2\n".repeat(5) + "pad a\nwait 0.3\n")).unwrap();
    assert_eq!(r.game.menu.options.listening(), Some("bind-throttle"));
    r.script("padstate rt=255 0.2\nwait 0.2\n").unwrap();
    assert_eq!(r.game.menu.options.listening(), None);
    let c = &r.game.session.controls.players[0].pad;
    assert_eq!(
        (c.bound(crate::DriveKey::Throttle), c.bound(crate::DriveKey::ShiftUp)),
        (Some(Input::Rt), Some(Input::A))
    );
    // the press that set a button does nothing else: B for the handbrake does not leave the page
    r.script(
        "pad down\nwait 0.2\npad down\nwait 0.2\npad down\nwait 0.2\npad down\nwait 0.2\npad a\nwait 0.3\n\
        pad b\nwait 0.3\n",
    )
    .unwrap();
    assert!(r.game.menu.options.is_open());
    assert_eq!(r.game.session.controls.players[0].pad.bound(crate::DriveKey::Handbrake), Some(Input::B));
    // Start leaves a control as it is
    r.script("pad a\nwait 0.3\npad start\nwait 0.3\n").unwrap();
    assert_eq!((r.game.menu.options.listening(), r.game.menu.options.is_open()), (None, true));
    // the window's own: the snapshot has them, the dump does not
    r.script(&"pad rb\nwait 0.2\n".repeat(2)).unwrap();
    r.script("pad a\nwait 0.2\n").unwrap();
    assert!(!r.game.snapshot().host.sound);
    // the Display tab's last row: the frame rate limit, 60 until it is stepped
    assert_eq!(r.game.snapshot().host.frame_rate, 60);
    let to_limit = "pad lb\nwait 0.2\n".to_string() + &"pad down\nwait 0.2\n".repeat(6) + "pad right\nwait 0.2\n";
    r.script(&to_limit).unwrap();
    assert_eq!(r.game.snapshot().host.frame_rate, 90);
    r.script("pad b\nwait 0.2\n").unwrap();
    assert!(!r.game.menu.options.is_open());
    assert!(!r.dump().contains("\noptions "));
}

/// The Vibration row: each step is felt for a moment on that player's controller, and only there.
#[test]
fn a_changed_vibration_is_felt() {
    use crate::rumble::Vibration;
    use engine_controller::rumble::Motors;
    let mut r = run("wait 0.1\n", 60);
    r.script(TO_OPTIONS).unwrap();
    r.script("slot 2\nconnect 1\nwait 0.3\nslot 1\npad rb\nwait 0.2\n").unwrap();
    let model = crate::options::model(&r.game.session.controls, &r.game.host, &Default::default());
    let rows = model.tabs[1].sheets[0].rows.clone();
    let at = rows.iter().position(|x| x.key == "vibration").unwrap();
    r.script(&"pad down\nwait 0.1\n".repeat(at + 1)).unwrap();
    assert_eq!(r.game.motors(), [Motors::OFF; 4]);
    r.script("pad right 0.1\n").unwrap();
    assert_eq!(r.game.session.controls.players[0].vibration, Vibration::High);
    let [one, rest @ ..] = r.game.motors();
    assert!(one.strong > 100 && rest == [Motors::OFF; 3], "{one:?} {rest:?}");
    r.script("wait 0.5\n").unwrap();
    assert_eq!(r.game.motors(), [Motors::OFF; 4]);
    // at its end: nothing changed, nothing felt
    r.script("pad right 0.1\n").unwrap();
    assert_eq!(r.game.motors(), [Motors::OFF; 4]);
    // off: nothing to feel
    r.script("pad a 0.1\n").unwrap();
    assert_eq!((r.game.session.controls.players[0].vibration, r.game.motors()), (Vibration::Off, [Motors::OFF; 4]));
}

/// In a race the player's controller has the car's levels; in the pause, with the setting off, on the keyboard and
/// after the race it rests. Player 2's car is player 2's.
#[test]
#[ignore = "needs the installed GT2 OVol (GT2_INSTALLED)"]
fn the_motors_run_while_the_car_is_driven_and_rest_otherwise() {
    use engine_controller::rumble::Motors;
    const OFF: [Motors; 4] = [Motors::OFF; 4];
    for physics in ["classic", "amateur", "professional", "master"] {
        let mut controls = crate::pad::Controls::default();
        controls.set("physics", physics).unwrap();
        controls.set("p1-device", "pad1").unwrap();
        controls.set("p2-device", "pad2").unwrap();
        let session = Session {
            roots: vec![installed_gt2()],
            titles: Vec::new(),
            skip_title: true,
            controls,
            ..Default::default()
        };
        let o = Options { display_hz: 30, size: (1920, 1080), out: std::env::temp_dir() };
        let mut r = Run::new(Game::new(session, layout()), None, &o, quiet);
        // (an empty slot is looked at only now and then)
        r.script("connect 0\nconnect 1\nwait 3\n").unwrap();
        assert!(r.game.pad_connected(0) && r.game.pad_connected(1));
        assert_eq!(r.game.motors(), OFF);
        r.script("drive tahiti_t car gt2-q2sgr split 1 0 easy 0 1 with - car gt2-q2sgr\n").unwrap();
        let mut waited = 0;
        while r.game.state != GameState::Race(crate::state::RaceStep::Racing) {
            assert_eq!(r.game.motors(), OFF, "before the start");
            waited += 1;
            assert!(waited < 60, "{physics}: no start, {:?}", r.game.state);
            r.script("wait 0.5\n").unwrap();
        }
        // player 1 alone drives off, into whatever comes: player 2 stands still
        r.script("padset rt=255,a\n").unwrap();
        let mut felt = [0u8; 4];
        let mut light = false;
        for _ in 0..240 {
            r.script("wait 0.0334\n").unwrap();
            let m = r.game.motors();
            felt = std::array::from_fn(|i| felt[i].max(m[i].strong));
            light |= m[0].weak > 0;
        }
        println!("{physics}: the most felt {felt:?}, the light motor {light}");
        assert!(felt[0] > 40, "{physics} {felt:?}");
        assert_eq!(felt[2..], [0, 0]);
        assert!(felt[1] < felt[0], "{physics} {felt:?}");
        let race = r.game.race.as_mut().unwrap();
        assert!(race.rumble(0).is_some() && race.rumble(1).is_some() && race.rumble(2).is_none());
        // (as if at that moment)
        race.model.world_mut().cars.rumble.rows[0].big = 200;
        race.camera.outputs(&race.model).unwrap();
        assert!(r.game.motors()[0].strong > 100);
        r.game.session.controls.players[0].vibration = crate::rumble::Vibration::Off;
        assert_eq!(r.game.motors()[0], Motors::OFF);
        r.game.session.controls.players[0].vibration = Default::default();
        r.game.session.controls.players[0].devices = crate::pad::players::DeviceSet::KEYBOARD;
        assert_eq!(r.game.motors()[0], Motors::OFF);
        r.game.session.controls.players[0].devices = crate::pad::players::DeviceSet::pad(0);
        let race = r.game.race.as_mut().unwrap();
        race.model.world_mut().race.replay = race::resources::ReplayMode::Replay;
        race.camera.outputs(&race.model).unwrap();
        assert_eq!(r.game.motors(), OFF);
        let race = r.game.race.as_mut().unwrap();
        race.model.world_mut().race.replay = race::resources::ReplayMode::Live;
        race.camera.outputs(&race.model).unwrap();
        r.script("pad start\nwait 0.3\n").unwrap();
        assert_eq!(r.game.state, GameState::Race(crate::state::RaceStep::Paused));
        let race = r.game.race.as_mut().unwrap();
        race.model.world_mut().cars.rumble.rows[0].big = 200;
        race.camera.outputs(&race.model).unwrap();
        assert_eq!(r.game.motors(), OFF, "paused");
        // (the race mutes it too)
        assert_eq!(r.game.race.as_ref().unwrap().rumble(0), None, "paused");
    }
}

/// The Controllers tab's players: a device each, the keyboard one player's, a controller's buttons under their own
/// names.
#[test]
fn options_gives_each_player_a_device() {
    use crate::pad::players::DeviceSet;
    const ANY: DeviceSet = DeviceSet::ANY;
    const KEYBOARD: DeviceSet = DeviceSet::KEYBOARD;
    const NONE: DeviceSet = DeviceSet::NONE;
    let pad = DeviceSet::pad;
    let mut r = run("wait 0.1\n", 60);
    r.script(TO_OPTIONS).unwrap();
    let go = |r: &mut Run, keys: &str| {
        for k in keys.split(' ') {
            r.script(&format!("pad {k}\nwait 0.2\n")).unwrap();
        }
    };
    let devices = |r: &Run| -> [DeviceSet; 4] { r.game.session.controls.players.map(|p| p.devices) };
    go(&mut r, "rb down");
    assert_eq!(devices(&r), [ANY, NONE, NONE, NONE]);
    go(&mut r, "right");
    assert_eq!(devices(&r), [KEYBOARD, NONE, NONE, NONE]);
    assert!(r.game.snapshot().keyboard);
    // player 2 takes it: player 1 has the controller that is there
    go(&mut r, "up right down left");
    assert_eq!(devices(&r), [pad(0), KEYBOARD, NONE, NONE]);
    // and back; no controller is left over but the one player 1 lets go
    go(&mut r, "up left down right");
    assert_eq!(devices(&r), [KEYBOARD, pad(0), NONE, NONE]);
    // (the prompts are player 1's keys now, player 2's buttons keep their names)
    go(&mut r, "up right down");
    let m = crate::options::model(&r.game.session.controls, &r.game.snapshot().host, &Default::default());
    let throttle = m.tabs[1].sheets[1].rows.iter().find(|x| x.key == "bind-throttle").unwrap();
    assert_eq!(throttle.value, "Cross");
    // a second controller, chosen by a button pressed on it
    r.script("slot 2\nconnect 1\nwait 0.3\nslot 1\n").unwrap();
    go(&mut r, "down a");
    assert_eq!(r.game.menu.options.listening(), Some("which"));
    r.script("slot 2\npad x\nwait 0.3\nslot 1\n").unwrap();
    assert_eq!((devices(&r), r.game.menu.options.listening()), ([KEYBOARD, pad(1), NONE, NONE], Option::None));
}

/// The Transmission row on a player's sheet sets that player's transmission (and says so for game.cfg); a recording
/// from before the setting has no such row, so its steps land where they did.
#[test]
fn options_sets_a_players_transmission() {
    use crate::pad::players::Transmission::{Automatic, Manual};
    let mut r = run("wait 0.1\n", 60);
    r.script(TO_OPTIONS).unwrap();
    let rows = |c: &crate::pad::Controls, p: usize| {
        let m = crate::options::model(c, &Default::default(), &Default::default());
        m.tabs[1].sheets[p].rows.iter().map(|x| x.key).collect::<Vec<_>>()
    };
    assert_eq!(rows(&r.game.session.controls, 0)[..3], ["device", "held", "transmission"]);
    // the Controllers tab, down past the device and what is held: Right is manual, Left automatic again
    r.script("pad rb\nwait 0.2\npad down\nwait 0.2\npad down\nwait 0.2\npad down\nwait 0.2\npad right\nwait 0.2\n")
        .unwrap();
    assert_eq!(r.game.session.controls.players.map(|p| p.transmission), [Manual, Automatic, Automatic, Automatic]);
    r.script("pad left\nwait 0.2\n").unwrap();
    assert_eq!(r.game.session.controls.players[0].transmission, Automatic);
    // player 2's sheet has it once player 2 plays
    let mut c = crate::pad::Controls::default();
    assert!(!rows(&c, 1).contains(&"transmission"));
    c.players[1].devices = crate::pad::players::DeviceSet::KEYBOARD;
    assert!(rows(&c, 1).contains(&"transmission"));
    c.transmissions = false;
    assert!(!rows(&c, 0).contains(&"transmission") && !rows(&c, 1).contains(&"transmission"));
}

/// The player's transmission setting gives an Arcade car (`car ID`) its gearbox; a recording from before the setting
/// drives automatic.
#[test]
#[ignore = "needs the installed GT2 OVol (GT2_INSTALLED)"]
fn an_arcade_car_has_the_players_transmission() {
    let manual = |controls: crate::pad::Controls| {
        let session = Session {
            roots: vec![installed_gt2()],
            titles: Vec::new(),
            skip_title: true,
            controls,
            ..Default::default()
        };
        let o = Options { display_hz: 30, size: (1920, 1080), out: std::env::temp_dir() };
        let mut r = Run::new(Game::new(session, layout()), None, &o, quiet);
        r.script("drive tahiti_t car gt2-q2sgr\nwait 4.5\ndrive-key throttle down\nwait 6\n").unwrap();
        let race = r.game.race.as_ref().expect("a race");
        (race.model.world().cars.powertrain.rows[0].manual, race.model.hud().gear)
    };
    let mut c = crate::pad::Controls::default();
    let (auto, auto_gear) = manual(c.clone());
    c.set("transmission", "manual").unwrap();
    let (man, man_gear) = manual(c.clone());
    // manual stays in first under full throttle; automatic has gone up
    assert!(!auto && man, "{auto} {man}");
    assert!(auto_gear > 1 && man_gear == 1, "automatic in gear {auto_gear}, manual in gear {man_gear}");
    c.transmissions = false;
    assert!(!manual(c).0, "a recording from before the setting drives automatic");
}

/// A recording from when each player had a tab has those tabs, so its steps land where they did.
#[test]
fn old_recordings_keep_a_tab_for_each_player() {
    let mut c = crate::pad::Controls::default();
    let names = |c: &crate::pad::Controls| {
        let m = crate::options::model(c, &Default::default(), &Default::default());
        m.tabs.iter().map(|t| (t.name, t.sheets.len(), t.sheets[0].rows.len())).collect::<Vec<_>>()
    };
    c.generation = 11;
    let before = names(&c);
    c.generation = crate::pad::GENERATION;
    let now = names(&c);
    assert_eq!(now[1].2, before[1].2 + 1, "the Vibration row");
    assert_eq!(now[0].2, before[0].2 + 1, "the Difficulty row");
    assert_eq!(
        now.iter().map(|t| (t.0, t.1)).collect::<Vec<_>>(),
        [("Game", 1), ("Controllers", 4), ("Display", 1), ("Sound", 1), ("Debug", 1)]
    );
    assert_eq!(now[3].2, 7);
    c.generation = 11;
    assert_eq!(names(&c)[3].2, 5, "without the race music's and the song display's");
    c.generation = 7;
    let mut then = before[..4].to_vec();
    then[2].2 -= 1;
    assert_eq!(names(&c), then, "without the test rows and the quality's");
    c.generation = 5;
    assert_eq!(names(&c)[3].2, 3, "without the music's rows");
    c.generation = 2;
    let old = names(&c);
    assert_eq!(
        old.iter().map(|t| t.0).collect::<Vec<_>>(),
        ["Game", "Player 1", "Player 2", "Player 3", "Player 4", "Display", "Sound"]
    );
    assert_eq!((old[1].2, old[6].2), (before[1].2, 4));
    let mut r = run("wait 0.1\n", 60);
    r.game.session.controls.generation = 2;
    r.script(TO_OPTIONS).unwrap();
    r.script("pad rb\nwait 0.2\npad rb\nwait 0.2\npad left\nwait 0.2\n").unwrap();
    assert_eq!(r.game.session.controls.players[1].devices, crate::pad::players::DeviceSet::KEYBOARD);
}

/// Select with R1 or L1 skips in the menus, where neither button does anything else then; a recording from before has
/// the buttons as they were.
#[test]
fn select_with_r1_or_l1_skips_in_the_menus() {
    let mut r = run("wait 0.1\n", 60);
    r.script(TO_OPTIONS).unwrap();
    let tab = |r: &Run| r.game.menu.options.tab;
    let first = tab(&r);
    r.script("pad next\nwait 0.2\npad next\nwait 0.2\npad previous\nwait 0.2\n").unwrap();
    assert_eq!((tab(&r), r.game.music.asks.skips, r.game.menu.options.is_open()), (first, [2, 1], true));
    r.script("pad rb\nwait 0.2\n").unwrap();
    assert_ne!(tab(&r), first, "R1 alone is the page's");
    let mut r = run("wait 0.1\n", 60);
    r.game.session.controls.generation = 11;
    r.script(TO_OPTIONS).unwrap();
    r.script("pad next\nwait 0.2\n").unwrap();
    assert_eq!(r.game.music.asks.skips, [0, 0]);
    assert!(!r.game.menu.options.is_open() || tab(&r) != first, "Select goes back, or R1 turns the tab");
}

/// The combination while a control waits for a button gives it nothing.
#[test]
fn a_skip_is_not_the_button_a_control_waits_for() {
    use engine_controller::PadSnapshot;
    let mut g = game(true);
    let state = |back, rb| PadSnapshot { back, rb, ..PadSnapshot::default() };
    assert_eq!(g.pad_read(2, &state(false, false)).0, state(false, false));
    let (race, menus) = g.pad_read(2, &state(true, true));
    assert_eq!((race, menus, g.music.asks.skips), (state(true, false), state(false, false), [1, 0]));
    g.session.controls.generation = 11;
    assert_eq!(g.pad_read(2, &state(true, true)), (state(true, true), state(true, true)));
}
