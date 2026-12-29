use super::*;

/// A spec past GT2's slots (an import's 9-speed box and 24-point curve; GT2's data never has one) expands
/// without a panic, as a 7-speed and a 16-point curve (#2).
#[test]
fn wide_spec_is_clamped_not_a_panic() {
    let mut spec = RaceSpec::default();
    for t in spec.tires.iter_mut() {
        t.size = cardb::race_spec::TireSize {
            rim_inches: 17,
            width_code: 22,
            profile: cardb::race_spec::Percent(45),
        };
    }
    spec.engine.idle = cardb::race_spec::Rpm10(60);
    spec.engine.redline = cardb::race_spec::Rpm100(70);
    spec.engine.curve_points = 24;
    for i in 0..16 {
        spec.engine.rpm_points[i] = cardb::race_spec::Rpm100(10 + 5 * i as i32);
        spec.engine.torque_points[i] = 3000 + 100 * i as u16;
    }
    spec.gearbox.gear_count = 9;
    spec.gearbox.final_drive = cardb::race_spec::Ratio1000(3500);
    for (i, r) in spec.gearbox.ratios.iter_mut().enumerate() {
        *r = cardb::race_spec::Ratio1000(3500 - 300 * i as i32);
    }
    spec.gearbox.clutch_release = cardb::race_spec::Rpm10(150);
    let (rolling, overlay, tables) = (
        RollingResistance {
            tarmac: 100,
            speed_curve: vec![(0, 4096), (1 << 20, 4096)],
        },
        OverlayTables::default(),
        ClassicTables::default(),
    );
    let cx = SpecContext {
        driver: SpecDriver::Other,
        event_ai_grip: [[0; 2]; 4],
        ai_grip_mix: [0; 4],
        dirt_course: false,
        air_factor: 3276,
        rolling: &rolling,
        overlay: &overlay,
        tables: &tables,
    };
    let mut c = CarSpec::<Classic>::default();
    c.engine = engine_block(&spec);
    assert_eq!(c.engine.torque_curve.points.len(), 16);
    drivetrain(&spec, &cx, &mut c);
    assert_eq!(c.drivetrain.gear_count, 7);
    c.mass.mass.0 = 1200 << 4;
    top_speed_and_brake_term(&cx, &mut c);
    let (b, br) = cardb::engine::engine_block_marked(&spec);
    assert!(br.curve_points_clamped && b.omega.len() == 16);
    spec.engine.curve_points = 0;
    let (b, br) = cardb::engine::engine_block_marked(&spec);
    assert!(br.curve_points_clamped && b.omega.len() == 1);
}

#[test]
fn mass_floor_matches_the_formula() {
    assert_eq!(mass_floor(1560), 1560);
    assert_eq!(mass_floor(900), 900);
    assert_eq!(mass_floor(800), 840);
    assert_eq!(mass_floor(600), 810);
}

#[test]
fn unit_conversions() {
    // brakes: 392 per unit (+ 8v >> 12)
    assert_eq!(n98(66, 3), 392 * 66);
    // kgf.m -> 1/4 N.m: x 39.2
    assert_eq!(kgf_to_q4(10), 392);
    assert_eq!(half(-3), -1);
    assert_eq!(half(3), 1);
}

#[test]
fn tire_radius_of_a_225_45_17() {
    // width code 22 (225 mm), profile 45 %, rim 17 in: width 0.905 m?? the code's width term is (22 x 40960 +
    // 20480) / 1000 = 921 (0.225 m x 4096), sidewall 921 x 45 / 20 = 2072?? / 20 -> the term is the width
    // times the profile in % / 20 (two sidewalls / 1000 cancel): radius = sidewall/2.. as GT2 computes it.
    let (w, s, r) = tire_radius(17, 22, 45);
    assert_eq!(w, 921);
    assert_eq!(s, 921 * 45 / 20);
    assert_eq!(r, s16(s + 17 * 1_040_384 / 20_000));
}

#[test]
fn curve_lookup_interpolates_and_clamps() {
    let x = [0, 10, 20, 30, 40, 50];
    let y = [0, 100, 150, 175, 180, 180];
    assert_eq!(curve_lookup(&x, &y, -5), 0);
    assert_eq!(curve_lookup(&x, &y, 99), 180);
    assert_eq!(curve_lookup(&x, &y, 15), 125);
    assert_eq!(curve_lookup(&x, &y, 30), 175);
    let xs = [0i16, 512, 1024];
    let ys = [0i16, 4096, 2048];
    assert_eq!(curve_s16(&xs, &ys, 256), 2048);
    assert_eq!(lateral_at(&xs, &ys, -256), -2048);
    assert_eq!(lateral_at(&xs, &ys, 2048 - 256), 2048);
}

#[test]
fn damper_fit_zero_when_points_do_not_fit() {
    assert_eq!(damper_fit(0, 1, 2, 3), DamperFit::default());
    assert_eq!(damper_fit(5, 10, 4, 20), DamperFit::default());
}
