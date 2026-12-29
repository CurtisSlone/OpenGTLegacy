use super::*;

#[test]
fn championship_codes() {
    for c in ["pr_tuning_0500", "ex_formula_1500", "eur1000mile_0400"] {
        assert!(is_championship(c), "{c}");
    }
    for c in [
        "am_sunday_0000",
        "de_vw_gti_0001",
        "pr_tuning_0501",
        "family",
        "é00",
        "",
    ] {
        assert!(!is_championship(c), "{c}");
    }
}

#[test]
fn a_row_of_another_size_is_refused() {
    assert!(RaceRow::read("x", 1, &[0; 150], &BTreeMap::new()).is_err());
}
