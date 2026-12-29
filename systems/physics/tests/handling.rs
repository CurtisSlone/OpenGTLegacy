//! Handling measured: six of GT2's cars on a flat plane without walls, set manoeuvres on the pad's
//! stick and pedals, for each setting of `HANDLING_SETS` (`name=rate:knobs;...`, default the modern levels; a name alone
//! that is a level's takes its knobs, `classic` GT2's own physics). It prints, it does not judge.
//!
//! `cargo test --release -p physics --test handling -- --ignored --nocapture`. `GTL_OVOL_ROOT`: the folder holding the `gt2`
//! OVol (default `~/.cache/gt-legacy/ovol`). Read only. `HANDLING_CARS`: car codes, comma-separated.

use std::path::PathBuf;
use std::sync::Arc;

use course::course::Course;
use course::fixtures::flat;
use classic_core::units::{Ang4096, Classic, PhysLen, Vec3};
use ovol::io::Ovol;
use cardb::build;
use profile_classic::input::PadCommand;
use profile_classic::load::{self, ClassicData, RaceOptions};
use profile_classic::session::{FrameRecord, Runner};
use profile_classic::world::World;
use modern_core::state::ModernPhysics;
use physics::{Level, ModernKnobs, PhysicsChoice};

mod common;
use common::car_code;

const TAU: f64 = std::f64::consts::TAU;
const TICK: f64 = 2184.0 / 65536.0;
/// Civic Type R (front drive), Silvia (rear), Supra (rear), Skyline R34 (four), MR2 (mid), Corvette ZR-1 (rear).
const CARS: &str = "h2crn,n2skn,t2ssn,n24rn,t2mgn,czr1n";

/// One tick's controls: the stick (-1 right to 1 left), throttle and brake (0 to 15).
type Pad = (f64, u8, u8);

#[derive(Clone, Copy, Debug, Default)]
struct Kin {
    speed: f64,
    yaw: f64,
    slide: f64,
}

struct Lab<'a> {
    data: &'a ClassicData,
    grid: Course,
    plane: Arc<Course>,
    car: u32,
    choice: PhysicsChoice,
}

impl Lab<'_> {
    /// A run from `kmh` (0: a standing start): `pad(t, last)` gives each tick's controls until it gives none.
    fn run(&self, kmh: i32, mut pad: impl FnMut(f64, Kin) -> Option<Pad>) -> Vec<Kin> {
        let tune = build::stock_setup(&self.data.cars, build::car_row(&self.data.cars, self.car).unwrap()).unwrap();
        let mut b =
            self.data.free_drive_tuned(self.car, self.car, &tune, "testline", RaceOptions::default(), 0).map_err(|e| e.0).unwrap();
        b.rules.laps = 9;
        let mut w = load::build_world(&self.data.tables, &self.grid, &b).map_err(|e| e.0).unwrap();
        self.place(&mut w);
        if self.choice.model == physics::ModelKind::Modern {
            let k = &self.choice.modern;
            modern_core::state::select(&mut w, Some(ModernPhysics::with_globals(k.rate, 0, k.globals().unwrap())));
        }
        let mut r = Runner::new();
        let (mut out, mut t, mut on, mut last) = (Vec::new(), 0.0, false, Kin::default());
        for _ in 0..20_000 {
            let (steer, throttle_step, brake_step) = if on {
                let Some(p) = pad(t, last) else { break };
                p
            } else {
                (0.0, 0, 0)
            };
            let steer = (128.0 - 127.0 * steer).round() as u8;
            let command = PadCommand { flags: 1 | 2 | 4, buttons: 0, steer, throttle_step, brake_step };
            let s = r.frame(&mut w, FrameRecord { command, ..Default::default() });
            assert!(!s.done, "the race ended");
            if w.race.hold.holding() || !s.outcome.ticked {
                continue;
            }
            if !on {
                if kmh > 0 {
                    profile_classic::physics::classic::start::rolling_start(&mut w.cars, 0, kmh);
                }
                on = true;
                continue;
            }
            t += TICK;
            last = kin(&w);
            out.push(last);
        }
        out
    }

    fn place(&self, w: &mut World<Classic>) {
        w.race.course = Some(self.plane.clone());
        let t = w.race.classic_tables.clone().expect("classic tables");
        let c = &mut w.cars;
        let plane = c.ground_plane.rows[0].height.0;
        let b = &mut c.body.rows[0];
        b.position = Vec3 { x: PhysLen(0), y: PhysLen(-400 * 4096), z: PhysLen(b.position.z.0 - plane) };
        b.heading = Ang4096(0);
        b.previous_position_xz = [b.position.x, b.position.y];
        b.basis = profile_classic::physics::classic::body::euler_to_basis(&t, b.pitch.0 as i32, b.roll.0 as i32, 0);
        c.ground_plane.rows[0].height = PhysLen(0);
        let g = &mut c.wheel_ground.rows[0];
        for k in 0..4 {
            g.ground_height.0[k] = PhysLen(g.ground_height.0[k].0 - plane);
            g.probe_height.0[k] = PhysLen(g.probe_height.0[k].0 - plane * 16);
            g.surface.0[k] = profile_classic::components::wheel::Surface(0);
        }
        c.ground.rows[0].section_hint = 0;
    }
}

fn kin(w: &World<Classic>) -> Kin {
    let b = &w.cars.body.rows[0];
    let (vx, vy) = (f64::from(b.velocity.x.0) / 4096.0, f64::from(b.velocity.y.0) / 4096.0);
    let (s, c) = (f64::from(b.heading.0) * TAU / 4096.0).sin_cos();
    let (u, v) = (-vx * s + vy * c, -vx * c - vy * s);
    let slide = if vx.hypot(vy) > 4.0 { v.atan2(u).to_degrees() } else { 0.0 };
    Kin { speed: vx.hypot(vy), yaw: (f64::from(b.yaw_rate.0) * TAU / 524_288.0).to_degrees(), slide }
}

/// The throttle that holds `kmh`.
fn hold(kmh: f64, k: Kin) -> u8 {
    (4.0 + 1.5 * (kmh - k.speed * 3.6)).clamp(0.0, 15.0).round() as u8
}

/// The largest slide (degrees) and turn (deg/s) of a run.
fn worst(r: &[Kin]) -> [f64; 2] {
    r.iter().fold([0.0f64; 2], |[b, y], k| [b.max(k.slide.abs()), y.max(k.yaw.abs())])
}

const COLUMNS: [&str; 10] = [
    "0-100 s", "100-0 m", "corner g", "to 90% s", "turn 100", "turn 160", "flick 130", "lift 140", "trail 160", "power 60",
];

/// Every manoeuvre for one car: the first four figures, then the largest slide (degrees) and turn (deg/s) of each.
fn measure(l: &Lab) -> ([f64; 4], [[f64; 2]; 6]) {
    // full throttle to 100 km/h, then a full stop
    let r = l.run(0, |t, k| (t < 40.0 && k.speed * 3.6 < 100.0).then_some((0.0, 15, 0)));
    let start = r.len() as f64 * TICK;
    let r = l.run(105, |t, k| (t < 0.1 || (t < 20.0 && k.speed > 0.1)).then_some((0.0, 0, 15)));
    let stop: f64 = r.iter().filter(|k| k.speed * 3.6 <= 100.0).map(|k| k.speed * TICK).sum();
    // the stick turned in slowly at 100 km/h: the most sideways pull held for a second
    let r = l.run(100, |t, k| (t < 12.0).then_some(((t / 10.0).min(1.0), hold(100.0, k), 0)));
    let g: Vec<f64> = r.iter().map(|k| if k.slide.abs() < 20.0 { k.speed * k.yaw.to_radians() / 9.8 } else { 0.0 }).collect();
    let corner = g.windows(30).map(|w| w.iter().sum::<f64>() / 30.0).fold(0.0, f64::max);
    // a third of the stick at once at 100 km/h: the time to 90 % of the turn it settles at
    let r = l.run(100, |t, k| (t < 3.0).then_some((if t < 0.5 { 0.0 } else { 0.35 }, hold(100.0, k), 0)));
    let last = &r[r.len() - 15..];
    let settled = last.iter().map(|k| k.yaw).sum::<f64>() / last.len() as f64;
    let rise = r.iter().position(|k| k.yaw >= 0.9 * settled).map_or(9.0, |i| i as f64 * TICK - 0.5);
    let turn = |kmh: i32| l.run(kmh, |t, k| (t < 3.0).then_some((if t < 0.3 { 0.0 } else { 1.0 }, hold(f64::from(kmh), k), 0)));
    // full stick left, then right, then let go
    let flick = l.run(130, |t, _| (t < 4.0).then_some((if t < 0.3 { 0.0 } else if t < 1.0 { 1.0 } else if t < 1.8 { -1.0 } else { 0.0 }, 6, 0)));
    // in a turn, the throttle let go
    let lift = l.run(140, |t, k| (t < 4.0).then_some((0.7, if t < 1.5 { hold(140.0, k) } else { 0 }, 0)));
    // braking into a turn at seven tenths of the pedal
    let trail = l.run(160, |t, _| (t < 3.0).then_some((if t < 0.5 { 0.0 } else { 0.8 }, 0, if t < 0.3 { 0 } else { 10 })));
    // full throttle in a tight turn
    let power = l.run(60, |t, _| (t < 4.0).then_some((0.8, if t < 0.7 { 4 } else { 15 }, 0)));
    ([start, stop, corner, rise], [turn(100), turn(160), flick, lift, trail, power].map(|r| worst(&r)))
}

#[test]
#[ignore = "needs the installed GT2 OVol (GTL_OVOL_ROOT)"]
fn the_handling_measured() {
    let home = || PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache/gt-legacy/ovol");
    let root = std::env::var_os("GTL_OVOL_ROOT").map(PathBuf::from).unwrap_or_else(home).join("gt2");
    let gt2 = Ovol::open(&root).expect("GT2");
    let data = ClassicData::read(&gt2).map_err(|e| e.0).expect("GT2's data");
    let sets = std::env::var("HANDLING_SETS").unwrap_or("classic;amateur;professional;master".into());
    let cars = std::env::var("HANDLING_CARS").unwrap_or(CARS.into());
    let grid = load::read_course(&gt2, "testline").map_err(|e| e.0).expect("the course");
    let plane = Arc::new(flat(0));
    for set in sets.split(';') {
        let (name, choice) = match set.split_once('=') {
            Some((n, k)) => {
                let (rate, knobs) = k.split_once(':').expect("rate:knobs");
                let modern = ModernKnobs { rate: rate.parse().unwrap(), set: knobs.into(), ..Default::default() };
                (n, PhysicsChoice { modern, ..PhysicsChoice::modern() })
            }
            None => (set, profiles::choice(Level::parse(set).expect("a level"))),
        };
        println!("\n{name}: {} Hz {}\n{:8}{}", choice.modern.rate, choice.modern.set, "", COLUMNS.map(|c| format!("{c:>11}")).concat());
        let mut sum = ([0.0; 4], [[0.0; 2]; 6]);
        let (mut n, mut spun) = (0.0, [0; 6]);
        for c in cars.split(',') {
            let (grid, plane, car, choice) = (grid.clone(), plane.clone(), car_code(c), choice.clone());
            let l = Lab { data: &data, grid, plane, car, choice };
            let (a, b) = measure(&l);
            print_row(c, a, b);
            (0..4).for_each(|i| sum.0[i] += a[i]);
            (0..6).for_each(|i| {
                (0..2).for_each(|j| sum.1[i][j] += b[i][j]);
                spun[i] += usize::from(b[i][0] > 30.0);
            });
            n += 1.0;
        }
        print_row("mean", sum.0.map(|x| x / n), sum.1.map(|x| x.map(|y| y / n)));
        println!("{:52}{}", "past 30 degrees", spun.map(|s| format!("{s:>11}")).concat());
    }
}

fn print_row(name: &str, a: [f64; 4], b: [[f64; 2]; 6]) {
    let b = b.map(|[s, y]| format!("{:>11}", format!("{s:.0}/{y:.0}")));
    println!("{name:8}{:>11.2}{:>11.1}{:>11.2}{:>11.2}{}", a[0], a[1], a[2], a[3], b.concat());
}
