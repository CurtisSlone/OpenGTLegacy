use super::*;
use crate::rows::{CameraRow, Path, PathPoint};
use crate::shots::{Mount, Side};

fn setup() -> Setup {
    let mut rows = vec![Mount::default(); 13];
    rows[0] = Mount { offset: [0.0, 0.8, 0.0], inside: true, ..Mount::default() };
    rows[8] = Mount { offset: [0.0, 0.4, 0.0], side: Side::Left, ..Mount::default() };
    rows[12] = Mount { offset: [0.0, 15.0, 0.0], level: true, ..Mount::default() };
    Setup {
        mounts: Mounts { rows, side_gap_m: 0.3 },
        chase: [ChaseOffset { up_m: 1.8, back_m: 5.4 }, ChaseOffset { up_m: 1.8, back_m: 6.8 }],
        lag: LagGains::default(),
        car_focal: 1.35,
        fallback: CarView::ChaseFar,
        dt: 1.0 / 30.0,
    }
}

fn car(place: u8, distance_m: f64) -> Subject {
    Subject {
        position: [distance_m, 0.0, 0.0],
        axes: math::IDENTITY,
        lap: 1,
        distance_m,
        place,
        radius_m: 2.0,
        half_width_m: 0.9,
    }
}

fn table() -> CourseCameras {
    let eye = |x: f64| Path::Linear(vec![PathPoint { length: 0.0, point: [x, 5.0, 20.0] }]);
    CourseCameras {
        lap_fold: 1,
        rows: vec![
            CameraRow {
                lap_first: 1,
                lap_last: 1,
                from_m: 0.0,
                to_m: 100.0,
                shot: Shot::Tracking { focal_max: 4.0, focal_min: 2.0, fill: 1.0, path: eye(50.0) },
            },
            CameraRow {
                lap_first: 1,
                lap_last: 1,
                from_m: 100.0,
                to_m: 200.0,
                shot: Shot::Follow { focal: [2.0, 3.0], path: eye(150.0) },
            },
            CameraRow { lap_first: 1, lap_last: 1, from_m: 300.0, to_m: 400.0, shot: Shot::OnBoard { mount: 0, focal: 1.5 } },
            CameraRow { lap_first: 1, lap_last: 1, from_m: 400.0, to_m: 500.0, shot: Shot::Hold },
        ],
    }
}

fn frame<'a>(t: &'a CourseCameras, cars: &'a [Subject], buttons: Buttons) -> Frame<'a> {
    Frame { cameras: Some(t), length_m: 1000.0, cars, buttons }
}

#[test]
fn tv_rows_cut_when_the_row_changes_and_fall_back_in_a_gap() {
    let (s, t) = (setup(), table());
    let mut d = Director::new(0);
    let at = |d: &mut Director, m: f64| d.step(&s, &frame(&t, &[car(1, m)], Buttons::default())).expect("a car");
    let p = at(&mut d, 10.0);
    assert_eq!((p.source, p.cut, p.inside), (Source::Row(0), true, false));
    assert_eq!(p.view.eye, [50.0, 5.0, 20.0]);
    let p = at(&mut d, 20.0);
    assert_eq!((p.source, p.cut), (Source::Row(0), false));
    let p = at(&mut d, 150.0);
    assert_eq!((p.source, p.cut, p.view.focal), (Source::Row(1), true, 2.5));
    // 200..300: no row: the fallback car view, a cut in and a cut out
    let p = at(&mut d, 250.0);
    assert_eq!((p.source, p.cut), (Source::Car(CarView::ChaseFar), true));
    assert_eq!(p.view.eye, [250.0, 1.8, 6.8]);
    let p = at(&mut d, 350.0);
    assert_eq!((p.source, p.cut, p.inside, p.view.focal), (Source::Row(2), true, true, 1.5));
    assert_eq!(p.view.eye, [350.0, 0.8, 0.0]);
    // a row with no camera of the game's own keeps the last picture's camera
    let q = at(&mut d, 450.0);
    assert_eq!((q.source, q.cut, q.view), (Source::Row(3), true, p.view));
    // lap 2 folds onto lap 1
    let mut second = car(1, 10.0);
    second.lap = 2;
    let p = d.step(&s, &frame(&t, &[second], Buttons::default())).expect("a car");
    assert_eq!(p.source, Source::Row(0));
}

#[test]
fn the_buttons_step_mode_view_and_car() {
    let (s, t) = (setup(), table());
    let cars = [car(2, 10.0), car(1, 30.0), car(3, 5.0)];
    let mut d = Director::new(0);
    let press = |d: &mut Director, b: Buttons| d.step(&s, &frame(&t, &cars, b)).expect("cars");
    assert_eq!(press(&mut d, Buttons::default()).target, 0);
    // one place ahead: the leader (car 1); ahead of the leader wraps to the last place (car 2)
    let p = press(&mut d, Buttons { car_ahead: true, ..Buttons::default() });
    assert_eq!((p.target, p.cut), (1, true));
    assert_eq!(press(&mut d, Buttons { car_ahead: true, ..Buttons::default() }).target, 2);
    // behind the last wraps to the leader; both at once does nothing
    assert_eq!(press(&mut d, Buttons { car_behind: true, ..Buttons::default() }).target, 1);
    assert_eq!(press(&mut d, Buttons { car_behind: true, car_ahead: true, ..Buttons::default() }).target, 1);
    // the car views: the mode button, then the view button through GT2's nine
    let p = press(&mut d, Buttons { mode: true, ..Buttons::default() });
    assert_eq!((p.source, p.inside, p.cut), (Source::Car(CarView::Mount(0)), true, true));
    let mut seen = Vec::new();
    for _ in 0..9 {
        seen.push(press(&mut d, Buttons { view: true, ..Buttons::default() }).source);
    }
    let want: Vec<Source> = (1..10).map(|k| Source::Car(CAR_VIEWS[k % 9])).collect();
    assert_eq!(seen, want);
    // the view button in the TV mode steps the choice without changing the picture
    let p = press(&mut d, Buttons { mode: true, ..Buttons::default() });
    assert_eq!((d.mode, p.source), (Mode::Tv, Source::Row(0)));
    let p = press(&mut d, Buttons { view: true, ..Buttons::default() });
    assert_eq!((d.car_view, p.source, p.cut), (1, Source::Row(0), false));
}

#[test]
fn a_seek_cuts_and_settles_the_chase_camera() {
    let s = setup();
    let mut d = Director::new(0);
    d.mode = Mode::Car;
    d.car_view = 1;
    let none = CourseCameras::default();
    let mut c = car(1, 0.0);
    let step = |d: &mut Director, c: Subject| d.step(&s, &frame(&none, &[c], Buttons::default())).expect("a car");
    assert!(step(&mut d, c).cut);
    // the car turns a quarter: the chase camera trails
    c.axes = math::euler(core::f64::consts::FRAC_PI_2, 0.0, 0.0);
    let p = step(&mut d, c);
    assert!(!p.cut);
    let (yaw, _) = math::yaw_pitch(&p.view.axes);
    assert!(yaw > 0.0 && yaw < 0.1, "{yaw}");
    // after a seek the camera is straight behind the car, and the picture cuts
    d.reset();
    let p = step(&mut d, c);
    let (yaw, _) = math::yaw_pitch(&p.view.axes);
    assert!(p.cut && (yaw - core::f64::consts::FRAC_PI_2).abs() < 1e-12);
    assert_eq!(d.step(&s, &frame(&none, &[], Buttons::default())), None);
}
