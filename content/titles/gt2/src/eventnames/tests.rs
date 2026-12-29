use super::*;

#[test]
fn names() {
    assert_eq!(of("SND0003"), Some(("Sunday Cup", Some("special_1"))));
    assert_eq!(of("GT305"), Some(("GT300 Championship", Some("special_4"))));
    assert_eq!(of("GVS0001"), Some(("Beetle Challenge", Some("one_make"))));
    assert_eq!(of("G1000"), Some(("0-1000 m", None)));
    assert_eq!(of("FREECHAMP05"), Some(("Expert", Some("generator"))));
    for no in ["FPM0001", "FPS0001", "LJB00", "A0A", "", "éé0001"] {
        assert_eq!(of(no), None, "{no}");
    }
    for page in CUPS.iter().map(|c| c.2).chain(WHOLE.iter().filter_map(|w| w.2)) {
        assert!(PAGES.contains(&page), "{page}");
    }
    let mut seen = std::collections::BTreeSet::new();
    assert!(CUPS.iter().map(|c| c.0).chain(ONE_MAKE.iter().map(|m| m.0)).all(|p| seen.insert(p)));
}
