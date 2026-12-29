use super::*;
use menu::events::Hall;

const TEXT: &str = "version\t1\nsnow\tgt4-ice\nwet\tgt3-rain\ntag\tk\tK cars\n\
    event\ta\tA Cup\topen\tCups\nrule\tpower_max\t150\nrule\ttags\tk\told\npart-tier\t1\ngrid\t4\napart\n\
    level\tb\npace\t100\t110.5\nrace\t2\tgt4-a\tgt2-a*5\nrace\t3\tgt4-b\nrivals_not\trally\tgt4-b\n\
    pays\t10\t5\ntitle\t50\nneeds\tprize\nprize\tgt4-x\tgt2-x\n\
    event\tb\tB Hours\tendurance\tLong\nendurance\nrace-minutes\t90\tgt4-a\npays\t10\n";

#[test]
fn the_text_of_an_old_recording_reads() {
    let p = parse(TEXT).unwrap();
    let (words, plans) = p.records();
    assert_eq!(words.courses("snow"), ["gt4-ice".to_string()]);
    assert_eq!(words.courses("wet"), ["gt3-rain".to_string()]);
    assert_eq!(words.tag_words(&["k"]), Some("K cars"));
    let a = &plans[0];
    assert_eq!((a.event.id.as_str(), a.event.group.as_deref(), a.event.order), ("gtl-event-a", Some("Cups"), 0));
    assert_eq!((a.league.as_str(), a.format, a.grid, a.rounds.len()), ("open", Format::Series, 4, 2));
    assert_eq!(a.rounds[0].courses[1], RoundCourse { id: "gt2-a".into(), laps: Some(5) });
    assert_eq!(career::param_int(&a.event.rules, "power_max"), Some(150));
    let names: Vec<&str> = a.event.params.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, [PART_TIER, APART, LEVEL, PACE[0], PACE[1]]);
    assert_eq!(career::param_int(&a.event.params, PACE[1]), Some(110_500));
    assert_eq!((a.event.rewards.credits_by_place.clone(), a.event.rewards.bonus), (vec![10, 5], Some(50)));
    assert_eq!((a.needs.clone(), a.prizes.len()), (vec![Need::Prize], 2));
    assert_eq!(a.rivals_not.as_ref().map(|r| r.tag.as_str()), Some("rally"));
    let b = &plans[1];
    assert_eq!((b.format, b.event.kind.clone()), (Format::Endurance, EventKind::Endurance));
    assert_eq!((b.rounds[0].minutes, b.event.order), (Some(90), 1));
    assert_eq!((p.hall_of("gtl-event-b"), p.hall_of("gtl-event-c")), (Some(Hall::LongRaces), None));
}

#[test]
fn the_plans_come_back_from_their_file() {
    let p = parse(TEXT).unwrap();
    let b = encode(&p).unwrap();
    assert!(b.starts_with(MAGIC));
    assert_eq!(decode(&b).unwrap(), p);
    let shipped = Programs::default();
    assert!(!shipped.is_empty());
    assert_eq!(decode(&encode(&shipped).unwrap()).unwrap(), shipped);
    assert!(decode(&b[1..]).unwrap_err().contains("not an event plans file"));
    assert_eq!(decode(&encode(&Programs::none()).unwrap()).unwrap(), Programs::none());
}

#[test]
fn a_wrong_line_is_an_error() {
    let head = "version\t1\nevent\ta\tA\topen\tCups\n";
    for (bad, why) in [
        ("version\t2\n".to_string(), "version"),
        ("version\t1\nrace\t2\tgt2-a\n".into(), "before the first event"),
        ("version\t1\nevent\ta\tA\tbeginner\tCups\n".into(), "no such league"),
        (head.into(), "no race"),
        (format!("{head}pace\tnan\t100\n"), "no number"),
        (format!("{head}rule\tcolor\tred\n"), "not known"),
        (format!("{head}pace\t110\t100\n"), "fastest"),
        (format!("{head}race\ttwo\tgt2-a\n"), "no number"),
        (format!("{head}race\t2\tgt2-a*x\n"), "no number"),
        (format!("{head}race\t256\tgt2-a\n"), "at most 255 laps"),
        (format!("{head}race\t200\tgt2-a\tgt2-b*300\n"), "at most 255 laps"),
        (format!("{head}race-minutes\t1441\tgt2-a\n"), "1 to 1440 minutes"),
        (format!("{head}race-minutes\t0\tgt2-a\n"), "1 to 1440 minutes"),
        (format!("{head}race-minutes\t60\tgt2-a*4\n"), "by the clock"),
        (format!("{head}endurance\nrace\t2\tgt2-a\nrace\t2\tgt2-b\n"), "one race"),
        (format!("{head}endurance\tyes\n"), "not known"),
    ] {
        let e = parse(&bad).unwrap_err();
        assert!(e.contains(why), "{e}");
    }
}
