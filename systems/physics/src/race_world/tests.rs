use super::{WriteError, write_cars};
use crate::model::{CarLook, CarState, TireSize, WheelPose};
use race_state::RaceWorld;

fn car(k: usize) -> CarState {
    let x = k as f64;
    CarState {
        lap: 2,
        distance_m: 100.0 + x,
        section: (k > 0).then_some(7),
        draw_position: [x, 0.5, -x],
        draw_rotation: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        wheels: std::array::from_fn(|w| WheelPose {
            steer: 0.1 * w as f64,
            spin: 1.0,
            stroke: 0.02,
            place: [0.7, 0.3, 1.2],
            camber: -0.01,
        }),
        look: CarLook {
            light_row: 1,
            braking: true,
            shine: 0.5,
            shadow_position: [x, 0.0, -x],
            tires: [TireSize {
                radius: 0.3,
                width: 0.2,
                sidewall: 0.1,
            }; 2],
            ..CarLook::default()
        },
        // physics' own fields the race world does not hold
        speed: 30.0,
        rpm: 6000.0,
        ..CarState::default()
    }
}

#[test]
fn each_car_lands_in_its_row() {
    let mut w = RaceWorld::new(3, 1).unwrap();
    let cars: Vec<CarState> = (0..3).map(car).collect();
    write_cars(&cars, &mut w.physics).unwrap();
    let (m, p, l) = (&w.physics.motion.rows, &w.physics.progress.rows, &w.physics.look.rows);
    assert_eq!(m[2].position, [2.0, 0.5, -2.0]);
    assert_eq!(m[1].wheels[3].steer, 0.1 * 3.0);
    assert_eq!(m[0].wheels[0].place, [0.7, 0.3, 1.2]);
    assert_eq!((p[1].lap, p[1].distance_m, p[1].section), (2, 101.0, Some(7)));
    assert_eq!(p[0].section, None);
    assert!(l[2].braking && l[2].light_row == 1 && l[2].shine == 0.5);
    assert_eq!(l[2].shadow_position, [2.0, 0.0, -2.0]);
    assert_eq!(l[0].tires[1].radius_m, 0.3);
}

#[test]
fn a_world_with_other_car_rows_is_refused() {
    let mut w = RaceWorld::new(2, 1).unwrap();
    let cars: Vec<CarState> = (0..3).map(car).collect();
    assert_eq!(
        write_cars(&cars, &mut w.physics),
        Err(WriteError::CarCount { model: 3, world: 2 })
    );
    // nothing written
    assert_eq!(w.physics.motion.rows[0].position, [0.0; 3]);
}
