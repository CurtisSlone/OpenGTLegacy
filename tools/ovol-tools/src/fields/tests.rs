use super::*;

#[test]
fn fields_and_notes() {
    let body = "    /// What it is.\n    #[codec(added)]\n    pub a: Vec<(u8, u8)>,\n    // skipped\n    b: u8\n";
    let f = parse_fields(body).unwrap();
    assert_eq!(f[0], ("a".into(), "Vec<(u8, u8)>".into(), vec!["added".into()], "What it is.".into()));
    assert_eq!(f[1], ("b".into(), "u8".into(), vec![], String::new()));
    assert!(parse_fields("fn x() {}").is_err());
    let with = codec_attrs(&["#[codec(with = crate::format::codec::block_opt)]", "#[serde(skip)]"]).unwrap();
    assert_eq!(with, ["raw block, optional"]);
    assert!(codec_attrs(&["#[codec(other)]"]).is_err());
}

#[test]
fn variants() {
    let text = "\n    /// One.\n    A = 2,\n    B(#[codec(with = x::block)] Vec<u8>, u8),\n    C { x: u8 },\n";
    let v = parse_variants(text);
    let v = v.unwrap();
    assert_eq!((v[0].name.as_str(), v[0].discriminant.as_deref(), v[0].doc.as_str()), ("A", Some("2"), "One."));
    assert_eq!(v[1].fields[0], ("0".into(), "Vec<u8>".into(), vec!["raw block".into()], String::new()));
    assert_eq!(v[1].fields[1].1, "u8");
    assert!(matches!(v[2].shape, Shape::Struct) && v[2].fields[0].0 == "x");
}

#[test]
fn versions_and_markers() {
    let v = kind_versions("{ match self { Kind::A => 2, Kind::B\n | Kind::C => 1, Kind::D => other(), } }");
    assert_eq!(v.into_iter().collect::<Vec<_>>(), [("A", "2"), ("B", "1"), ("C", "1")]);
    let doc = format!("x\n{}old\n{} y", begin("kinds"), end("kinds"));
    let new = splice(&doc, "kinds", "new\n").unwrap();
    assert_eq!(new, format!("x\n{}new\n{} y", begin("kinds"), end("kinds")));
    assert!(splice("none", "kinds", "").is_err());
}
