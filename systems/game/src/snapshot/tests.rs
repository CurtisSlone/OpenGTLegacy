use super::*;
use camera::math::M3;

/// The blow-off goes by the throttle asked for (the pedal while the clutch holds, so traction control's cut does not
/// count; `physics::outputs` says which): held full, no blow-off; a shift's cut and a lift, one each.
#[test]
fn traction_control_does_not_blow_the_turbo_off() {
    let run = |asked: &[i32]| {
        let mut state = -1;
        let mut blown = |&a: &i32| {
            state = blow_off_step(state, a, 7000);
            state > 0
        };
        asked.iter().map(&mut blown).filter(|b| *b).count()
    };
    assert_eq!(run(&[4096; 6]), 0, "traction control");
    assert_eq!(run(&[4096, 0, 4096, 4096]), 1, "a shift");
    assert_eq!(run(&[4096, 0, 4096]), 1, "a lift");
}

fn yaw(r: f64) -> M3 {
    let (s, c) = r.sin_cos();
    [[c, 0.0, s], [0.0, 1.0, 0.0], [-s, 0.0, c]]
}

fn close(a: &M3, b: &M3) -> bool {
    a.iter()
        .flatten()
        .zip(b.iter().flatten())
        .all(|(x, y)| (x - y).abs() < 1e-9)
}

fn shot(x: f64, mode: u8, cut: bool) -> RaceShot {
    let cam = CameraShot {
        eye: [x, 1.0, 0.0],
        axes: yaw(x),
        shift: (0.0, 0.0),
        fov_y: 0.8 + x,
        x_scale: 1.1,
        lod_zoom: 1.0,
        mode: CameraMode {
            player_view: mode,
            ..CameraMode::default()
        },
        mirror: None,
    };
    RaceShot {
        cars: vec![CarShot {
            pose: Pose {
                position: [x, 0.0, 0.0],
                rotation: transpose(&yaw(x)),
            },
            wheels: core::array::from_fn(|w| physics::WheelPose {
                steer: 0.1 * x,
                spin: 6.2 + 0.2 * x,
                stroke: 0.0,
                place: [w as f64, x, 0.0],
                camber: -0.01 * x,
            }),
            look: physics::CarLook {
                light_row: x as u8,
                braking: x > 0.5,
                shine: 1.0 - x,
                shadow_position: [x, 0.0, 0.0],
                shadow_rotation: transpose(&yaw(x)),
                tires: Default::default(),
            },
        }],
        views: [
            ViewShot {
                active: true,
                camera: Some(cam),
                cut,
            },
            ViewShot::default(),
            ViewShot::default(),
            ViewShot::default(),
        ],
        ..RaceShot::default()
    }
}

#[test]
fn the_frame_lies_between_the_two_ticks_and_a_cut_is_not_blended() {
    let (a, b) = (shot(0.0, 0, false), shot(1.0, 0, false));
    let f = RaceFrame::blend(Some(&a), &b, 0.25);
    let v = f.views[0].as_ref().unwrap();
    assert!(v.blended);
    assert!((v.camera.eye[0] - 0.25).abs() < 1e-12);
    assert!((v.camera.fov_y - 1.05).abs() < 1e-12);
    assert!((v.cars[0].pose.position[0] - 0.25).abs() < 1e-12);
    assert!(close(&v.cars[0].pose.rotation, &transpose(&yaw(0.25))));
    // the wheels and the car draw's inputs: places, camber, shine and the shadow blended; the spin the short
    // way round (6.2 to 6.4 crosses a turn); the light row and the brake lamps the newest tick's
    let (w, l) = (&v.cars[0].wheels[1], &v.cars[0].look);
    assert!((w.place[1] - 0.25).abs() < 1e-12 && (w.camber + 0.0025).abs() < 1e-12);
    assert!((w.spin - 6.25).abs() < 1e-9);
    assert!((l.shine - 0.75).abs() < 1e-12 && (l.shadow_position[0] - 0.25).abs() < 1e-12);
    assert!(close(&l.shadow_rotation, &transpose(&yaw(0.25))));
    assert_eq!((l.light_row, l.braking), (1, true));
    assert!(f.views[1].is_none());
    // a cut: drawn at the newest tick
    let c = shot(1.0, 0, true);
    let f = RaceFrame::blend(Some(&a), &c, 0.25);
    let v = f.views[0].as_ref().unwrap();
    assert!(!v.blended);
    assert_eq!(v.camera, c.views[0].camera.unwrap());
    assert_eq!(v.cars, c.cars);
}

/// GHOST: the ghost is blended like a car, but never into the tick it appeared or started its lap again in.
#[test]
fn the_ghost_blends_like_a_car_unless_it_cut() {
    let ghost = |s: &RaceShot, x: f64, cut: bool| {
        let mut s = s.clone();
        let mut car = s.cars[0];
        car.pose.position = [x, 0.0, 5.0];
        s.ghost = Some(crate::ghost::GhostShot { car, cut });
        s
    };
    let (a, b) = (shot(0.0, 0, false), shot(1.0, 0, false));
    let at = |prev: &RaceShot, cur: &RaceShot| {
        let f = RaceFrame::blend(Some(prev), cur, 0.25);
        f.views[0].as_ref().unwrap().ghost.map(|g| g.pose.position[0])
    };
    // no ghost in the newest tick: none drawn
    assert_eq!(at(&ghost(&a, 10.0, false), &b), None);
    // both ticks have it: between them
    let x = at(&ghost(&a, 10.0, false), &ghost(&b, 12.0, false)).unwrap();
    assert!((x - 10.5).abs() < 1e-12);
    // it cut (its lap started again), or it was not there the tick before: the newest tick's
    assert_eq!(at(&ghost(&a, 400.0, false), &ghost(&b, 12.0, true)), Some(12.0));
    assert_eq!(at(&a, &ghost(&b, 12.0, false)), Some(12.0));
    // a view that cut draws the newest tick's ghost too
    let c = ghost(&shot(1.0, 0, true), 12.0, false);
    assert_eq!(at(&ghost(&a, 10.0, false), &c), Some(12.0));
}
