use super::*;

/// B-1's shape: gold 38.650, silver, bronze, near miss; 10 near misses pass.
fn targets() -> Targets {
    Targets { ms: vec![38_650, 39_100, 39_900, 41_000], near_miss_limit: 3 }
}

#[test]
fn a_time_must_be_under_its_target() {
    let t = targets();
    assert_eq!(t.medal(38_649), Some(0));
    assert_eq!(t.medal(38_650), Some(1));
    assert_eq!(t.medal(39_899), Some(2));
    assert_eq!((t.medal(39_900), t.under(39_900)), (None, Some(3)));
    assert_eq!(t.under(41_000), None);
}

#[test]
fn near_misses_pass_the_test_at_the_limit() {
    let t = targets();
    let mut r = TestResult::default();
    for k in 1..=2 {
        r = t.after(r, 40_500, 8_000);
        assert_eq!((r.grade, r.near_misses), (None, k));
    }
    // a slower run counts nothing
    assert_eq!(t.after(r, 50_000, 9_000), r);
    r = t.after(r, 40_400, 8_100);
    assert_eq!((r.grade, r.near_misses, r.best), (Some(PASSED), 3, Some((40_400, 8_100))));
    // with a result they are not counted any more, and the best grade is kept
    assert_eq!(t.after(r, 40_500, 0).near_misses, 3);
    r = t.after(r, 38_000, 8_500);
    assert_eq!(r.grade, Some(0));
    assert_eq!(t.after(r, 39_500, 0).grade, Some(0));
}
