use super::*;

#[test]
fn view_projection_maps_the_target_to_the_center() {
    let v = look_at([0.0, 1.0, 5.0], [0.0, 1.0, 0.0], [0.0, 1.0, 0.0]);
    let p = perspective_reversed(1.0, 1.0, 0.1);
    let m = mat4_mul(&p, &v);
    let q = [0.0f32, 1.0, 0.0, 1.0];
    let clip: Vec<f32> = (0..4).map(|r| (0..4).map(|c| m[c][r] * q[c]).sum()).collect();
    assert!(clip[0].abs() < 1e-5 && clip[1].abs() < 1e-5);
    let depth = clip[2] / clip[3];
    assert!((depth - 0.1 / 5.0).abs() < 1e-5, "{depth}");
}

#[test]
fn an_off_center_lens_puts_its_center_ray_mid_screen() {
    // looking down -z from the origin; the picture's center looks along tangents (0.1, -0.05), x 1.1 wider
    let cam = crate::Camera {
        eye: [0.0; 3],
        target: [0.0, 0.0, -1.0],
        up: [0.0, 1.0, 0.0],
        fov_y: 1.0,
        near: 0.1,
        center: [0.1, -0.05],
        x_scale: 1.1,
    };
    let m = mat4_mul(&cam.projection(16.0 / 9.0), &cam.view());
    let ndc = |q: [f32; 3]| {
        let q = [q[0], q[1], q[2], 1.0];
        let c: Vec<f32> = (0..4).map(|r| (0..4).map(|k| m[k][r] * q[k]).sum()).collect();
        [c[0] / c[3], c[1] / c[3]]
    };
    let mid = ndc([0.1 * 7.0, -0.05 * 7.0, -7.0]);
    assert!(mid[0].abs() < 1e-5 && mid[1].abs() < 1e-5, "{mid:?}");
    // one tangent unit to the right of the center ray: f x 1.1 / aspect in NDC
    let f = 1.0 / 0.5f32.tan();
    let r = ndc([1.1 * 3.0, -0.05 * 3.0, -3.0]);
    assert!(
        (r[0] - f * 1.1 / (16.0 / 9.0)).abs() < 1e-4 && r[1].abs() < 1e-5,
        "{r:?}"
    );
    // centered and square: the old projection
    let c = crate::Camera {
        center: [0.0, 0.0],
        x_scale: 1.0,
        ..cam
    };
    assert_eq!(c.projection(1.5), perspective_reversed(1.0, 1.5, 0.1));
}
