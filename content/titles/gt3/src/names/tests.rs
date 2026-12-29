use super::*;

#[test]
fn decodes_the_game_text() {
    assert_eq!(
        decode(b"C\x81\xf4te d\xa1\xc7Azur").as_deref(),
        Some("C\u{f4}te d\u{2019}Azur")
    );
    assert_eq!(decode(b"Smokey Mountain ").as_deref(), Some("Smokey Mountain"));
    assert_eq!(
        decode(b"\xa5\xbf\xa5\xd2\xa5\xc1-II").as_deref(),
        Some("\u{30bf}\u{30d2}\u{30c1}-II")
    );
    // a kanji, an ISO-8859 part other than 1 and a cut pair are not decoded
    assert_eq!(decode(b"\xc5\xec\xb5\xfe"), None);
    assert_eq!(decode(b"\x82\xe9"), None);
    assert_eq!(decode(b"ab\x81"), None);
}

#[test]
fn reverse_pairs() {
    let codes: Vec<String> = ["rome", "r_rome", "r_test"].map(String::from).to_vec();
    assert_eq!(reverse_of("r_rome", &codes).as_deref(), Some("rome"));
    assert_eq!(reverse_of("r_test", &codes), None);
    assert_eq!(reverse_of("rome", &codes), None);
}

#[test]
fn names_by_language() {
    let n = CourseNames {
        rows: vec![
            (
                DATABASES[0],
                BTreeMap::from([("route5".to_string(), b"Special Stage Route 5 Wet".to_vec())]),
            ),
            (DATABASES[1], BTreeMap::from([("L_x".to_string(), b"-".to_vec())])),
        ],
        menu: vec![
            (
                "en-US".into(),
                BTreeMap::from([("route5".to_string(), b"Special Stage Route 5".to_vec())]),
            ),
            (
                "fr".into(),
                BTreeMap::from([("route5".to_string(), b"Special Stage Route 5".to_vec())]),
            ),
            (
                "ja".into(),
                BTreeMap::from([("route5".to_string(), b"\xc5\xec".to_vec())]),
            ),
        ],
        notes: Vec::new(),
    };
    assert_eq!(
        n.names("route5"),
        vec![
            ("en-US".to_string(), "Special Stage Route 5 Wet".to_string()),
            ("fr".to_string(), "Special Stage Route 5".to_string()),
        ]
    );
    assert!(n.names("L_x").is_empty());
    assert_eq!(
        n.sources("route5"),
        [
            "database/paramdb_us.db",
            "database/.id_db_idx_us.db",
            "database/.id_db_str_us.db",
            "database/paramunistr_us.db",
            "menu/US/arcade1.pmb",
            "menu/FR/arcade1.pmb",
        ]
    );
}
