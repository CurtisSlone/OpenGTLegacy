use ovol::models::records::gt2_rows as r;

use super::*;

#[test]
fn pin_sets_the_whole_range_and_widen_keeps_the_rest() {
    let mut su = r::DbSuspension::default();
    (su.ride_min_f, su.ride_max_f, su.ride_f) = (100, 140, 120);
    (su.ride_min_r, su.ride_max_r, su.ride_r) = (100, 140, 120);
    ride(&mut su, 0, 90, Hold::Pin);
    ride(&mut su, 1, 150, Hold::Widen);
    assert_eq!((su.ride_min_f, su.ride_max_f, su.ride_f), (90, 90, 90));
    assert_eq!((su.ride_min_r, su.ride_max_r, su.ride_r), (100, 150, 150));
    camber(&mut su, 1, 12, Hold::Pin);
    spring(&mut su, 0, 30, Hold::Widen);
    assert_eq!((su.camber_min_r, su.camber_max_r, su.camber_r, su.camber_f), (12, 12, 12, 0));
    assert_eq!((su.spring_min_f, su.spring_max_f, su.spring_f, su.spring_r), (0, 30, 30, 0));
    let mut rm = r::DbRacingModify::default();
    downforce(&mut rm, 1, 26, Hold::Pin);
    assert_eq!((rm.cl_r_min, rm.cl_r_max, rm.cl_r, rm.cl_f), (26, 26, 26, 0));
}

#[test]
fn the_curve_fills_or_keeps_the_slots_past_its_points() {
    let mut e = r::DbEngine::default();
    (e.rpm2, e.torque2, e.rpm15) = (7, 70, 9);
    curve(&mut e, &[(10, 1000), (40, 2000)], None);
    assert_eq!((e.rpm0, e.torque1, e.rpm2, e.torque2, e.rpm15, e.n_points), (10, 2000, 7, 70, 9, 2));
    curve(&mut e, &[(20, 500)], Some((255, 0xFFFF)));
    assert_eq!((e.rpm0, e.torque0, e.rpm1, e.torque1, e.torque15, e.n_points), (20, 500, 255, 0xFFFF, 0xFFFF, 1));
}

#[test]
fn the_ratios_keep_seven_forward_gears() {
    let mut g = r::DbGear::default();
    ratios(&mut g, 3100, &[3000, 2000, 1500]);
    assert_eq!((g.ratio0, g.ratio1, g.ratio3, g.ratio4, g.ratio7), (3100, 3000, 1500, 0xFFFF, 0xFFFF));
    ratios(&mut g, 0xFFFF, &[8, 7, 6, 5, 4, 3, 2, 1]);
    assert_eq!((g.ratio0, g.ratio1, g.ratio7), (0xFFFF, 8, 2));
    final_drive(&mut g, 4100);
    assert_eq!((g.final_min, g.final_max, g.final_default), (4100, 4100, 4100));
}

#[test]
fn the_center_split_is_the_specs_only_on_4wd() {
    let mut dt = r::DbDrivetrain { center_split: 40, ..Default::default() };
    center_split(&mut dt, 2, None);
    assert_eq!(dt.center_split, 40);
    center_split(&mut dt, 2, Some(0.3));
    assert_eq!(dt.center_split, 30);
    center_split(&mut dt, 0, Some(0.3));
    assert_eq!(dt.center_split, 255);
}

#[test]
fn stock_dampers_are_one_step_rows() {
    let mut su = r::DbSuspension::default();
    let d = |lo: f64, hi: f64| Damper { low_speed_mps: 0.3, low_force_n: lo, high_speed_mps: 0.7, high_force_n: hi };
    stock_dampers(&mut su, [d(490.0, 980.0), d(49.0, 98.0), d(147.0, 196.0), d(245.0, 294.0)]);
    let rows = fields::dampers(&su);
    assert_eq!((rows[0].steps, rows[0].low.min, rows[0].low.max, rows[0].low.default), (1, 10, 10, 1));
    assert_eq!((rows[0].high.min, rows[0].high.max, rows[0].high.default), (20, 20, 1));
    assert_eq!((rows[1].low.min, rows[2].high.max, rows[3].low.min, rows[3].high.min), (1, 4, 5, 6));
}
