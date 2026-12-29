use super::*;

#[test]
fn whole_hp_rounds_and_stops_at_zero() {
    assert_eq!(whole_hp(206_000.0), 276);
    assert_eq!(whole_hp(745.7 * 99.6), 100);
    assert_eq!(whole_hp(-5.0), 0);
}

#[test]
fn disc_limits_in_hp() {
    assert_eq!(disc_ps_limit_hp(0), 0);
    assert_eq!(disc_ps_limit_hp(100), 99);
    assert_eq!(disc_ps_limit_hp(507), 500);
    // whole PS keep their order: more PS is never less hp
    assert!((1..3000).all(|p| disc_ps_limit_hp(p + 1) >= disc_ps_limit_hp(p)));
}
