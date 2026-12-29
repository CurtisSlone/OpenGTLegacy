//! A real race under both physics models, written into the race world (`race-state`) after every tick: what lands
//! in the rows is what each model publishes, and the progress stays on the course.
//!
//! `cargo test --release -p physics --test race_world -- --ignored`. `GT2_INSTALLED`: the installed GT2 OVol
//! (default `~/.cache/gt-legacy/ovol/gt2`).


use race_state::RaceWorld;
use ovol::io::Ovol;
use physics::{DriverInput, PhysicsChoice, PhysicsModel, race_world};
use profile_classic::load::{self, ClassicData};

mod common;
use common::var;

/// The first license test's race on `choice`, `ticks` ticks at full throttle, the world checked after each.
fn drive(data: &ClassicData, o: &Ovol, choice: &PhysicsChoice, ticks: usize) -> (f64, f64) {
    let d = data.demos.first().expect("a license demo");
    let b = data.demo_race(d).expect("the demo's race");
    let course = load::read_course(o, &b.course_stem).expect("the course");
    let w = load::build_world(&data.tables, &course, &b).expect("the world");
    let length = f64::from(w.race.timing.length.0) / 65536.0;
    let mut model = profiles::load(w, choice, 0).expect("the physics");
    let n = model.cars().len();
    let mut world = RaceWorld::new(n, 1).expect("the race world");
    let input = DriverInput {
        throttle: 1.0,
        ..DriverInput::default()
    };
    let start = model.cars()[0].draw_position;
    for t in 0..ticks {
        model.tick(&[input]);
        race_world::write(&model, &mut world.physics).expect("the cars written");
        let cars = model.cars();
        for (k, c) in cars.iter().enumerate() {
            let (m, p, l) = (
                &world.physics.motion.rows[k],
                &world.physics.progress.rows[k],
                &world.physics.look.rows[k],
            );
            assert_eq!(
                (m.position, m.rotation),
                (c.draw_position, c.draw_rotation),
                "tick {t} car {k}"
            );
            assert_eq!(m.wheels.map(|w| w.spin), c.wheels.map(|w| w.spin), "tick {t} car {k}");
            assert_eq!(
                (p.lap, p.distance_m, p.section),
                (i32::from(c.lap), c.distance_m, c.section),
                "tick {t} car {k}"
            );
            assert!(
                (0.0..=length).contains(&p.distance_m),
                "tick {t} car {k}: {} of {length}",
                p.distance_m
            );
            assert_eq!((l.braking, l.shine), (c.look.braking, c.look.shine), "tick {t} car {k}");
        }
    }
    let end = world.physics.motion.rows[0].position;
    let moved = ((end[0] - start[0]).powi(2) + (end[2] - start[2]).powi(2)).sqrt();
    (moved, world.physics.progress.rows[0].distance_m)
}

#[test]
#[ignore = "needs the installed GT2 OVol"]
fn both_models_write_the_race_world() {
    let o = Ovol::open(&var("GT2_INSTALLED", ".cache/gt-legacy/ovol/gt2")).expect("the installed OVol");
    let data = ClassicData::read(&o).expect("GT2's classic records");
    for (name, choice) in [
        ("classic", PhysicsChoice::classic()),
        ("modern", PhysicsChoice::modern()),
    ] {
        let (moved, distance) = drive(&data, &o, &choice, 600);
        println!("{name}: car 0 moved {moved:.1} m, at {distance:.1} m along the route");
        assert!(moved > 10.0, "{name}: the car moved {moved} m in 20 s at full throttle");
    }
}
