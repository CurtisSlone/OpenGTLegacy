use super::*;

fn axles(r: f32, q: f32) -> [AxleFit; 2] {
    core::array::from_fn(|k| AxleFit {
        menu_x: 0.8,
        x: 0.85,
        y: r - q,
        radius: r,
        z: if k == 0 { -1.3 } else { 1.3 },
    })
}

fn on_ground(r: f32, x: f32, zf: f32, zr: f32) -> Vec<RecordWheel> {
    (0..4u8)
        .map(|p| RecordWheel {
            place: p,
            centre: [if p % 2 == 0 { -x } else { x }, r, if p < 2 { zf } else { zr }],
        })
        .collect()
}

#[test]
fn gt3_and_gt4_bodies_drop_by_the_ride_height() {
    let a = axles(0.32, 0.135);
    let w = on_ground(0.32, 0.8, -1.3, 1.3);
    let s3 = seat("gt3", &w, &a).unwrap();
    assert!((s3.body[1] + 0.135).abs() < 1e-6 && s3.body[2] == 0.0, "{s3:?}");
    assert_eq!(s3.wheel, [[0.0; 3]; 4]);
    let s4 = seat("gt4", &w, &a).unwrap();
    assert!((s4.body[1] - (-0.135 - 0.008)).abs() < 1e-6, "{s4:?}");
    assert_eq!(seat("gt2", &w, &a), None);
    assert_eq!(seat("gt3", &[], &a), None);
}

#[test]
fn gt1_moves_along_z_and_keeps_its_wheels_own_places() {
    let a = axles(0.30, 0.12);
    // the body's wheels 20 cm ahead of GT2's wheelbase in front, 10 cm behind, in GT2's frame already
    let mut w = on_ground(0.30 - 0.12, 0.78, -1.5, 1.4);
    w[0].centre[1] += 0.01;
    let s = seat("gt1", &w, &a).unwrap();
    assert!((s.body[2] - 0.05).abs() < 1e-6, "{s:?}");
    assert!((s.body[1] + 0.0025).abs() < 1e-6, "{s:?}");
    // the front wheels drawn 15 cm ahead of GT2's center (on the seated body), x at the record's track
    assert!(
        (s.wheel[0][2] + 0.15).abs() < 1e-6 && (s.wheel[3][2] - 0.15).abs() < 1e-6,
        "{s:?}"
    );
    assert!(
        (s.wheel[0][0] - 0.02).abs() < 1e-6 && (s.wheel[1][0] + 0.02).abs() < 1e-6,
        "{s:?}"
    );
    assert_eq!(s.wheel[0][1], 0.0);
}
