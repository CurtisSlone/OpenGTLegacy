use super::*;

fn close(a: [f32; 3], b: [f32; 3]) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() < 1e-3)
}

#[test]
fn narrow_views_keep_the_horizontal_field() {
    let cam = Orbit::fit(None, NamedView::Side).camera();
    assert_eq!(fit_aspect(cam, 800, 400).fov_y, cam.fov_y);
    let narrow = fit_aspect(cam, 400, 800);
    // the horizontal field of the narrow view is the camera's vertical one
    let fov_x = 2.0 * ((narrow.fov_y * 0.5).tan() * 0.5).atan();
    assert!((fov_x - cam.fov_y).abs() < 1e-5);
}

#[test]
fn named_views_look_from_the_right_sides() {
    // a car 4.4 m long (front at -z), 1.8 m wide, 1.3 m tall
    let b = Some(([-0.9, 0.0, -2.2], [0.9, 1.3, 2.2]));
    let front = Orbit::fit(b, NamedView::Front);
    assert!(front.eye()[2] < -2.0, "front from -z: {:?}", front.eye());
    assert!(Orbit::fit(b, NamedView::Rear).eye()[2] > 2.0);
    let side = Orbit::fit(b, NamedView::Side).eye();
    assert!(side[0] > 2.0 && side[2].abs() < 1e-3, "side from +x: {side:?}");
    let tq = Orbit::fit(b, NamedView::ThreeQuarter).eye();
    assert!(tq[0] > 0.0 && tq[2] < 0.0 && tq[1] > 0.65, "front right, above: {tq:?}");
    let top = Orbit::fit(b, NamedView::Top).eye();
    assert!(top[1] > 4.0, "{top:?}");
    // the camera looks at the bounds' center
    assert!(close(front.camera().target, [0.0, 0.65, 0.0]));
    for v in NamedView::ALL {
        assert_eq!(NamedView::parse(v.name()), Some(v));
    }
}

#[test]
fn the_orbit_turns_pans_and_zooms_within_limits() {
    let mut o = Orbit::fit(None, NamedView::Side);
    let d = o.distance;
    o.zoom(1.0);
    assert!(o.distance < d);
    o.zoom(-1000.0);
    assert!((o.distance - o.radius * 30.0).abs() < 1e-3);
    o.turn(0.0, 10_000.0);
    assert!(o.pitch <= 1.5);
    // a pan from the side (eye toward +x, the camera's right is -z): the scene follows the mouse, so a drag to
    // the right moves the center against the camera's right, toward +z
    let mut p = Orbit::fit(None, NamedView::Side);
    let c0 = p.center;
    p.pan(100.0, 0.0, 400.0);
    assert!(p.center[2] > c0[2], "{:?}", p.center);
    assert!((p.center[1] - c0[1]).abs() < 1e-4);
    // the turned view keeps the center
    let q = p.with_view(NamedView::Front);
    assert_eq!(q.center, p.center);
}
