use super::*;

#[test]
fn driver_helpers() {
    assert_eq!(mul12_32(-1, 4096), -1);
    assert_eq!(mul12_32(-1, 1), 0);
    assert_eq!(q12_mul(-1, 1), 0);
    assert_eq!(mul12_floor(-1, 1), -1);
    assert_eq!(isqrt6_or_zero(1), 64);
    assert_eq!(isqrt6_or_zero(-5), 0);
    assert_eq!(len2_approx(3, -4), 6);
    assert_eq!(len3_approx(4, 4, 4), 6);
    assert_eq!(angle_diff(2047, -2048), -1);
    assert_eq!(div_shift(1, 2, 0), 2048);
}
