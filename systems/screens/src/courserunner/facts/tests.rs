use super::*;
use ovol::models::records::catalog::{CourseLayout, SourceFacts};

#[test]
fn facts_from_a_catalog_line_alone() {
    let line = CourseLine {
        id: "gt2-x".into(),
        names: vec![("en-US".into(), "X Ring".into())],
        length_m: Some(1609.344),
        layout: Some(CourseLayout::Circuit),
        surface: Some(Ground::Dirt),
        reverse_of: Some("gt2-y".into()),
        source: SourceFacts {
            edition_of: None,
            region: Some(Region::Us),
        },
    };
    let f = facts(
        Some(Title::Gt2),
        Some(&line),
        &Err("missing".into()),
        &Err("missing".into()),
        None,
    );
    let get = |k: &str| f.raced.iter().find(|r| r.0 == k).map(|r| r.1.clone()).unwrap();
    assert_eq!(get("Course"), "X Ring");
    assert_eq!(get("Title"), "GT2");
    assert_eq!(get("Length"), "1.609 km (1.000 mi)");
    assert_eq!(get("Layout"), "circuit");
    assert_eq!(get("Surface"), "dirt");
    assert_eq!(get("Time of day"), NOT_HELD);
    assert_eq!(get("Reverse of"), "gt2-y");
    assert_eq!(get("Region"), "North America");
    // the failed reads show as facts
    assert_eq!(f.source.len(), 3);
    assert_eq!(f.source[1].1[0], row("read", "missing"));
}
