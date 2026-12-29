use super::*;

#[test]
fn a_tire_grips_best_in_its_window() {
    assert_eq!(heat_grip(85.0), (1.0, 0));
    assert_eq!(heat_grip(HEAT_AIR), (1.0 - HEAT_LOSS[0], -63));
    assert_eq!(heat_grip(200.0), (1.0 - HEAT_LOSS[1], 127));
    let mut was = 0.0;
    for t in 25..=70 {
        let g = heat_grip(f64::from(t)).0;
        assert!(g > was);
        was = g;
    }
}

#[test]
fn real_size_abs_only_lowers_the_pedal() {
    // a partial pedal below the ceiling is the line pressure on both wheels, whatever their grip
    assert_eq!(pedal_demand(true, 0.4, 0.9), 0.4);
    assert_eq!(pedal_demand(true, 0.4, 0.6), 0.4);
    // at the ceiling the ABS releases, never adds
    assert_eq!(pedal_demand(true, 1.0, 0.7), 0.7);
    assert!(pedal_demand(true, 0.3, 0.2) <= 0.3);
    // GT2: the pedal scales the ceiling (each wheel a share of its own grip)
    assert!((pedal_demand(false, 0.4, 0.9) - 0.36).abs() < 1e-12);
    assert!((pedal_demand(false, 0.4, 0.6) - 0.24).abs() < 1e-12);
    // full pedal: both laws agree
    assert_eq!(pedal_demand(true, 1.0, 0.55), pedal_demand(false, 1.0, 0.55));
    assert_eq!(pedal_demand(true, 0.5, 0.0), 1.0 / 4096.0);
}

#[test]
fn slip_ratio_signs() {
    // wheelspin: negative; braking: positive; equal: zero; faded at low speed
    assert!(slip_ratio(30.0, 20.0, 1.0, 5.56) < 0.0);
    assert!(slip_ratio(10.0, 20.0, 1.0, 5.56) > 0.0);
    assert_eq!(slip_ratio(20.0, 20.0, 1.0, 5.56), 0.0);
    assert!((slip_ratio(0.0, 20.0, 1.0, 5.56) - 1.0).abs() < 1e-12);
    let s = slip_ratio(2.0, 1.0, 1.0, 5.56);
    assert!((s - (-0.5 * 2.0 / 5.56)).abs() < 1e-12);
}

/// A car shaped like the Mustang's numbers (springs, dampers, GT2's inertias), at rest on its static strokes.
fn body_params() -> ModernParams {
    use crate::params::DamperCurve;
    let mut p = ModernParams {
        mass: 1500.0,
        sprung_mass: 1460.0,
        cg_height: 0.5,
        ..Default::default()
    };
    for (a, t) in p.tires.iter_mut().enumerate() {
        t.axle_distance = if a == 0 { 1.2 } else { 1.4 };
        t.half_track = 0.75;
        t.spring_rate = 19_600.0;
        t.anti_roll = 4_900.0;
        t.static_stroke = -0.18;
        t.bump_start = -0.25;
        t.stroke_min = -0.3;
        t.droop = 0.1;
        t.bump_rubber = 100_000.0;
        t.unsprung_weight = 98.0;
        t.bound = DamperCurve {
            offset: -0.24,
            base: -490.0 * (0.24f64).sqrt() / 0.49,
            gain: 490.0 / 0.49,
        };
        t.rebound = t.bound;
    }
    p.pitch_gain = [1.2 / 1432.0, 1.4 / 1432.0];
    p.roll_gain = [0.75 / 600.0, 0.75 / 600.0];
    p
}

#[test]
fn the_linearized_roll_mode_carries_the_linear_bar() {
    use crate::settings::StabModel;
    let p = body_params();
    // k_bar = scale x k_ar per axle; per wheel the roll rate is k + 2 k_bar (d = 2 h phi)
    let lin = ModernGlobals {
        stab_model: StabModel::Linear,
        stab_scale: 1.0,
        ..Default::default()
    };
    let k_roll: f64 = 4.0 * (19_600.0 + 2.0 * 4_900.0) * 0.75 * 0.75;
    let [_, (f_lin, ..)] = p.attitude_modes(&lin);
    let [_, (f_quad, ..)] = p.attitude_modes(&ModernGlobals {
        stab_model: StabModel::Gt2,
        ..lin.clone()
    });
    assert!((f_lin / f_quad - (k_roll / (4.0 * 19_600.0 * 0.5625)).sqrt()).abs() < 1e-9);
}

/// The 2-speed box's coupling slews toward the target-rpm ratio at 0.125 x throttle a second and
/// stays in [floor, 1]; the forward / reverse box never picks a gear above 1.
#[test]
fn cvt_coupling_slews_within_its_floor_and_the_box_has_two_gears() {
    let car = ModernCar {
        gear: 1,
        clutch: ClutchPhase::Engaged,
        engine_omega: 500.0,
        ..Default::default()
    };
    // wheel side 1,000 rad/s, target 3,000 rpm (314 rad/s): goal 0.314; from 0.5 one step of 0.1 s at full throttle
    let s = car.cvt_coupling(0.182, 3000.0, 1.0, 1000.0, 0.1);
    assert!((s - (0.5 - 0.0125)).abs() < 1e-12, "{s}");
    // far below the floor's goal: clamped to the floor
    let car = ModernCar {
        engine_omega: 10.0,
        ..car
    };
    assert_eq!(car.cvt_coupling(0.182, 3000.0, 1.0, 10_000.0, 0.1), 0.182);
    // not engaged: gear 1's ratio
    let car = ModernCar {
        clutch: ClutchPhase::LaunchSlip,
        ..car
    };
    assert_eq!(car.cvt_coupling(0.182, 3000.0, 1.0, 1000.0, 0.1), 1.0);
    let inp = CarInputs {
        throttle: 1.0,
        ..Default::default()
    };
    let car = ModernCar {
        gear: 1,
        ..Default::default()
    };
    assert_eq!(car.gear_fwd_rev(&inp, 50.0), None, "no gear 2");
    let car = ModernCar {
        gear: 0,
        ..Default::default()
    };
    assert_eq!(car.gear_fwd_rev(&inp, 0.0), Some(1));
    let rev = CarInputs {
        gear_request: GearRequest::Reverse,
        ..Default::default()
    };
    let car = ModernCar {
        gear: 1,
        ..Default::default()
    };
    assert_eq!(car.gear_fwd_rev(&rev, 0.0), Some(0));
}

/// A shift button held, let go and pressed again, at every level's step rate: one gear a press; the rule before it: a gear
/// each time the timer ran out.
#[test]
fn one_press_of_a_shift_button_changes_one_gear() {
    use GearRequest::{Down, None as Off, Up};
    let mut p = ModernParams::default();
    p.gearbox.gear_count = 6;
    for rate in [30, 60, 120, 360] {
        let dt = 1.0 / f64::from(rate);
        let run = |press: bool, from: u8, presses: &[(GearRequest, f64)]| -> Vec<u8> {
            let mut car = ModernCar { gear: from, clutch: ClutchPhase::Engaged, ..Default::default() };
            let mut gears = Vec::new();
            for &(gear_request, time) in presses {
                let inp = CarInputs { gear_request, manual: true, throttle: 1.0, ..Default::default() };
                for _ in 0..(time / dt).round() as u32 {
                    car.gear = car.gear_choice(&p, &inp, 30.0, dt, true, press).unwrap_or(car.gear);
                }
                gears.push(car.gear);
            }
            gears
        };
        assert_eq!(run(true, 2, &[(Up, 0.5), (Off, 0.1), (Up, 0.1), (Off, 0.1), (Down, 2.0)]), [3, 3, 4, 4, 3], "{rate} Hz");
        // a switch that bounces: up for less than one of GT2's ticks is the same press
        if rate > 60 {
            let bounce = [(Up, 0.05), (Off, 1.0 / 60.0), (Up, 0.05), (Off, 0.05), (Up, 0.05)];
            assert_eq!(run(true, 2, &bounce), [3, 3, 3, 3, 4], "{rate} Hz");
        }
        assert_eq!(run(false, 1, &[(Up, 0.6)]), [6], "the old rule, {rate} Hz");
    }
}

/// The hybrid box at rest gives the motor's 294 N.m at full throttle (engine off below 3 km/h).
#[test]
fn hybrid_box_gives_the_motor_torque_at_rest() {
    let mut p = ModernParams::default();
    p.gearbox.gear_count = 1;
    p.gearbox.ratios[1] = 3.9;
    p.gearbox.shift_rpm = 4000.0;
    p.engine.rev_limit_rpm = 4500.0;
    p.engine.inertia = 0.2;
    p.engine.torque = Curve::new(vec![(0.0, 50.0), (500.0, 100.0)]);
    let mut car = ModernCar {
        gear: 1,
        ..Default::default()
    };
    let g = ModernGlobals::default();
    let (t, _) = car.hybrid_box(&p, &g, 1.0, 0.0, 1.0 / 120.0);
    assert!((t - 294.0).abs() < 1e-9, "{t}");
    assert_eq!(car.engine_omega, 0.0, "the engine stays off at rest");
    // at 50 km/h the schedule asks for engine speed and the engine starts
    let (_, out) = car.hybrid_box(&p, &g, 1.0, 50.0 / 3.6, 1.0 / 120.0);
    assert!(out > 0.0 && car.engine_omega > 0.0);
}
