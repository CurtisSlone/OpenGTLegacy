use super::*;

fn near(a: [f32; 3], b: [f32; 3]) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() < 1e-3)
}

#[test]
fn a_line_wraps_and_interpolates() {
    let p = Line::new(vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 0.0, 10.0]]);
    assert_eq!(p.length(), 20.0);
    assert!(near(p.point(5.0).unwrap(), [5.0, 0.0, 0.0]));
    assert!(near(p.point(15.0).unwrap(), [10.0, 0.0, 5.0]));
    assert!(near(p.point(25.0).unwrap(), [5.0, 0.0, 0.0]));
    assert!(near(p.point(-5.0).unwrap(), [10.0, 0.0, 5.0]));
    let c = p.look(0.0, 2.0, 5.0).unwrap();
    assert!(near(c.eye, [0.0, 2.0, 0.0]) && near(c.target, [5.0, 0.8, 0.0]));
    assert!(Line::new(Vec::new()).point(1.0).is_none());
}

#[test]
fn the_camera_eases_in_and_out_and_never_stops() {
    let t = Take {
        secs: 9.0,
        speed: 30.0,
        ..Take::default()
    };
    let d = |at: f32| distance(&t, 1000.0, at);
    assert_eq!(d(0.0), 0.0);
    // the middle runs at full speed, the ends slower but moving
    assert!((d(5.0) - d(4.0) - 30.0).abs() < 0.5);
    assert!(d(0.1) > 0.0 && d(0.5) - d(0.0) < 15.0 * 0.5 + 1.0);
    let start = Take { start: 0.25, ..t };
    assert_eq!(distance(&start, 1000.0, 0.0), 250.0);
    let flat = Take { ease: 0.0, ..t };
    assert_eq!(distance(&flat, 1000.0, 2.0), 60.0);
}

#[test]
fn on_a_straight_the_camera_looks_down_the_road_level() {
    let l = Line::new((0..100).map(|k| [0.0, 0.0, k as f32 * 10.0]).collect());
    let c = camera(&l, 200.0, &Take::default()).unwrap();
    assert!((c.eye[1] - 1.3).abs() < 1e-3 && c.target[2] > c.eye[2] + 30.0);
    assert!((c.up[0]).abs() < 1e-3 && (c.up[1] - 1.0).abs() < 1e-3);
}
