#[test]
fn anchor_only_lowers_for_a_road_under_the_wheels() {
    // GT4SHADOW: road data 10 cm over the contacts left the whole grid under the drawn road
    assert_eq!(super::anchor_offset(&[0.10, 0.12, 0.08, 0.10]), 0.0);
    assert!((super::anchor_offset(&[-0.04, -0.06, -0.05, -0.05]) + 0.05).abs() < 1e-6);
    assert_eq!(super::anchor_offset(&[]), 0.0);
}

use super::*;

fn fp() -> Footprint {
    Footprint::new(
        [-0.9, 0.0, -2.2],
        [0.9, 1.3, 2.2],
        Some([[-0.75, -1.3], [0.75, -1.3], [-0.75, 1.3], [0.75, 1.3]]),
    )
    .unwrap()
}

fn area(p: &[[f32; 2]]) -> f32 {
    (0..p.len())
        .map(|k| cross2(p[k], p[(k + 1) % p.len()]))
        .sum::<f32>()
        .abs()
        / 2.0
}

#[test]
fn the_wedges_cover_the_footprint_once() {
    let f = fp();
    let [x0, z0, x1, z1] = f.rect();
    let w = f.wedges();
    assert_eq!(w.len(), 4);
    let sum: f32 = w.iter().map(|(_, p)| area(p)).sum();
    assert!((sum - (x1 - x0) * (z1 - z0)).abs() < 1e-3, "{sum}");
    // each wedge holds the center (a corner) and its two tires (on its edges)
    for (pair, p) in &w {
        let c = f.centre();
        assert!(
            p.iter()
                .any(|v| (v[0] - c[0]).abs() < 1e-4 && (v[1] - c[1]).abs() < 1e-4),
            "{p:?}"
        );
        let turn = (0..p.len())
            .map(|k| {
                cross2(
                    sub2(p[(k + 1) % p.len()], p[k]),
                    sub2(p[(k + 2) % p.len()], p[(k + 1) % p.len()]),
                )
            })
            .sum::<f32>()
            .signum();
        for q in [f.wheels[pair[0]], f.wheels[pair[1]]] {
            let inside =
                (0..p.len()).all(|k| turn * cross2(sub2(p[(k + 1) % p.len()], p[k]), sub2(q, p[k])) >= -1e-4);
            assert!(inside, "{q:?} {p:?}");
        }
    }
}

#[test]
fn a_footprint_with_crossed_tires_puts_them_at_the_corners() {
    let f = Footprint::new(
        [-1.0, 0.0, -2.0],
        [1.0, 1.0, 2.0],
        Some([[0.7, -1.3], [-0.7, -1.3], [-0.7, 1.3], [0.7, 1.3]]),
    )
    .unwrap();
    assert_eq!(f.wheels[0][0], -1.0 + 2.0 / 6.0);
    assert!(Footprint::new([0.0; 3], [0.0; 3], None).is_none());
}

#[test]
fn the_contact_shadow_is_darkest_under_the_tires_and_fades_out_past_the_body() {
    let f = fp();
    let tire = f.darkness(0.75, 1.3);
    let middle = f.darkness(0.0, 0.0);
    assert!(tire > middle && middle >= CONTACT_DARKNESS - 1e-3 && tire <= CONTACT_MAX);
    assert!(f.darkness(0.0, 2.2 + CONTACT_EDGE_M.1 + 0.01) < 1e-3);
    // the image's border is white (the road as it is)
    let im = f.image(16, 32);
    assert_eq!(&im.rgba[0..4], &[255, 255, 255, 255]);
    let mid = ((16 * 16 + 8) * 4) as usize;
    assert!(im.rgba[mid] < 128);
}

#[test]
fn each_wedge_lands_on_its_tires_on_a_tilted_road() {
    let f = fp();
    // the car on a road that rises to the right, the front left tire on a kerb 8 cm up
    let lift = |x: f32, z: f32| 0.1 * x + 0.02 * z;
    let mut contacts = f.wheels.map(|w| [w[0] + 10.0, lift(w[0], w[1]), w[1] - 5.0]);
    contacts[0][1] += 0.08;
    let up = [0.0, 1.0, 0.0];
    let cw = centre(&contacts);
    for ([i, j], _) in f.wedges() {
        let m = wedge_transform(
            [f.centre(), f.wheels[i], f.wheels[j]],
            [cw, contacts[i], contacts[j]],
            up,
        )
        .unwrap();
        for (l, w) in [(f.wheels[i], contacts[i]), (f.wheels[j], contacts[j]), (f.centre(), cw)] {
            let p = mat4_transform_point(&m, [l[0], 0.0, l[1]]);
            for a in 0..3 {
                let want = w[a] + if a == 1 { SHADOW_LIFT_M } else { 0.0 };
                assert!((p[a] - want).abs() < 1e-4, "{p:?} {w:?}");
            }
        }
    }
}

#[test]
fn the_plane_lies_over_every_contact() {
    let mut contacts = [
        [-0.75, 0.0, -1.3],
        [0.75, 0.0, -1.3],
        [-0.75, 0.0, 1.3],
        [0.75, 0.0, 1.3],
    ];
    contacts[1][1] = 0.1;
    let pose = ShadowPose {
        body: engine_render::mat4_identity(),
        contacts,
    };
    let (o, n) = pose.plane().unwrap();
    assert!(n[1] > 0.9);
    for c in contacts {
        assert!(dot(sub(o, c), n) >= SHADOW_LIFT_M - 1e-5, "{c:?}");
    }
}

#[test]
fn a_point_flattens_along_the_sun_onto_the_plane() {
    let sun = ShadowSun::new([1.0, 1.0, 0.0], 0.45).unwrap();
    let (frame, d) = sun_frame([0.0; 3], [0.0, 1.0, 0.0], &sun, [0.0, 0.0, 1.0]).unwrap();
    // the light falls along the frame's +z
    assert!(d[0].abs() < 1e-6 && d[1] < 0.0 && d[2] > 0.0);
    let to_plane = mat4_mul(&flatten_along(d), &rigid_inverse(&frame));
    // a roof point 1 m up at the origin: its shadow 1 m away from the sun (world -x), on the plane
    let q = mat4_transform_point(&to_plane, [0.0, 1.0, 0.0]);
    let back = mat4_transform_point(&frame, q);
    assert!(
        (back[0] + 1.0).abs() < 1e-5 && back[1].abs() < 1e-5 && back[2].abs() < 1e-5,
        "{back:?}"
    );
    // a sun under the minimum over the plane casts nothing
    let low = ShadowSun::new([1.0, 0.1, 0.0], 0.45).unwrap();
    assert!(sun_frame([0.0; 3], [0.0, 1.0, 0.0], &low, [0.0, 0.0, 1.0]).is_none());
}

#[test]
fn the_mask_camera_maps_its_rectangle_to_the_texture() {
    let rect = [-2.0, -1.0, 4.0, 7.0];
    let cam = mask_camera(rect);
    let vp = mat4_mul(&cam.projection(1.0), &cam.view());
    let uv = |x: f32, z: f32| {
        let c = [
            vp[0][0] * x + vp[2][0] * z + vp[3][0],
            vp[0][1] * x + vp[2][1] * z + vp[3][1],
            vp[0][3] * x + vp[2][3] * z + vp[3][3],
        ];
        [(c[0] / c[2] + 1.0) / 2.0, (1.0 - c[1] / c[2]) / 2.0]
    };
    for (x, z, u, v) in [
        (-2.0, -1.0, 0.0, 0.0),
        (4.0, -1.0, 1.0, 0.0),
        (4.0, 7.0, 1.0, 1.0),
        (1.0, 3.0, 0.5, 0.5),
    ] {
        let got = uv(x, z);
        assert!(
            (got[0] - u).abs() < 1e-4 && (got[1] - v).abs() < 1e-4,
            "({x}, {z}): {got:?}"
        );
    }
}

/// An 8-bit target as the blur writes it: the clear rounded, then each tap of `m` (the mask, 0..1) times the
/// tint rounded and added, clamped at 255.
fn blurred(darkness: f32, m: f32) -> u32 {
    let (floor, tap) = blur_levels(darkness);
    let unorm = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    (0..BLUR_TAPS.len()).fold(unorm(floor), |acc, _| (acc + unorm(m * tap)).min(255))
}

#[test]
fn the_blurred_shadow_moves_by_a_255th_as_its_darkness_eases() {
    let mut last = None;
    for k in 0..=1000 {
        let d = k as f32 / 1000.0;
        // the lit road is left as it is, the middle of the shadow is 1 - darkness to a 255th
        assert_eq!(blurred(d, 1.0), 255, "lit at darkness {d}");
        let mid = blurred(d, 0.0);
        assert_eq!(mid, ((1.0 - d) * 255.0).round() as u32, "middle at darkness {d}");
        if let Some(prev) = last {
            assert!(prev >= mid && prev - mid <= 1, "step {prev} -> {mid} at darkness {d}");
        }
        last = Some(mid);
        // the edge lies between them
        let edge = blurred(d, 0.5);
        assert!(mid <= edge && edge <= 255);
    }
}

#[test]
fn the_grid_covers_the_square_once() {
    let g = grid_triangles(SUN_GRID);
    assert_eq!(g.len(), 2 * SUN_GRID * SUN_GRID);
    let total: f32 = g.iter().map(|t| area(t)).sum();
    assert!((total - 1.0).abs() < 1e-5, "{total}");
    // each counterclockwise the same way (none folded)
    assert!(g.iter().all(|t| cross2(sub2(t[1], t[0]), sub2(t[2], t[0])) > 0.0));
}

#[test]
fn a_grid_point_goes_onto_the_road_along_the_light() {
    // the plane at y = 0; the light down and toward +z at 60 degrees
    let (s, c) = 60f32.to_radians().sin_cos();
    let light = [0.0, -s, c];
    let flat = |_: [f32; 3]| Some(0.0f32);
    let p = [0.3, 0.0, 0.4];
    assert_eq!(on_the_road(p, light, &flat), Some(p));
    // a kerb 0.15 m high for x > 1: a point over it rises onto it, back along the light, and the light through
    // the new point still passes the plane's point
    let kerb = |q: [f32; 3]| Some(if q[0] > 1.0 { 0.15f32 } else { 0.0 });
    let q = on_the_road([1.5, 0.0, 0.0], light, &kerb).unwrap();
    assert!((q[1] - 0.15).abs() < 1e-5, "{q:?}");
    let back = (0.0 - q[1]) / light[1];
    assert!(
        (q[2] + back * light[2]).abs() < 1e-4 && (q[0] - 1.5).abs() < 1e-6,
        "{q:?}"
    );
    // a road a little under the plane (the road data's ripple): the point stays on the plane
    let ripple = |_: [f32; 3]| Some(-0.04f32);
    assert_eq!(on_the_road(p, light, &ripple), Some(p));
    // a road falling away past the slack (behind a crest): followed, less the slack
    let drop = |_: [f32; 3]| Some(-0.3f32);
    let q = on_the_road(p, light, &drop).unwrap();
    assert!((q[1] - (-0.3 + SUN_ROAD_SLACK_M)).abs() < 1e-5, "{q:?}");
    // a wall's top, another level, or no road: the plane
    let wall = |_: [f32; 3]| Some(0.9f32);
    assert_eq!(on_the_road(p, light, &wall), None);
    assert_eq!(on_the_road(p, light, &|_| None), None);
    // the height between the slack's two sides is continuous (no jump as the road falls through it)
    let at = |h: f32| on_the_road(p, light, &move |_| Some(h)).unwrap()[1];
    for k in 0..60 {
        let h = -k as f32 * 0.005;
        assert!((at(h) - at(h - 0.005)).abs() <= 0.0051, "{h}");
    }
}

#[test]
fn no_sun_shadow_at_night_or_without_a_sun() {
    assert!(ShadowSun::new([0.0, 1.0, 0.0], 0.0).is_none());
    assert!(ShadowSun::new([0.0, -1.0, 0.0], 0.5).is_none());
    assert!(ShadowSun::new([f32::NAN, 1.0, 0.0], 0.5).is_none());
    assert_eq!(
        ShadowSun::new([0.0, 2.0, 0.0], 0.5).map(|s| s.toward),
        Some([0.0, 1.0, 0.0])
    );
}
