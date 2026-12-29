use super::*;
use classic_core::units::{EngineSpeedQ12, SpeedQ12};

#[test]
fn time_step_formulas() {
    let mut dt = CarDt::default();
    time_step(&TimeScale(Q12(4096)), TickRate::CLASSIC, &mut dt);
    assert_eq!((dt.dt.0, dt.inv_dt), (2184, 30 << 12));
    time_step(&TimeScale(Q12(3072)), TickRate::CLASSIC, &mut dt);
    assert_eq!((dt.dt.0, dt.inv_dt), (2184 * 3072 >> 12, (30 << 24) / 3072));
    // the unseen zero scale: the reciprocal is the MIPS quotient of a division by zero
    time_step(&TimeScale(Q12(0)), TickRate::CLASSIC, &mut dt);
    assert_eq!((dt.dt.0, dt.inv_dt), (0, -1));
}

#[test]
fn aero_drag_and_draft() {
    let mut spec = CarSpec::<Classic>::default();
    spec.aero.drag_coef = 1000;
    spec.aero.downforce_coef.0 = [400, 800];
    let body = RigidBody::<Classic> {
        speed: SpeedQ12(40960 * 4),
        ..Default::default()
    };
    let constants = PhysicsConstants {
        slipstream_floor: Q12(1024),
        ..Default::default()
    };
    let mut su = Surroundings::<Classic> {
        draft_input: Q12(4096),
        draft_factor: Q12(4000),
        ..Default::default()
    };
    let mut out = AeroForces::default();
    aero(&spec, &body, Dt1616(2184), &constants, &mut su, &mut out);
    // 4000 + (4096 * 2184 >> 16) = 4136 -> capped
    assert_eq!(su.draft_factor, Q12(4096));
    let v = 40960 * 4;
    let q = ((v >> 5) * (v >> 5)) >> 12;
    let k = (1024 * q) >> 12;
    assert_eq!(out.drag, ForceQ4(-((1000 * k) >> 12)));
    assert_eq!(out.downforce[1], ForceQ4((800 * k) >> 12));
    // decay without an input
    su.draft_input = Q12(0);
    aero(&spec, &body, Dt1616(2184), &constants, &mut su, &mut out);
    assert_eq!(su.draft_factor, Q12(4096 - (2184 >> 6)));
}

#[test]
fn torque_lookup_reads_the_curve() {
    let mut spec = CarSpec::<Classic>::default();
    spec.engine.torque_curve.points = vec![
        (EngineSpeedQ12(0), TorqueQ4(100)),
        (EngineSpeedQ12(4096), TorqueQ4(300)),
    ];
    spec.engine.friction = -8192;
    let mut pt = Powertrain::<Classic> {
        engine_speed: EngineSpeedQ12(2048),
        ..Default::default()
    };
    torque_lookup(&spec, &mut pt);
    assert_eq!(pt.engine_torque, TorqueQ4(200));
    assert_eq!(pt.engine_friction, TorqueQ4(-4096));
}
