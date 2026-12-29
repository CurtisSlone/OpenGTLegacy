use super::tube_pixels_per_point;

#[test]
fn tube_scale_follows_the_window_height() {
    // 540 points at 480 lines, whatever the height
    assert!((tube_pixels_per_point(720, 480) - 720.0 / 540.0).abs() < 1e-6);
    assert!((tube_pixels_per_point(1080, 480) - 2.0).abs() < 1e-6);
    assert!((tube_pixels_per_point(2160, 480) - 4.0).abs() < 1e-6);
    // never below today's scale; no lines is one line
    assert_eq!(tube_pixels_per_point(400, 480), 1.0);
    assert_eq!(tube_pixels_per_point(0, 0), 1.0);
}
