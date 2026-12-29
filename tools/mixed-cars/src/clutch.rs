//! The engine in a gear change on modern physics.

use physics::RaceParts;
use std::fmt::Write as _;
use std::path::Path;

use game::race::{DriveRequest, RaceMode, RaceSession};
use profile_classic::components::car::ClutchPhase;
use physics::{DriverInput, PhysicsModel};

use crate::titles::controls;
use crate::{Ctx, Res};

/// What a player does: how, and what comes of it.
const WAYS: [&str; 5] = ["wall, automatic", "wall, then up", "stop, then up", "stop, then down", "rolls back, then up"];

/// A player's car `car` driven by hand on modern's generation `gen`: to a standstill in the way `way`, then the throttle held for
/// 10 s (and on a wall reverse for 3 s after that, the way out a player has). The engine's rpm at the end of the 10 s, its
/// lowest, the clutch, the speed, and the rpm after the reverse gear.
/// `at`: the AI drives the car there first (meters; a hill).
fn stop(c: &Ctx, course: &str, at: Option<f64>, car: &str, way: usize, generation: u8) -> Res<String> {
    let mut k = controls(game::mixed::data::Profile::Modern, false);
    k.physics.modern.generation = generation;
    let req = DriveRequest { course: Some(course.into()), car: Some(car.into()), mode: RaceMode::Free, ..DriveRequest::default() };
    let mut s = c.race(&req, &k)?;
    s.model.world_mut().cars.powertrain.rows[0].manual = way != 0;
    let on = |s: &RaceSession| {
        let w = s.model.world();
        let m = w.race.modern().and_then(|m| m.cars.first());
        (f64::from(w.cars.body.rows[0].speed.0) / 4096.0, m.map_or(0.0, |m| m.rpm()), w.cars.contacts.rows[0].wall_result)
    };
    let go = DriverInput { throttle: 1.0, ..Default::default() };
    let tick = |s: &mut RaceSession, d: DriverInput| s.model.tick(&[d]);
    if let Some(at) = at {
        s.model.set_autopilot(true);
        let length = f64::from(s.model.world().race.timing.length.0) / 65536.0;
        let mut n = 0;
        while n < 100_000 {
            let d = f64::from(s.model.world().cars.progress.rows[0].distance.0) / 65536.0;
            if d >= at && d < at + 50.0 && d < length {
                break;
            }
            tick(&mut s, DriverInput::default());
            n += 1;
        }
        s.model.set_autopilot(false);
        s.model.world_mut().cars.powertrain.rows[0].manual = way != 0;
    }
    // off the line, up to 12 m/s
    let mut n = 0;
    while on(&s).0 < 12.0 && n < 4000 {
        tick(&mut s, go);
        n += 1;
    }
    let mut up = false;
    if way < 2 {
        // into the wall beside the road, the throttle held
        n = 0;
        while (on(&s).0.abs() > 0.5 || on(&s).2 & 3 == 0) && n < 6000 {
            tick(&mut s, DriverInput { steer: 1.0, ..go });
            n += 1;
        }
    } else {
        n = 0;
        while on(&s).0 > 0.2 && n < 4000 {
            // (in second by then, to go down from)
            let shift = way == 3 && n == 2;
            tick(&mut s, DriverInput { brake: 1.0, shift_up: shift, ..Default::default() });
            n += 1;
        }
        n = 0;
        while way == 4 && on(&s).0 > -0.5 && n < 600 {
            tick(&mut s, DriverInput::default());
            n += 1;
        }
    }
    let (mut low, mut dead, t) = (1e9f64, 0.0, s.model.race().clock);
    let hold = DriverInput { steer: if way < 2 { 1.0 } else { 0.0 }, ..go };
    while s.model.race().clock < t + 10.0 {
        let mut d = hold;
        if way != 0 && !up && s.model.race().clock > t + 0.1 {
            (d.shift_up, d.shift_down, up) = (way != 3, way == 3, true);
        }
        let was = s.model.race().clock;
        tick(&mut s, d);
        low = low.min(on(&s).1);
        dead += if on(&s).1 < 300.0 { s.model.race().clock - was } else { 0.0 };
    }
    let (v, rpm, _) = on(&s);
    let w = s.model.world();
    let (gear, clutch) = (w.cars.powertrain.rows[0].gear, w.cars.powertrain.rows[0].clutch);
    let t = s.model.race().clock;
    while s.model.race().clock < t + 3.0 {
        tick(&mut s, DriverInput { reverse: true, ..Default::default() });
    }
    let clutch = match clutch {
        ClutchPhase::Declutched => "open",
        ClutchPhase::Engaged => "engaged",
        ClutchPhase::LaunchSlip => "launching",
        ClutchPhase::ShiftSlip => "changing",
    };
    Ok(format!("{rpm:.0}\t{low:.0}\t{dead:.1}\t{gear}\t{clutch}\t{v:.1}\t{:.0}\t{:.1}", on(&s).1, on(&s).0))
}

/// The newest generation of modern's defaults.
const NEWEST: u8 = modern_core::settings::generations::DEFAULTS_GENERATION;

/// `clutch OUT.tsv COURSE CARS`: each of CARS (with commas) driven (COURSE@METERS: from there on) by a player to a standstill in [`WAYS`], on modern's
/// generation 13 and today's.
pub fn clutch(c: &Ctx, out: &Path, course: &str, cars: &str) -> Res<()> {
    let (course, at) = course.split_once('@').map_or((course, None), |(a, b)| (a, b.parse().ok()));
    let work: Vec<(&str, usize, u8)> = cars
        .split(',')
        .flat_map(|car| (0..WAYS.len()).flat_map(move |w| [13, NEWEST].map(|g| (car, w, g))))
        .collect();
    let rows = c.each(&work, |_, (car, way, g)| stop(c, course, at, car, *way, *g))?;
    let mut t = String::from("car\tway\tgeneration\trpm\tlowest\tdead_s\tgear\tclutch\tspeed\trpm_after_reverse\tspeed_after_reverse\n");
    for ((car, way, g), r) in work.iter().zip(rows) {
        let _ = writeln!(t, "{car}\t{}\t{g}\t{}", WAYS[*way], r.unwrap_or_else(|e| e));
    }
    print!("{t}");
    std::fs::write(out, t).map_err(|e| format!("{}: {e}", out.display()))
}
