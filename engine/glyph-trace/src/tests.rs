use super::*;

#[test]
fn a_traced_square_fills_its_pixels_at_twice_the_size() {
    let (w, h) = (6, 6);
    let mut ink = vec![0f32; w * h];
    for y in 1..5 {
        for x in 1..5 {
            ink[y * w + x] = 1.0;
        }
    }
    let c = trace::trace(&ink, w, h, &trace::DEFAULT);
    let polys = outline_polys(&c, 2.0, (0.0, 0.0));
    let cov = raster::coverage(&polys, 12, 12);
    // the middle is full, the corner empty, and the ink area about 4 x 4 texels x 4
    assert!(cov[6 * 12 + 6] > 0.99 && cov[0] == 0.0);
    let total: f32 = cov.iter().sum();
    assert!((total - 64.0).abs() < 6.0, "{total}");
}
