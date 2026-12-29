use super::*;
use crate::settings::generations::DEFAULTS_GENERATION;
use crate::settings::{BrakeSize, ModernGlobals};

/// A 1,200 kg car on GT2-like brakes (front 4,508 N.m, rear 3,332 N.m per wheel: bytes 46 / 34) and a linear
/// tire (mu 1.2, the brake curve's peak 1.0 at slip 0.1).
fn car(mu: f64) -> ModernParams {
    let mut p = ModernParams {
        mass: 1200.0,
        sprung_mass: 1160.0,
        cg_height: 0.45,
        front_weight: 0.55,
        ..Default::default()
    };
    for (a, t) in p.tires.iter_mut().enumerate() {
        t.axle_distance = if a == 0 { 1.1 } else { 1.4 };
        t.sprung_weight = 1160.0 * G * if a == 0 { 0.55 } else { 0.45 };
        t.unsprung_weight = 98.0;
        t.radius = 0.3;
        t.load = Curve::new(vec![(0.0, 0.0), (20_000.0, 20_000.0 * mu)]);
        t.camber = Curve::new(vec![(0.0, 1.0), (1.0, 1.0)]);
        t.long_a = Curve::new(vec![(0.0, 0.0), (0.1, 1.0), (1.0, 0.8)]);
        t.peak_slip_brake = 0.1;
        t.brake_torque = if a == 0 { 46.0 * 98.0 } else { 34.0 * 98.0 };
        t.abs_gain = 12.0;
    }
    p
}

fn globals() -> ModernGlobals {
    let mut g = ModernGlobals::default();
    g.apply_defaults_generation(DEFAULTS_GENERATION);
    g.tire_load_flat = false;
    g.tire_load_sens = 0.0;
    g.transfer_physical = false;
    g
}

#[test]
fn brake_capacity_keeps_gt2s_balance_and_covers_both_axles() {
    let g = globals();
    assert_eq!(g.brake_size, BrakeSize::Real);
    let p = car(1.2);
    let s = p.brake_sizing(&g);
    // the stop at the limit: mu g
    assert!((s.decel / G - 1.2).abs() < 1e-3, "decel {}", s.decel / G);
    // the transfer moves load to the front: m_s H a / L / 2 per wheel
    let dn = 1160.0 * 0.45 * s.decel / 2.5 / 2.0;
    assert!((s.load[0] - (1160.0 * G * 0.55 / 2.0 + 98.0 + dn)).abs() < 1.0);
    // one scale for both axles, set by the axle that needs the most
    assert!(s.scale < 1.0 && s.scale > 0.2, "scale {}", s.scale);
    assert!((s.capacity[0] / s.capacity[1] - 46.0 / 34.0).abs() < 1e-9);
    for a in 0..2 {
        assert!(s.capacity[a] >= g.brake_size_margin * s.need[a] - 1e-6);
    }
    let tight = (0..2).map(|a| s.capacity[a] / s.need[a]).fold(f64::INFINITY, f64::min);
    assert!((tight - g.brake_size_margin).abs() < 1e-9);
}

#[test]
fn brake_capacity_never_exceeds_gt2s_torque() {
    // a grip so high that GT2's torque is below the need: GT2's torque stays (no braking gained or lost)
    let g = globals();
    let s = car(4.0).brake_sizing(&g);
    assert_eq!(s.scale, 1.0);
    assert_eq!(s.capacity, [46.0 * 98.0, 34.0 * 98.0]);
}

#[test]
fn the_balance_knob_moves_one_axle() {
    let mut g = globals();
    let mut p = car(1.2);
    p.tires[1].abs_gain = 15.0; // rear 3 steps up
    g.brake_balance_step = 0.0;
    let off = p.brake_sizing(&g);
    g.brake_balance_step = 0.05;
    let on = p.brake_sizing(&g);
    assert!((on.gt2[1] / off.gt2[1] - 1.15).abs() < 1e-9 && on.gt2[0] == off.gt2[0]);
}
