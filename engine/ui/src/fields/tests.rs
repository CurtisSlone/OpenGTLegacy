use super::*;

fn f(name: &str, ty: &str, node: Node) -> Field {
    Field {
        name: name.into(),
        ty: ty.into(),
        node,
    }
}

fn s(v: &str) -> Node {
    Node::Scalar(v.into())
}

fn sample() -> Node {
    Node::Fields(vec![
        f(
            "engine",
            "Engine",
            Node::Fields(vec![
                f(
                    "rated",
                    "Rated",
                    Node::Fields(vec![
                        f("power_w", "Option<f64>", s("206000")),
                        f("torque_nm", "Option<f64>", Node::Missing),
                    ]),
                ),
                f("redline_rpm", "Option<f64>", s("7000")),
            ]),
        ),
        f(
            "ride_height_m",
            "[Option<f64>; 2]",
            Node::List(vec![s("0.12"), Node::Missing]),
        ),
        f("layout", "Option<Layout>", Node::Variant("Fr".into(), vec![])),
        f(
            "ratios",
            "Option<Vec<f64>>",
            Node::Numbers {
                ty: "f64".into(),
                len: 2,
                preview: vec!["3.2".into(), "2.1".into()],
            },
        ),
    ])
}

#[test]
fn a_tree_becomes_rows_with_paths_and_real_units() {
    let r = rows("spec", &sample());
    let by = |p: &str| r.iter().find(|x| x.path == p).unwrap_or_else(|| panic!("{p}: {r:#?}"));
    assert!(by("spec.engine").group);
    assert_eq!(by("spec.engine.rated.power_w").depth, 2);
    assert_eq!(by("spec.engine.rated.power_w").label, "power");
    assert_eq!(
        by("spec.engine.rated.power_w").real.as_deref(),
        Some("206 kW (276 hp)")
    );
    assert!(by("spec.engine.rated.torque_nm").missing);
    assert_eq!(by("spec.engine.rated.torque_nm").source, "none");
    assert_eq!(by("spec.engine.redline_rpm").real.as_deref(), Some("7000 rpm"));
    // an axle pair is front and rear, in the pair's unit
    assert_eq!(by("spec.ride_height_m.0").label, "front");
    assert_eq!(by("spec.ride_height_m.0").real.as_deref(), Some("120 mm"));
    assert_eq!(by("spec.ride_height_m.1").label, "rear");
    assert_eq!(by("spec.layout").source, "Fr");
    assert_eq!(by("spec.ratios").source, "2 x f64: [3.2, 2.1]");
}

#[test]
fn units_follow_the_names() {
    assert_eq!(real("max_angle_rad", "0.5235987756").as_deref(), Some("30 deg"));
    assert_eq!(real("mass_kg", "1000").as_deref(), Some("1000 kg (2205 lb)"));
    assert_eq!(real("front_weight", "0.55").as_deref(), Some("55 %"));
    assert_eq!(real("spring_npm", "49033.25").as_deref(), Some("49.03 N/mm (5 kgf/mm)"));
    assert_eq!(
        real("top_speed_kmh", "160.9344").as_deref(),
        Some("160.9 km/h (100 mph)")
    );
    assert_eq!(real("kind_raw", "3").as_deref(), Some("3 (raw)"));
    assert_eq!(real("year", "1999"), None);
    assert_eq!(real("power_w", "\"text\""), None);
    assert_eq!(label("wheel_inertia_kgm2"), "wheel inertia");
    assert_eq!(label("ratios"), "ratios");
}

#[test]
fn the_filter_keeps_groups_of_matching_rows_and_collapsing_hides_children() {
    let r = rows("", &sample());
    let mut p = FieldsPanel::default();
    let all = p.visible(&r);
    assert_eq!(all.len(), r.len());
    p.filter = "power".into();
    let v: Vec<&str> = p.visible(&r).iter().map(|&i| r[i].path.as_str()).collect();
    assert_eq!(v, ["engine", "engine.rated", "engine.rated.power_w"]);
    p.filter.clear();
    p.toggle("engine");
    let v: Vec<&str> = p.visible(&r).iter().map(|&i| r[i].path.as_str()).collect();
    assert_eq!(v[0], "engine");
    assert_eq!(v[1], "ride_height_m");
    p.toggle("engine");
    p.hide_missing = true;
    assert!(p.visible(&r).iter().all(|&i| !r[i].missing));
}
