use super::*;

#[test]
fn toggles_parse() {
    let t = Toggles::parse("grid, walls,minimap").unwrap();
    assert!(t.has(CourseLayer::Grid) && t.has(CourseLayer::Walls) && t.minimap);
    assert!(!t.has(CourseLayer::Pit));
    assert!(Toggles::parse("nope").is_err());
    assert_eq!(Toggles::parse("all").unwrap().layers.len(), CourseLayer::ALL.len());
    assert!(Toggles::parse("none").unwrap().layers.is_empty());
}
