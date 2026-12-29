use super::*;

/// Runs `seconds` of a display at `hz`, at most [`MAX_TICKS_PER_FRAME`] ticks a frame; the ticks run.
fn run(hz: u64, seconds: u64) -> (u64, Pacer) {
    run_at(R, hz, seconds)
}

/// The rate most tests run at.
const R: Rate = Rate::per_second(30);

fn run_at(rate: Rate, hz: u64, seconds: u64) -> (u64, Pacer) {
    let mut p = Pacer::new(rate);
    let mut c = TickClock::new(rate);
    for _ in 0..hz * seconds {
        p.add(Span::frame(hz));
        let mut n = 0;
        while n < MAX_TICKS_PER_FRAME && p.take() {
            c.advance();
            n += 1;
        }
    }
    (c.tick(), p)
}

#[test]
fn thirty_ticks_per_second_at_any_display_rate() {
    for hz in [10, 24, 30, 50, 59, 60, 75, 90, 120, 144, 165, 240, 360, 1000] {
        for s in [1, 7, 60] {
            let (ticks, p) = run(hz, s);
            assert_eq!(ticks, 30 * s, "{hz} Hz for {s} s");
            assert_eq!((p.due(), p.dropped()), (0, 0), "{hz} Hz");
        }
    }
}

#[test]
fn real_time_in_nanoseconds_adds_up_exactly() {
    let mut p = Pacer::new(R);
    let mut n = 0;
    // 1/144 s does not divide into nanoseconds; frames of 6,944,444 and 6,944,445 ns as a display would see them
    let mut t = 0u64;
    for f in 1..=144u64 {
        let next = f * 1_000_000_000 / 144;
        p.add(Span::from_duration(std::time::Duration::from_nanos(next - t)));
        t = next;
        while p.take() {
            n += 1;
        }
    }
    assert_eq!(n, 30);
    assert_eq!(p.alpha(), 0.0);
}

#[test]
fn alpha_is_the_fraction_toward_the_next_tick() {
    let mut p = Pacer::new(R);
    p.add(Span::frame(60));
    assert_eq!((p.due(), p.alpha()), (0, 0.5));
    p.add(Span::frame(60));
    assert!(p.take());
    assert_eq!(p.alpha(), 0.0);
    let c = TickClock::at(3, R);
    assert_eq!(c.draw_seconds(0.5), 3.5 / 30.0);
    assert_eq!(c.seconds(), 0.1);
}

#[test]
fn a_stall_is_dropped_not_raced() {
    let mut p = Pacer::new(R);
    p.add(Span { num: 2, den: 1 });
    assert_eq!(p.due(), MAX_BEHIND_TICKS);
    assert_eq!(p.dropped(), 60 - MAX_BEHIND_TICKS);
}

#[test]
fn alpha_after_adds_the_later_time_and_holds_at_one() {
    let mut p = Pacer::new(R);
    p.add(Span::frame(120));
    assert!((p.alpha_after(Span::frame(120)) - 0.5).abs() < 1e-12);
    assert_eq!(p.alpha_after(Span::frame(10)), 1.0);
    assert_eq!(p.alpha(), 0.25);
    assert!((p.until_next().as_secs_f64() - 0.75 / 30.0).abs() < 1e-9);
}

#[test]
fn the_rate_is_the_callers() {
    for rate in [1, 25, 30, 50, 60, 120] {
        for hz in [30, 59, 60, 120, 144] {
            let (ticks, p) = run_at(Rate::per_second(rate), hz, 7);
            // every tick's worth of time handed in is run, still due or dropped
            assert_eq!(ticks + p.due() + p.dropped(), rate * 7, "{rate} ticks a second at {hz} Hz");
            if rate <= hz {
                assert_eq!((ticks, p.due(), p.dropped()), (rate * 7, 0, 0), "{rate} ticks a second at {hz} Hz");
            }
        }
    }
    let r = Rate::per_second(120);
    assert_eq!(Span::ticks(3, r), Span { num: 3, den: 120 });
    assert_eq!((r.hz(), r.ticks_in(2), r.tick_seconds()), (120, 240, 1.0 / 120.0));
    assert_eq!((r.per_second_of(0.5), r.per_tick_of(60.0)), (60.0, 0.5));
    assert_eq!((r.ticks_of(0.25), r.seconds_of(60.0)), (30.0, 0.5));
    assert_eq!(Rate::per_second(0).hz(), 1);
    let mut c = TickClock::new(r);
    c.advance();
    assert_eq!((c.rate(), c.seconds()), (r, 1.0 / 120.0));
}
