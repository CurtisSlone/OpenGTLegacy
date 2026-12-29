use super::*;

#[test]
fn classic_tick_dt() {
    assert_eq!(TickRate::CLASSIC.classic_dt(), 2184);
    assert_eq!(TickRate::CLASSIC_60.classic_dt(), 1092);
}

#[test]
fn damage_class_by_kind_and_mode() {
    assert_eq!(damage_class(3, 0, 0, 0, false), 1);
    assert_eq!(damage_class(0, 0, 1, 0, false), 2);
    assert_eq!(damage_class(0, 0, 1, 0, true), 0);
    assert_eq!(damage_class(2, 1, 0, 0, false), 2);
    assert_eq!(damage_class(2, 1, 0, 1, false), 0);
    assert_eq!(damage_class(2, 0, 0, 0, false), 0);
    assert_eq!(damage_class(6, 1, 1, 0, false), 0);
}
