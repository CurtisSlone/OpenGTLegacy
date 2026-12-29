use super::*;

/// A car that faces the wrong way shows as half a turn, not as none.
#[test]
fn half_a_turn_is_not_nothing() {
    assert_eq!(way([0.0, 0.0], [0.0, -5.0]), 0.0);
    assert_eq!(way([0.0, 0.0], [5.0, 0.0]), 90.0);
    assert_eq!(turn(190.0, 10.0).abs(), 180.0);
    assert_eq!(turn(350.0, 10.0), -20.0);
}
