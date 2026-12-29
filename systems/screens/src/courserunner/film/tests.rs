use super::*;

#[test]
fn a_plan_reads_its_settings_and_refuses_others() {
    let p = plan("# a comment\ngt2-x secs=8 speed=40 start=0.5\n\ngt1-y lens=40 side=-2\n").unwrap();
    let (a, b) = (&p[0].take, &p[1].take);
    assert_eq!(
        (p.len(), a.secs, a.speed, a.start, b.lens, b.side),
        (2, 8.0, 40.0, 0.5, 40.0, -2.0)
    );
    assert!(plan("gt2-x fast=1").is_err() && plan("gt2-x secs=0").is_err());
}
