use super::*;

#[test]
fn three_point_turn_after_a_pinned_crawl() {
    let mut f = FixCar::default();
    let dt = 1.0 / 120.0;
    let mut t = 0.0;
    // state 4, reversing, rear right corner on the wall, 2 km/h backward
    while !f.rear_exit(dt, 4, -1, 8, -2276) {
        t += dt;
        assert!(t < 1.0);
    }
    assert!((t - PINNED_S).abs() < 2.0 * dt);
    // the forward leg holds, then ends on a front hit
    assert!(f.rear_exit(dt, 4, -1, 0, 0));
    assert!(!f.rear_exit(dt, 4, -1, 1, 0));
    assert_eq!(f.forward_s, 0.0);
    // state 0 or driving forward never triggers it
    let mut g = FixCar::default();
    for _ in 0..1000 {
        assert!(!g.rear_exit(dt, 0, -1, 8, 0));
        assert!(!g.rear_exit(dt, 4, 1, 8, 0));
    }
}

/// A car on the edge of GT2's window is done reversing after half a second; not with its nose on a wall, not while it
/// points elsewhere, and not while it still rolls.
#[test]
fn a_car_with_its_way_ahead_is_done_reversing() {
    let dt = 1.0 / 120.0;
    let after = |aerr: i32, wr: u8, sp: i32| {
        let mut f = FixCar::default();
        (1..1200).find(|_| f.way_ahead(dt, aerr, wr, sp)).map(|n| f64::from(n) * dt)
    };
    for (aerr, sp) in [(120, 0), (135, -700), (120, 700)] {
        let s = after(aerr, 0, sp).expect("it ends");
        assert!((s - WAY_S).abs() < 2.0 * dt, "{s}");
    }
    assert!(after(120, 8, 0).is_some(), "a rear corner is GT2's own way out");
    for (aerr, wr, sp) in [(120, 1, 0), (120, 2, 0), (300, 0, 0), (120, 0, -8000), (140, 0, 0)] {
        assert_eq!(after(aerr, wr, sp), None, "{aerr} {wr} {sp}");
    }
    // the half second is one stretch
    let mut f = FixCar::default();
    for k in 0..1000 {
        assert!(!f.way_ahead(dt, if k % 50 == 49 { 400 } else { 120 }, 0, 0));
    }
    assert!(forward_window(-4096) > forward_window(-2048) && forward_window(-40_000) == 682);
    // dumps of recordings from before have no such field
    assert!(!format!("{:?}", FixCar::default()).contains("way_s"));
}

/// On an open course the cars start at the end of the length and drive over its start: progress with the wrap, and one
/// that stands there is stuck all the same.
#[test]
fn cars_behind_an_open_courses_start_make_progress() {
    let len = 7000 << 16;
    let run = |wraps: bool, mps: f64| {
        let mut f = FixCar::default();
        (0..40).any(|k| {
            let d = (f64::from(len) + f64::from(k) * mps * 65536.0 - 6553.6) as i32 % len;
            f.progress(1.0, CourseDistanceQ(d), len, wraps, 15.0, None)
        })
    };
    assert!(run(false, 20.0), "as it was");
    assert!(!run(true, 20.0));
    assert!(run(true, 0.0) && run(true, 0.3));
}

#[test]
fn progress_clock_wraps_at_the_lap_line() {
    let len = 1000 << 16;
    let mut f = FixCar::default();
    let dt = 0.5;
    assert!(!f.progress(dt, CourseDistanceQ(995 << 16), len, true, 15.0, None));
    // 12 m on, over the lap line: progress
    assert!(!f.progress(dt, CourseDistanceQ(7 << 16), len, true, 15.0, None));
    assert_eq!(f.mark, Some(CourseDistanceQ(7 << 16)));
    // standing still: stuck after 15 s
    let mut stuck = false;
    for _ in 0..30 {
        stuck = f.progress(dt, CourseDistanceQ(8 << 16), len, true, 15.0, None);
    }
    assert!(stuck);
    // backward does not count as progress
    let mut g = FixCar::default();
    g.progress(dt, CourseDistanceQ(500 << 16), len, true, 15.0, None);
    g.progress(dt, CourseDistanceQ(480 << 16), len, true, 15.0, None);
    assert_eq!(g.mark, Some(CourseDistanceQ(500 << 16)));
}

/// On classic a car that backs along the course under 2 m/s counts as standing; one that drives off does not.
#[test]
fn crawling_is_no_progress_on_classic() {
    let run = |mps: f64, own: bool| {
        let (mut f, mut c) = (FixCar::default(), 0.0);
        (0..6000).find(|k| {
            let d = CourseDistanceQ((f64::from(*k) / 60.0 * mps * 65536.0) as i32);
            f.progress(1.0 / 60.0, d, 0, false, 15.0, own.then_some(&mut c))
        })
    };
    assert!(run(0.9, true).is_some_and(|k| (890..920).contains(&k)));
    assert_eq!([run(0.9, false), run(2.5, true), run(30.0, true)], [None; 3]);
    assert_eq!(run(0.0, true), run(0.0, false), "standing as before");
    // slow once, then off again: the slow stretch is forgotten
    let (mut f, mut c) = (FixCar::default(), 0.0);
    for (t, d) in [(0.0, 0), (8.0, 10), (1.0, 20), (14.0, 25)] {
        assert!(!f.progress(t, CourseDistanceQ(d << 16), 0, false, 15.0, Some(&mut c)), "at {d} m");
    }
    assert!(f.progress(1.0, CourseDistanceQ(25 << 16), 0, false, 15.0, Some(&mut c)));
}

#[test]
fn recovery_debug_form_is_the_hashed_one() {
    use crate::components::race::Recovery;
    // the typed-state hash streams the Debug form: the names from before the rename
    assert_eq!(format!("{:?}", Recovery::Reverse), "Recover");
    assert_eq!(format!("{:?}", Recovery::Recover), "Reverse");
    assert_eq!(Recovery::Reverse.code(), 3);
    assert_eq!(format!("{:?}", Recovery::Other(7)), "Other(7)");
}

#[test]
fn crawl_steering_flips_for_reverse() {
    assert_eq!(crawl_steer(1000, 1), 341);
    assert_eq!(crawl_steer(1000, -1), -341);
    assert_eq!(crawl_steer(-1000, 1), -341);
    assert_eq!(crawl_steer(0, 1), 0);
}
