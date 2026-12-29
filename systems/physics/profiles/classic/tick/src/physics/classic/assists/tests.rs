use super::*;
use classic_core::units::{ForceQ4, SpeedQ12, TorqueQ4};

#[test]
fn tcs_relief_formula() {
    assert_eq!(tcs_relief(500, 4096, 1024), 4096);
    assert_eq!(tcs_relief(-2048, 4096, 1024), 4096 - 1024);
    assert_eq!(tcs_relief(9000, 8192, 0), 0);
}

#[test]
fn abs_scales_by_the_slip_past_the_target() {
    let mut spec = CarSpec::<Classic>::default();
    spec.tires.0[0].peak_slip_brake = Q12(600);
    spec.tires.0[1].peak_slip_brake = Q12(600);
    spec.brakes.abs_gain.0 = [Q12(12 * 4096), Q12(12 * 4096)];
    spec.brakes.radius_ratio.0 = [8, 8];
    let body = RigidBody::<Classic>::default();
    let mut susp = Suspension::<Classic>::default();
    susp.load_speed_factor.0 = [Q12(4096); 4];
    let mut tires = TireState::<Classic>::default();
    tires.grip.0 = [ForceQ4(4096 * 600); 4];
    tires.slip_ratio.0 = [Q12(600), Q12(700), Q12(0), Q12(4000)];
    let constants = PhysicsConstants {
        abs_understeer_percent: 100,
        ..Default::default()
    };
    let mut d = [PedalQ12(4096); 4];
    abs_asc(
        &spec,
        &body,
        &susp,
        &tires,
        &AssistMeasures::default(),
        &constants,
        0,
        0,
        &mut d,
    );
    // at the target: the torque cap only (grip x ratio >> 12 = 4800 -> 1)
    assert_eq!(d[0], PedalQ12(4096));
    // 100 past the target with gain 12: 1 - 1200 / 4096
    let k = (4800 * (4096 - ((100 * 12 * 4096) >> 12))) >> 12;
    assert_eq!(d[1], PedalQ12(k.min(4096) as i16));
    // far past: released to the floor 1
    assert_eq!(d[3], PedalQ12(1));
}

#[test]
fn measures_understeer_share() {
    let atan = (0..=4096)
        .map(|i| ((i as f64 / 4096.0).atan() / core::f64::consts::TAU * 4096.0).round() as i16)
        .collect();
    let sine = (0..5120)
        .map(|i| ((i as f64 / 4096.0 * core::f64::consts::TAU).sin() * 4096.0).round() as i16)
        .collect();
    let t = ClassicTables {
        sine,
        atan,
        atan_mirror: [-1, 0, 0, -1, 0, -1, -1, 0],
        atan_base: [1024, 0, -1024, 0, 1024, 2048, -1024, -2048],
    };
    let mut spec = CarSpec::<Classic>::default();
    spec.geometry.wheelbase = classic_core::units::PhysLen(10240);
    let mut body = RigidBody::<Classic> {
        speed: SpeedQ12(81920),
        ..Default::default()
    };
    // the kinematic yaw rate of steering 100 at 20 m/s on a 2.5 m wheelbase; half of it -> share 0.5
    let kin = div64(
        (mul12_floor(81920, t.sin(100)) as i64) << 12,
        ((10240 * 25736) >> 12) as i64,
    ) as i32;
    body.yaw_rate = classic_core::units::YawRate128((kin << 7) / 2);
    let m = measures(&spec, &body, 100, &t);
    assert!((m.understeer.0 - 2048).abs() <= 1, "{:?}", m.understeer);
    assert_eq!(m.slide, Q12(0));
    // not moving forward: no measures
    body.speed = SpeedQ12(0);
    assert_eq!(measures(&spec, &body, 100, &t), AssistMeasures::default());
}

#[test]
fn tcs_cuts_on_wheelspin() {
    let mut spec = CarSpec::<Classic>::default();
    spec.drivetrain.drive = DriveCode::Rear;
    spec.tires.0[1].peak_slip_drive = Q12(-400);
    let pt = Powertrain::<Classic> {
        clutch: ClutchPhase::Engaged,
        engine_torque: TorqueQ4(100),
        ..Default::default()
    };
    let mut susp = Suspension::<Classic>::default();
    susp.load.0 = [ForceQ4(1); 4];
    let mut tires = TireState::<Classic>::default();
    tires.slip_ratio.0 = [Q12(0), Q12(0), Q12(-800), Q12(-300)];
    let mut thr = PedalQ12(4096);
    traction_control(&spec, &pt, &susp, &tires, 4096, 4096, 0, &mut thr);
    assert_eq!(thr, PedalQ12((4096 - 400) as i16));
    let _ = SpeedQ12(0);
}
