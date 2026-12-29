//! The modern collisions measured: one car against a wall at set angles, one car against another at
//! set places, and races of six AI cars, with the physics before the new contacts (defaults generation 10) and with
//! them.
//!
//! `cargo test --release -p physics --test contacts -- --ignored --nocapture`. `GTL_OVOL_ROOT`: the folder holding the
//! `gt1` to `gt4` OVols (default `~/.cache/gt-legacy/ovol`). Read only. `CONTACTS_SET`: more knobs for the
//! new one; `CONTACTS_GENERATIONS=11,12`: other generations.

use physics::RaceParts;

use classic_core::units::Classic;
use ovol::io::Ovol;
use physics::ModernKnobs;
use profile_classic::load::ClassicData;
use profile_classic::session::Runner;
use profile_classic::world::World;
use modern_core::state::ModernPhysics;

mod common;
use common::{installs, race_of_six, road, tick};

/// The defaults generations compared: `CONTACTS_GENERATIONS` (`10,11`).
fn generations() -> Vec<u8> {
    let v = std::env::var("CONTACTS_GENERATIONS").unwrap_or("10,11".into());
    v.split(',').map(|g| g.parse().expect("a generation")).collect()
}

struct Race {
    w: World<Classic>,
    r: Runner,
}

impl Race {
    /// The race of six on course `id` (GT2's own: its file's name) on modern physics, the AI driving every car.
    fn new(data: &ClassicData, gt2: &Ovol, id: &str, generation: u8, laps: u8) -> Result<Race, String> {
        let mut w = race_of_six(data, &road(gt2, id)?, id, laps)?;
        w.cars.entrant.rows[0].autopilot = true;
        let k = ModernKnobs {
            generation,
            set: if generation > 10 { std::env::var("CONTACTS_SET").unwrap_or_default() } else { String::new() },
            ..ModernKnobs::default()
        };
        modern_core::setup::level_tires(&mut w, &k.globals().unwrap());
        modern_core::state::select(&mut w, Some(ModernPhysics::with_globals(k.rate, 0, k.globals().unwrap())));
        Ok(Race { w, r: Runner::new() })
    }

    /// One of GT2's ticks; false when the race is over.
    fn tick(&mut self) -> bool {
        tick(&mut self.r, &mut self.w)
    }

    fn start(&mut self, s: f64) {
        while self.w.race.hold.holding() {
            self.tick();
        }
        (0..(s * 30.0) as u32).for_each(|_| assert!(self.tick()));
    }

    fn m(&mut self) -> &mut ModernPhysics {
        self.w.race.modern_mut().expect("modern")
    }
}

const KMH: f64 = 3.6;

fn turn(a: f64) -> f64 {
    (a + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI
}

/// Car 0, its wheel straight and its pedals free, sent at the wall on its left.
#[test]
#[ignore = "needs the installed OVol roots (GTL_OVOL_ROOT)"]
fn one_car_against_a_wall() {
    let (gt2, data) = installs();
    println!("gen  angle  before  after 0.1 / 1 s km/h   most yaw deg/s   off the wall's line after 1 / 2.5 s   wall ticks");
    for angle in [3.0f64, 8.0, 15.0, 25.0, 45.0, 70.0, 90.0] {
        for generation in generations() {
            let mut r = Race::new(&data, &gt2, "testline", generation, 3).unwrap();
            r.start(12.0);
            r.w.cars.entrant.rows[0].autopilot = false;
            let (heading, speed) = (r.m().cars[0].heading, 40.0);
            {
                let c = &mut r.m().cars[0];
                c.heading += angle.to_radians();
                let f = [-c.heading.sin(), c.heading.cos()];
                (c.vel[0], c.vel[1], c.yaw_rate) = (f[0] * speed, f[1] * speed, 0.0);
            }
            // where it meets the wall; then again from 8 m short of it, at full speed
            let (w0, mut n) = (r.w.clone(), 0);
            while !r.w.cars.contacts.rows[0].wall {
                let h = heading + angle.to_radians();
                let c = &mut r.m().cars[0];
                (c.heading, c.yaw_rate) = (h, 0.0);
                (c.vel[0], c.vel[1]) = (-h.sin() * speed, h.cos() * speed);
                assert!(r.tick() && n < 900, "no wall");
                n += 1;
            }
            let (p, hint) = (r.m().cars[0].pos, r.m().cars[0].hint);
            r = Race { w: w0, r: Runner::new() };
            {
                let c = &mut r.m().cars[0];
                let f = [-c.heading.sin(), c.heading.cos()];
                for k in 0..2 {
                    c.pos[k] = p[k] - 8.0 * f[k];
                }
                c.pos[2] = p[2];
                c.hint = hint;
            }
            n = 0;
            let v = |r: &mut Race| r.m().cars[0].vel[0].hypot(r.m().cars[0].vel[1]);
            let mut was = v(&mut r);
            while !r.w.cars.contacts.rows[0].wall {
                was = v(&mut r);
                assert!(r.tick() && n < 300, "no wall");
                n += 1;
            }
            let d = r.m().cars[0].contacts.wall_dir;
            let mut line = (-d[0]).atan2(d[1]);
            if turn(line - heading).abs() > std::f64::consts::FRAC_PI_2 {
                line += std::f64::consts::PI;
            }
            let (mut yaw, mut walls, mut at, mut off) = (0.0f64, 1, [0.0; 2], [0.0; 2]);
            for t in 1..=75 {
                yaw = yaw.max(r.m().cars[0].yaw_rate.abs());
                if t == 3 {
                    at[0] = v(&mut r);
                }
                if t == 30 {
                    at[1] = v(&mut r);
                    off[0] = turn(r.m().cars[0].heading - line);
                }
                r.tick();
                walls += u32::from(r.w.cars.contacts.rows[0].wall);
            }
            off[1] = turn(r.m().cars[0].heading - line);
            println!(
                "{generation:3}  {angle:5.0}  {:6.0}  {:6.0} / {:4.0}            {:6.0}           {:6.0} / {:4.0}               {walls:3}",
                was * KMH, at[0] * KMH, at[1] * KMH, yaw.to_degrees(), off[0].to_degrees(), off[1].to_degrees()
            );
        }
    }
}

/// Car 0 put beside or behind car 1 on the straight and steered into it by its speed, both then hands off.
#[test]
#[ignore = "needs the installed OVol roots (GTL_OVOL_ROOT)"]
fn one_car_against_another() {
    let (gt2, data) = installs();
    println!("hit                              gen   yaw of the hitter / the hit car after 0.2 s deg/s   turned after 1.5 s   side speed kept");
    // (name, car 0's place from car 1: ahead and left m, its speed over car 1's: ahead m/s, and its nose toward it, degrees)
    let hits: [(&str, [f64; 2], [f64; 2]); 7] = [
        ("rear, square", [-5.2, 0.0], [6.0, 0.0]),
        ("rear, half over", [-5.2, 0.9], [6.0, 0.0]),
        ("rear corners only", [-5.2, 1.5], [6.0, 0.0]),
        ("doors", [0.0, 1.8], [0.0, 5.0]),
        ("nose on the rear quarter", [-3.2, 2.0], [1.0, 8.0]),
        ("same, a light lean", [-3.2, 1.8], [0.5, 2.0]),
        ("tail on the front wheel", [3.2, 1.8], [-2.0, -6.0]),
    ];
    for (name, at, dv) in hits {
        for generation in generations() {
            let mut r = Race::new(&data, &gt2, "testline", generation, 3).unwrap();
            r.start(15.0);
            for i in 0..2 {
                r.w.cars.entrant.rows[i].autopilot = false;
            }
            let h;
            {
                let m = r.m();
                h = m.cars[0].heading;
                let (f, l) = ([-h.sin(), h.cos()], [-h.cos(), -h.sin()]);
                let v = 40.0;
                let p = m.cars[0].clone();
                // both the same car: what differs is the place
                m.params[1] = m.params[0].clone();
                m.cars[1] = p.clone();
                m.cars[1].vel = [f[0] * v, f[1] * v, 0.0];
                m.cars[1].yaw_rate = 0.0;
                let c = &mut m.cars[0];
                c.yaw_rate = 0.0;
                c.heading = h - dv[1].to_radians();
                for k in 0..2 {
                    c.pos[k] += f[k] * at[0] + l[k] * at[1];
                }
                let g = c.heading;
                (c.vel[0], c.vel[1]) = (-g.sin() * (v + dv[0]), g.cos() * (v + dv[0]));
                // the others out of the way
                for k in 2..6 {
                    m.cars[k].pos[2] += 500.0;
                }
            }
            let mut hit = false;
            let mut most = [0.0f64; 2];
            for t in 0..60 {
                r.tick();
                hit |= r.w.cars.contacts.rows[1].car;
                if hit && t < 40 {
                    for (i, y) in most.iter_mut().enumerate() {
                        let q = r.m().cars[i].yaw_rate;
                        if q.abs() > y.abs() {
                            *y = q;
                        }
                    }
                }
            }
            let gone = [0, 1].map(|i| turn(r.m().cars[i].heading - h).to_degrees());
            println!(
                "{name:32} {generation:3}   {:6.0} / {:4.0}     {:6.0} / {:4.0}   {}",
                most[0].to_degrees(), most[1].to_degrees(), gone[0], gone[1], if hit { "" } else { "NO HIT" }
            );
        }
    }
}

/// Races of six, every car driven by the AI: how often they touch, how hard they are turned, and whether they get
/// round.
#[test]
#[ignore = "needs the installed OVol roots (GTL_OVOL_ROOT); minutes"]
fn races_of_six() {
    let (gt2, data) = installs();
    println!("course              gen  wall ticks  car ticks  hits>50  yaw jump p99 / most deg/s  spins  put back  all round in s");
    let list = std::env::var("CONTACTS_COURSES")
        .unwrap_or("laguna,trial,grindel,seattle,gt1-autumn,gt3-rome,gt3-tokyo,gt4-seoul,gt4-nurburgring".into());
    for id in list.split(',') {
        for generation in generations() {
            let mut r = match Race::new(&data, &gt2, id, generation, 2) {
                Ok(r) => r,
                Err(e) => {
                    println!("{id}: {e}");
                    break;
                }
            };
            r.start(0.0);
            let (mut wall, mut car, mut hard, mut jumps, mut spins) = (0u32, 0u32, 0u32, Vec::new(), 0u32);
            let mut spun = [false; 6];
            let mut was: Vec<f64> = r.m().cars.iter().map(|c| c.yaw_rate).collect();
            let mut t = 0u32;
            let mut round = [0u32; 6];
            while t < 30 * 900 && r.tick() {
                t += 1;
                for i in 0..6 {
                    if r.w.cars.laps.rows[i].lap >= 2 && round[i] == 0 {
                        round[i] = t;
                    }
                    let k = &r.w.cars.contacts.rows[i];
                    let (kw, kc, imp) = (k.wall, k.car, k.impact.0);
                    wall += u32::from(kw);
                    car += u32::from(kc);
                    hard += u32::from(imp > 410);
                    let c = &r.m().cars[i];
                    if kw || kc {
                        jumps.push((c.yaw_rate - was[i]).abs().to_degrees());
                    }
                    was[i] = c.yaw_rate;
                    // a spin: the car slides more than 90 degrees off its heading at speed
                    let v = c.vel[0].hypot(c.vel[1]);
                    let along = (-c.heading.sin() * c.vel[0] + c.heading.cos() * c.vel[1]) / v.max(0.1);
                    if v > 5.0 && along < 0.0 && !spun[i] {
                        spun[i] = true;
                        spins += 1;
                    } else if along > 0.9 {
                        spun[i] = false;
                    }
                }
                if round.iter().all(|&n| n > 0) {
                    break;
                }
            }
            jumps.sort_by(f64::total_cmp);
            let p99 = jumps.get(jumps.len() * 99 / 100).copied().unwrap_or(0.0);
            let back = r.w.race.own_ai.as_ref().map_or(0, |a| a.resets);
            let n = round.iter().filter(|&&n| n > 0).count();
            println!(
                "{id:18}  {generation:3}  {wall:10}  {car:9}  {hard:7}  {p99:8.0} / {:4.0}            {spins:5}  {back:8}  {n}/6 {:5.0}",
                jumps.last().copied().unwrap_or(0.0), f64::from(t) / 30.0
            );
        }
    }
}
