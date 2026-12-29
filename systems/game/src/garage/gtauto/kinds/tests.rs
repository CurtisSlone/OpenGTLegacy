use super::*;

#[test]
fn every_kind_has_a_slot_a_category_and_words() {
    for id in super::super::SLOTS.iter().copied().chain(KINDS.iter().map(|k| k.id)) {
        assert_eq!(SLOTS.iter().filter(|s| **s == id).count(), 1, "{id}");
    }
    for k in &KINDS {
        let n = super::super::CATEGORIES.iter().filter(|(c, ..)| joins(c).contains(&k.id)).count();
        assert_eq!(n, 1, "{}", k.id);
        assert!(!about(k.id).is_empty());
    }
    // (a setting's number and its place name it)
    for (n, d) in DIALS.iter().enumerate().filter(|(_, d)| d.at == 0) {
        assert_eq!(dial(FIRST + n as u8, 0), Some(d));
    }
    assert_eq!(dial(101, 1).map(|d| (d.kind, d.at)), Some(("anti_roll_bars", 1)));
    assert!(dial(9, 0).is_none() && dial(100, 1).is_none() && dial(200, 0).is_none());
}
