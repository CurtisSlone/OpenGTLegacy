use super::CarState;

#[test]
fn the_gear_reads_as_gt2_counts_it() {
    // GT2's gear is the ratio index: 0 reverse, 1 first (a car at rest starts in 1); there is no neutral
    let label = |gear| {
        CarState {
            gear,
            ..Default::default()
        }
        .gear_label()
    };
    assert_eq!(
        (label(0), label(1), label(2), label(6)),
        ("R".into(), "1".into(), "2".into(), "6".into())
    );
}
