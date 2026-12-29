use super::*;
use ovol::models::records::event::{Param, Rewards};
use ovol::models::records::value::Value;

fn event(kind: EventKind, license: &str, laps: Option<u32>, grid: i64) -> Event {
    let grid = Param { name: "grid".into(), value: Value::Int(grid) };
    Event {
        id: "gt4-event-x-0001".into(),
        names: Vec::new(),
        kind,
        group: None,
        order: 0,
        races: vec![Race {
            course: Some("gt4-laguna".into()),
            courses: Vec::new(),
            laps,
            opponents: Vec::new(),
            targets: Vec::new(),
            params: vec![grid],
        }],
        license: Some(license.into()),
        requires: Vec::new(),
        rules: Vec::new(),
        rewards: Rewards::default(),
        params: Vec::new(),
        rows: Vec::new(),
    }
}

#[test]
fn a_race_is_the_records() {
    let e = event(EventKind::Race, "gt4-license-ib", Some(5), 6);
    let r = race(&e, race_of(&e, 0).unwrap(), false, true).unwrap();
    assert_eq!((r.laps, r.cars, r.start_speed_kmh, r.like, r.tire_wear), (5, 6, 0, "FFC0003", false));
    assert_eq!(race(&e, &e.races[0], true, true).unwrap().laps, 1, "point to point");
    assert_eq!(cars(&event(EventKind::Race, "", None, 20).races[0]), 6);
    assert!(race_of(&e, 2).is_err());
    let e = event(EventKind::Endurance, "gt3-license-ia", Some(60), 2);
    let r = race(&e, &e.races[0], false, true).unwrap();
    assert_eq!((r.laps, r.cars, r.like, r.tire_wear), (60, 2, "ELS0001", true));
    assert!(!race(&e, &e.races[0], false, false).unwrap().tire_wear, "no pit lane");
}

#[test]
fn a_rally_is_loose_by_its_tire_rule() {
    let mut e = event(EventKind::Rally, "gt3-license-r", Some(2), 2);
    assert!(!loose(&e) && tires(&e) == Tires::Stock, "a paved rally");
    for (rule, on) in [("dirt", true), ("snow", true), ("sports", false)] {
        e.rules = vec![Param { name: "tires".into(), value: Value::Text(rule.into()) }];
        assert_eq!((loose(&e), tires(&e) == Tires::Dirt), (on, on), "{rule}");
    }
    assert_eq!(race(&e, &e.races[0], false, false).unwrap().like, "FFC0002");
}

#[test]
fn two_hours_are_gt2s_and_other_times_our_own() {
    let mut e = event(EventKind::Endurance, "gt3-license-ia", None, 6);
    let clock = |e: &mut Event, m: i64| {
        e.races[0].params.retain(|p| p.name != "time_limit_min");
        e.races[0].params.push(Param { name: "time_limit_min".into(), value: Value::Int(m) });
    };
    clock(&mut e, 120);
    assert_eq!((not_yet(&e), race(&e, &e.races[0], false, false).unwrap().laps), (None, 99));
    assert_eq!((long(&e), race(&e, &e.races[0], false, false).unwrap().minutes), (None, None));
    let mut b = super::super::book::Book::default();
    for m in [1, 240, 1440] {
        clock(&mut e, m);
        assert_eq!((not_yet(&e), race(&e, &e.races[0], false, false).unwrap().minutes), (None, Some(m as u16)));
        // a recording from before them has them as they were
        b.before_long = true;
        assert!(b.not_yet(&e).unwrap().contains("clock"));
        b.before_long = false;
        assert_eq!(b.not_yet(&e), None);
    }
    for m in [0, -5, 1441, 100_000] {
        clock(&mut e, m);
        assert!(not_yet(&e).unwrap().contains("clock") && race(&e, &e.races[0], false, false).is_err(), "{m}");
    }
    // an event of the game's own for 2 hours is by its own clock
    let mut own = e.clone();
    own.id = "gtl-event-end-x".into();
    clock(&mut own, 120);
    assert_eq!(race(&own, &own.races[0], false, false).unwrap().minutes, Some(120));
    clock(&mut e, 240);
    e.races[0].laps = Some(50);
    assert!(not_yet(&e).unwrap().contains("clock"), "laps and a time");
}

#[test]
fn what_cannot_be_raced_says_why() {
    assert_eq!(not_yet(&event(EventKind::Race, "", Some(2), 6)), None);
    assert_eq!(not_yet(&event(EventKind::Rally, "", Some(2), 2)), None);
    for (k, laps, word) in [
        (EventKind::Challenge, Some(2), "missions"),
        (EventKind::Endurance, None, "clock"),
    ] {
        let why = not_yet(&event(k, "", laps, 6)).unwrap();
        assert!(why.contains(word), "{why}");
    }
    // the courses that once had no line or a route off the road
    for c in ["gt1-outbahn", "gt4-motegi", "gt4-motegi-east", "gt4-paris-rally", "gt4-r-paris-rally"] {
        let mut e = event(EventKind::Race, "", Some(2), 6);
        e.races[0].course = Some(c.into());
        assert_eq!(not_yet(&e), None);
    }
    // the first build's recordings ask as it did
    for (kind, c, word) in [
        (EventKind::Race, "gt1-outbahn", "racing line"),
        (EventKind::Race, "gt4-motegi-east", "get round"),
        (EventKind::Rally, "gt4-assisi", "rallies"),
    ] {
        let mut e = event(kind, "", Some(2), 6);
        e.races[0].course = Some(c.into());
        assert!(not_yet_at_first(&e).unwrap().contains(word));
    }
    assert_eq!(not_yet_at_first(&event(EventKind::Race, "", Some(2), 6)), None);
    // a course installed without its racing lines
    let mut e = event(EventKind::Race, "", Some(2), 6);
    e.races[0].course = Some("gt4-motegi".into());
    let mut b = super::super::book::Book::default();
    assert_eq!(b.not_yet(&e), None);
    b.old_courses = vec!["gt4-motegi".into()];
    assert!(b.not_yet(&e).unwrap().contains("Install Gran Turismo 4 again"));
    // one with no opponents that can be built; the first build offered it
    let mut e = event(EventKind::Race, "", Some(2), 6);
    e.id = "gt1-event-17".into();
    assert!(b.not_yet(&e).unwrap().contains("weight"));
    b.at_first = true;
    assert_eq!(b.not_yet(&e), None);
    // GT2's are GT2's own
    let mut e = event(EventKind::Rally, "", Some(2), 6);
    e.id = "gt2-event-x".into();
    assert_eq!(not_yet(&e), None);
}
