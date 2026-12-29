use super::*;
use crate::layout::Layout;
use std::f32::consts::TAU;

fn view() -> CarView {
    Layout::from_json(include_str!("../../../../assets/menu/gt-menu-v2.json"))
        .unwrap()
        .car_view
}

#[test]
fn only_tiles_in_the_visible_strip_are_on_screen() {
    let v = [401.0, 105.0, 1920.0, 1080.0];
    assert!(on_screen([900.0, 560.0, 940.0, 400.0], v));
    // partly showing at either edge
    assert!(on_screen([1900.0, 560.0, 940.0, 400.0], v));
    assert!(on_screen([-500.0, 560.0, 940.0, 400.0], v));
    // wholly under the left column or past the right edge
    assert!(!on_screen([-540.0, 560.0, 940.0, 400.0], v));
    assert!(!on_screen([1920.0, 560.0, 940.0, 400.0], v));
    assert!(!on_screen([2900.0, 560.0, 940.0, 400.0], v));
}

/// The car view's geometry is tested in the camera system (`camera::orbit`); here, that the layout's framing reaches
/// the renderer's camera: the floor point projects where the layout puts it.
#[test]
fn the_orbit_camera_is_gt2s_car_view() {
    let v = view();
    let floor = [0.5, 0.2, -1.0];
    for yaw in [0.0f32, 1.0, 3.0, 5.5] {
        let c = orbit_camera(floor, yaw, 470.0 / 200.0, &v);
        let d: [f32; 3] = std::array::from_fn(|k| c.eye[k] - floor[k]);
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        assert!((len - v.distance_m).abs() < 1e-3, "distance {len}");
        // pitch above the floor point, the yaw around it
        assert!((d[1] / len - v.pitch_deg.to_radians().sin()).abs() < 1e-4);
        let a = d[0].atan2(d[2]).rem_euclid(TAU);
        assert!((a - yaw.rem_euclid(TAU)).abs() < 1e-4, "yaw {a} for {yaw}");
        // the floor point projects at floor_at of the height, in the middle across
        let vp = engine_render::mat4_mul(&c.projection(470.0 / 200.0), &c.view());
        let p = [floor[0], floor[1], floor[2], 1.0];
        let clip: [f32; 4] = std::array::from_fn(|i| (0..4).map(|k| vp[k][i] * p[k]).sum());
        let (x, y) = (clip[0] / clip[3], clip[1] / clip[3]);
        assert!(x.abs() < 1e-3, "x {x}");
        assert!(
            ((1.0 - y) * 0.5 - v.floor_at).abs() < 1e-3,
            "floor at {}",
            (1.0 - y) * 0.5
        );
    }
    // the lens: a picture height is focal_per_height focal lengths
    let c = orbit_camera(floor, 0.0, 470.0 / 200.0, &v);
    assert!((1.0 / (2.0 * (c.fov_y * 0.5).tan()) - v.focal_per_height).abs() < 1e-3);
    // a picture narrower than fit_aspect is framed on its width: the same focal length across
    let narrow = orbit_camera(floor, 0.0, v.fit_aspect * 0.5, &v);
    let f = 1.0 / (2.0 * (narrow.fov_y * 0.5).tan());
    assert!((f - v.focal_per_height * 0.5).abs() < 1e-3, "{f}");
}
