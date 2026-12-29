use super::*;

#[test]
fn sizes_parse() {
    assert_eq!(parse_size("1600x900", WINDOW_MAX).unwrap(), (1600, 900));
    assert!(parse_size("1600", WINDOW_MAX).is_err());
    assert!(parse_size("0x10", WINDOW_MAX).is_err());
    assert!(parse_size("99999x10", WINDOW_MAX).is_err());
    assert_eq!(parse_size("99999x10", u32::MAX).unwrap(), (99999, 10));
}

#[test]
fn the_size_argument_falls_back_to_the_default() {
    let args = |s: &[&str]| s.iter().map(|a| a.to_string()).collect::<Vec<_>>();
    assert_eq!(size_arg(&args(&["--size", "8x6"]), (4, 3), WINDOW_MAX).unwrap(), (8, 6));
    assert_eq!(size_arg(&args(&[]), (4, 3), WINDOW_MAX).unwrap(), (4, 3));
    assert!(size_arg(&args(&["--size", "8"]), (4, 3), WINDOW_MAX).is_err());
}

#[test]
fn the_drawn_share_counts_pixels_off_the_clear_color() {
    let clear = [0.0, 0.0, 0.0];
    let px = [0, 0, 0, 255, 0, 0, 1, 255, 200, 0, 0, 255, 0, 9, 0, 255];
    assert_eq!(drawn_pixels(&px, clear), 2);
    assert_eq!(drawn_share(&px, clear), 0.5);
    assert_eq!(drawn_share(&[], clear), 0.0);
}
