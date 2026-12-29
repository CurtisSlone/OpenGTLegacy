use super::*;

#[test]
fn set_numbers() {
    assert_eq!(set_of(85, 88), 85_088);
    assert_eq!(engine_sound::id(PREFIX, set_of(3, 4)), "gt1-engine-03004");
    let mut row = vec![0u8; 0x190];
    row[SPEC_ENGINE] = 92;
    row[SPEC_EXHAUST] = 95;
    assert_eq!(banks_of(&row), Some((92, 95)));
    assert_eq!(banks_of(&row[..0x100]), None);
}
