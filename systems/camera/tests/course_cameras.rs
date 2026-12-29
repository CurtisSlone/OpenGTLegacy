//! The title-neutral director against GT2's own replay camera on every TV camera of GT2's disc, from the answers
//! GT2's integer camera gave (`course-cameras.txt` in the tapes' folder, written while that
//! camera was still in the tree): `camera::Director` on each course's rows in real units (`common::rows`), the same cars
//! and the same buttons, step by step. Compared each step: the row chosen, the cut, the eye, the axes, the zoom and
//! the inside flag; then the car views (the mode and view buttons through GT2's nine) and the step to another car.
//!
//! `cargo test --release -p camera --test course_cameras -- --ignored --nocapture`. `GT2_DISC` (the disc image; the
//! test does nothing without it), `GT2_INSTALLED` (the installed OVol, default `~/.cache/gt-legacy/ovol/gt2`),
//! `GTL_CAMERA_TAPES`.

mod common;

use std::path::PathBuf;

use camera::director::{Buttons, CarView, Director, Frame, Setup, Source};
use camera::shots::{ChaseOffset, LagGains, Mount, Mounts, Side, Subject};
use common::{H_HALF, Reference, UNIT, axes_gap, gap, matrix};
use title_disc::image::Image;
use ovol::io::Ovol;
use profile_classic::load::ClassicData;
use title_gt2::course;
use title_gt2::course::cameras;
use title_gt2::vol::Gt2Disc;

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

/// The disc image, from `GT2_DISC`; none set, the test has nothing to read.
fn disc_path() -> Option<PathBuf> {
    std::env::var_os("GT2_DISC").map(PathBuf::from)
}

fn installed() -> PathBuf {
    std::env::var_os("GT2_INSTALLED")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".cache/gt-legacy/ovol/gt2"))
}

/// The director's set-up for a GT2 race from GT2's camera tables: the on-board mounts, the chase offsets, the lens.
fn setup(data: &ClassicData) -> Setup {
    let ct = &data.tables.camera;
    let mounts = Mounts {
        rows: ct
            .onboard
            .iter()
            .enumerate()
            .map(|(k, r)| Mount {
                side: match k {
                    8 | 10 => Side::Left,
                    9 | 11 => Side::Right,
                    _ => Side::None,
                },
                level: k >= 12,
                inside: k == 0 || k == 7,
                ..Mount::from_units(r.offset, r.turn, r.tilt, 1.0 / UNIT, 4096.0)
            })
            .collect(),
        side_gap_m: 19_660.0 / UNIT,
    };
    let chase = ct.chase.map(|c| {
        let (up_m, back_m) = c.meters();
        ChaseOffset { up_m, back_m }
    });
    Setup {
        mounts,
        chase,
        lag: LagGains::default(),
        car_focal: f64::from(ct.fov_h[1]) / H_HALF,
        fallback: CarView::ChaseFar,
        dt: 1.0 / 30.0,
    }
}

/// What the comparison found.
#[derive(Default)]
struct Tally {
    steps: usize,
    rows: [usize; 4],
    fallback: usize,
    car_views: usize,
    cuts: usize,
    eye: f64,
    axes: f64,
    h: f64,
}

/// One step's line: the cars, the buttons, GT2's answer and its tolerance.
struct Step {
    cars: Vec<Subject>,
    buttons: Buttons,
    row: Option<usize>,
    target: usize,
    cut: bool,
    inside: bool,
    eye: [f64; 3],
    axes: [[f64; 3]; 3],
    h: f64,
    tol: [f64; 3],
    kind: Option<usize>,
}

fn step(v: &[f64]) -> Step {
    let n = v[0] as usize;
    let cars = (0..n)
        .map(|k| {
            let c = &v[1 + 17 * k..1 + 17 * (k + 1)];
            Subject {
                position: [c[0], c[1], c[2]],
                axes: matrix(&c[3..12]),
                lap: c[12] as i32,
                distance_m: c[13],
                place: c[14] as u8,
                radius_m: c[15],
                half_width_m: c[16],
            }
        })
        .collect();
    let w = &v[1 + 17 * n..];
    let on = |x: f64| x != 0.0;
    let index = |x: f64| (x >= 0.0).then_some(x as usize);
    Step {
        cars,
        buttons: Buttons {
            car_ahead: on(w[0]),
            car_behind: on(w[1]),
            mode: on(w[2]),
            view: on(w[3]),
        },
        row: index(w[4]),
        target: w[5] as usize,
        cut: on(w[6]),
        inside: on(w[7]),
        eye: [w[8], w[9], w[10]],
        axes: matrix(&w[11..20]),
        h: w[20],
        tol: [w[21], w[22], w[23]],
        kind: index(w[24]),
    }
}

#[test]
#[ignore = "needs the GT2 disc, an installed GT2 OVol and the integer camera's answers"]
fn the_director_equals_gt2s_replay_camera_on_every_course() {
    let o = Ovol::open(&installed()).expect("the installed OVol");
    let data = ClassicData::read(&o).expect("GT2's classic records");
    let setup = setup(&data);
    let Some(disc_path) = disc_path() else {
        eprintln!("GT2_DISC is not set: nothing to compare");
        return;
    };
    let img = Image::open(&disc_path).expect("the disc image");
    let disc = Gt2Disc::open(&img).expect("GT2.VOL");
    let mut r = Reference::open("course-cameras.txt");
    let mut tally = Tally::default();
    let mut courses = 0;
    let mut line = r.text();
    while let Some(head) = line.strip_prefix("course ").map(str::to_owned) {
        let (stem, length_m) = head.rsplit_once(' ').expect("a course line");
        let length_m: f64 = length_m.parse().expect("the course's length");
        let bytes = course::file(&disc, stem, "tro").expect("tro");
        let rows = common::rows(&cameras::parse(&bytes).unwrap_or_else(|e| panic!("{stem}: {e}")));
        let mut director = Director::new(0);
        courses += 1;
        loop {
            line = r.next_line().unwrap_or_default();
            if line.is_empty() || line.starts_with("course ") {
                break;
            }
            let (numbers, what) = line.split_once(" | ").expect("a step line");
            let v: Vec<f64> = numbers
                .split_whitespace()
                .map(|x| x.parse().expect("a number"))
                .collect();
            let s = step(&v);
            let at = format!("{stem}: {what}");
            let frame = Frame {
                cameras: Some(&rows),
                length_m,
                cars: &s.cars,
                buttons: s.buttons,
            };
            let p = director.step(&setup, &frame).expect("cars");
            // the same camera chosen
            match p.source {
                Source::Row(i) => assert_eq!(s.row, Some(i), "{at}: the row"),
                Source::Car(_) => assert_eq!(s.row, None, "{at}: no row"),
            }
            assert_eq!(s.target, p.target, "{at}: the car watched");
            assert_eq!(s.cut, p.cut, "{at}: the cut ({:?})", p.source);
            assert_eq!(s.inside, p.inside, "{at}: inside");
            // the same picture: the eye, the axes, the zoom
            let (de, da) = (gap(p.view.eye, s.eye), axes_gap(&p.view.axes, &s.axes));
            let dh = (p.view.focal * H_HALF - s.h).abs();
            let [eye_tol, axes_tol, h_tol] = s.tol;
            assert!(de <= eye_tol, "{at}: the eye is {de:.4} m off ({:?})", p.source);
            assert!(
                da <= axes_tol,
                "{at}: the axes are {da:.5} off, allowed {axes_tol:.5} ({:?})",
                p.source
            );
            assert!(
                dh <= h_tol,
                "{at}: H {} against {:.2} ({:?})",
                s.h,
                p.view.focal * H_HALF,
                p.source
            );
            tally.steps += 1;
            tally.cuts += usize::from(p.cut);
            match (p.source, s.kind) {
                (Source::Row(_), Some(k)) if k < 4 => tally.rows[k] += 1,
                (Source::Row(_), _) => {}
                (Source::Car(_), _) if director.mode == camera::Mode::Tv => tally.fallback += 1,
                (Source::Car(_), _) => tally.car_views += 1,
            }
            tally.eye = tally.eye.max(de);
            tally.axes = tally.axes.max(da);
            tally.h = tally.h.max(dh);
        }
    }
    r.done();
    println!(
        "{courses} courses, {} steps: follow {}, fixed {}, on-board {}, tracking {}, no row (fallback view) {}, car views \
         {}; {} cuts; worst eye {:.4} m, axes {:.5}, H {:.2}",
        tally.steps,
        tally.rows[0],
        tally.rows[1],
        tally.rows[2],
        tally.rows[3],
        tally.fallback,
        tally.car_views,
        tally.cuts,
        tally.eye,
        tally.axes,
        tally.h
    );
    assert!(courses > 10, "{courses} courses");
    assert!(
        tally.rows.iter().all(|n| *n > 0) && tally.fallback > 0 && tally.car_views > 0,
        "every kind compared"
    );
}
