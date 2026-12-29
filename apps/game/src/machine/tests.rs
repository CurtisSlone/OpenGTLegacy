use super::*;

fn sample(at: f64, state: &str) -> Sample {
    Sample {
        at,
        state: state.into(),
        ..Sample::default()
    }
}

#[test]
fn the_samples_before_and_after_a_trip_are_written() {
    let mut w = Watch::default();
    assert_eq!(w.add(sample(0.0, "a")).len(), 1, "the first sample is written");
    for i in 1..=20 {
        assert!(w.add(sample(f64::from(i), "a")).is_empty());
    }
    let v = w.trip("a freeze", 20.5);
    assert_eq!(v.len(), 1 + KEPT);
    assert!(v[0].contains("a freeze at +20.5 s"), "{}", v[0]);
    assert!(v[1].starts_with("machine: before +9.0 s"), "{}", v[1]);
    assert!(v[KEPT].starts_with("machine: before +20.0 s"), "{}", v[KEPT]);
    for i in 0..AFTER {
        let l = w.add(sample(f64::from(21 + i), "a"));
        assert!(l[0].starts_with("machine: after"), "{l:?}");
    }
    assert!(w.add(sample(50.0, "a")).is_empty());
    // a second trip does not write the same samples again
    assert_eq!(w.trip("again", 50.5).len(), 2);
}

#[test]
fn a_changed_state_gets_a_line_and_a_quiet_minute_one() {
    let mut w = Watch::default();
    w.add(sample(0.0, "power Ac"));
    let l = w.add(sample(1.0, "power Battery"));
    assert!(l[0].contains("from [power Ac] to [power Battery]"), "{l:?}");
    let n: usize = (0..EVERY)
        .map(|i| w.add(sample(f64::from(i), "power Battery")).len())
        .sum();
    assert_eq!(n, 1);
}

#[test]
fn the_busy_share_of_the_cpu() {
    assert_eq!(busy((100, 1000), (850, 2000)), Some(25.0));
    assert_eq!(busy((100, 1000), (100, 1000)), None);
    assert_eq!(busy((0, 0), (10, 10)), Some(0.0));
}

#[test]
fn a_sample_reads_the_machine_or_says_why_not() {
    let mut p = Probe::open();
    let s = p.sample();
    println!("{}", s.line());
    assert!(s.cpu.contains("not known"), "nothing to compare with yet: {}", s.cpu);
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(400) {
        fixed_work();
    }
    let b = p.sample();
    println!("{}", b.line());
    assert!(
        b.cpu.contains("% busy, this program ") && !b.cpu.contains("not known"),
        "{}",
        b.cpu
    );
    assert!(!b.cpu.contains("program 0.0"), "{}", b.cpu);
    assert!(s.gpu.starts_with("GPU "), "{}", s.gpu);
    assert!(s.work_ms > 0.0 && s.best_ms <= s.work_ms);
}
