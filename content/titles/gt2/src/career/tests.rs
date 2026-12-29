use super::*;

#[test]
fn series_ids() {
    assert_eq!(series_of("GT30503"), Some(("GT305", 3)));
    assert_eq!(series_of("FREECHAMP0501"), Some(("FREECHAMP05", 1)));
    for id in ["GJL0002", "G1000", "LJB00", "A1A", "GMAX"] {
        assert_eq!(series_of(id), None, "{id}");
    }
}

#[test]
fn ids() {
    assert_eq!(event_id("GT305"), "gt2-event-gt305");
    assert_eq!(license_id("IA"), "gt2-license-ia");
    assert_eq!(car_id(crate::rows::car_key("skylr").unwrap()), "gt2-skylr");
}
