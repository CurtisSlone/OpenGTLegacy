use super::*;
use crate::{ChaseOffset, PlayerView, RaceCameras, RaceSetup};
use race_state::{Motion, Phase, RaceWorld, ShotKind};

const IDENTITY: M3 = math::IDENTITY;

/// The hood view: the eye sits over the box's top, behind its front, so the estimated nose lands at
/// HOOD_NOSE_SCREEN of the picture over its bottom; the view takes the car's axes and moves with it.
#[test]
fn the_hood_eye_shows_the_nose_low_in_the_picture() {
    // a 4.4 x 1.3 m car, its front at z -2.2
    let mount = HoodMount::new([-0.9, 0.1, -2.2], [0.9, 1.4, 2.2]).expect("a box");
    let fov_y = 1.09725;
    let eye = mount.eye(fov_y, 0.0);
    assert!((eye[1] - (1.4 + HOOD_ABOVE_M)).abs() < 1e-9);
    assert!(eye[0].abs() < 1e-9);
    let nose = [0.0, 0.1 + HOOD_NOSE_SHARE * 1.3, -2.2];
    let tan = (nose[1] - eye[1]) / (eye[2] - nose[2]);
    let t = (fov_y * 0.5).tan();
    let from_bottom = (tan + t) / (2.0 * t);
    assert!((from_bottom - HOOD_NOSE_SCREEN).abs() < 1e-9, "{from_bottom}");
    assert!(
        eye[2] > -2.2 && eye[2] < 0.0,
        "behind the front, ahead of the middle: {}",
        eye[2]
    );
    // no box, no mount
    assert!(HoodMount::new([f64::MAX; 3], [f64::MIN; 3]).is_none());
    // the camera rides the car: turned a quarter turn about y, the eye turns with it, the axes are the car's
    let rot = [[0.0, 0.0, 1.0], [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]];
    let position = [10.0, 0.0, 5.0];
    let cam = CameraShot {
        fov_y,
        mode: CameraMode {
            hood: true,
            ..CameraMode::default()
        },
        ..CameraShot::default()
    };
    let h = cam.hood(position, &rot, &mount);
    let want = math::add(position, math::apply(&rot, eye));
    for a in 0..3 {
        assert!((h.eye[a] - want[a]).abs() < 1e-9);
        for (got, want) in h.axes[a].iter().zip(&rot[a]) {
            assert!((got - want).abs() < 1e-9);
        }
    }
    assert_eq!((h.mode, h.fov_y), (cam.mode, cam.fov_y));
}

/// The race camera's in-car view of a car at the identity, its mirror as GT2's record: 0.2 m up and 0.5 m back,
/// mirrored, H 120 over 120 x 32; it looks backward (+z) and a little down, square pixels in its own window.
#[test]
fn the_mirror_view_is_gt2s_record() {
    let c = ChaseOffset { up_m: 1.8, back_m: 5.4 };
    let s = RaceSetup::gt2([c, c], [c, c], 216.0);
    let mut w = RaceWorld::new(1, 1).expect("a world");
    w.physics.motion.rows[0] = Motion {
        position: [1.0, 0.0, 0.0],
        rotation: IDENTITY,
        ..Motion::default()
    };
    w.game.clock.dt_s = 1.0 / 30.0;
    w.game.clock.phase = Phase::Running;
    let mut cams = RaceCameras::new(1, PlayerView::InCar);
    cams.step(&s, &mut w);
    let shot = w.camera.shot.rows[0].expect("a shot");
    assert_eq!(shot.kind, ShotKind::OnBoard(0));
    let mode = CameraMode {
        hood: true,
        ..CameraMode::default()
    };
    let cam = CameraShot::of(&shot, mode, w.camera.mirror.rows[0]);
    let m = cam.mirror_view().expect("a mirror");
    assert!((m.eye[0] - 1.0).abs() < 1e-12);
    assert!((m.eye[1] - (0.8 + 0.2)).abs() < 1e-4);
    assert!((m.eye[2] - 0.5).abs() < 1e-12);
    assert!((math::det(&m.axes) + 1.0).abs() < 1e-9, "mirrored");
    // it looks along minus its back column: backward (+z), down by 32 / 4096 of a turn
    let fwd = [-m.axes[0][2], -m.axes[1][2], -m.axes[2][2]];
    assert!(fwd[2] > 0.99);
    let down = (32.0 / 4096.0 * core::f64::consts::TAU).sin();
    assert!((fwd[1] + down).abs() < 1e-9, "{fwd:?}");
    assert!((m.fov_y - 2.0 * (16.0f64 / 120.0).atan()).abs() < 1e-12);
    assert_eq!((m.shift, m.x_scale, m.lod_zoom), ((0.0, 0.0), 1.0, 0.5));
    assert_eq!((m.mode, m.mirror), (cam.mode, None));
    // no mirror, no view
    assert!(CameraShot::of(&shot, mode, None).mirror_view().is_none());
}

#[test]
fn a_blend_moves_the_eye_and_lens_and_takes_the_newer_mode() {
    let shot = |x: f64, view: u8| CameraShot {
        eye: [x, 1.0, 0.0],
        axes: IDENTITY,
        fov_y: 0.8 + x,
        x_scale: 1.1,
        lod_zoom: 1.0,
        mode: CameraMode {
            player_view: view,
            ..CameraMode::default()
        },
        mirror: Some(Shot {
            eye: [x, 2.0, 0.0],
            axes: IDENTITY,
            fov_y: 0.3,
            shift: [0.0; 2],
            x_scale: 1.0,
            lod_zoom: 0.5,
            kind: ShotKind::OnBoard(0),
            target: 0,
            cut: false,
        }),
        ..CameraShot::default()
    };
    let (a, b) = (shot(0.0, 0), shot(1.0, 2));
    let m = CameraShot::blend(&a, &b, 0.25);
    assert!((m.eye[0] - 0.25).abs() < 1e-12 && (m.fov_y - 1.05).abs() < 1e-12);
    assert_eq!(m.mode, b.mode);
    assert!((m.mirror.expect("the mirror").eye[0] - 0.25).abs() < 1e-12);
    assert_eq!(CameraShot::blend(&a, &b, 0.0), a);
    assert_eq!(CameraShot::blend(&a, &b, 1.0), b);
    // a mirror that came or went is the newer tick's
    let none = CameraShot { mirror: None, ..b };
    assert_eq!(CameraShot::blend(&a, &none, 0.5).mirror, None);
}

#[test]
fn a_car_look_rides_the_car() {
    assert!(CarLook::named("nowhere").is_none());
    let side = CarLook::named("side").expect("side");
    let rot = [[0.0, 0.0, 1.0], [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]];
    let (eye, look, up) = side.place([10.0, 0.0, 0.0], &rot);
    assert_eq!(eye, [10.0, 0.6, -5.5]);
    assert_eq!(look, [10.0, 0.5, 0.0]);
    assert_eq!(up, [0.0, 1.0, 0.0]);
}
