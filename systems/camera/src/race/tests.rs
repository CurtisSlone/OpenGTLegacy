use super::*;
use race_state::{Controls, Motion};

fn setup() -> RaceSetup {
    let near = ChaseOffset { up_m: 1.8, back_m: 5.4 };
    let far = ChaseOffset { up_m: 1.8, back_m: 6.8 };
    RaceSetup::gt2([near, far], [near, far], 216.0)
}

/// A world of `cars` cars on the x axis heading +z (the back axis -z), running, `views` views.
fn world(cars: usize, views: usize) -> RaceWorld {
    let mut w = RaceWorld::new(cars, views).expect("a world");
    let heading_z = [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]];
    for k in 0..cars {
        w.physics.motion.rows[k] = Motion {
            position: [10.0 * k as f64, 0.0, 0.0],
            rotation: heading_z,
            ..Motion::default()
        };
    }
    w.game.clock.dt_s = 1.0 / 30.0;
    w.game.clock.phase = Phase::Running;
    w
}

fn shot(w: &RaceWorld, v: usize) -> Shot {
    w.camera.shot.rows[v].expect("a shot")
}

fn press(w: &mut RaceWorld, v: usize, c: Controls) {
    w.input.controls.rows[v] = c;
}

const VIEW: Controls = Controls {
    view_change: true,
    look_back: false,
    camera_mode: false,
    car_ahead: false,
    car_behind: false,
};
const BACK: Controls = Controls {
    view_change: false,
    look_back: true,
    ..VIEW
};

#[test]
fn the_view_change_goes_near_far_in_car_and_round() {
    let s = setup();
    let mut w = world(1, 1);
    let mut c = RaceCameras::new(1, PlayerView::ChaseNear);
    let mut kinds = Vec::new();
    for _ in 0..4 {
        c.step(&s, &mut w);
        kinds.push((shot(&w, 0).kind, shot(&w, 0).cut));
        press(&mut w, 0, VIEW);
        c.step(&s, &mut w);
        press(&mut w, 0, Controls::default());
    }
    let want = [
        ShotKind::Chase(0),
        ShotKind::Chase(1),
        ShotKind::OnBoard(0),
        ShotKind::Chase(0),
    ];
    assert_eq!(kinds.iter().map(|k| k.0).collect::<Vec<_>>(), want);
    assert!(kinds[0].1, "the first shot is a cut");
}

#[test]
fn the_chase_sits_behind_and_above_and_look_back_in_front() {
    let s = setup();
    let mut w = world(1, 1);
    let mut c = RaceCameras::new(1, PlayerView::ChaseNear);
    c.step(&s, &mut w);
    let e = shot(&w, 0).eye;
    assert!(
        (e[2] + 5.4).abs() < 1e-9 && (e[1] - 1.8).abs() < 1e-9 && e[0].abs() < 1e-9,
        "{e:?}"
    );
    press(&mut w, 0, BACK);
    c.step(&s, &mut w);
    let b = shot(&w, 0);
    assert!((b.eye[2] - 5.4).abs() < 1e-9, "in front: {:?}", b.eye);
    assert!(b.axes[2][2] > 0.99, "looking along -z, its back axis +z: {:?}", b.axes);
    assert!(b.cut, "turning round is a cut");
}

#[test]
fn the_mirror_shows_in_the_car_with_one_view_looking_forward() {
    let s = setup();
    let mut w = world(1, 1);
    let mut c = RaceCameras::new(1, PlayerView::InCar);
    c.step(&s, &mut w);
    let main = shot(&w, 0);
    assert!((main.eye[1] - 0.8).abs() < 1e-4, "{:?}", main.eye);
    let m = w.camera.mirror.rows[0].expect("a mirror");
    // behind the eye (the car's back is -z), looking backward: its back axis is the car's front
    assert!(m.eye[2] < main.eye[2] && m.axes[2][2] > 0.99, "{m:?}");
    assert!((m.lod_zoom - 0.5).abs() < 1e-12);
    press(&mut w, 0, BACK);
    c.step(&s, &mut w);
    assert_eq!(w.camera.mirror.rows[0], None, "no mirror looking back");
    let mut w2 = world(2, 2);
    let mut c2 = RaceCameras::new(2, PlayerView::InCar);
    c2.step(&s, &mut w2);
    assert_eq!(w2.camera.mirror.rows, vec![None, None], "no mirror in split screen");
}

#[test]
fn split_screen_has_its_own_lens_and_a_car_each() {
    let s = setup();
    let mut w = world(2, 2);
    let mut c = RaceCameras::new(2, PlayerView::ChaseNear);
    c.step(&s, &mut w);
    let (a, b) = (shot(&w, 0), shot(&w, 1));
    assert_eq!((a.target, b.target), (0, 1));
    assert!((a.fov_y - 2.0 * (66.0f64 / 216.0).atan()).abs() < 1e-12);
    assert!(a.eye[1] > 1.8, "pitched down further: the eye goes up {:?}", a.eye);
}

#[test]
fn the_race_lens_is_gt2s() {
    let l = Lens::gt2(216.0, false);
    assert!((l.fov_y() - 2.0 * (132.0f64 / 216.0).atan()).abs() < 1e-12);
    assert!((l.lod_zoom() - 160.0 / 216.0).abs() < 1e-12);
    assert_eq!(l.shift(), [0.0, 0.0]);
}

#[test]
fn the_hold_plays_the_fly_by_into_the_players_view() {
    let s = setup();
    let mut w = world(1, 1);
    w.game.clock.phase = Phase::Hold;
    w.game.clock.hold_s = 9.0;
    let mut c = RaceCameras::new(1, PlayerView::ChaseNear);
    let mut focals = Vec::new();
    for left in [9.0, 5.0, 2.2, 1.5, 0.5, 0.01] {
        w.game.clock.hold_left_s = left;
        c.step(&s, &mut w);
        let x = shot(&w, 0);
        assert_eq!(x.kind, ShotKind::FlyBy, "{left}");
        focals.push(1.0 / x.lod_zoom);
    }
    // it starts far ahead of the car, zoomed in
    w.game.clock.hold_left_s = 9.0;
    c.step(&s, &mut w);
    assert!(shot(&w, 0).eye[2] > 100.0, "{:?}", shot(&w, 0).eye);
    assert!((focals[0] - 921.0 / 160.0).abs() < 1e-9, "{focals:?}");
    assert!((focals[3] - 1.0).abs() < 1e-9, "the orbit's lens: {focals:?}");
    assert!(
        (focals[5] - 216.0 / 160.0).abs() < 0.05,
        "the zoom ends on the player's lens: {focals:?}"
    );
    w.game.clock.hold_left_s = 0.0;
    w.game.clock.phase = Phase::Running;
    c.step(&s, &mut w);
    assert_eq!(shot(&w, 0).kind, ShotKind::Chase(0));
    assert!(shot(&w, 0).cut);
}

#[test]
fn paused_the_controls_are_not_taken() {
    let s = setup();
    let mut w = world(1, 1);
    w.game.clock.paused = true;
    let mut c = RaceCameras::new(1, PlayerView::ChaseNear);
    press(
        &mut w,
        0,
        Controls {
            look_back: true,
            ..VIEW
        },
    );
    c.step(&s, &mut w);
    assert_eq!((c.views[0].view, c.views[0].look_back), (PlayerView::ChaseNear, false));
}

#[test]
fn turning_with_travel_the_chase_follows_where_the_car_goes() {
    // the car points along +z but slides along +x at 10 m/s
    let run = |travel: Option<Travel>| {
        let s = RaceSetup { travel, ..setup() };
        let mut w = world(1, 1);
        let mut c = RaceCameras::new(1, PlayerView::ChaseNear);
        for t in 0..90 {
            w.physics.motion.rows[0].position = [f64::from(t) / 3.0, 0.0, 0.0];
            c.step(&s, &mut w);
        }
        shot(&w, 0).axes
    };
    let plain = run(None);
    assert!(plain[2][2] < -0.999, "with the car, the back axis stays -z: {plain:?}");
    let along = run(Some(Travel::default()));
    assert!(
        along[0][2] < -0.99,
        "with its travel, the back axis turns to -x: {along:?}"
    );
}

#[test]
fn turning_with_travel_needs_the_car_to_move() {
    let s = RaceSetup {
        travel: Some(Travel::default()),
        ..setup()
    };
    let mut w = world(1, 1);
    let mut c = RaceCameras::new(1, PlayerView::ChaseNear);
    // 0.3 m/s sideways: under GT2's 0.56 m/s
    for t in 0..90 {
        w.physics.motion.rows[0].position = [f64::from(t) * 0.01, 0.0, 0.0];
        c.step(&s, &mut w);
    }
    assert!(shot(&w, 0).axes[2][2] < -0.999);
}

#[test]
fn the_camera_says_when_its_eye_is_in_the_car() {
    let s = setup();
    let mut w = world(1, 1);
    let mut c = RaceCameras::new(1, PlayerView::InCar);
    c.step(&s, &mut w);
    assert!(c.views[0].inside);
    press(&mut w, 0, BACK);
    c.step(&s, &mut w);
    assert!(c.views[0].inside, "looking back from the seat");
    press(&mut w, 0, VIEW);
    c.step(&s, &mut w);
    assert!(!c.views[0].inside, "chase near");
}

#[test]
fn a_floor_keeps_the_chase_over_the_ground() {
    let mut s = setup();
    let mut w = world(1, 1);
    // the car nose down a steep drop: the chase eye falls under the road the car is on
    w.physics.motion.rows[0].rotation = math::euler(TURN / 2.0, -0.6, 0.0);
    let mut c = RaceCameras::new(1, PlayerView::ChaseNear);
    let flat = |_: usize, _: V3| Some(0.0);
    c.step_on(&s, &mut w, &flat);
    assert!(shot(&w, 0).eye[1] < 0.0, "no floor: under the road");
    s.floor = Some(Floor { height_m: 0.3 });
    let mut c = RaceCameras::new(1, PlayerView::ChaseNear);
    c.step_on(&s, &mut w, &flat);
    let low = shot(&w, 0);
    assert!((low.eye[1] - 0.3).abs() < 1e-9, "on the floor: {:?}", low.eye);
    let back = math::length(math::sub(low.eye, w.physics.motion.rows[0].position));
    assert!((back - 1.8f64.hypot(5.4)).abs() < 1e-9, "the same way back");
    c.step(&s, &mut w);
    assert!(shot(&w, 0).eye[1] < 0.0, "no course: no floor");
    w.physics.motion.rows[0].rotation = math::euler(TURN / 2.0, 0.0, 0.0);
    let mut c = RaceCameras::new(1, PlayerView::ChaseNear);
    c.step_on(&s, &mut w, &flat);
    assert!((shot(&w, 0).eye[1] - 1.8).abs() < 1e-9, "level: as it was");
}
