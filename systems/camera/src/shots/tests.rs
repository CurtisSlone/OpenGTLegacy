use super::*;
use crate::rows::PathPoint;

fn car(position: V3) -> Subject {
    Subject { position, axes: math::IDENTITY, lap: 1, distance_m: 0.0, place: 1, radius_m: 2.0, half_width_m: 0.9 }
}

fn one(point: V3) -> Path {
    Path::Linear(vec![PathPoint { length: 0.0, point }])
}

#[test]
fn tracking_holds_the_cars_size_and_clamps_in_gt2s_order() {
    let p = one([0.0, AIM_UP_M, 0.0]);
    // 100 m away: fill 0.5 x 100 / 2 = 25
    assert_eq!(tracking(40.0, 1.0, 0.5, &p, 0.0, [100.0, 0.0, 0.0], 2.0).focal, 25.0);
    assert_eq!(tracking(20.0, 1.0, 0.5, &p, 0.0, [100.0, 0.0, 0.0], 2.0).focal, 20.0);
    assert_eq!(tracking(40.0, 30.0, 0.5, &p, 0.0, [100.0, 0.0, 0.0], 2.0).focal, 30.0);
    // swapped bounds: above the first one gives the first one
    assert_eq!(tracking(10.0, 30.0, 0.5, &p, 0.0, [100.0, 0.0, 0.0], 2.0).focal, 10.0);
    // no radius: the upper bound
    assert_eq!(tracking(40.0, 1.0, 0.5, &p, 0.0, [100.0, 0.0, 0.0], 0.0).focal, 40.0);
}

#[test]
fn follow_aims_above_the_car_and_zooms_with_progress() {
    let v = follow([2.0, 4.0], &one([0.0, 0.0, 10.0]), 0.25, [0.0, -AIM_UP_M, 0.0]);
    assert_eq!(v.focal, 2.5);
    // looking along -z: back is +z
    assert_eq!([v.axes[0][2], v.axes[1][2], v.axes[2][2]], [0.0, 0.0, 1.0]);
    assert!((v.fov_y() - 2.0 * (0.75f64 / 2.5).atan()).abs() < 1e-15);
}

#[test]
fn mounts_sit_on_the_car() {
    let c = car([10.0, 1.0, -5.0]);
    let incar = Mount { offset: [0.0, 0.8, 0.0], inside: true, ..Mount::default() };
    let v = on_board(&incar, 0.3, &c, 1.35);
    assert_eq!((v.eye, v.axes), ([10.0, 1.8, -5.0], math::IDENTITY));
    let left = Mount { offset: [0.0, 0.4, 0.0], side: Side::Left, ..Mount::default() };
    assert_eq!(on_board(&left, 0.3, &c, 1.35).eye, [10.0 - 1.2, 1.4, -5.0]);
    // a level mount ignores the car's turn
    let turned = Subject { axes: math::euler(1.0, 0.2, 0.1), ..c };
    let over = Mount { offset: [0.0, 15.0, 0.0], level: true, ..Mount::default() };
    assert_eq!(on_board(&over, 0.3, &turned, 1.35).eye, [10.0, 16.0, -5.0]);
    let m = Mount::from_units([0, 52429, 0], [1024, 0, 0], [0, -2048, 0], 1.0 / 65536.0, 4096.0);
    assert!((m.offset[1] - 0.8).abs() < 1e-5 && (m.turn[0] - core::f64::consts::FRAC_PI_2).abs() < 1e-12);
    assert!((m.tilt[1] + core::f64::consts::PI).abs() < 1e-12);
}

#[test]
fn chase_sits_behind_and_the_lag_settles() {
    let c = car([0.0; 3]);
    let v = chase(ChaseOffset { up_m: 1.8, back_m: 5.4 }, &c, 0.0, 0.0, 1.35);
    assert_eq!(v.eye, [0.0, 1.8, 5.4]);
    // a quarter turn of the car: the camera trails at first and is behind it again after a few seconds
    let g = LagGains::default();
    let mut lag = Lag::settled(0.0, 0.0);
    let target = core::f64::consts::FRAC_PI_2;
    lag.step(&g, target, 0.0, 1.0 / 30.0);
    assert!(lag.yaw_lag > 1.5 && lag.yaw_lag < target);
    for _ in 0..150 {
        lag.step(&g, target, 0.0, 1.0 / 30.0);
    }
    assert!(lag.yaw_lag.abs() < 1e-3 && lag.pitch_lag == 0.0);
}
