use super::*;
use classic_core::units::{SpeedQ12, Unproven};

fn synthetic_tables() -> ClassicTables {
    let atan = (0..=4096)
        .map(|i| ((i as f64 / 4096.0).atan() / core::f64::consts::TAU * 4096.0).round() as i16)
        .collect();
    let sine = (0..5120)
        .map(|i| ((i as f64 / 4096.0 * core::f64::consts::TAU).sin() * 4096.0).round() as i16)
        .collect();
    ClassicTables {
        sine,
        atan,
        atan_mirror: [-1, 0, 0, -1, 0, -1, -1, 0],
        atan_base: [1024, 0, -1024, 0, 1024, 2048, -1024, -2048],
    }
}

#[test]
fn slip_direction_fade_bands() {
    let t = synthetic_tables();
    let mut s = Suspension::<Classic>::default();
    let mut tires = TireState::default();
    // 0.5 km/h: no fade, no direction; 5 km/h: the ramp; 20 km/h: full
    for (v, fade) in [
        (569, 0),
        (
            5689,
            ((isqrt((5689 * 5689) >> 12, 6).unwrap() * 1638 - 1_864_044) as u32 >> 12) as i32,
        ),
        (22756, 4096),
    ] {
        s.patch_velocity_long.0[0] = SpeedQ12(v);
        slip_direction(&s, &t, &mut tires);
        assert_eq!(tires.slide_fade.0[0], Q12(fade), "{v}");
    }
    let _ = Unproven(0);
}

#[test]
fn slip_ratio_drive_and_brake() {
    let t = synthetic_tables();
    let mut s = Suspension::<Classic>::default();
    s.load_speed_factor.0 = [Q12(4096); 4];
    s.patch_velocity_long.0 = [SpeedQ12(40960); 4];
    let mut spin = WheelSpin::<Classic>::default();
    spin.spin_speed.0 = [SpeedQ12(45056), SpeedQ12(36864), SpeedQ12(40960), SpeedQ12(0)];
    let ws = WheelSteer::<Classic>::default();
    let mut tires = TireState::default();
    slip_ratio(&s, &spin, &ws, &t, &mut tires);
    // spinning 10 % faster: drive side, ratio (d - s) / s
    assert_eq!(tires.slip_side.0[0], SlipSide::Drive);
    assert_eq!(tires.slip_ratio.0[0], Q12(((-4096i64 << 12) / 45056) as i32));
    // 10 % slower: brake side, over the ground speed
    assert_eq!(tires.slip_side.0[1], SlipSide::Brake);
    assert_eq!(tires.slip_ratio.0[1], Q12(((4096i64 << 12) / 40960) as i32));
    assert_eq!(tires.slip_ratio.0[2], Q12(0));
    // a stopped wheel on a moving car: |spin| <= 70, spin < ground: locked (1)
    assert_eq!((tires.slip_ratio.0[3], tires.slip_sign.0[3]), (Q12(4096), -1));
}

#[test]
fn lateral_curve_folds_the_quadrants() {
    use classic_core::units::Curve;
    let mut t = AxleTire::<Classic>::default();
    t.lateral = Curve {
        points: vec![(Ang4096(0), Q12(0)), (Ang4096(1024), Q12(1024))],
    };
    assert_eq!(lateral_curve(&t, 300), 300);
    assert_eq!(lateral_curve(&t, -300), -300);
    // past 90 degrees the angle folds back toward 180
    assert_eq!(lateral_curve(&t, 1500), 2048 - 1500);
    assert_eq!(lateral_curve(&t, -1500), -(2048 - 1500));
}

#[test]
fn wear_grip_regions() {
    let w = TireWearRules {
        max_wear: 800_000,
        loss_at_max: 983,
        low_grip_threshold: 3727,
        new_tire_start: -20000,
        cold_loss: 409,
        knee: 700_000,
        loss_at_knee: 491,
    };
    let mut t = TireState::<Classic>::default();
    t.wear.0 = [900_000, 750_000, 350_000, -10_000];
    wear_grip(&w, &mut t);
    assert_eq!(
        (t.wear_grip.0[0], t.wear_gauge.0[0], t.wear.0[0]),
        (Q12(4096 - 983), 127, 800_000)
    );
    let q = ((50_000i64 << 12) / 100_000) as i32;
    assert_eq!(t.wear_grip.0[1], Q12(4096 - mul12_floor(q, 983 - 491) - 491));
    assert_eq!(t.wear_gauge.0[1], ((q >> 6) + 64) as i8);
    assert_eq!(t.wear_grip.0[2], Q12(4096 - mul12_floor(491, 2048)));
    assert_eq!(t.wear_grip.0[3], Q12(4096 - mul12_floor(409, 2048)));
    assert_eq!(t.wear_gauge.0[3], -32);
}

#[test]
fn long_forces_pick_the_side() {
    let mut t = TireState::<Classic>::default();
    t.grip.0 = [ForceQ4(8192); 4];
    t.slip_sign.0 = [1, -1, 1, 1];
    t.slip_side.0 = [SlipSide::Drive, SlipSide::Drive, SlipSide::Brake, SlipSide::Brake];
    let mut s = Suspension::<Classic>::default();
    s.load_speed_factor.0 = [Q12(2048); 4];
    let (d, b) = long_forces(&[2048; 4], &s, &mut t);
    assert_eq!(t.long_force_drive.0[0], ForceQ4(4096));
    assert_eq!(t.long_force_drive.0[1], ForceQ4(-4096));
    assert_eq!(
        (t.long_force_drive.0[2], t.long_force_brake.0[2]),
        (ForceQ4(0), ForceQ4(4096))
    );
    assert_eq!((d[0], b[0], d[2], b[2]), (2048, 0, 0, 2048));
}

#[test]
fn wheel_angles_ackermann_toe() {
    let mut spec = CarSpec::<Classic>::default();
    spec.steering.ackermann = [4992, 3424];
    spec.alignment.toe.0 = [2, -1];
    let mut ws = WheelSteer::default();
    wheel_angles(&spec, Ang4096(200), 0, &Default::default(), &mut ws);
    assert_eq!(
        ws.yaw.0,
        [
            Ang4096(((200i32 * 4992 >> 12) - 2) as i16),
            Ang4096(((200i32 * 3424 >> 12) + 2) as i16),
            Ang4096(1),
            Ang4096(-1)
        ]
    );
    wheel_angles(&spec, Ang4096(-200), 0, &Default::default(), &mut ws);
    assert_eq!(ws.yaw.0[0], Ang4096((-(200i32 * 3424 >> 12) - 2) as i16));
}
