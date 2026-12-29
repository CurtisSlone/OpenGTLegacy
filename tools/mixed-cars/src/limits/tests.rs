use super::*;

/// A car with grip 10 m/s2 all round, on a circle of 100 m: 31.6 m/s everywhere.
#[test]
fn a_circle_is_driven_at_the_grip() {
    let g = Grip { side: [(16.0, 10.0), (28.0, 10.0), (44.0, 10.0)], brake: 10.0, pull: vec![5.0; 20], top: 80.0 };
    let k = vec![0.01; 314];
    let t = ideal(&k, &g, 1.0);
    assert!((t - 628.0 / 1000f64.sqrt()).abs() < 0.2, "{t}");
    // a straight in between is faster, less grip slower
    let mut half = k.clone();
    half[..157].fill(0.0);
    assert!(ideal(&half, &g, 1.0) < t && ideal(&k, &g, 0.9) > t);
}
