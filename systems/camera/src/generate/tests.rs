use super::*;

/// A circle of radius 100 m, counterclockwise seen from above, a point every 5 degrees.
fn circle() -> (Vec<RoutePoint>, f64) {
    let r = 100.0;
    let length = core::f64::consts::TAU * r;
    let route = (0..72)
        .map(|i| {
            let a = f64::from(i) * core::f64::consts::TAU / 72.0;
            RoutePoint { distance_m: a * r, position: [r * a.cos(), 2.0, r * a.sin()], across: [a.cos(), a.sin()] }
        })
        .collect();
    (route, length)
}

#[test]
fn a_lap_is_covered_with_no_gap_on_both_lap_sets() {
    let (route, length) = circle();
    let t = from_route(&route, length, false, &Rule::default(), None);
    // 628 m / 150 m: four stretches, twice
    assert_eq!((t.lap_fold, t.rows.len()), (1, 8));
    for lap in [0, 1, 2, 7] {
        let mut last = None;
        for step in 0..1000 {
            let d = length * f64::from(step) / 1000.0;
            let i = t.select(lap, d, length).unwrap_or_else(|| panic!("no camera on lap {lap} at {d}"));
            assert!(last.is_none_or(|l| i >= l), "rows in order");
            last = Some(i);
        }
        assert_eq!(last, Some(if lap == 0 { 3 } else { 7 }));
    }
}

#[test]
fn cameras_sit_out_and_up_on_alternating_sides() {
    let (route, length) = circle();
    let rule = Rule::default();
    let t = from_route(&route, length, false, &rule, None);
    for (i, r) in t.rows.iter().take(4).enumerate() {
        let Shot::Tracking { path, .. } = &r.shot else { panic!("a tracking camera") };
        let eye = path.first().expect("one point");
        let from_middle = eye[0].hypot(eye[2]);
        let want = if i % 2 == 0 { 100.0 + rule.out_m } else { 100.0 - rule.out_m };
        assert!((from_middle - want).abs() < 1e-9, "{i}: {from_middle}");
        assert_eq!(eye[1], 2.0 + rule.up_m);
    }
    // a wall 4 m out on the right: those cameras stay inside it
    let limit = |_: &RoutePoint, side: f64| if side > 0.0 { 3.0 } else { 100.0 };
    let t = from_route(&route, length, false, &rule, Some(&limit));
    let Shot::Tracking { path, .. } = &t.rows[0].shot else { panic!("a tracking camera") };
    let eye = path.first().expect("one point");
    assert!((eye[0].hypot(eye[2]) - 103.0).abs() < 1e-9);
}

#[test]
fn an_open_course_keeps_its_last_camera_and_bad_input_gives_none() {
    let (route, length) = circle();
    let t = from_route(&route, length, true, &Rule::default(), None);
    assert_eq!(t.select(1, length + 500.0, length), Some(7));
    assert_eq!(t.rows[7].to_m, f64::MAX);
    assert_eq!(from_route(&[], length, false, &Rule::default(), None), CourseCameras::default());
    assert_eq!(from_route(&route, 0.0, false, &Rule::default(), None), CourseCameras::default());
    assert_eq!(from_route(&route, f64::NAN, false, &Rule::default(), None), CourseCameras::default());
}
