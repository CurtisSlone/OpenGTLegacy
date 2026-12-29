use super::*;

#[test]
fn cover() {
    assert!((periodic_cover(0.0, 1.0, 3.0, 0.0, 1.0) - 1.0).abs() < 1e-9);
    assert!((periodic_cover(0.5, 1.5, 3.0, 0.0, 1.0) - 0.5).abs() < 1e-9);
    assert!((periodic_cover(3.0, 4.0, 3.0, 0.0, 1.0) - 1.0).abs() < 1e-9);
}

#[test]
fn mean_is_one() {
    for name in Profile::NAMES {
        let m = Mask::build(&Profile::by_name(name).unwrap(), 97, 61);
        for c in 0..3 {
            let mean: f32 = m.t[c].iter().sum::<f32>() / m.t[c].len() as f32;
            assert!((mean - 1.0).abs() < 1e-3, "{name} {c} {mean}");
        }
    }
}
