//! The title-neutral camera rules against GT2's integer camera's answers on made-up rows (`made-up.txt` in the
//! tapes' folder, written while that camera was still in the tree): the row choice, the progress, both
//! path kinds, the follow, fixed and tracking cameras, and the lag spring against the integer form.
//! No game data: the rows are made up and GT2's sine table was computed.
//!
//! `cargo test --release -p camera --test made_up -- --ignored --nocapture`. `GTL_CAMERA_TAPES`: the tapes' folder.

mod common;

use camera::shots::{self, Lag, LagGains};
use common::{Reference, UNIT, axes_gap, gap, matrix, meters, radians};
use title_gt2::course::cameras::TvShot;

/// GT2's look-at works to 12 bits on vectors scaled to about 15.
const AXES_TOL: f64 = 3.0 / 4096.0;

/// A GT2 answer: the matrix (4.12 as floats), the eye (course units) and H.
fn answer(v: &[f64]) -> ([[f64; 3]; 3], [f64; 3], f64) {
    (
        matrix(&v[..9]).map(|r| r.map(|x| x / 4096.0)),
        [v[9], v[10], v[11]].map(|x| x / UNIT),
        v[12],
    )
}

#[test]
#[ignore = "needs the integer camera's answers in the tapes' folder"]
fn the_camera_rules_equal_gt2s_on_made_up_rows() {
    let mut r = Reference::open("made-up.txt");

    r.part("rows");
    let length = f64::from(common::MADE_UP_LENGTH) / UNIT;
    for (t, asks) in common::made_up_tables() {
        let rows = common::rows(&t);
        let (mut found, mut none) = (0, 0);
        for (lap, d) in asks {
            let want = r.numbers();
            let i = rows.select(lap, f64::from(d) / UNIT, length);
            assert_eq!(
                i.map_or(-1.0, |i| i as f64),
                want[0],
                "lap {lap} d {d} fold {}",
                t.lap_modulus
            );
            match i {
                Some(i) => {
                    found += 1;
                    let uf = rows.rows[i].progress(f64::from(d) / UNIT, length);
                    assert!(
                        (uf - want[1] / 4096.0).abs() <= 1.0 / 4096.0,
                        "progress {uf} against {}",
                        want[1]
                    );
                }
                None => none += 1,
            }
        }
        assert!(found > 1000 && none > 1000, "both outcomes sampled: {found} {none}");
    }

    r.part("paths");
    let mut worst = 0f64;
    for (k, p) in common::made_up_paths().iter().enumerate() {
        let f = common::path(p);
        let tol = common::longest(p) / 4096.0 + 0.001;
        for u in common::path_steps() {
            let w = r.numbers();
            let d = gap(f.point(f64::from(u) / 4096.0), [w[0], w[1], w[2]]);
            assert!(d <= tol, "path {k} at {u}: {d} m apart (allowed {tol})");
            worst = worst.max(d);
        }
    }
    println!("paths: worst {worst:.4} m");
    assert_eq!(camera::Path::Linear(Vec::new()).point(0.5), [0.0; 3]);

    r.part("aims");
    let (mut clamped, mut free) = (0, 0);
    for (k, a) in common::made_up_aims().iter().enumerate() {
        let f = common::path(&a.path);
        let uf = f64::from(a.u) / 4096.0;
        let target = meters(a.target);
        let tol = common::longest(&a.path) / 4096.0 + 0.001;
        // follow
        let (m, e, h) = answer(&r.numbers());
        let v = shots::follow(a.zoom.map(|z| f64::from(z) / 160.0), &f, uf, target);
        assert!(gap(v.eye, e) <= tol, "follow {k}: eye");
        // the aim moves with the eye: allow the eye's tolerance over the distance on top of the 12 bits
        let dist = gap(target, v.eye).max(1.0);
        assert!(axes_gap(&v.axes, &m) <= AXES_TOL + 2.0 * tol / dist, "follow {k}: axes");
        assert!(
            (v.focal * 160.0 - h).abs() <= 1.0,
            "follow {k}: H {h} against {}",
            v.focal * 160.0
        );
        // tracking, with bounds in order and swapped
        let (m, e, h) = answer(&r.numbers());
        let (hi, lo) = a.bounds;
        let v = shots::tracking(
            f64::from(hi) / 160.0,
            f64::from(lo) / 160.0,
            common::fill(a.scale),
            &f,
            uf,
            target,
            common::radius_m(common::MODEL),
        );
        assert!(gap(v.eye, e) <= tol, "tracking {k}: eye");
        assert!(
            axes_gap(&v.axes, &m) <= AXES_TOL + 2.0 * tol / dist,
            "tracking {k}: axes"
        );
        // GT2 measures the distance in whole 1/64 m (each axis cut to 1/64 m first) and divides in whole numbers
        let hf = v.focal * 160.0;
        let allowed = 4.0 + h * 3.0 / (dist * 64.0);
        assert!((hf - h).abs() <= allowed, "tracking {k}: H {h} against {hf}");
        if h == f64::from(hi) || h == f64::from(lo) {
            clamped += 1;
        } else {
            free += 1;
        }
    }
    assert!(
        clamped > 20 && free > 20,
        "both the bounds and the free zoom sampled: {clamped} {free}"
    );

    r.part("fixed");
    for (zoom, eye, angles) in common::made_up_fixed() {
        let w = r.numbers();
        let (m, e, h) = answer(&w);
        let camera::Shot::Fixed {
            eye: ef,
            yaw,
            pitch,
            roll,
            focal,
        } = common::shot(&TvShot::Fixed {
            zoom,
            eye,
            angles,
            pad: 0,
        })
        else {
            panic!("a fixed shot")
        };
        let v = shots::fixed(ef, yaw, pitch, roll, focal);
        assert_eq!(v.eye, e);
        assert!(axes_gap(&v.axes, &m) <= AXES_TOL, "angles {angles:?}");
        assert_eq!(v.focal * 160.0, h);
        // and GT2's general matrix of three angles
        let g = matrix(&w[13..22]).map(|r| r.map(|x| x / 4096.0));
        let f = camera::math::euler(
            radians(i32::from(angles[0])),
            radians(i32::from(angles[1])),
            radians(i32::from(angles[2])),
        );
        assert!(axes_gap(&f, &g) <= AXES_TOL);
    }

    r.part("lag");
    let mut lag = Lag::settled(0.0, 0.0);
    let gains = LagGains::default();
    let (mut worst, mut largest) = (0f64, 0f64);
    for (heading, pitch) in common::made_up_lag() {
        let w = r.numbers();
        lag.step(
            &gains,
            radians(heading),
            radians(pitch),
            f64::from(common::LAG_DT) / 65536.0,
        );
        let units = |r: f64| r / core::f64::consts::TAU * 4096.0;
        worst = worst
            .max((units(lag.yaw_lag) - w[0]).abs())
            .max((units(lag.pitch_lag) - w[1]).abs());
        largest = largest.max(w[0].abs());
    }
    // The integer spring cuts each tick's angle step and rate step to whole units toward zero: up to half a unit
    // a tick (15 units a second) is lost, which the spring makes up with a standing offset of that over (stiffness
    // / damping): 5 units on yaw, 7.5 on pitch (0.09 degree each), plus the cut of the rate.
    println!("lag spring: worst {worst:.2} units of 4,096 a turn; largest yaw lag {largest}");
    assert!(largest > 100.0, "the spring was moved");
    assert!(worst <= 12.0, "{worst}");
    r.done();
}
