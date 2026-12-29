//! A manual gearbox on every physics level: a shift button held for half a second changes one gear, and a recording from before
//! still has the old rule. The roots: the shared install (`~/.cache/gt-legacy/ovol/gt1..gt4`).
//!
//! `cargo test --release -p game --test shift_press -- --ignored --nocapture`.

use std::path::PathBuf;

use game::pad::Controls;
use game::race::DriveRequest;
use physics::{DriverInput, Level, PhysicsModel};

/// The gears after each press: three up and two down, each held for half a second with half a second between them.
fn gears(level: Level, set: u8) -> Vec<u8> {
    let shared = PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache/gt-legacy/ovol");
    let roots: Vec<PathBuf> = ["gt1", "gt2", "gt3", "gt4"].iter().map(|t| shared.join(t)).collect();
    let q = DriveRequest::parse(&"laguna car gt2-h2cnr single 2 difficult 3".split(' ').collect::<Vec<_>>()).unwrap();
    let mut c = Controls { physics: profiles::choice_in(level, set), level_set: set, ..Controls::default() };
    c.set("transmission", "manual").unwrap();
    let mut s = game::race::build(&roots, &q, &c).unwrap();
    let go = DriverInput { throttle: 1.0, ..Default::default() };
    let mut drive = |d: DriverInput, time: f64| {
        let to = s.model.race().clock + time;
        while s.model.race().clock < to {
            s.model.tick(&[d]);
        }
        s.model.world().cars.powertrain.rows[0].gear
    };
    // (the count and the first meters)
    drive(go, 3.0);
    let mut l = Vec::new();
    for up in [true, true, true, false, false] {
        l.push(drive(DriverInput { shift_up: up, shift_down: !up, ..go }, 0.5));
        assert_eq!(drive(go, 0.5), l[l.len() - 1], "{level:?}: the gear changed with no button pressed");
    }
    l
}

#[test]
#[ignore = "needs the installs"]
fn a_held_shift_button_changes_one_gear_on_every_level() {
    for level in Level::ALL {
        let (now, was) = (gears(level, profiles::LEVEL_SET), gears(level, 7));
        eprintln!("{level:?}: now {now:?}, before {was:?}");
        assert_eq!(now, [2, 3, 4, 3, 2], "{level:?}");
        assert_eq!(was == now, level == Level::Classic, "{level:?}: {was:?}");
    }
}
