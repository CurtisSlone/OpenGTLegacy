//! The physics levels measured: what the step rate changes, and what Amateur's driving aids do, with
//! GT2's AI driver. It prints, it does not judge. `LEVEL_SETS=60:aids=0.5;120:` drives other knobs (rate:set).
//!
//! `cargo test --release -p physics --test levels -- --ignored --nocapture`. `GTL_OVOL_ROOT`: the folder holding the `gt2`
//! OVol (default `~/.cache/gt-legacy/ovol`). Read only.

use physics::RaceParts;
use std::path::PathBuf;

use classic_core::units::Classic;
use ovol::io::Ovol;
use cardb::build;
use profile_classic::load::{self, ClassicData, RaceOptions};
use profile_classic::session::Runner;
use profile_classic::world::World;
use modern_core::state::ModernPhysics;
use physics::{Level, ModernKnobs};

mod common;
use common::tick;

/// Every so many-th car of GT2's is driven.
const EVERY: usize = 23;

struct Run {
    w: World<Classic>,
    r: Runner,
}

impl Run {
    fn new(data: &ClassicData, gt2: &Ovol, course: &str, car: u32, k: &ModernKnobs) -> Option<Run> {
        let road = load::read_course(gt2, course).expect("the course");
        let row = build::car_row(&data.cars, car).ok()?;
        let tune = build::stock_setup(&data.cars, row).ok()?;
        let mut b = data.free_drive_tuned(car, car, &tune, course, RaceOptions::default(), 0).ok()?;
        b.rules.laps = 9;
        let mut w = load::build_world(&data.tables, &road, &b).ok()?;
        w.cars.entrant.rows[0].autopilot = true;
        modern_core::state::select(&mut w, Some(ModernPhysics::with_globals(k.rate, 0, k.globals().unwrap())));
        Some(Run { w, r: Runner::new() })
    }

    fn tick(&mut self) -> bool {
        tick(&mut self.r, &mut self.w)
    }

    fn m(&mut self) -> &mut ModernPhysics {
        self.w.race.modern_mut().expect("modern")
    }
}

fn knobs(rate: u32, set: &str) -> ModernKnobs {
    ModernKnobs { rate, set: set.into(), ..ModernKnobs::default() }
}

#[test]
#[ignore = "needs the installed GT2 OVol (GTL_OVOL_ROOT)"]
fn the_levels_measured() {
    let home = || PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache/gt-legacy/ovol");
    let root = std::env::var_os("GTL_OVOL_ROOT").map(PathBuf::from).unwrap_or_else(home).join("gt2");
    let gt2 = Ovol::open(&root).expect("GT2");
    let data = ClassicData::read(&gt2).map_err(|e| e.0).expect("GT2's data");
    let sets: Vec<ModernKnobs> = match std::env::var("LEVEL_SETS") {
        Ok(v) => v.split(';').map(|s| s.split_once(':').map(|(r, k)| knobs(r.parse().unwrap(), k)).unwrap()).collect(),
        Err(_) => Level::ALL[1..].iter().map(|l| profiles::choice(*l).modern).chain([knobs(60, "")]).collect(),
    };
    for course in ["testline", "laguna"] {
        println!("{course}: 90 s of GT2's AI driver, {} cars", data.cars.cars.len().div_ceil(EVERY));
        for k in &sets {
            let t0 = std::time::Instant::now();
            let mut hottest = 0.0f64;
            let mut temps = [[0.0f64; 4]; 3];
            let (mut cars, mut ticks, mut far, mut slip, mut angle, mut spins, mut v3) = (0, 0, 0.0, 0.0, 0.0, 0, 0.0);
            for c in data.cars.cars.iter().step_by(EVERY) {
                let Some(mut r) = Run::new(&data, &gt2, course, c.id, k) else { continue };
                while r.w.race.hold.holding() {
                    r.tick();
                }
                cars += 1;
                let (mut s1, mut b1) = (0.0f64, 0.0f64);
                for i in 1..=2700 {
                    if !r.tick() {
                        break;
                    }
                    ticks += 1;
                    let c = &r.m().cars[0];
                    let (f, v) = ([-c.heading.sin(), c.heading.cos()], c.vel[0].hypot(c.vel[1]));
                    let along = f[0] * c.vel[0] + f[1] * c.vel[1];
                    if v > 5.0 {
                        b1 = b1.max((f[0] * c.vel[1] - f[1] * c.vel[0]).atan2(along).abs().to_degrees());
                    }
                    far += v / 30.0;
                    s1 = s1.max(c.slip.iter().fold(0.0, |m, x| m.max(-x)));
                    if let (Some(h), Some(k)) = (c.heat, [300, 1200, 2700].iter().position(|t| *t == i)) {
                        temps[k] = std::array::from_fn(|w| temps[k][w] + h[w]);
                        hottest = h.iter().fold(hottest, |m, x| m.max(*x));
                    }
                    if i == 90 {
                        v3 += v * 3.6;
                    }
                }
                slip += s1;
                angle += b1;
                spins += usize::from(b1 > 45.0);
            }
            let n = cars as f64;
            println!(
                "{:3} Hz {:22} {cars} cars: {:.1} km/h after 3 s, {:.0} m in 90 s, most slip {:.2}, most body angle {:.1}, {spins} spun; {:.0} us a tick",
                k.rate, k.set, v3 / n, far / n, slip / n, angle / n, t0.elapsed().as_micros() as f64 / ticks.max(1) as f64
            );
            if hottest > 0.0 {
                println!("      mean C after 10, 40 and 90 s: {:.0?}, hottest {hottest:.0}", temps.map(|t| t.map(|x| x / n)));
            }
            assert!(cars > 5);
        }
    }
}
