use super::*;

#[test]
fn the_light_row_is_the_majority_under_the_wheels() {
    assert_eq!(light_row_of([0, 0, 0, 0]), 0);
    assert_eq!(light_row_of([1, 1, 0, 2]), 1);
    assert_eq!(light_row_of([2, 2, 2, 0]), 2);
    // ties go to the lower row
    assert_eq!(light_row_of([0, 0, 1, 1]), 0);
    assert_eq!(light_row_of([1, 1, 2, 2]), 1);
    assert_eq!(light_row_of([0, 0, 2, 2]), 0);
}

#[test]
fn the_shine_falls_with_the_dirt() {
    assert_eq!(shine_of(0), 96);
    assert_eq!(shine_of(300_000), 48);
    assert_eq!(shine_of(600_000), 0);
    // the dirt's cap (0x75300) leaves a little: f = 3,276, (820 x 3) >> 7
    assert_eq!(shine_of(0x75300), 19);
}
