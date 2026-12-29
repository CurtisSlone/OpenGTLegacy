use super::*;

#[test]
fn background_and_tinted_holes_count_as_background() {
    assert!(shows_bg(BG));
    assert!(shows_bg([255, 60, 255, 255]));
    assert!(shows_bg([110, 0, 112, 255]));
    assert!(!shows_bg([200, 40, 120, 255]));
    assert!(!shows_bg([30, 0, 30, 255]));
    assert!(!shows_bg([255, 255, 255, 255]));
}

#[test]
fn box_resize_averages_and_diff_counts() {
    let mut a = Rgba::new(2, 2, [0, 0, 0, 255]);
    a.set(0, 0, [255, 255, 255, 255]);
    let s = a.resized(1, 1);
    assert_eq!(s.at(0, 0), [63, 63, 63, 255]);
    let b = Rgba::new(2, 2, [0, 0, 0, 255]);
    let (changed, _) = diff(&a, &b, 16).unwrap();
    assert!((changed - 0.25).abs() < 1e-9);
    let m = foreground(&a, 8);
    assert_eq!(m, vec![true, false, false, false]);
    assert!((iou(&m, &[true, true, false, false]) - 0.5).abs() < 1e-9);
}
