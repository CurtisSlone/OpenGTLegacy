use super::*;

#[test]
fn classic_scales_match_the_inventory() {
    // 10 km/h = 11378 in speed units; dt 2184 = 1/30 s; gravity 40141 = 9.8 m/s^2.
    assert!((SpeedQ12(11378).to_si() * 3.6 - 10.0).abs() < 0.001);
    assert!((Dt1616(2184).to_si() - 1.0 / 30.0).abs() < 1e-4);
    assert!((SpeedQ12(40141).to_si() - 9.8).abs() < 1e-3);
    assert!((ClockUnits(100).to_si() - 1.0 / 30.0).abs() < 1e-12);
    assert!(Unproven(5).to_si().is_nan());
}
