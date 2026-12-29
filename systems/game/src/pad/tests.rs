//! The pad path against legacy's: `legacy_sweep.txt` is `tools/legacy-ref pad`
//! (gilrs'
//! XInput conversion; see that tool's `pad.rs`), a sweep of raw stick, trigger, button and keyboard values under
//! nine option sets. Every sample must give the same record and race pad word here.

use super::*;
use crate::race::{DriveKey, KeyPresses};
use profile_classic::pad::frame_record;

fn snapshot(w: &[&str]) -> (PadSnapshot, u16) {
    let n = |i: usize| w[i].parse::<i32>().expect("a number");
    let bits = u16::from_str_radix(w[6], 16).expect("hex");
    let on = |i: u16| bits >> i & 1 != 0;
    let p = PadSnapshot {
        lx: n(0) as i16,
        ly: n(1) as i16,
        rx: n(2) as i16,
        ry: n(3) as i16,
        lt: n(4) as u8,
        rt: n(5) as u8,
        a: on(0),
        b: on(1),
        x: on(2),
        y: on(3),
        up: on(4),
        down: on(5),
        left: on(6),
        right: on(7),
        start: on(8),
        back: on(9),
        lb: on(10),
        rb: on(11),
        l3: on(12),
        r3: on(13),
    };
    (p, u16::from_str_radix(w[7], 16).expect("hex"))
}

#[test]
fn sweep_equals_legacys_path() {
    let text = include_str!("legacy_sweep.txt");
    let mut cases: Vec<Controls> = Vec::new();
    let (mut n, mut bad) = (0, Vec::new());
    for line in text.lines() {
        let w: Vec<&str> = line.split(' ').collect();
        if w[0] == "case" {
            let opts = line.splitn(3, ' ').nth(2).unwrap_or("");
            let pairs: Vec<(&str, &str)> = opts.split(';').filter_map(|kv| kv.split_once('=')).collect();
            cases.push(Controls::from_pairs(pairs).expect("the case's options"));
            continue;
        }
        let c = &cases[w[0].parse::<usize>().expect("a case")];
        let (pad, kb) = snapshot(&w[1..9]);
        let want: Vec<u32> = w[10..16]
            .iter()
            .map(|h| u32::from_str_radix(h, 16).expect("hex"))
            .collect();
        let c = &c.players[0].pad;
        let report = HostPad::new(c).report(c, Some(&pad), kb);
        let r = frame_record(&report, &c.setup);
        let k = &r.command;
        let got = vec![
            u32::from(k.flags),
            u32::from(k.buttons),
            u32::from(k.steer),
            u32::from(k.throttle_step),
            u32::from(k.brake_step),
            r.race_held,
        ];
        if got != want {
            bad.push(format!("{line}: ours {got:x?}"));
        }
        n += 1;
    }
    assert_eq!(cases.len(), 9);
    assert!(n > 3000, "{n} samples");
    assert!(
        bad.is_empty(),
        "{} of {n} differ: {:#?}",
        bad.len(),
        &bad[..bad.len().min(20)]
    );
}

#[test]
fn triggers_keep_gilrs_hysteresis() {
    let c = PadSetup::default();
    let mut h = HostPad::new(&c);
    let mut held = |rt: u8| {
        let p = PadSnapshot {
            rt,
            ..Default::default()
        };
        h.report(&c, Some(&p), 0).wire & wire::R2 != 0
    };
    // 191 / 255 = 0.749 (not pressed), 192 = 0.753 (pressed); released at 0.65 (165 = 0.647), held at 166
    assert!(!held(191));
    assert!(held(192));
    assert!(held(170));
    assert!(held(166));
    assert!(!held(165));
    assert!(!held(170));
}

#[test]
fn select_r3_toggles_analog() {
    let c = PadSetup::default();
    let mut h = HostPad::new(&c);
    let combo = PadSnapshot {
        back: true,
        r3: true,
        lx: -32768,
        ..Default::default()
    };
    let r = h.report(&c, Some(&combo), 0);
    assert!(!h.analog);
    assert_eq!(r.kind, ReportKind::Digital);
    assert_eq!(r.wire & (wire::SELECT | wire::R3), 0);
    assert_eq!(r.wire & wire::LEFT, wire::LEFT, "digital mode: the stick is the d-pad");
    h.report(&c, Some(&combo), 0);
    assert!(!h.analog, "held, no second toggle");
    h.report(&c, Some(&PadSnapshot::default()), 0);
    h.report(&c, Some(&combo), 0);
    assert!(h.analog);
}

/// legacy psx-play's keyboard (gt2r-pad `pad.rs` `key_button`): X Cross, Z Circle, S Square, A Triangle, the arrows
/// the d-pad, E L2, R R2, Enter Start. The game's drive keys are the buttons legacy's keys for the same job press
/// (GT2's default rows), so keyboard driving gives legacy's records (the sweep's keyboard samples on the digital pad).
#[test]
fn drive_keys_press_legacys_keyboard_buttons() {
    let legacy_key = [
        (DriveKey::Throttle, wire::CROSS),   // X
        (DriveKey::Brake, wire::SQUARE),     // S
        (DriveKey::Left, wire::LEFT),        // ArrowLeft
        (DriveKey::Right, wire::RIGHT),      // ArrowRight
        (DriveKey::ShiftUp, wire::R2),       // R
        (DriveKey::ShiftDown, wire::L2),     // E
        (DriveKey::Handbrake, wire::CIRCLE), // Z
        (DriveKey::Reverse, wire::TRIANGLE), // A
    ];
    let none = KeyPresses::default();
    for (k, b) in legacy_key {
        assert_eq!(key_wire(k.bit(), &none, false, false), b, "{k:?}");
        assert_eq!(key_wire(k.bit(), &none, true, false), 0, "{k:?} while paused");
    }
    let p = KeyPresses {
        pause: true,
        up: true,
        down: false,
        confirm: true,
    };
    assert_eq!(key_wire(0, &p, true, false), wire::START | wire::UP | wire::CROSS);
    assert_eq!(key_wire(0, &p, false, false), wire::START);
    // after the finish Enter goes on to the results
    assert_eq!(key_wire(0, &p, false, true), wire::START | wire::CROSS);
    // the keyboard alone is a digital pad: Left steers digitally, Cross is the throttle button (GT2's digital row)
    let c = PadSetup::default();
    let r = HostPad::new(&c).report(&c, None, wire::LEFT | wire::CROSS);
    let rec = frame_record(&r, &c.setup);
    assert_eq!((rec.command.flags, rec.command.buttons), (0, 0x05));
}

#[test]
fn options_read_back_from_the_start_file() {
    let mut c = Controls::default();
    for (k, v) in [
        ("pad", "dualshock"),
        ("stick-steer", "deadzone=0.02,sens=1.3,curve=1.7,axis=rx"),
        ("stick-pedals", "deadzone=0.1,axis=ly"),
        ("row-analog", "82 82 A1 C1 0B 08 0D 05 0C 04 00"),
    ] {
        c.set(k, v).expect("an option");
    }
    assert_eq!(Controls::from_text(&c.to_text()), Ok(c));
    assert_eq!(
        Controls::from_text(&Controls::default().to_text()),
        Ok(Controls::default())
    );
    assert!(Controls::default().set("stick-steer", "deadzone=2").is_err());
    assert!(Controls::default().set("pad", "wheel").is_err());
}

/// Each player's transmission: a cfg key and a flag, read back from the start file; a start file without player 1's line
/// is from before the setting (automatic, and the garage cars drive as their words say).
#[test]
fn transmission_reads_back_and_old_start_files_are_automatic() {
    use players::Transmission::{Automatic, Manual};
    assert!(keys().iter().any(|k| k == "transmission") && keys().iter().any(|k| k == "p4-transmission"));
    let mut c = Controls::default();
    assert_eq!(c.players.map(|p| p.transmission), [Automatic; 4]);
    c.set("transmission", "manual").unwrap();
    c.set("p3-transmission", "manual").unwrap();
    assert_eq!(c.players.map(|p| p.transmission), [Manual, Automatic, Manual, Automatic]);
    assert!(c.set("transmission", "sequential").is_err() && c.set("p2-transmission", "auto").is_err());
    assert_eq!(c.players[1].transmission, Automatic);
    let t = c.to_text();
    assert!(t.contains("\ntransmission = manual\n") && t.contains("\np3-transmission = manual\n"), "{t}");
    assert!(!t.contains("p2-transmission"), "{t}");
    assert_eq!(Controls::from_text(&t), Ok(c.clone()));
    // the cfg's pairs too
    assert_eq!(Controls::from_pairs([("transmission", "manual")]).unwrap().players[0].transmission, Manual);
    // a new session writes automatic, and reads it back as the setting
    let now = Controls::from_text(&Controls::default().to_text()).unwrap();
    assert!(Controls::default().to_text().contains("\ntransmission = automatic\n"));
    assert!(now.transmissions && now.players[0].transmission == Automatic);
    // an old start file: automatic, before the setting, and written back as it was
    let old = Controls::default().to_text().replace("transmission = automatic\n", "");
    let o = Controls::from_text(&old).unwrap();
    assert!(!o.transmissions && o.players.iter().all(|p| p.transmission == Automatic));
    assert_eq!(o.to_text(), old);
    // the state dump's text is as before unless someone drives manual
    assert!(!format!("{:?}", Controls::default()).contains("ransmission"));
    assert!(format!("{c:?}").contains("p1_transmission: Manual"));
}

#[test]
fn graded_parts_read_back_and_old_start_files_have_none() {
    let mut c = Controls::default();
    assert!(Controls::from_text(&c.to_text()).unwrap().graded_parts);
    c.set("graded-parts", "off").unwrap();
    assert!(!Controls::from_text(&c.to_text()).unwrap().graded_parts);
    let old: String = Controls::default().to_text().lines().filter(|l| !l.starts_with("graded")).map(|l| format!("{l}\n")).collect();
    assert!(!Controls::from_text(&old).unwrap().graded_parts);
    // and one from before the dealers' exclusives replays without them
    assert!(Controls::default().exclusives && Controls::from_text(&Controls::default().to_text()).unwrap().exclusives);
    let old = Controls::default().to_text().replace("exclusives = on\n", "");
    assert!(!Controls::from_text(&old).unwrap().exclusives);
    // and one from before a maker's stages were climbed buys any of them
    assert!(Controls::from_text(&Controls::default().to_text()).unwrap().maker_stages);
    let old = Controls::default().to_text().replace("maker-stages = on\n", "");
    assert!(!Controls::from_text(&old).unwrap().maker_stages);
    // and one from before the engine's vendors has the two makers there were, and GT2's turbos and NA tunes
    assert!(Controls::from_text(&Controls::default().to_text()).unwrap().engine_vendors);
    let old = Controls::default().to_text().replace("engine-vendors = on\n", "");
    assert!(!Controls::from_text(&old).unwrap().engine_vendors);
    // and one from before the one-off parts replays without them
    assert!(Controls::from_text(&Controls::default().to_text()).unwrap().one_offs);
    let old = Controls::default().to_text().replace("one-offs = on\n", "");
    assert!(!Controls::from_text(&old).unwrap().one_offs);
    // and one from before the kinds of part GT2 never sold has none of them
    assert!(Controls::from_text(&Controls::default().to_text()).unwrap().part_kinds);
    let old = Controls::default().to_text().replace("part-kinds = on\n", "");
    assert!(!Controls::from_text(&old).unwrap().part_kinds);
    // and one from before the makers of everything but the engine has GT2's own parts and the few makers there were
    assert!(Controls::from_text(&Controls::default().to_text()).unwrap().part_makers);
    let old = Controls::default().to_text().replace("part-makers = on\n", "");
    let old = Controls::from_text(&old).unwrap();
    assert!(!old.part_makers && old.part_kinds && old.engine_vendors);
    // and one from before traction controls came on with their part has them off until they are set
    assert!(Controls::from_text(&Controls::default().to_text()).unwrap().traction_on);
    let old = Controls::default().to_text().replace("traction-on = on\n", "");
    let old = Controls::from_text(&old).unwrap();
    assert!(!old.traction_on && old.part_makers);
    let old = Controls::default().to_text().replace("title-events = on\n", "");
    assert!(!Controls::from_text(&old).unwrap().title_events && Controls::default().title_events);
    // and one from before the imported courses' pit lanes without those
    assert!(Controls::from_text(&Controls::default().to_text()).unwrap().pit_lanes);
    let old = Controls::default().to_text().replace("pit-lanes = on\n", "");
    let old = Controls::from_text(&old).unwrap();
    assert!(!old.pit_lanes && old.title_events);
    // one from the first build with pit lanes ends 99 laps after 2 hours, and leaves a car that stands in the pits
    let now = Controls::from_text(&Controls::default().to_text()).unwrap();
    assert!(now.full_distance && now.pit_rescue);
    let old = Controls::default().to_text().replace("full-distance = on\nlong-races = on\npit-rescue = on\n", "");
    let old = Controls::from_text(&old).unwrap();
    assert!(!old.full_distance && !old.pit_rescue && old.pit_lanes && old.ai_lines);
    // one from before the long races has none
    let old = Controls::from_text(&Controls::default().to_text().replace("long-races = on\n", "")).unwrap();
    assert!(now.long_races && !old.long_races && old.full_distance);
    // one from before the Master level's open pit lanes races the imported courses without them
    let old = Controls::default().to_text().replace("pits-open = on\n", "");
    let old = Controls::from_text(&old).unwrap();
    assert!(now.pits_open && !old.pits_open && old.pit_rescue && old.pit_lanes);
    // one from before GT2's own lanes began earlier has them as they are on the disc
    let old = Controls::from_text(&Controls::default().to_text().replace("gt2-lanes = on\n", "")).unwrap();
    assert!(now.gt2_lanes && !old.gt2_lanes && old.pits_open);
    // one from before the earlier braking races without it
    let old = Controls::default().to_text().replace("early-braking = on\n", "");
    let old = Controls::from_text(&old).unwrap();
    assert!(now.early_braking && !old.early_braking && old.pit_rescue);
    // one from before the game's own computer driver races GT2's
    let old = Controls::default().to_text().replace(&format!("computer-driver = {}\n", computer_driver::DRIVER), "");
    let old = Controls::from_text(&old).unwrap();
    assert!(now.computer_driver == computer_driver::DRIVER && old.computer_driver == 0 && old.early_braking);
    // one from before the Ice Race's fifth grid place was moved starts from the old one
    let old = Controls::default().to_text().replace("ice-grid = on\n", "");
    let old = Controls::from_text(&old).unwrap();
    assert!(now.ice_grid && !old.ice_grid && old.computer_driver == computer_driver::DRIVER);
    // one from before the cars stood behind their grid places on imported courses has them where they were
    let old = Controls::default().to_text().replace("grid-back = on\n", "");
    let old = Controls::from_text(&old).unwrap();
    assert!(now.grid_back && !old.grid_back && old.ice_grid);
    // one from before the cars that get away slowly did so under the computer leaves them standing
    let old = Controls::default().to_text().replace("slow-cars = on\n", "");
    let old = Controls::from_text(&old).unwrap();
    assert!(now.slow_cars && !old.slow_cars && old.grid_back);
    // one from before the weakest cars' pull was measured has GT2's driver in a race with one
    let old = Controls::default().to_text().replace("weak-cars = on\n", "");
    let old = Controls::from_text(&old).unwrap();
    assert!(now.weak_cars && !old.weak_cars && old.slow_cars);
    // one from before the rubber band was taken out has it; it stays so when its start file is written again, and nothing else
    // turns it on
    let old = Controls::default().to_text().replace("rubber-band = off\n", "");
    let old = Controls::from_text(&old).unwrap();
    assert!(!now.rubber_band && old.rubber_band && old.ice_grid);
    assert!(Controls::from_text(&old.to_text()).unwrap().rubber_band);
    assert!(Controls::from_pairs([("rubber-band", "on")]).is_err());
    assert!(!Controls::from_pairs([("units", "mph")]).unwrap().rubber_band);
    // one from before the title screen's list leaves the title on any press
    let old = Controls::default().to_text().replace("title-list = on\n", "");
    let old = Controls::from_text(&old).unwrap();
    assert!(now.title_list && !old.title_list && !old.rubber_band);
    // one from before Special Stage City has the lists without it
    let old = Controls::default().to_text().replace("own-courses = on\n", "");
    let old = Controls::from_text(&old).unwrap();
    assert!(now.own_courses && !old.own_courses && old.early_braking);
    // one from the first build with the other titles' events keeps those, and the racing lines it had
    let old = Controls::default().to_text().replace("ai-lines = on\n", "");
    let c = Controls::from_text(&old).unwrap();
    assert!(c.title_events && !c.ai_lines && Controls::default().ai_lines);
}

#[test]
fn mixed_fields_read_back_and_old_start_files_have_none() {
    let mut c = Controls::default();
    assert!(Controls::from_text(&c.to_text()).unwrap().mixed_fields);
    c.set("mixed-fields", "off").unwrap();
    assert!(!Controls::from_text(&c.to_text()).unwrap().mixed_fields);
    let old: String = Controls::default().to_text().lines().filter(|l| !l.starts_with("mixed")).map(|l| format!("{l}\n")).collect();
    assert!(!Controls::from_text(&old).unwrap().mixed_fields);
}

#[test]
fn camera_lag_reads_back_and_old_start_files_keep_setting_1() {
    for v in ["0", "1"] {
        let mut c = Controls::default();
        c.set("camera-lag", v).expect("an option");
        assert_eq!(Controls::from_text(&c.to_text()), Ok(c));
    }
    assert_eq!(Controls::default().camera_lag.setting(), 0);
    assert!(Controls::default().set("camera-lag", "2").is_err());
    // a start file from before camera-lag: those sessions ran with setting 1
    let old: String = Controls::default()
        .to_text()
        .lines()
        .filter(|l| !l.starts_with("camera-lag"))
        .map(|l| format!("{l}\n"))
        .collect();
    let c = Controls::from_text(&old).expect("old start file");
    assert_eq!(c.camera_lag, CameraLag::Setting(1));
}

#[test]
fn modern_writes_no_empty_knob_line_and_reads_old_files() {
    let mut c = Controls::default();
    c.set("physics", "modern").expect("an option");
    let text = c.to_text();
    assert!(!text.lines().any(|l| l.starts_with("modern-set")), "{text}");
    assert_eq!(Controls::from_text(&text), Ok(c.clone()));
    // a start file from before the fix: its empty `modern-set = ` line still reads
    let old = format!("{text}modern-set = \n");
    assert_eq!(Controls::from_text(&old), Ok(c.clone()));
    // a knob list is written and read back
    c.set("modern-set", "blend_floor=0.5").expect("a knob");
    let text = c.to_text();
    assert!(text.contains("modern-set = blend_floor=0.5\n"), "{text}");
    assert_eq!(Controls::from_text(&text), Ok(c));
}

/// RACEFIX: while driving each pad button presses one PS button, none shared: Back is Select (GT2's HUD toggle) and
/// Start is Start, in GT2's race word too. On the keyboard H is Select and Esc (the pause press) is Start; while paused
/// the drive keys (H among them) give GT2 nothing.
#[test]
fn back_is_select_and_start_is_start_while_driving() {
    use race::pause::Buttons;
    let c = PadSetup::default();
    type Row = (&'static str, fn(&mut PadSnapshot), u16);
    let table: [Row; 12] = [
        ("a", |s| s.a = true, wire::CROSS),
        ("b", |s| s.b = true, wire::CIRCLE),
        ("x", |s| s.x = true, wire::SQUARE),
        ("y", |s| s.y = true, wire::TRIANGLE),
        ("up", |s| s.up = true, wire::UP),
        ("down", |s| s.down = true, wire::DOWN),
        ("left", |s| s.left = true, wire::LEFT),
        ("right", |s| s.right = true, wire::RIGHT),
        ("start", |s| s.start = true, wire::START),
        ("back", |s| s.back = true, wire::SELECT),
        ("lb", |s| s.lb = true, wire::L1),
        ("rb", |s| s.rb = true, wire::R1),
    ];
    let rest = HostPad::new(&c).report(&c, Some(&PadSnapshot::default()), 0).wire;
    let mut seen = 0u16;
    for (name, f, bit) in table {
        let mut p = PadSnapshot::default();
        f(&mut p);
        let w = HostPad::new(&c).report(&c, Some(&p), 0).wire;
        assert_eq!(w & !rest, bit, "{name}");
        assert_eq!(seen & bit, 0, "{name}: a PS button another pad button already presses");
        seen |= bit;
    }
    let race = |p: PadSnapshot| {
        let r = HostPad::new(&c).report(&c, Some(&p), 0);
        Buttons(frame_record(&r, &c.setup).race_held)
    };
    let back = race(PadSnapshot {
        back: true,
        ..Default::default()
    });
    assert!(back.any(Buttons::SELECT) && !back.any(Buttons::START), "{back:?}");
    let start = race(PadSnapshot {
        start: true,
        ..Default::default()
    });
    assert!(start.any(Buttons::START) && !start.any(Buttons::SELECT), "{start:?}");
    // the keyboard
    let none = KeyPresses::default();
    assert_eq!(key_wire(DriveKey::Hud.bit(), &none, false, false), wire::SELECT);
    // HOODCAM: V is R1, GT2's view change (logical slot 8 on every default row), the pad's RB the same
    assert_eq!(key_wire(DriveKey::View.bit(), &none, false, false), wire::R1);
    assert_eq!(
        key_wire(DriveKey::View.bit(), &none, true, false),
        0,
        "paused: V gives GT2 nothing"
    );
    let setup = profile_classic::pad::ControllerSetup::default();
    let c = PadSetup::default();
    let mut host = HostPad::new(&c);
    let kb = host.report(&c, None, key_wire(DriveKey::View.bit(), &none, false, false));
    assert!(profile_classic::pad::view_change_held(&kb, &setup), "V");
    let rb = host.report(
        &c,
        Some(&PadSnapshot {
            rb: true,
            ..Default::default()
        }),
        0,
    );
    assert!(profile_classic::pad::view_change_held(&rb, &setup), "RB");
    assert_eq!(
        key_wire(DriveKey::Hud.bit(), &none, true, false),
        0,
        "paused: H gives GT2 nothing"
    );
    let esc = KeyPresses {
        pause: true,
        ..Default::default()
    };
    assert_eq!(key_wire(0, &esc, false, false), wire::START);
}

/// The physics switches go through the levels, a start file keeps each, and one from before them switches as it did.
#[test]
fn the_physics_switches_go_through_the_levels() {
    use physics::{Level, PhysicsChoice};
    let own = PhysicsChoice::modern();
    let mut c = Controls::default();
    for l in [Level::Amateur, Level::Professional, Level::Master, Level::Classic] {
        c.turn_physics(&own, 1, true);
        assert_eq!(profiles::level_of(&c.physics), Some(l));
        assert_eq!(Controls::from_text(&c.to_text()), Ok(c.clone()));
        // the word game.cfg keeps
        let mut k = Controls::default();
        k.set("physics", profiles::key(&c.physics)).expect("a level");
        assert_eq!(k.physics, c.physics);
    }
    // the page's list stops at its ends
    c.turn_physics(&own, -1, false);
    assert_eq!(profiles::level_of(&c.physics), Some(Level::Classic));
    // knobs of one's own stand in Professional's place
    let mut mine = PhysicsChoice::modern();
    mine.modern.set = "blend_floor=0.5".into();
    c.turn_physics(&mine, 2, true);
    let (name, key) = (profiles::name(&c.physics), profiles::key(&c.physics));
    assert_eq!((c.physics.clone(), name, key), (mine.clone(), "Modern", "modern"));
    c.turn_physics(&mine, 1, true);
    assert_eq!(profiles::level_of(&c.physics), Some(Level::Master));
    let old = Controls::default().to_text().replace("physics-levels = on\n", "");
    let mut old = Controls::from_text(&old).unwrap();
    assert!(!old.physics_levels);
    old.turn_physics(&own, 1, true);
    assert_eq!(old.physics, own);
    old.turn_physics(&own, 1, true);
    assert_eq!(old.physics, PhysicsChoice::classic());
}

/// The leagues' physics is a start file's line of its own; a recording from before it runs on the player's, and its Options
/// page has no row more than it had.
#[test]
fn a_recording_from_before_the_leagues_physics_has_none() {
    let rows = |c: &Controls| {
        let m = crate::options::model(c, &Default::default(), &Default::default());
        m.tabs[0].sheets[0].rows.iter().map(|r| (r.key, r.value.clone())).collect::<Vec<_>>()
    };
    let mut c = Controls::default();
    assert_eq!(c.league_physics, LeaguePhysics::ByLeague);
    assert_eq!(rows(&c)[1], ("league-physics", "By league".into()));
    let text = c.to_text();
    for (word, is, value) in [("own", LeaguePhysics::Own, "My setting"), ("league", LeaguePhysics::ByLeague, "By league")] {
        c.set("league-physics", word).unwrap();
        assert_eq!((c.league_physics, rows(&c)[1].1.as_str()), (is, value));
        assert_eq!(Controls::from_text(&c.to_text()).unwrap().league_physics, is);
    }
    assert!(c.set("league-physics", "open").is_err());
    let old = Controls::from_text(&text.replace("league-physics = league\n", "")).unwrap();
    assert_eq!(old.league_physics, LeaguePhysics::Before);
    assert_eq!(rows(&old).len() + 1, rows(&c).len());
    assert!(rows(&old).iter().all(|r| r.0 != "league-physics"));
    assert!(!old.to_text().contains("league-physics"));
    // a game.cfg without the line has the leagues' own levels
    assert_eq!(Controls::from_pairs([("physics", "master")]).unwrap().league_physics, LeaguePhysics::ByLeague);
}

#[test]
fn the_difficulty_reads_back_and_older_recordings_have_none() {
    use crate::difficulty::Difficulty;
    let last = |c: &Controls| {
        let m = crate::options::model(c, &Default::default(), &Default::default());
        m.tabs[0].sheets[0].rows.last().map(|r| (r.key, r.value.clone())).unwrap()
    };
    let mut c = Controls::default();
    assert_eq!((c.difficulty, last(&c)), (Some(Difficulty::Normal), ("difficulty", "Normal".into())));
    let text = c.to_text();
    for d in Difficulty::ALL {
        c.set("difficulty", d.word()).unwrap();
        assert_eq!((c.difficulty, last(&c).1.as_str()), (Some(d), d.name()));
        assert_eq!(Controls::from_text(&c.to_text()).unwrap().difficulty, Some(d));
    }
    assert!(c.set("difficulty", "insane").is_err());
    let old = Controls::from_text(&text.replace("difficulty = normal\n", "")).unwrap();
    assert_eq!(old.difficulty, None);
    assert!(last(&old).0 != "difficulty" && !old.to_text().contains("difficulty"));
    // (a recording of another build's generation in between has no row either)
    assert_ne!(last(&Controls { generation: crate::difficulty::ROW - 1, ..Controls::default() }).0, "difficulty");
    assert_eq!(Controls::from_pairs([("physics", "master")]).unwrap().difficulty, Some(Difficulty::Normal));
}

#[test]
fn a_level_picked_in_an_older_recording_gets_its_days_knobs() {
    let now = Controls::default().to_text();
    let c = Controls::from_text(&now).unwrap();
    let newest = modern_core::settings::generations::DEFAULTS_GENERATION;
    assert_eq!((c.level_set, c.physics.modern.generation), (profiles::LEVEL_SET, newest));
    // a classic session from before the level set and before the modern lines were always written: set 1, generation 10
    let old: String =
        now.lines().filter(|l| !l.starts_with("level-set") && !l.starts_with("modern-")).map(|l| format!("{l}\n")).collect();
    let mut c = Controls::from_text(&old).unwrap();
    assert_eq!((c.level_set, c.physics.modern.generation), (1, 10));
    c.set("physics", "master").unwrap();
    assert_eq!(c.physics, profiles::choice_in(physics::Level::Master, 1));
    // the one recording of set 2 started on Master with the slower wear
    let two = format!("{old}physics = modern\nmodern-defaults = 10\nmodern-rate = 360\nmodern-set = tire_heat=on,wear_scale=0.2\n");
    let mut c = Controls::from_text(&two).unwrap();
    assert_eq!(c.level_set, 2);
    assert_eq!(profiles::level_of_in(&c.physics, c.level_set), Some(physics::Level::Master));
    c.turn_physics(&c.physics.clone(), 1, true);
    assert_eq!(c.physics, physics::PhysicsChoice::classic());
    c.turn_physics(&profiles::choice_in(physics::Level::Master, 2), 1, true);
    assert_eq!(c.physics, profiles::choice_in(physics::Level::Amateur, 2));
}

/// Each player's vibration: Medium and unsaid until it is changed, so older start files and dumps read as they did.
#[test]
fn vibration_reads_back_and_is_silent_at_medium() {
    use crate::options::{View, model};
    use Vibration::{High, Medium, Off};
    assert!(keys().iter().any(|k| k == "vibration") && keys().iter().any(|k| k == "p4-vibration"));
    let mut c = Controls::default();
    assert!(!c.to_text().contains("vibration") && !format!("{c:?}").contains("vibration"));
    c.set("vibration", "off").unwrap();
    c.set("p3-vibration", "high").unwrap();
    assert!(c.set("vibration", "strong").is_err() && c.set("p2-vibration", "1").is_err());
    assert_eq!(c.players.map(|p| p.vibration), [Off, Medium, High, Medium]);
    let t = c.to_text();
    assert!(t.contains("\nvibration = off\n") && t.contains("\np3-vibration = high\n") && !t.contains("p2-vibration"), "{t}");
    assert_eq!(Controls::from_text(&t), Ok(c.clone()));
    assert_eq!(Controls::from_pairs([("vibration", "low")]).unwrap().players[0].vibration, Vibration::Low);
    assert!(format!("{c:?}").contains("p1_vibration: Off"));
    // the row: with a controller only, not in an older recording; the note of one without motors
    let note = |c: &Controls, v: &View| {
        let m = model(c, &Default::default(), v);
        m.tabs[1].sheets[0].rows.iter().find(|r| r.key == "vibration").map(|r| r.note.clone())
    };
    let mut v = View { there: [true, false, false, false], ..Default::default() };
    let usual = note(&c, &v).unwrap();
    v.shakes[0] = Some(false);
    assert_ne!(note(&c, &v).unwrap(), usual);
    assert_eq!(note(&Controls { generation: VIBRATION - 1, ..c.clone() }, &v), None);
    c.set("p1-device", "keyboard").unwrap();
    assert_eq!(note(&c, &v), None);
}

/// A controller's Select does not switch the HUD any more; a recording from before has it, and R3 with it is ANALOG still.
#[test]
fn select_is_the_musics_while_driving() {
    let c = PadSetup::default();
    let wire = |generation, back, r3| {
        let s = crate::race::drive_state(generation, c.kind, PadSnapshot { back, r3, ..Default::default() });
        let mut h = HostPad::new(&c);
        let was = h.analog;
        (h.report(&c, Some(&s), 0).wire & wire::SELECT != 0, h.analog != was)
    };
    assert_eq!((wire(11, true, false), wire(11, true, true)), ((true, false), (false, true)));
    assert_eq!((wire(14, true, false), wire(14, true, true)), ((false, false), (false, true)));
    const { assert!(crate::pad::GENERATION >= crate::music::PLAYER) };
    assert_eq!(Controls::from_text(&Controls::default().to_text()).unwrap().generation, crate::pad::GENERATION);
}

#[test]
fn the_graphics_rows_are_last_and_older_recordings_have_none() {
    use crate::options::{DrawnOn, Host, model};
    let host = Host { drawn_on: DrawnOn { api: "Vulkan", about: "A card." }, ..Host::default() };
    let display = |c: &Controls, h: &Host| -> Vec<(String, String, String)> {
        let m = model(c, h, &Default::default());
        let tab = m.tabs.iter().find(|t| t.name == "Display").unwrap();
        tab.sheets[0].rows.iter().map(|r| (r.name.clone(), r.value.clone(), r.note.clone())).collect()
    };
    let c = Controls::default();
    let now = display(&c, &host);
    let [.., shown, again] = &now[..] else { panic!("{now:?}") };
    assert_eq!((&*shown.0, &*shown.1, &*shown.2), ("Graphics", "Vulkan", "A card."));
    assert_eq!(&*again.0, "Try all graphics again");
    // a replay has no window to name
    assert_eq!(display(&c, &Host::default())[now.len() - 2].1, "-");
    let old = Controls { generation: 5, ..Controls::default() };
    assert_eq!(display(&old, &host)[..], now[..now.len() - 3]);
    // the Quality row, from generation 11 on, stands before them
    assert_eq!((&*now[now.len() - 3].0, &*now[now.len() - 3].1), ("Quality", "Auto"));
    let ten = display(&Controls { generation: 10, ..Controls::default() }, &host);
    assert_eq!([&now[..now.len() - 3], &now[now.len() - 2..]].concat(), ten);
}

#[test]
fn the_graphics_api_is_one_of_the_list() {
    use engine_render::Backend;
    let mut h = crate::options::Host::default();
    assert_eq!(h.graphics, Backend::Auto);
    for (v, b) in [("dx12", Backend::Dx12), ("vulkan", Backend::Vulkan), ("gl", Backend::Gl), ("auto", Backend::Auto)] {
        h.set("graphics", v).unwrap();
        assert_eq!(h.graphics, b);
    }
    assert!(h.set("graphics", "glide").unwrap_err().contains("vulkan"));
}

#[test]
fn the_page_before_a_race_reads_back_and_old_start_files_have_none() {
    let mut c = Controls::default();
    assert!(Controls::from_text(&c.to_text()).unwrap().pre_race);
    let old: String = c.to_text().lines().filter(|l| !l.starts_with("pre-race")).map(|l| format!("{l}\n")).collect();
    let back = Controls::from_text(&old).unwrap();
    assert!(!back.pre_race);
    assert_eq!(format!("{back:?}"), format!("{c:?}"), "not in the dump");
    c.set("pre-race", "off").unwrap();
    assert!(!Controls::from_text(&c.to_text()).unwrap().pre_race);
}

#[test]
fn the_quality_row_says_the_level_in_use_on_auto_only() {
    use crate::options::{Host, model, with_quality};
    use engine_render::Quality;
    let mut h = Host::default();
    assert_eq!(h.quality, None, "a game.cfg without the line");
    for (v, q) in [("high", Some(Quality::High)), ("medium", Some(Quality::Medium)), ("low", Some(Quality::Low)), ("auto", None)] {
        h.set("quality", v).unwrap();
        assert_eq!(h.quality, q);
    }
    assert!(h.set("quality", "best").unwrap_err().contains("medium"));
    let c = Controls::default();
    let said = |set, now| {
        let m = with_quality(&model(&c, &Host { quality: set, ..Host::default() }, &Default::default()), set, now);
        let mut rows = m.tabs.iter().flat_map(|t| &t.sheets).flat_map(|s| &s.rows);
        rows.find(|r| r.key == "quality").unwrap().value.clone()
    };
    assert_eq!(said(None, Some(Quality::Medium)), "Auto (Medium)");
    assert_eq!(said(None, None), "Auto");
    assert_eq!(said(Some(Quality::High), Some(Quality::High)), "High");
}
