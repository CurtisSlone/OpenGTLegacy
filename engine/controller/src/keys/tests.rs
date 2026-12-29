use super::*;

#[test]
fn every_key_reads_back_and_none_is_reserved() {
    for (i, k) in Key::ALL.iter().enumerate() {
        assert_eq!(Key::parse(k.id()), Some(*k));
        assert!(!reserved(k.id()) && !k.name().is_empty());
        assert!(Key::ALL[..i].iter().all(|o| o.name() != k.name()), "{}", k.name());
    }
    assert_eq!(Key::parse("Escape"), None);
    assert_eq!(Key::parse(""), None);
}
