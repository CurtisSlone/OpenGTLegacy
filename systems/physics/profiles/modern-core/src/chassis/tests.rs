use super::*;
use crate::params::DamperCurve;

/// A car shaped like the Mustang's numbers on its static strokes, the ground at 0.
fn car_params() -> ModernParams {
    let mut p = ModernParams {
        mass: 1500.0,
        sprung_mass: 1460.0,
        cg_height: 0.5,
        front_weight: 0.5,
        ..Default::default()
    };
    for t in p.tires.iter_mut() {
        // equal levers: the static strokes (half each axle's sprung weight) balance the pitch moments
        t.axle_distance = 1.3;
        t.half_track = 0.75;
        t.spring_rate = 19_600.0;
        t.anti_roll = 4_900.0;
        t.static_stroke = -1460.0 * G / 4.0 / 19_600.0;
        t.bump_start = -0.25;
        t.stroke_min = -0.3;
        t.droop = 0.1;
        t.bump_rubber = 100_000.0;
        t.unsprung_weight = 98.0;
        t.ride_height = 0.3;
        t.bound = DamperCurve {
            offset: -0.24,
            base: -490.0 * (0.24f64).sqrt() / 0.49,
            gain: 490.0 / 0.49,
        };
        t.rebound = t.bound;
    }
    p.pitch_gain = [1.3 / 1432.0, 1.3 / 1432.0];
    p.roll_gain = [0.75 / 600.0, 0.75 / 600.0];
    p
}

#[test]
fn a_car_at_rest_stands_on_its_static_strokes() {
    let p = car_params();
    let g = ModernGlobals::default();
    let mut c = ModernCar {
        pos: [0.0, 0.0, 0.3],
        ..Default::default()
    };
    let dt = 1.0 / 120.0;
    for _ in 0..1200 {
        c.chassis_step(&p, &g, dt, false, &[0.0; 4], &[0.0; 4]);
    }
    let sum: f64 = c.load.iter().sum();
    let weight = (1460.0 + 4.0 * 10.0) * G;
    assert!(!c.airborne);
    assert!((sum - weight).abs() < 0.01 * weight, "loads {sum} vs weight {weight}");
    assert!((c.pos[2] - 0.3).abs() < 0.01, "ride {}", c.pos[2]);
    assert!(c.chassis.pitch_w.abs() < 0.01 && c.chassis.roll_w.abs() < 1e-9);
}

#[test]
fn cornering_rolls_the_body_and_moves_the_load_outward() {
    let p = car_params();
    // GT2's transfer (defaults generation 2: `transfer_physical` off)
    let mut g = ModernGlobals::default();
    g.apply_defaults_generation(2);
    // a left turn at 5 m/s^2: the left side lifts (roll > 0), the right wheels carry more
    let mut c = ModernCar {
        pos: [0.0, 0.0, 0.3],
        accel: [0.0, 5.0],
        ..Default::default()
    };
    for _ in 0..1200 {
        c.chassis_step(&p, &g, 1.0 / 120.0, false, &[0.0; 4], &[0.0; 4]);
    }
    assert!(c.roll > 0.005, "roll {}", c.roll);
    assert!(
        c.load[1] > c.load[0] + 500.0 && c.load[3] > c.load[2] + 500.0,
        "{:?}",
        c.load
    );
    // GT2's heave along the body's up: the rolled body is pushed outward (to the right, -left)
    let out = c.chassis_step(&p, &g, 1.0 / 120.0, false, &[0.0; 4], &[0.0; 4]);
    assert!(out.support[1] < -0.05, "{:?}", out.support);
}

#[test]
fn high_above_the_road_the_wheels_hang_and_the_car_falls() {
    let p = car_params();
    let g = ModernGlobals::default();
    let mut c = ModernCar {
        pos: [0.0, 0.0, 2.0],
        ..Default::default()
    };
    c.chassis_step(&p, &g, 1.0 / 120.0, false, &[0.0; 4], &[0.0; 4]);
    assert!(c.airborne);
    assert_eq!(c.load, [0.0; 4]);
    assert!(c.vel[2] < 0.0);
    // landing: it comes down onto its springs and stays on the road (bottoming lifts it out of the stroke minimum)
    for _ in 0..600 {
        c.chassis_step(&p, &g, 1.0 / 120.0, false, &[0.0; 4], &[0.0; 4]);
    }
    assert!(!c.airborne && c.pos[2] > 0.0, "{} {}", c.airborne, c.pos[2]);
}

#[test]
fn the_physical_transfer_moves_the_real_sized_load_and_keeps_the_roll() {
    // a left turn at 5 m/s^2 with GT2's H 0.15 m; the physical heights h_s 0.5 m, roll centers
    // 0.05 / 0.10 m: the total lateral transfer is (m_s h_s + m_u r) a / t (equal tracks), the body's roll is GT2's
    let mut p = car_params();
    p.cg_height = 0.15;
    p.mean_ride = 0.3;
    p.body_height = 0.3 + (0.5 - 0.3) / 0.30;
    for t in p.tires.iter_mut() {
        t.sprung_weight = 1460.0 * G / 2.0;
        t.radius = 0.3;
    }
    // base = GT2's transfer (defaults generation 2); phys = only `transfer_physical` on top of it
    let mut base = ModernGlobals::default();
    base.apply_defaults_generation(2);
    let phys = ModernGlobals {
        transfer_physical: true,
        transfer_rc_front: 0.05 / 0.3,
        transfer_rc_rear: 0.10 / 0.3,
        ..base.clone()
    };
    let (hs, rc) = p.physical_heights(&phys);
    assert!(
        (hs - 0.5).abs() < 1e-9 && (rc[0] - 0.05).abs() < 1e-9 && (rc[1] - 0.10).abs() < 1e-9,
        "{hs} {rc:?}"
    );
    let run = |g: &ModernGlobals| {
        let mut c = ModernCar {
            pos: [0.0, 0.0, 0.3],
            accel: [0.0, 5.0],
            ..Default::default()
        };
        for _ in 0..2400 {
            c.chassis_step(&p, g, 1.0 / 120.0, false, &[0.0; 4], &[0.0; 4]);
        }
        c
    };
    let (a, b) = (run(&base), run(&phys));
    assert!(
        (a.roll - b.roll).abs() < 1e-12,
        "the body rolls as GT2's: {} {}",
        a.roll,
        b.roll
    );
    let dn = |c: &ModernCar| ((c.load[1] - c.load[0]) + (c.load[3] - c.load[2])) / 2.0;
    let want = (1460.0 * 0.5 + 4.0 * 10.0 * 0.3) * 5.0 / 1.5;
    assert!((dn(&b) - want).abs() < 0.03 * want, "transfer {} vs {want}", dn(&b));
    assert!(dn(&b) > 2.5 * dn(&a), "{} {}", dn(&b), dn(&a));
    // the loads' sum is unchanged; with the knob off nothing is added
    let sum = |c: &ModernCar| c.load.iter().sum::<f64>();
    assert!((sum(&a) - sum(&b)).abs() < 1e-6 * sum(&a));
    let ex = p.transfer_extra(&phys, [2.0, 0.0], 0.0, false);
    assert!(
        ex[0] < 0.0 && ex[0] == ex[1] && ex[2] == -ex[0] && ex[3] == ex[2],
        "{ex:?}"
    );
}
