use super::*;
use ovol::models::records::event::Rewards;

fn event(id: &str, kind: EventKind, group: &str, license: Option<&str>) -> Event {
    Event {
        id: id.into(),
        names: Vec::new(),
        kind,
        group: Some(group.into()).filter(|g: &String| !g.is_empty()),
        order: 0,
        races: Vec::new(),
        license: license.map(str::to_string),
        requires: Vec::new(),
        rules: Vec::new(),
        rewards: Rewards::default(),
        params: Vec::new(),
        rows: Vec::new(),
    }
}

#[test]
fn a_league_by_license_kind_and_hand() {
    let l = Leagues::shipped();
    let of = |id, kind, group, license| l.of_event(&event(id, kind, group, license));
    use EventKind::*;
    assert_eq!(of("gt1-event-00", Series, "", Some("gt1-license-b")), Some((Hall::Open, Sort::Championship)));
    assert_eq!(of("gt3-event-x-0001", Race, "pro", Some("gt3-license-ib")), Some((Hall::Professional, Sort::Race)));
    assert_eq!(of("gt4-event-x", Race, "Race_audi", None), Some((Hall::Open, Sort::Makers)));
    // an endurance race whatever its license; a mission and a license test nowhere
    assert_eq!(of("gt1-event-25", Endurance, "", Some("gt1-license-ia")), Some((Hall::LongRaces, Sort::Endurance)));
    assert_eq!(of("gt4-event-m", Challenge, "MissionHall", None), None);
    assert_eq!(of("gt3-event-l", LicenseTest, "B", None), None);
    // GT3's rallies by their place in the set, and one moved by hand
    for (id, h) in [
        ("gt3-event-dswiss-0001", Hall::Amateur),
        ("gt3-event-dswiss-0002", Hall::Professional),
        ("gt3-event-dswiss-0003", Hall::Master),
    ] {
        assert_eq!(of(id, Rally, "dirt", Some("gt3-license-r")), Some((h, Sort::Rally)));
    }
    let usa = of("gt4-event-usrusa-0500", Series, "RaceAmerican", Some("gt4-license-a"));
    assert_eq!(usa, Some((Hall::Professional, Sort::Championship)));
}

#[test]
fn each_league_has_its_physics_and_options_can_say_no() {
    let mut c = Controls { physics: profiles::choice(Level::Professional), ..Controls::default() };
    let of = |h, c: &Controls| SetPhysics::of(h, c).map(|s| s.level);
    let want = [Level::Classic, Level::Amateur, Level::Professional, Level::Master, Level::Master];
    for (h, l) in Hall::LEAGUES.into_iter().zip(want) {
        assert_eq!((of(h, &c), physics_name(h, &c)), (Some(l), l.name()), "{h:?}");
        let set = SetPhysics::of(h, &c).unwrap().choice;
        assert_eq!(set == profiles::choice(l), h != Hall::LongRaces, "{h:?}");
        // (the Endurance League is Master with more wear and nothing else)
        let (is, mut like) = (set.modern.globals().unwrap(), profiles::choice(l).modern.globals().unwrap());
        like.wear_scale = if h == Hall::LongRaces { 0.5 } else { like.wear_scale };
        assert_eq!((is, set.modern.rate), (like, profiles::choice(l).modern.rate), "{h:?}");
    }
    // the player's own in every other hall, and everywhere with the option
    for h in Hall::ALL.into_iter().filter(|h| !h.is_league()) {
        assert_eq!((of(h, &c), physics_name(h, &c)), (None, "Professional"), "{h:?}");
    }
    for no in [LeaguePhysics::Own, LeaguePhysics::Before] {
        c.league_physics = no;
        assert!(Hall::ALL.into_iter().all(|h| of(h, &c).is_none() && physics_name(h, &c) == "Professional"));
    }
    // a recording's leagues have the knobs the levels had then
    let then = Controls { level_set: 5, ..Controls::default() };
    assert_eq!(SetPhysics::of(Hall::Master, &then).unwrap().choice, profiles::choice_in(Level::Master, 5));
    let then = Controls { level_set: 6, ..Controls::default() };
    assert_eq!(SetPhysics::of(Hall::LongRaces, &then).unwrap().choice, profiles::choice_in(Level::Master, 6));
}

/// A kind decides before an event's ID does, and an ID before a license level; a league the game does not have
/// is skipped.
#[test]
fn what_decides_a_league() {
    use ovol::models::records::league::Placed;
    let of = |id: &str, licenses: &[&str], events: &[&str], kinds: &[&str]| League {
        id: id.into(),
        licenses: licenses.iter().map(|l| l.to_string()).collect(),
        events: events.iter().map(|p| Placed { pattern: p.to_string(), reason: String::new() }).collect(),
        kinds: kinds.iter().map(|k| k.to_string()).collect(),
        ..League::default()
    };
    let l = Leagues::of(&[
        of("open", &["none", "b"], &[], &[]),
        of("master", &[], &["gt1-event-2*"], &[]),
        of("endurance", &[], &[], &["endurance"]),
        of("beginner", &["b"], &["gt1-event-*"], &["endurance"]),
    ]);
    let hall = |id, kind, license| l.of_event(&event(id, kind, "", license)).map(|x| x.0);
    use EventKind::*;
    assert_eq!(hall("gt1-event-00", Race, Some("gt1-license-b")), Some(Hall::Open));
    assert_eq!(hall("gt1-event-01", Race, None), Some(Hall::Open));
    assert_eq!(hall("gt1-event-02", Race, Some("gt1-license-a")), None);
    assert_eq!(hall("gt1-event-20", Race, Some("gt1-license-b")), Some(Hall::Master));
    assert_eq!(hall("gt1-event-21", Endurance, Some("gt1-license-b")), Some(Hall::LongRaces));
    assert!(fits("a*c", "abc") && fits("a*c", "ac") && !fits("ab*bc", "abc") && !fits("ab", "abc"));
    let fast = League { id: "open".into(), physics: "master".into(), ..League::default() };
    assert_eq!(level_in(&[fast], Hall::Open), Some(Level::Master));
    assert_eq!((level_in(&[], Hall::Open), level(Hall::Rally)), (None, None));
}
