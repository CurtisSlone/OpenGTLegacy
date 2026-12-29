use super::*;
use ovol::models::records::event::{Param, Rewards};
use ovol::models::records::value::Value;

#[test]
fn each_event_has_its_page() {
    let word = |id: &str, kind, group: Option<&str>, page: Option<&str>| {
        let value = |p: &str| Param { name: "page".into(), value: Value::Text(p.into()) };
        let e = Event {
            id: id.into(),
            names: Vec::new(),
            kind,
            group: group.map(str::to_string),
            order: 0,
            races: Vec::new(),
            license: None,
            requires: Vec::new(),
            rules: Vec::new(),
            rewards: Rewards::default(),
            params: page.map(value).into_iter().collect(),
            rows: Vec::new(),
        };
        Page::of(&e).map(|p| (p.hall, p.word))
    };
    use EventKind::*;
    assert_eq!(word("gt2-event-a", Race, Some("4WD"), Some("special_1")), Some((Hall::Special, "Special 1")));
    assert_eq!(word("gt2-event-lia00", LicenseTest, Some("IA"), None), None);
    assert_eq!(word("gt1-event-16", Series, None, None), Some((Hall::League, "GT League")));
    assert_eq!(word("gt1-event-19", Race, None, None), Some((Hall::Special, "Spot Race")));
    assert_eq!(word("gt1-event-25", Endurance, None, None), Some((Hall::Endurance, "Endurance")));
    assert_eq!(word("gt3-event-x", Race, Some("pro"), None), Some((Hall::League, "Professional")));
    assert_eq!(word("gt3-event-x", Rally, Some("dirt"), None), Some((Hall::Rally, "Rally")));
    assert_eq!(word("gt4-event-x", Series, Some("Race_audi"), None), Some((Hall::Special, "Makers")));
    assert_eq!(word("gt4-event-x", Challenge, Some("MissionHall"), None), Some((Hall::Special, "Missions")));
    assert_eq!(word("gt4-event-x", Challenge, Some("IA"), None), Some((Hall::Special, "Coffee Break")));
    assert_eq!(word("gt4-event-x", MachineTest, Some("PowerAndSpeed"), None), None);
    assert_eq!(word("gt3-event-x", LicenseTest, Some("B"), None), None);
}
