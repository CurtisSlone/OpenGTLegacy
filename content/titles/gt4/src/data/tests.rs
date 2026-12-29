use super::*;

#[test]
fn same_bodies() {
    let b = |x: f64| [[-x, 0.0, -2.0], [x, 1.2, 2.0]];
    let linked = vec![
        ("mazd0059".to_string(), b(0.9)),
        ("mazd0013".to_string(), b(1.0)),
        ("lxus0010".to_string(), b(0.8)),
        ("mazd0090".to_string(), b(0.9)),
    ];
    assert_eq!(same_body("mazd0014", &b(0.9005), &linked), Some("mazd0059"));
    assert_eq!(same_body("toyt0059", &b(0.8), &linked), Some("lxus0010"));
    assert_eq!(same_body("toyt0001", &b(0.5), &linked), None);
}

#[test]
fn makers() {
    let t = |id: i64| BTreeMap::from([(MAKER_PATH.to_string(), Value::Int(id))]);
    let m = MakerIds::of(&assets::repository_decided().unwrap());
    let ids: Vec<u8> = m.by_id.keys().copied().collect();
    assert_eq!(ids, (0..93).filter(|i| ![0, 1, 21].contains(i)).collect::<Vec<u8>>());
    let two = (m.by_id.get(&2).map(String::as_str), m.by_id.get(&24).map(String::as_str));
    assert_eq!(two, (Some("acura"), Some("mg-rover")));
    assert_eq!(maker_of(&t(15), Some("Civic"), &m).as_deref(), Some("honda"));
    assert_eq!(maker_of(&t(4), None, &m).as_deref(), Some("aston-martin"));
    assert_eq!(maker_of(&t(78), None, &m).as_deref(), Some("ford-australia"));
    assert_eq!(maker_of(&t(92), None, &m).as_deref(), Some("trickstar"));
    assert_eq!(
        maker_of(&t(0), Some("Alpine A110 1600S '73"), &m).as_deref(),
        Some("alpine")
    );
    assert_eq!(
        maker_of(&t(0), Some("Aston Martin DB9"), &m).as_deref(),
        Some("aston-martin")
    );
    assert_eq!(maker_of(&t(0), Some("Alpineless"), &m), None);
    assert_eq!(maker_of(&t(21), None, &m), None);
    assert_eq!(maker_of(&t(93), None, &m), None);
    assert_eq!(maker_of(&BTreeMap::new(), None, &m), None);
}

#[test]
fn rims() {
    assert_eq!(rim_inches(26), 26.0);
    assert_eq!(rim_inches(60), 60.0);
    assert_eq!(rim_inches(61), 6.1);
    assert_eq!(rim_inches(150), 15.0);
    assert!((rim_m_as_game(26.0 * 0.00254) - 26.0 * 0.0254).abs() < 1e-9);
    assert_eq!(rim_m_as_game(150.0 * 0.00254), 150.0 * 0.00254);
}

#[test]
fn ids() {
    assert_eq!(car_id("vw__0001"), "gt4-vw--0001");
    assert_eq!(car_id("ACRA0001"), "gt4-acra0001");
}
