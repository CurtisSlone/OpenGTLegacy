use engine_ui::{Row, rows};
use ovol::format::tree::{Field, Node};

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

/// A record's tree with every kind of node.
fn sample() -> Node {
    Node::Fields(vec![
        f(
            "engine",
            "Engine",
            Node::Fields(vec![
                f("power_w", "Option<f64>", s("206000")),
                f("torque_nm", "Option<f64>", Node::Missing),
            ]),
        ),
        f(
            "ride_height_m",
            "[Option<f64>; 2]",
            Node::List(vec![s("0.12"), Node::Missing]),
        ),
        f("layout", "Option<Layout>", Node::Variant("Fr".into(), vec![])),
        f(
            "aspiration",
            "Aspiration",
            Node::Variant("Turbo".into(), vec![f("boost", "f64", s("0.8"))]),
        ),
        f(
            "ratios",
            "Option<Vec<f64>>",
            Node::Numbers {
                ty: "f64",
                len: 2,
                preview: vec!["3.2".into(), "2.1".into()],
            },
        ),
    ])
}

fn row(depth: usize, path: &str, label: &str, ty: &str, source: &str, real: Option<&str>) -> Row {
    Row {
        depth,
        path: path.into(),
        name: path.rsplit('.').next().unwrap_or(path).into(),
        label: label.into(),
        ty: ty.into(),
        source: source.into(),
        real: real.map(str::to_string),
        group: false,
        missing: source == "none",
    }
}

fn group(depth: usize, path: &str, label: &str, ty: &str, note: &str) -> Row {
    Row {
        group: true,
        ..row(depth, path, label, ty, note, None)
    }
}

/// The rows the panel showed when it walked the record's tree itself: the copy gives the same ones.
#[test]
fn a_records_tree_gives_the_rows_it_always_gave() {
    let named = |name: &str, r: Row| Row {
        name: name.into(),
        ..r
    };
    let want = vec![
        group(0, "engine", "engine", "Engine", ""),
        row(
            1,
            "engine.power_w",
            "power",
            "Option<f64>",
            "206000",
            Some("206 kW (276 hp)"),
        ),
        row(1, "engine.torque_nm", "torque", "Option<f64>", "none", None),
        group(0, "ride_height_m", "ride height", "[Option<f64>; 2]", "2 items"),
        named("front", row(1, "ride_height_m.0", "front", "", "0.12", Some("120 mm"))),
        named("rear", row(1, "ride_height_m.1", "rear", "", "none", None)),
        row(0, "layout", "layout", "Option<Layout>", "Fr", None),
        group(0, "aspiration", "aspiration", "Aspiration", "Turbo"),
        row(1, "aspiration.boost", "boost", "f64", "0.8", None),
        row(0, "ratios", "ratios", "Option<Vec<f64>>", "2 x f64: [3.2, 2.1]", None),
    ];
    assert_eq!(rows("", &super::node(&sample())), want);
}
