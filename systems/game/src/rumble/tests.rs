use super::*;

#[test]
fn the_levels_go_up_with_the_setting() {
    let of = |big, small| Vibration::ALL.map(|v| v.motors(big, small)).map(|m| (m.strong, m.weak));
    assert_eq!(of(0, false), [(0, 0); 4]);
    assert_eq!(of(255, true), [(0, 0), (96, 96), (168, 168), (255, 255)]);
    assert_eq!(of(100, false), [(0, 0), (40, 0), (72, 0), (104, 0)]);
    for v in Vibration::ALL {
        assert_eq!(Vibration::parse(v.word()), Ok(v));
    }
    assert!(Vibration::parse("strong").is_err());
}
