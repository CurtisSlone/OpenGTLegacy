use super::{DriveRequest, RaceMode, TireChoice, SETUP_SIZE};

/// The tire wear switch is the request's last two words; without them the request and its text are as before.
/// The Master level opens an imported course's pit lane in every race, whoever set the level; nothing else does, and a
/// start file from before (`pits-open` off) does not.
#[test]
fn the_master_level_opens_the_pit_lane() {
    use crate::pad::Controls;
    let on = |c: &Controls, words: &[&str]| super::pits_open(&DriveRequest::parse(words).unwrap(), c);
    let level = |l: &str| {
        let mut c = Controls::default();
        c.set("physics", l).unwrap();
        c
    };
    let master = level("master");
    let race = ["gt4-suzuka", "car", "gt2-ljb09", "single", "3"];
    assert!(on(&master, &race) && on(&master, &["gt4-suzuka", "car", "gt2-ljb09", "split", "with", "-", "car", "gt2-a1rsn"]));
    assert!(on(&master, &["gt4-suzuka", "car", "gt2-ljb09", "event", "gtl-event-master-gt500", "1", "1"]));
    for other in ["classic", "amateur", "professional"] {
        assert!(!on(&level(other), &race), "{other}");
    }
    // a time trial, a free drive and a race with the tires switched off have no wear
    assert!(!on(&master, &["gt4-suzuka", "car", "gt2-ljb09", "time"]) && !on(&master, &["gt4-suzuka", "car", "gt2-ljb09"]));
    assert!(!on(&master, &["gt4-suzuka", "car", "gt2-ljb09", "single", "3", "wear", "off"]));
    assert!(!on(&Controls { pits_open: false, ..master.clone() }, &race));
    // an older level set's Master too, and knobs of the player's own that make it no level do not
    let mut own = master.clone();
    own.physics.modern.set = "wall_friction=0.3".into();
    assert!(!on(&own, &race));
}

#[test]
fn the_wear_switch_is_the_requests_last_words() {
    let plain = DriveRequest::parse(&["laguna", "car", "gt2-ljb09", "single", "3"]).unwrap();
    assert_eq!(plain.tires, TireChoice::Event);
    assert_eq!(plain.words(), "laguna car gt2-ljb09 single 3 normal 0");
    assert!(!format!("{plain:?}").contains("tires"));
    let on = DriveRequest::parse(&["laguna", "car", "gt2-ljb09", "single", "3", "wear", "on"]).unwrap();
    assert_eq!(on.tires, TireChoice::On);
    assert!(matches!(on.mode, RaceMode::Single { laps: 3, .. }));
    assert_eq!(on.words(), "laguna car gt2-ljb09 single 3 normal 0 wear on");
    let words = on.words();
    let w: Vec<&str> = words.split(' ').collect();
    assert_eq!(DriveRequest::parse(&w).unwrap(), on);
    // another title's garage car with its parts and settings
    let tuned = DriveRequest {
        own_setup: Some([0xA5; SETUP_SIZE]),
        ..DriveRequest::parse(&["laguna", "car", "gt4-cizt0001", "rally"]).unwrap()
    };
    let words = tuned.words();
    assert_eq!(DriveRequest::parse(&words.split(' ').collect::<Vec<_>>()).unwrap(), tuned);
    assert!(DriveRequest::parse(&["laguna", "car", "gt4-cizt0001", "setup", "a5"]).is_err());
    // graded parts' modifiers, after everything else
    let graded = DriveRequest { parts: "0:800,16:-5000".parse().unwrap(), ..on.clone() };
    let words = graded.words();
    assert_eq!(words, "laguna car gt2-ljb09 single 3 normal 0 wear on parts 0:800,16:-5000");
    assert_eq!(DriveRequest::parse(&words.split(' ').collect::<Vec<_>>()).unwrap(), graded);
    assert!(DriveRequest::parse(&["laguna", "car", "gt2-ljb09", "parts", "800"]).is_err());
    let rally = DriveRequest::parse(&["gt3-smtnorth", "car", "gt2-ljb09", "rally"]).unwrap();
    assert_eq!((rally.mode, rally.mode.timed()), (RaceMode::Rally, true));
    assert_eq!(rally.words(), "gt3-smtnorth car gt2-ljb09 rally");
    let off = DriveRequest::parse(&["-", "59", "wear", "off"]).unwrap();
    assert_eq!((off.tires, off.words().as_str()), (TireChoice::Off, "- 59 wear off"));
    for t in [TireChoice::Off, TireChoice::On, TireChoice::Short, TireChoice::Shortest] {
        assert_eq!(TireChoice::parse(t.word().unwrap()), Some(t));
    }
    assert_eq!(TireChoice::Event.word(), None);
    assert!(DriveRequest::parse(&["-", "59", "wear", "sometimes"]).is_err());
}
