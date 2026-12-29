use super::*;
use std::f32::consts::TAU;

fn near(a: [f32; 3], b: [f32; 3]) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() < 1e-3)
}

fn unit(c: &LookAt) -> [f32; 3] {
    let v: [f32; 3] = std::array::from_fn(|k| c.target[k] - c.eye[k]);
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    v.map(|x| x / l)
}

/// The menus' car view (assets/menu/gt-menu-v2.json).
const FRAMING: CarFraming = CarFraming {
    pitch_deg: 9.67,
    distance_m: 9.3,
    focal_per_height: 3.1,
    floor_at: 0.72,
    fit_aspect: 1.8,
};

#[test]
fn the_camera_behind_sits_behind_the_slot() {
    // facing +x (a quarter turn)
    let c = behind([100.0, 5.0, 0.0], std::f32::consts::FRAC_PI_2, 10.0, 2.0);
    assert!(near(c.eye, [90.0, 7.0, 0.0]));
    assert!(c.target[0] > 100.0);
    let g = grid([0.0; 3], 0.0);
    assert!(near(g.eye, [0.0, 4.5, 14.0]) && near(g.target, [0.0, 1.0, -40.0]));
}

#[test]
fn fly_moves_in_its_own_frame_and_reads_back_a_camera() {
    let mut f = Fly {
        eye: [0.0; 3],
        yaw: 0.0,
        pitch: 0.0,
    };
    f.step(1.0, 0.0, 0.0);
    assert!(near(f.eye, [0.0, 0.0, -1.0]));
    f.step(0.0, 1.0, 0.5);
    assert!(near(f.eye, [1.0, 0.5, -1.0]));
    let o = Orbit::over(Some(([0.0; 3], [100.0, 10.0, 100.0])), 0.5).look();
    let back = Fly::from_look(o.eye, o.target).look();
    assert!(near(unit(&o), unit(&back)));
    // the map view looks straight down with north (-z) up
    let top = Orbit::over(None, TOP_PITCH).look();
    assert_eq!(top.up, [0.0, 0.0, -1.0]);
}

#[test]
fn a_named_view_looks_at_the_middle_of_the_bounds() {
    let b = Some(([0.0, 0.0, 0.0], [2.0, 1.0, 4.0]));
    for v in ["front", "side", "top", "low", "three-quarter"] {
        let c = named(b, v);
        assert!(near(c.target, [1.0, 0.5, 2.0]), "{v}");
    }
    // the front view is on the +z side, the side view on +x
    assert!(named(b, "front").eye[2] > 4.0 && named(b, "side").eye[0] > 2.0);
}

#[test]
fn the_car_view_is_gt2s() {
    let v = FRAMING;
    let floor = [0.5, 0.2, -1.0];
    for yaw in [0.0f32, 1.0, 3.0, 5.5] {
        let c = car_view(floor, yaw, 470.0 / 200.0, &v);
        let d: [f32; 3] = std::array::from_fn(|k| c.eye[k] - floor[k]);
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        assert!((len - v.distance_m).abs() < 1e-3, "distance {len}");
        // pitch above the floor point, the yaw around it
        assert!((d[1] / len - v.pitch_deg.to_radians().sin()).abs() < 1e-4);
        let a = d[0].atan2(d[2]).rem_euclid(TAU);
        assert!((a - yaw.rem_euclid(TAU)).abs() < 1e-4, "yaw {a} for {yaw}");
    }
    // the lens: a picture height is focal_per_height focal lengths
    let c = car_view(floor, 0.0, 470.0 / 200.0, &v);
    assert!((1.0 / (2.0 * (c.fov_y * 0.5).tan()) - v.focal_per_height).abs() < 1e-3);
    // a picture narrower than fit_aspect is framed on its width: the same focal length across
    let narrow = car_view(floor, 0.0, v.fit_aspect * 0.5, &v);
    let f = 1.0 / (2.0 * (narrow.fov_y * 0.5).tan());
    assert!((f - v.focal_per_height * 0.5).abs() < 1e-3, "{f}");
}

#[test]
fn the_spin_turns_at_its_rate_and_pauses() {
    let rate = rate(12.0);
    let mut s = Spin::new(0.0);
    // the first frame starts the clock
    assert_eq!(s.advance(5.0, rate, false), 0.0);
    // 60 frames of 1/60 s: one second turns a twelfth of a turn
    let mut t = 5.0;
    for _ in 0..60 {
        t += 1.0 / 60.0;
        s.advance(t, rate, false);
    }
    assert!((s.yaw - TAU / 12.0).abs() < 1e-4, "{}", s.yaw);
    // paused (the strip sliding): no turn, and no catching up afterwards
    let before = s.yaw;
    for _ in 0..30 {
        t += 1.0 / 60.0;
        s.advance(t, rate, true);
    }
    assert_eq!(s.yaw, before);
    t += 1.0 / 60.0;
    s.advance(t, rate, false);
    assert!((s.yaw - before - rate / 60.0).abs() < 1e-4);
    // a stall turns at most MAX_STEP's worth; held off screen, the next frame only restarts the clock
    let before = s.yaw;
    s.advance(t + 3.0, rate, false);
    assert!((s.yaw - before - rate * MAX_STEP as f32).abs() < 1e-4);
    let before = s.yaw;
    s.hold();
    assert_eq!(s.advance(t + 100.0, rate, false), before);
    // 12 s at the layout's rate is one turn (wrapped)
    let mut s = Spin::new(1.0);
    let mut t = 0.0;
    s.advance(t, rate, false);
    for _ in 0..720 {
        t += 1.0 / 60.0;
        s.advance(t, rate, false);
    }
    assert!((s.yaw - 1.0).abs() < 1e-3, "{}", s.yaw);
}
