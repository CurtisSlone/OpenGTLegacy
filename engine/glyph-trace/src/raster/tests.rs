use super::*;

#[test]
fn square_covers_its_pixels() {
    let sq = vec![(1.0, 1.0), (3.0, 1.0), (3.0, 3.0), (1.0, 3.0)];
    let c = coverage(&[sq], 4, 4);
    assert!((c[5] - 1.0).abs() < 1e-6 && c[0] == 0.0);
    let half = vec![(0.5, 0.0), (1.0, 0.0), (1.0, 1.0), (0.5, 1.0)];
    let c = coverage(&[half], 2, 1);
    assert!((c[0] - 0.5).abs() < 1e-6, "{c:?}");
}
