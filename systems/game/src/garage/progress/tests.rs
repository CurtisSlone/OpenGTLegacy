use super::*;

#[test]
fn spend_refuses_when_short_and_changes_nothing() {
    let mut p = Progress::default();
    assert!(p.is_new());
    assert!(p.spend(10_001).is_err());
    assert!(p.spend(-1).is_err());
    assert_eq!(p, Progress::default());
    p.spend(4_000).unwrap();
    assert_eq!(p.credits, 6_000);
    p.spend(6_000).unwrap();
    assert_eq!(p.credits, 0);
    assert!(p.earn(-5).is_err());
    p.earn(i64::MAX).unwrap();
    p.earn(1).unwrap();
    assert_eq!(p.credits, i64::MAX, "no clamp past i64 (D3)");
    p.advance_days(3);
    assert_eq!(p.day, 4);
    assert!(!p.is_new());
}

#[test]
fn steps_and_texts() {
    let mut p = Progress::default();
    assert_eq!((p.credits_text(), p.day_text()), ("10,000 Cr.".into(), "Day 1".into()));
    p.step("credits 1250000").unwrap();
    p.step("advance 213").unwrap();
    assert_eq!((p.credits_text(), p.day_text()), ("1,250,000 Cr.".into(), "Day 214".into()));
    assert!(p.step("spend 2000000").is_err());
    assert!(p.step("earn x").is_err());
    assert!(p.step("jump 3").is_err());
    assert_eq!(p.credits, 1_250_000);
}
