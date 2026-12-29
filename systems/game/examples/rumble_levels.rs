//! What GT2's vibration levels are in recorded races: the recordings played again, player 1's levels
//! counted by what the car was doing.
//!
//! `rumble_levels FILE.rec... [--ovol-root DIR]...`

use std::path::{Path, PathBuf};

use game::Game;
use physics::PhysicsModel;
use game::record::{Recording, replay_each};

/// One thing the car does: the ticks of it, the big motor's levels, the light motor's ticks.
#[derive(Default)]
struct Row {
    big: Vec<u8>,
    small: usize,
}

const ROWS: [&str; 7] = ["hit", "front wheels on a curb", "a wheel off the road", "front wheels spin or lock", "standing", "the road, braking", "the road"];

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (mut files, mut roots, mut i) = (Vec::new(), Vec::new(), 0);
    while i < args.len() {
        if args[i] == "--ovol-root" {
            roots.push(PathBuf::from(args.get(i + 1).ok_or("--ovol-root DIR")?));
            i += 1;
        } else {
            files.push(args[i].clone());
        }
        i += 1;
    }
    for f in files {
        let rec = Recording::read(Path::new(&f))?;
        let session = rec.session(Some(roots.clone()).filter(|r| !r.is_empty()));
        let physics = profiles::name(&session.controls.physics).to_string();
        let text = std::fs::read_to_string(&rec.layout).map_err(|e| e.to_string())?;
        let layout = menu::Layout::from_json(&text)?;
        let mut rows: [Row; 7] = Default::default();
        let (mut sent, mut last, mut turns) = (0usize, None, 0usize);
        let rep = replay_each(&rec, Game::new(session, layout), &mut [], &mut |g| {
            let Some(r) = g.race.as_ref() else { return };
            let Some((big, small)) = r.rumble(0).filter(|_| matches!(g.state, game::GameState::Race(game::state::RaceStep::Racing))) else {
                return;
            };
            let c = &r.model.world().cars;
            let on = |k: usize| c.wheel_ground.rows[0].surface.0[k].0;
            let slip = |k: usize| f64::from(c.tires.rows[0].slip_ratio.0[k].0) / 4096.0;
            let speed = r.model.cars().first().map_or(0.0, |c| c.speed);
            let is = match () {
                () if c.rumble.rows[0].hit_hold != 0 => 0,
                () if on(0) == 1 || on(1) == 1 => 1,
                () if (0..4).any(|k| on(k) >= 2) => 2,
                () if slip(0).abs().max(slip(1).abs()) > 0.2 => 3,
                () if speed.abs() < 1.0 => 4,
                () if c.tires.rows[0].long_force_brake.0[0].0 != 0 => 5,
                () => 6,
            };
            rows[is].big.push(big);
            rows[is].small += usize::from(small);
            sent += 1;
            let m = game::rumble::Vibration::Medium.motors(big, small);
            turns += usize::from(last.replace(m) != Some(m));
        });
        println!("{f}\n  {physics}, {}; {sent} ticks driven, {turns} of them change the motors at Medium", if rep.exact() { "EXACT" } else { "DIVERGED" });
        for (name, r) in ROWS.iter().zip(&mut rows).filter(|r| !r.1.big.is_empty()) {
            r.big.sort_unstable();
            let n = r.big.len();
            let at = |p: usize| r.big[(n - 1) * p / 100];
            let mean = r.big.iter().map(|b| f64::from(*b)).sum::<f64>() / n as f64;
            println!(
                "  {name:26} {n:6} ticks  big: mean {mean:5.1}  10% {:3}  50% {:3}  90% {:3}  most {:3}  light on {:4}",
                at(10), at(50), at(90), at(100), r.small
            );
        }
    }
    Ok(())
}
