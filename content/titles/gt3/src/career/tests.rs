use super::*;

#[test]
fn kinds_by_code() {
    for (c, k) in [
        ("Gtype_r_e_0501", Some(EventKind::Series)),
        ("Gsunday_e_0001", Some(EventKind::Race)),
        ("Dr_swiss_0001", Some(EventKind::Rally)),
        ("Eroute11_n_0001", Some(EventKind::Endurance)),
        ("L0B0001", Some(EventKind::LicenseTest)),
        ("demo_01", None),
        ("ALNK", None),
        ("", None),
    ] {
        assert_eq!(kind_of(c), k, "{c}");
    }
}

#[test]
fn short_files_give_nothing() {
    assert!(prize_sets(&[0xFF; 20]).is_empty());
    assert!(titles(&[0xFF; 40], "x").is_empty());
    let _ = menu_items(&[1; 64]);
}
