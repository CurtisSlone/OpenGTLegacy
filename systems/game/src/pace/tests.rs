use super::*;

fn rate(limit: u16, present: Present, hz: Option<f64>) -> Option<f64> {
    period(limit, present, hz).map(|p| 1.0 / p.as_secs_f64())
}

#[test]
fn the_limit_follows_the_display_and_the_present_mode() {
    use Present::{Immediate, Mailbox, Vsync};
    let near = |a: Option<f64>, b: f64| a.is_some_and(|a| (a - b).abs() < 0.01);
    assert!(near(rate(120, Immediate, Some(240.0)), 120.0));
    assert!(near(rate(240, Immediate, Some(240.0)), 225.0));
    assert!(near(rate(120, Immediate, Some(60.0)), 59.016));
    assert!(near(rate(120, Immediate, None), 120.0));
    assert_eq!(rate(0, Immediate, Some(240.0)), None);
    // vsync paces by itself where the limit is the display's rate or more
    assert_eq!(rate(120, Vsync, Some(60.0)), None);
    assert_eq!(rate(120, Vsync, Some(119.98)), None);
    assert_eq!(rate(60, Vsync, Some(59.94)), None);
    assert!(near(rate(120, Vsync, Some(240.0)), 120.0));
    assert!(near(rate(120, Mailbox, Some(60.0)), 120.0));
}

#[test]
fn the_rate_holds_with_late_wakes_and_a_stall_is_not_caught_up() {
    let t0 = Instant::now();
    let ms = Duration::from_micros;
    let mut p = Pace::default();
    assert_eq!(p.wait(t0), Duration::ZERO);
    p.set(Some(ms(8_000)));
    let mut now = t0;
    for _ in 0..1000 {
        // each wake half a millisecond late
        now = now + p.wait(now) + ms(500);
        p.drew(now);
    }
    let mean = (now - t0).as_secs_f64() / 1000.0;
    assert!((mean - 0.008).abs() < 0.000_01, "{mean}");
    // a stall of 100 ms: one picture, then a whole period
    now += ms(100_000);
    assert_eq!(p.wait(now), Duration::ZERO);
    p.drew(now);
    assert_eq!(p.wait(now), ms(8_000));
    // a picture drawn before its time (the system asked) does not add up either
    p.drew(now + ms(1_000));
    assert_eq!(p.wait(now + ms(1_000)), ms(8_000));
    p.set(None);
    p.drew(now);
    assert_eq!(p.wait(now), Duration::ZERO);
}
