use super::*;
use crate::components::spec::BoostStage;
use classic_core::units::{Rpm, TorqueQ4};

#[test]
fn clutch_slip_gain_formula() {
    assert_eq!(clutch_slip_gain(0), 0x1000);
    assert_eq!(clutch_slip_gain(-(0x8555 + 4096)), 0x1000 + 30);
    assert_eq!(clutch_slip_gain(i32::MAX), 0x1200);
}

#[test]
fn limiter_cuts_at_the_limit_and_returns_500_below() {
    let mut spec = CarSpec::<Classic>::default();
    spec.engine.rev_limit = Rpm(8000);
    let mut pt = Powertrain::<Classic> {
        engine_torque: TorqueQ4(1000),
        engine_friction: TorqueQ4(-200),
        rpm: Rpm(7999),
        ..Default::default()
    };
    assert_eq!(engine_limiter(&spec, &mut pt, 4096), 800 + 200);
    pt.rpm = Rpm(8000);
    assert_eq!(engine_limiter(&spec, &mut pt, 4096), 200);
    pt.rpm = Rpm(7600);
    assert_eq!(engine_limiter(&spec, &mut pt, 4096), 200);
    pt.rpm = Rpm(7499);
    assert_eq!(engine_limiter(&spec, &mut pt, 4096), 1000);
}

#[test]
fn turbo_cap_shape() {
    let st = BoostStage::<Classic> {
        rpm: Rpm(4000),
        boost: BoostQ12(2048),
        b: BoostQ12(0),
        curvature: 0,
        kind: 0,
    };
    let t = TurboSpec {
        gauge_max: BoostQ12(1024),
        stages: [st, BoostStage::default()],
    };
    // at the stage rpm: full stage boost, capped by the gauge maximum
    assert_eq!(turbo_cap(&t, 4000, 0), 4096 + 1024);
    // beyond 3x the stage rpm: none
    assert_eq!(turbo_cap(&t, 12000, 0), 4096);
}

#[test]
fn half_truncates() {
    for x in [0, 1, -1, 7, -7, i32::MIN] {
        assert_eq!(half(x), x.wrapping_div(2));
    }
}
