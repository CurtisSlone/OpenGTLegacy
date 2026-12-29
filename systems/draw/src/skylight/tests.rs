use super::*;

#[test]
fn lifting_keeps_the_azimuth() {
    let t = toward_at(200.0, 10.0);
    let l = lifted(t, SUN_MIN_ELEVATION);
    let (a, e) = azimuth_elevation(l);
    assert!(
        (a - 200.0).abs() < 1e-3 && (e - SUN_MIN_ELEVATION).abs() < 1e-3,
        "{a} {e}"
    );
    let high = toward_at(20.0, 60.0);
    let (a, e) = azimuth_elevation(lifted(high, SUN_MIN_ELEVATION));
    assert!((a - 20.0).abs() < 1e-3 && (e - 60.0).abs() < 1e-3);
}

#[test]
fn the_open_level_counts_every_light() {
    let mut l = Light::new(toward_at(0.0, D4_NORMAL_ELEVATION), [1.0; 3], [0.2; 3]);
    assert!((open_level(&l) - 1.2).abs() < 1e-4);
    l.more[0] = Some(DirLight {
        toward: toward_at(0.0, D4_NORMAL_ELEVATION),
        color: [0.5; 3],
        specular: [0.0; 3],
    });
    assert!((open_level(&l) - 1.7).abs() < 1e-4);
}
