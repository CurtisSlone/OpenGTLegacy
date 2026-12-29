use crate::settings::ModernGlobals;
use crate::state::ModernPhysics;
use crate::{car, curve, params};
use crate::settings::generations::DEFAULTS_GENERATION;
use crate::settings::{BrakeSize, DamperRange, WallModel};

#[test]
fn defaults_generation_1_is_the_build_before_setup_modern() {
    let mut g = ModernGlobals::default();
    g.apply_defaults_generation(1);
    assert!(
        !g.momentum_consistent
            && g.driven_wheel_mass == 1.0
            && !g.stab_load_split
            && g.damper_range == DamperRange::Gt2
    );
    assert!(!g.active_yaw && !g.transfer_physical && !g.tire_load_flat && g.tire_load_sens == 0.0);
    g.apply_defaults_generation(2);
    assert!(
        g.momentum_consistent
            && g.driven_wheel_mass == 0.0
            && g.stab_load_split
            && g.damper_range == DamperRange::Wide
    );
    assert!(!g.active_yaw && !g.transfer_physical && !g.tire_load_flat && !g.lsd_preload_sum && !g.launch_hold);
    g.apply_defaults_generation(DEFAULTS_GENERATION);
    assert!(
        g.momentum_consistent
            && g.driven_wheel_mass == 0.0
            && g.stab_load_split
            && g.damper_range == DamperRange::Wide
    );
    assert!(
        g.active_yaw
            && g.transfer_physical
            && g.tire_load_flat
            && g.tire_load_sens == 0.2
            && g.lsd_preload_sum
            && g.launch_hold
    );
    assert!(g.viscous_linear == 0.0);
    assert_eq!(g.braked_wheel_mass, 1.0);
    assert_eq!(g.brake_size, BrakeSize::Real);
    assert!(g.brake_balance_step == 0.05 && !g.abs_gain_controller);
    g.apply_defaults_generation(4);
    assert!(g.brake_size == BrakeSize::Real && g.brake_balance_step == 0.0 && g.abs_gain_controller);
    g.apply_defaults_generation(3);
    assert!(g.active_yaw && g.transfer_physical && g.brake_size == BrakeSize::Gt2);
    g.apply_defaults_generation(7);
    assert!(g.ai_recovery && g.ai_reset_pit_face);
    g.apply_defaults_generation(8);
    assert!(g.ai_recovery && !g.ai_reset_pit_face && g.launch_hold && !g.launch_hold_rise);
    g.apply_defaults_generation(9);
    assert!(g.launch_hold && g.launch_hold_rise);
    assert!(!g.grip_envelope && !g.brake_ebd);
    g.apply_defaults_generation(10);
    assert!(g.grip_envelope && g.brake_ebd && g.grip_scale == 1.0);
    g.apply_defaults_generation(11);
    assert!(g.yaw_inertia_gt3 == 0.0 && !g.transfer_gt3 && g.aids == 0.0);
    g.apply_defaults_generation(12);
    assert!(g.yaw_inertia_gt3 > 0.0 && g.transfer_gt3 && g.aids > 0.0 && g.wall_model == WallModel::Rigid);
    assert!(!g.wear_races && g.wear_scale == 1.0 && g.wear_cold == 1.0);
    g.apply_defaults_generation(13);
    assert!(g.yaw_inertia_gt3 > 0.0 && g.transfer_gt3 && g.aids == 0.0);
    assert!(g.wear_races && g.wear_scale == 0.2 && g.wear_cold == 0.2);
    assert!(!g.shift_clutch_idle);
    g.apply_defaults_generation(14);
    assert!(g.shift_clutch_idle && g.wear_races && g.transfer_gt3 && !g.shift_press);
    g.apply_defaults_generation(15);
    assert!(g.shift_clutch_idle && g.shift_press);
}

#[test]
fn the_grip_envelope_lifts_a_light_wheel_on_a_rising_curve() {
    // GT2's stock load curve shape (grip per newton 1.02 to 52 load bytes, 1.155 at 100, 1.115 at 200; G = 1)
    let t = params::TireParams {
        load: curve::Curve::new(vec![(0.0, 0.0), (52.0, 52.0 * 1.02), (100.0, 115.5), (200.0, 223.0)]),
        ..Default::default()
    };
    let mut g = ModernGlobals::default();
    g.tire_load_flat = true;
    g.grip_envelope = false;
    let off = car::flat_mu(&g, &t, 64.0);
    assert!((off - t.load.at(64.0) / 64.0).abs() < 1e-12);
    g.grip_envelope = true;
    // a wheel at 64 bytes takes the 100-byte knot's grip per newton
    assert!((car::flat_mu(&g, &t, 64.0) - 1.155).abs() < 1e-12);
    // above the knot the curve's own value is the largest
    assert!((car::flat_mu(&g, &t, 120.0) - t.load.at(120.0) / 120.0).abs() < 1e-12);
    // a falling curve (the racing compounds' shape) is unchanged
    let f = params::TireParams {
        load: curve::Curve::new(vec![(0.0, 0.0), (52.0, 62.4), (100.0, 117.5), (200.0, 198.0)]),
        ..Default::default()
    };
    assert!((car::flat_mu(&g, &f, 60.0) - f.load.at(60.0) / 60.0).abs() < 1e-12);
}

#[test]
fn the_wide_damper_range_moves_the_low_speed_slope_and_keeps_the_default() {
    // a GT2-shaped curve (Mustang front bound at its default: 7,635 N s/m at rest)
    let c = params::DamperCurve {
        offset: -0.24,
        base: -490.0 * (0.24f64).sqrt() / 0.49,
        gain: 490.0 / 0.49,
    };
    let mut g = ModernGlobals::default();
    g.damper_range = DamperRange::Wide;
    // the default step (position 0) is GT2's curve, bit for bit
    for v in [0.0, 0.01, 0.05, 0.3, 0.7, 1.0] {
        assert_eq!(g.damper_at(&c, 0.0, v), c.at(v));
    }
    // the stiffest step (position +1): x ratio at rest, GT2's curve at the knots
    let v = 1e-4;
    assert!((g.damper_at(&c, 1.0, v) / c.at(v) - g.damper_wide_ratio).abs() < 1e-3);
    assert!((g.damper_at(&c, 1.0, 0.7) / c.at(0.7) - 1.0).abs() < 0.03);
    // the softest (position -1): / ratio at rest
    assert!((g.damper_at(&c, -1.0, v) / c.at(v) - 1.0 / g.damper_wide_ratio).abs() < 1e-3);
    // GT2's range ignores the position
    g.damper_range = DamperRange::Gt2;
    assert_eq!(g.damper_at(&c, 1.0, 0.05), c.at(0.05));
}

#[test]
fn rates_divide_the_clock() {
    for r in [120, 150, 300, 600] {
        let m = ModernPhysics::new(r, 0);
        assert_eq!(3000 % m.rate, 0);
        assert_eq!(m.steps_per_tick(30) * 30, r);
    }
}

#[test]
fn a_rate_that_does_not_divide_the_clock_is_refused() {
    // (here the rate falls back to 120 and the knobs' check reports it)
    assert_eq!(ModernPhysics::new(90, 0).rate, 120);
}

#[test]
fn the_chassis_knob_is_accepted_on_and_refused_off() {
    let mut g = ModernGlobals::default();
    let was = g.clone();
    assert_eq!(g.apply_overrides("chassis=on"), Ok(()));
    assert_eq!(g.apply_overrides("chassis=1"), Ok(()));
    assert_eq!(g, was);
    for off in ["chassis=off", "chassis=0"] {
        let e = g.apply_overrides(off).expect_err("refused");
        assert!(e.contains("chassis") && e.contains("not supported"), "{e}");
    }
    assert!(g.apply_overrides("chassis=maybe").is_err());
}
