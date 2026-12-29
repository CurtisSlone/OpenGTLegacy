use super::*;

/// What a level is found to take and how long it was drawn, its pictures taking `at`(ms since it began).
fn level(at: impl Fn(f64) -> f64, wake: f64) -> (f64, f64) {
    let (mut each, mut t) = (Vec::new(), 0.0);
    while !judge(&each, 11.0, wake) {
        each.push(at(t));
        t += at(t);
    }
    (at_end(&each), t)
}

#[test]
fn a_fast_level_is_not_drawn_longer() {
    assert_eq!(level(|_| 5.0, WAKE), (5.0, 350.0));
    assert_eq!(level(|_| 1.0, WAKE), (1.0, MOST as f64));
    // one hitch
    assert_eq!(level(|t| if (200.0..206.0).contains(&t) { 60.0 } else { 6.0 }, WAKE).0, 6.0);
}

#[test]
fn a_sleeping_card_is_judged_awake() {
    // a tenth of its clock for the first 600 ms
    let (t, long) = level(|t| if t < 600.0 { 60.0 } else { 6.0 }, WAKE);
    assert_eq!(t, 6.0);
    assert!(long < LEVEL + WAKE, "{long}");
    // the clock goes up step by step
    assert!(level(|t| (60.0 - t / 20.0).max(8.0), WAKE).0 <= 11.0);
    // a software adapter has no clock to wait for
    assert_eq!(level(|t| if t < 600.0 { 60.0 } else { 6.0 }, 0.0).0, 60.0);
}

#[test]
fn a_slow_card_is_found_slow_in_bounded_time() {
    for ms in [15.0, 90.0, 400.0] {
        let (t, long) = level(|_| ms, WAKE);
        assert_eq!(t, ms);
        assert!(long < LEVEL + WAKE + ms, "{long}");
    }
    // awake after 100 ms and still slow: no need for all of it
    let (t, long) = level(|t| if t < 100.0 { 50.0 } else { 20.0 }, WAKE);
    assert_eq!(t, 20.0);
    assert!(long < 800.0, "{long}");
    assert_eq!(at_end(&[]), 0.0);
}
