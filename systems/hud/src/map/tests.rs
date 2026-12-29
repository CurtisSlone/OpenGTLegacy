use super::*;

#[test]
fn a_route_is_drawn_at_gt2s_scale_around_its_box() {
    // a 1 km square loop: GT2's 25 m a pixel (40 texels across), centered
    let sq = [[0.0, 0.0], [1000.0, 0.0], [1000.0, 1000.0], [0.0, 1000.0]];
    let m = route_map("gt4-test", &sq, false);
    let f = m.frame.unwrap();
    assert!((f.px_per_m - 0.04).abs() < 1e-12);
    assert_eq!(f.center_m, [500.0, 500.0]);
    let Pixels::Palette { indices, .. } = &m.art.images[0].pixels else {
        panic!("a palette image")
    };
    let at = |x: usize, y: usize| (indices[y * 48 + x / 2] >> ((x & 1) * 4)) & 15;
    // the loop's left side runs down x = 28 (48 - 20); the middle is clear
    assert_eq!(at(28, 48), 0);
    assert_eq!(at(48, 48), 15);
    assert!(m.art.piece("minimap").is_some());
    // a 5 km route is drawn smaller to fit with its margin
    let big = [[0.0, 0.0], [5000.0, 0.0], [5000.0, 100.0]];
    let f = route_frame(&big);
    assert!((f.px_per_m - 84.0 / 5000.0).abs() < 1e-12);
}
