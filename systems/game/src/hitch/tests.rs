use super::*;
use std::time::Duration;

#[test]
fn a_long_frame_gets_a_line_and_the_race_a_summary() {
    let mut h = Hitch::new(Some(60.0), false);
    assert!((h.threshold_ms() - 25.0).abs() < 1e-9);
    let t = Instant::now();
    let p = Parts::default();
    // the race's first picture: the setup line, no gap yet
    let l = h.presented(t, 1, "Race(Racing)", true, p.clone());
    assert!(l[0].starts_with("hitch: display frame 16.67 ms"));
    assert!(
        h.presented(t + Duration::from_millis(16), 2, "Race(Racing)", true, p.clone())
            .is_empty()
    );
    let slow = Parts {
        ticks: 2,
        sim_ns: 30_000_000,
        ..p.clone()
    };
    let l = h.presented(t + Duration::from_millis(56), 3, "Race(Racing)", true, slow);
    assert_eq!(l.len(), 1);
    assert!(
        l[0].contains("gap 40.0 ms") && l[0].contains("main cost: sim ticks"),
        "{}",
        l[0]
    );
    let l = h.presented(t + Duration::from_millis(72), 4, "Results", false, p.clone());
    assert!(l[0].starts_with("hitch: race summary: 3 frames"), "{}", l[0]);
    assert!(l[0].contains("1 long") && l[0].contains("sim ticks 1"), "{}", l[0]);
}

#[test]
fn the_summary_says_the_latency_and_when_the_frames_waited_for_the_display() {
    let mut h = Hitch::new(Some(60.0), false);
    h.set_vsync(true);
    let t = Instant::now();
    let mut p = Parts::default();
    h.presented(t, 1, "Race(Racing)", true, p.clone());
    p.input(10_000_000);
    p.input(20_000_000);
    p.tick_to_present_ns = Some(5_000_000);
    h.presented(t + Duration::from_millis(16), 2, "Race(Racing)", true, p.clone());
    // six long frames that waited for the display
    let waited = Parts {
        wait_ns: 40_000_000,
        ..Parts::default()
    };
    for k in 0..6u64 {
        h.presented(
            t + Duration::from_millis(66 + 50 * k),
            3 + k,
            "Race(Racing)",
            true,
            waited.clone(),
        );
    }
    let l = h.finish().unwrap();
    assert!(
        l.contains("input to tick mean 15.0 ms, max 20.0 (2 inputs), tick to present mean 5.0 ms"),
        "{l}"
    );
    assert!(l.contains("`present = mailbox`"), "{l}");
    // not on a window that already draws without waiting
    h.set_vsync(false);
    h.presented(t, 1, "Race(Racing)", true, Parts::default());
    for k in 0..6u64 {
        h.presented(
            t + Duration::from_millis(50 * (k + 1)),
            2 + k,
            "Race(Racing)",
            true,
            waited.clone(),
        );
    }
    assert!(!h.finish().unwrap().contains("mailbox"));
}

#[test]
fn ticks_and_reads_on_their_own_threads_are_not_the_frames_cost() {
    let mut h = Hitch::new(Some(60.0), false);
    let t = Instant::now();
    h.presented(t, 1, "Race(Racing)", true, Parts::default());
    let p = Parts {
        ticks: 2,
        sim_ns: 30_000_000,
        sim_thread: true,
        pads_ns: 1_000_000,
        pads_thread: true,
        ..Parts::default()
    };
    let l = h.presented(t + Duration::from_millis(40), 2, "Race(Racing)", true, p.clone());
    assert!(
        l[0].contains("sim 30.0 (2 ticks, own thread, waited 0.0), pads 1.0 (own thread)")
            && l[0].contains("other 40.0")
            && l[0].contains("main cost: outside the frame"),
        "{}",
        l[0]
    );
}

#[test]
fn the_rest_of_the_gap_is_split_and_the_course_place_is_said() {
    let mut h = Hitch::new(Some(240.0), false);
    let t = Instant::now();
    let at = |m: f64, sector: u8| Progress {
        route_m: m,
        length_m: 1000.0,
        lap: 1,
        sector,
        sectors: 3,
    };
    h.presented(
        t,
        1,
        "Race(Racing)",
        true,
        Parts {
            course: Some(at(10.0, 0)),
            ..Parts::default()
        },
    );
    // a sector line in this frame's ticks, and a long frame right after it
    let crossing = Parts {
        course: Some(at(250.0, 1)),
        crossed: Some((40, "sector 0->1".into())),
        ..Parts::default()
    };
    h.presented(t + Duration::from_millis(4), 40, "Race(Racing)", true, crossing);
    let p = Parts {
        course: Some(at(251.0, 1)),
        handler_ns: 3_000_000,
        winit_ns: 1_000_000,
        idle_ns: 20_000_000,
        sleep_ns: 2_000_000,
        build_ns: 2_000_000,
        ..Parts::default()
    };
    let l = h.presented(t + Duration::from_millis(30), 41, "Race(Racing)", true, p);
    assert!(
        l[0].contains("(our handlers 1.0, winit 1.0, not in our code 18.0)")
            && l[0].contains("main cost: outside the frame: not in our code")
            && l[0].contains("course: 251.0 m of 1000.0, lap 1, sector 1 of 3")
            && l[0].contains("last crossed sector 0->1 at tick 40 (1 ticks, 1 frames before this one)"),
        "{}",
        l[0]
    );
    let sum = h.finish().unwrap();
    assert!(sum.contains("(at a lap or sector line) 1"), "{sum}");
}

#[test]
fn a_long_sim_tick_and_a_long_wait_get_lines() {
    let mut h = Hitch::new(Some(60.0), false);
    let t = Instant::now();
    let quick = SimTick {
        tick: 5,
        total_ns: 300_000,
        ..SimTick::default()
    };
    assert!(h.sim_tick(t, &quick, None).is_none());
    let slow = SimTick {
        tick: 6,
        total_ns: 12_000_000,
        record_ns: 11_000_000,
        ..SimTick::default()
    };
    let l = h.sim_tick(t, &slow, None).unwrap();
    assert!(
        l.starts_with("hitch: sim tick 6 took 12.0 ms: inbox 0.00, recorder 11.00"),
        "{l}"
    );
    let own = SimTick { on_own: true, ..quick };
    assert!(h.sim_tick(t, &own, None).unwrap().contains("without the window's ask"));
    assert!(h.sim_wait(t, 6, 1_000_000).is_none());
    assert!(h.sim_wait(t, 6, 4_100_000).unwrap().contains("waited 4.1 ms"));
}

#[test]
fn lines_are_rate_limited() {
    let mut h = Hitch::new(None, false);
    let t = Instant::now();
    let mut shown = 0;
    for k in 0..30u64 {
        shown += h
            .presented(t + Duration::from_millis(30 * k), k, "Menu", false, Parts::default())
            .len();
    }
    // 29 gaps of 30 ms in 0.87 s: twenty lines
    assert_eq!(shown, 20);
}
