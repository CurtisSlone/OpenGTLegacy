use super::*;
use ovol::models::records::league::{APART, PACE};

/// A stand-in much shorter than the course has its own laps, and the opponents of the World Championship are no
/// rally cars where its last round is on GT3's Test Course.
#[test]
fn a_stand_in_has_its_own_laps() {
    let p = Programs::default();
    let of = |games: &[&str], id: &str| {
        let there = |c: &str| games.iter().any(|g| c.starts_with(g));
        p.events(&there, &there).into_iter().find(|e| e.id == format!("gtl-event-{id}")).expect("listed")
    };
    let wind = |games: &[&str]| {
        let e = of(games, "master-wind");
        (e.races[0].course.clone().unwrap(), e.races[0].laps)
    };
    assert_eq!(wind(&["gt1", "gt2", "gt3", "gt4"]), ("gt4-testcourse".into(), Some(4)));
    assert_eq!(wind(&["gt2", "gt3"]), ("gt3-testcourse".into(), Some(4)));
    assert_eq!(wind(&["gt2"]), ("gt2-s_speed".into(), Some(14)));
    assert_eq!(wind(&["gt1", "gt2"]), ("gt2-s_speed".into(), Some(14)));
    let not = |games: &[&str]| career::param_text(&of(games, "master-final").params, RIVALS_NOT).map(str::to_string);
    assert_eq!(not(&["gt1", "gt2", "gt3", "gt4"]), None);
    assert_eq!(not(&["gt2", "gt3"]), Some("rally".into()));
    assert_eq!(not(&["gt2"]), None);
    assert!(p.named().0.contains(&"gt2-s_speed"));
}

#[test]
fn the_shipped_file_reads() {
    let p = Programs::default();
    let on = p.events(&|_| true, &|_| true);
    for (h, n) in [(Hall::Open, 23), (Hall::Amateur, 23), (Hall::Professional, 22), (Hall::Master, 15), (Hall::LongRaces, 14)] {
        assert_eq!(on.iter().filter(|e| p.hall_of(&e.id) == Some(h)).count(), n, "{h:?}");
    }
    let mut ids: Vec<&str> = on.iter().map(|e| e.id.as_str()).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), on.len(), "one ID each");
    let tags = crate::mixed::themes::Themes::shipped();
    for e in &on {
        assert!(crate::race::EventCode::new(&e.id).is_some(), "{}", e.id);
        assert_eq!((e.rewards.prizes.len(), e.license.is_none()), (1, true), "{}", e.id);
        assert!(career::param_int(&e.params, PACE[0]).is_some() && super::super::title::not_yet(e).is_none(), "{}", e.id);
        assert!(career::entry::unknown_rules(e).is_empty(), "{}", e.id);
        // (a level with no GT2 event of its own drives as the weakest)
        assert_ne!(super::super::title::like(e), "SND0001", "{}", e.id);
        if let Some(Value::List(l)) = career::param(&e.rules, "tags") {
            for t in l {
                let Value::Text(t) = t else { panic!("{}", e.id) };
                assert!(p.tag_words(&[t.as_str()]).is_some(), "{t} has a word");
                // a grid of six and one over; the four games have three formula cars
                let least = if t == "formula" { 3 } else { 7 };
                assert!(tags.cars_with(t) >= least, "{t}: {} cars", tags.cars_with(t));
            }
        }
    }
}

/// The rounds of the leagues: the courses named first come from at least three games in every event (dirt, snow and rain
/// excepted), no game has much more than its share of a league, and no event names a course twice.
#[test]
fn the_rounds_are_spread_over_the_games() {
    let p = Programs::default();
    let on = p.events(&|_| true, &|_| true);
    for (h, rounds) in [(Hall::Open, 111), (Hall::Amateur, 110), (Hall::Professional, 89), (Hall::Master, 81)] {
        let mut of = std::collections::BTreeMap::<String, usize>::new();
        for e in on.iter().filter(|e| p.hall_of(&e.id) == Some(h)) {
            let first: Vec<&str> = e.races.iter().filter_map(|r| r.course.as_deref()).collect();
            let games: std::collections::BTreeSet<&str> = first.iter().map(|c| &c[..3]).collect();
            // (Like the Wind is one race)
            let loose = career::param_text(&e.rules, "tires").is_some() || e.id.ends_with("pro-wet") || e.id.ends_with("master-wind");
            assert!(games.len() >= 3 || loose, "{}: {first:?}", e.id);
            assert_eq!(first.iter().collect::<std::collections::BTreeSet<_>>().len(), first.len(), "{}", e.id);
            first.iter().for_each(|c| *of.entry(c[..3].to_string()).or_default() += 1);
        }
        println!("{h:?}: {of:?}");
        assert_eq!(of.values().sum::<usize>(), rounds, "{h:?}");
        assert!(of.len() == 4 && of.values().all(|n| *n * 6 >= rounds && *n * 5 <= rounds * 2), "{h:?}: {of:?}");
    }
    let compact = on.iter().find(|e| e.id == "gtl-event-open-compact").unwrap();
    assert_eq!(compact.rewards.prizes[0].car, "gt4-niss0020", "the March");
}

/// With any one game not installed every round still has a course and no event one twice, and every Amateur and Professional
/// event has a prize car.
#[test]
fn every_round_has_a_stand_in() {
    let p = Programs::default();
    let all = p.events(&|_| true, &|_| true);
    for without in ["gt1-", "gt2-", "gt3-", "gt4-"] {
        let there = |id: &str| !id.starts_with(without);
        let on = p.events(&there, &there);
        assert_eq!(on.len(), all.len(), "without {without}");
        for (e, full) in on.iter().zip(&all) {
            assert_eq!(e.races.len(), full.races.len(), "{} without {without}", e.id);
            let on: std::collections::BTreeSet<_> = e.races.iter().map(|r| r.course.as_deref()).collect();
            assert_eq!(on.len(), e.races.len(), "{} without {without}", e.id);
            if p.hall_of(&e.id) == Some(Hall::LongRaces) {
                assert_eq!((e.kind.clone(), e.races.len()), (EventKind::Endurance, 1), "{}", e.id);
            }
            if p.hall_of(&e.id) != Some(Hall::Open) {
                // the snow rally is on snow with GT4 and on dirt without it, and says so
                let tires = career::param_text(&e.rules, "tires");
                let is = if without == "gt4-" { "dirt" } else { "snow" };
                assert!(!e.id.ends_with("-snow") || tires == Some(is), "{without} {tires:?}");
                assert_eq!(e.rewards.prizes.len(), 1, "{} without {without}", e.id);
            }
        }
    }
}

/// With GT2 alone or with one other game every Professional event that is listed has all its races and a prize, and the two
/// that could not be what they are called are not listed: the touring cars are GT3's and GT4's, and so are the wet courses.
#[test]
fn an_event_that_cannot_be_run_is_not_listed() {
    let p = Programs::default();
    let all = p.events(&|_| true, &|_| true);
    let pro = |v: &[Event]| v.iter().filter(|e| p.hall_of(&e.id) == Some(Hall::Professional)).cloned().collect::<Vec<_>>();
    for (games, out) in [
        (&["gt2-"][..], &["gtl-event-pro-touring", "gtl-event-pro-wet"][..]),
        (&["gt2-", "gt1-"], &["gtl-event-pro-touring", "gtl-event-pro-wet"]),
        (&["gt2-", "gt3-"], &[]),
        (&["gt2-", "gt4-"], &[]),
    ] {
        let there = |id: &str| games.iter().any(|g| id.starts_with(g));
        let on = pro(&p.events(&there, &there));
        for full in pro(&all) {
            let e = on.iter().find(|e| e.id == full.id);
            assert_eq!(e.is_none(), out.contains(&full.id.as_str()), "{} with {games:?}", full.id);
            let Some(e) = e else { continue };
            assert_eq!((e.races.len(), e.rewards.prizes.len()), (full.races.len(), 1), "{} with {games:?}", e.id);
        }
    }
    // (Route 5 in GT4 is dry: Tsukuba is the wet one there)
    let wet = p.0.words.courses("wet");
    assert!(wet.iter().all(|c| c != "gt4-route5") && wet.len() == 3);
}

/// Each league pays more than the one below, the least against the least and so on, and no car is a prize twice from
/// Amateur up, nor one of Open's. Championships apart, every event of a league pays more in all than any of the league below.
#[test]
fn each_league_pays_more_than_the_one_below() {
    let p = Programs::default();
    let on = p.events(&|_| true, &|_| true);
    let (p, on) = (&p, &on);
    let of = |h: Hall| on.iter().filter(move |e| p.hall_of(&e.id) == Some(h));
    let wins = |h: Hall| {
        let mut v: Vec<u32> = of(h).map(|e| e.rewards.credits_by_place[0]).collect();
        v.sort_unstable();
        v
    };
    let all = |h: Hall| {
        let cups = of(h).filter(|e| e.group.as_deref() != Some("Championship"));
        cups.map(|e| e.rewards.credits_by_place[0] * e.races.len() as u32 + e.rewards.bonus.unwrap_or(0)).collect::<Vec<_>>()
    };
    let cars = |h: Hall| of(h).map(|e| e.rewards.prizes[0].car.clone()).collect::<std::collections::BTreeSet<_>>();
    let mut given = cars(Hall::Open);
    for (low, high, n) in [(Hall::Open, Hall::Amateur, 23), (Hall::Amateur, Hall::Professional, 22), (Hall::Professional, Hall::Master, 15)] {
        assert!(wins(low).iter().zip(wins(high)).all(|(a, b)| *a < b), "{high:?}");
        assert!(all(low).iter().max() < all(high).iter().min(), "{high:?}: {:?} {:?}", all(low), all(high));
        let new = cars(high);
        assert_eq!(new.len(), n, "{high:?}: one car each");
        assert!(given.is_disjoint(&new), "{high:?}: {:?}", given.intersection(&new));
        given.extend(new);
    }
    // (the Endurance League's money is its own: `the_endurance_events_are_long_single_races`)
    let new = cars(Hall::LongRaces);
    assert!(new.len() == 14 && given.is_disjoint(&new), "{:?}", given.intersection(&new));
}

#[test]
fn the_first_installed_stands_in() {
    let text = "version\t1\nevent\ta\tA Cup\topen\tCups\nrule\tpower_max\t150\nlevel\tb\npace\t100\t110\n\
            race\t2\tgt4-a\tgt2-a\nrace\t3\tgt4-b\npays\t10\t5\ntitle\t50\nprize\tgt4-x\tgt2-x\n";
    let p = recorded::parse(text).unwrap();
    assert_eq!((p.has(Hall::Open), p.has(Hall::Master)), (true, false));
    let gt2 = |id: &str| id.starts_with("gt2-");
    let e = &p.events(&gt2, &gt2)[0];
    // one of its two courses is there: a single race
    assert_eq!((e.kind.clone(), e.races.len(), e.races[0].course.as_deref()), (EventKind::Race, 1, Some("gt2-a")));
    assert_eq!((e.rewards.prizes[0].car.as_str(), e.rewards.prizes[0].condition.as_str()), ("gt2-x", "win"));
    let e = &p.events(&|_| true, &|_| true)[0];
    assert_eq!((e.kind.clone(), e.races[0].course.as_deref()), (EventKind::Series, Some("gt4-a")));
    assert_eq!((e.rewards.bonus, e.rewards.prizes[0].condition.as_str()), (Some(50), "series_win"));
    let e = &p.events(&|_| false, &|_| false)[0];
    assert!(super::super::title::not_yet(e).unwrap().contains("no race"));
    // an event for cars with a tag: none of them installed, and it has no race and says so
    let text = text.replace("rule\tpower_max\t150", "rule\ttags\tformula\told");
    let p = recorded::parse(&text).unwrap();
    let e = &p.events_with(&|t| t != "formula" && t != "old", &|_| true, &gt2)[0];
    assert!(e.races.is_empty() && e.rewards.prizes.is_empty());
    assert_eq!(super::super::title::not_yet(e).as_deref(), Some("No car for this event is installed."));
    let e = &p.events_with(&|t| t == "formula", &|_| true, &|_| true)[0];
    assert_eq!((e.races.len(), super::super::title::not_yet(e)), (2, None));
    assert!(Programs::none().is_empty() && Programs::none().events(&|_| true, &|_| true).is_empty());
}

/// The Endurance League: one race each, by laps or by the clock, listed only where a course and a car for it are installed, its
/// pages by length; a win pays more for a longer race, and more than any round of the Master League.
#[test]
fn the_endurance_events_are_long_single_races() {
    let p = Programs::default();
    let of = |games: &[&str]| -> Vec<Event> {
        let there = |id: &str| games.iter().any(|g| id.starts_with(g));
        p.events(&there, &there).into_iter().filter(|e| p.hall_of(&e.id) == Some(Hall::LongRaces)).collect()
    };
    let all = of(&["gt1", "gt2", "gt3", "gt4"]);
    for games in [&["gt2"][..], &["gt1", "gt2"], &["gt2", "gt3"], &["gt2", "gt4"], &["gt1", "gt2", "gt3"], &["gt1", "gt2", "gt4"], &["gt2", "gt3", "gt4"]] {
        let on = of(games);
        assert_eq!(on.len(), 14, "{games:?}");
        for e in &on {
            assert_eq!((e.kind.clone(), e.races.len(), e.rewards.prizes.len()), (EventKind::Endurance, 1, 1), "{} with {games:?}", e.id);
            assert!(e.rewards.bonus.is_none() && e.rewards.prizes[0].condition == "win", "{}", e.id);
        }
    }
    let of_id = |v: &[Event], id: &str| v.iter().find(|e| e.id == format!("gtl-event-end-{id}")).cloned();
    let race = |e: &Event| (e.races[0].laps, career::param_int(&e.races[0].params, "time_limit_min"));
    assert_eq!(race(&of_id(&all, "lemans").unwrap()), (None, Some(1440)));
    assert_eq!(race(&of_id(&all, "suzuka").unwrap()), (Some(170), None));
    assert_eq!(race(&of_id(&of(&["gt2"]), "suzuka").unwrap()), (Some(202), None));
    // no course, or no car with its tags: the event is not listed
    assert!(p.events(&|_| false, &|_| true).iter().all(|e| p.hall_of(&e.id) != Some(Hall::LongRaces)));
    let none = p.events_with(&|t| t != "mx5", &|_| true, &|_| true);
    assert!(of_id(&none, "roadster").is_none() && of_id(&none, "rome").is_some());
    // the pages, and the money
    let mut pages: Vec<&str> = all.iter().filter_map(|e| e.group.as_deref()).collect();
    pages.dedup();
    assert_eq!(pages, ["Under 2 Hours", "2 to 4 Hours", "6 to 24 Hours"]);
    let win: Vec<u32> = all.iter().map(|e| e.rewards.credits_by_place[0]).collect();
    assert!(win.is_sorted_by(|a, b| a <= b), "{win:?}");
    let master = p.events(&|_| true, &|_| true);
    let master = master.iter().filter(|e| p.hall_of(&e.id) == Some(Hall::Master)).map(|e| e.rewards.credits_by_place[0]).max();
    assert!(Some(win[0]) > master);
    for e in &all {
        let pay = &e.rewards.credits_by_place;
        assert!(pay.len() == 6 && pay.is_sorted_by(|a, b| a > b), "{}", e.id);
        // (what the record says is what is paid)
        assert!(career::payout::Rules::OURS.paid(pay[0].into()) == i64::from(pay[0]), "{}", e.id);
        assert!(career::param(&e.params, APART).is_some(), "{}", e.id);
    }
}

/// An event of single races with more than one race is not listed, and the rules for the car as bought are the
/// event's own, each with `stock_` before its name.
#[test]
fn single_races_and_the_car_as_bought() {
    let text = "version\t1\nevent\ta\tA Cup\topen\tCups\nrace\t2\tgt4-a\nrace\t3\tgt4-b\npays\t10\n";
    let (words, mut plans) = recorded::parse(text).unwrap().records();
    assert_eq!(plans[0].format, Format::Series);
    plans[0].stock = vec![param("power_max", Value::Int(150))];
    let p = Programs::of(words.clone(), plans.clone()).unwrap();
    let e = &p.events(&|_| true, &|_| true)[0];
    assert_eq!(career::param_int(&e.rules, "stock_power_max"), Some(150));
    assert!(career::entry::unknown_rules(e).is_empty());
    plans[0].format = Format::Single;
    assert!(Programs::of(words.clone(), plans.clone()).unwrap().events(&|_| true, &|_| true).is_empty());
    plans[0].league = "beginner".into();
    assert!(Programs::of(words, plans).unwrap_err().contains("no league beginner"));
}

/// The part kinds an event file can name are the shop's and the graded ones, as the garage names a car's parts.
#[test]
fn the_files_part_kinds_are_the_garages() {
    let shop = cardb::shop::KINDS.iter().map(|k| k.id);
    let all: Vec<&str> = shop.chain(career::parts::kinds::KINDS.iter().map(|k| k.id)).collect();
    assert_eq!(all, assets::leagues::PART_KINDS);
}

impl Programs {
    /// These programs with their plans changed by `edit`.
    pub(in crate::events) fn edited(&self, edit: impl FnOnce(&mut Vec<EventPlan>)) -> Programs {
        let (words, mut plans) = self.records();
        edit(&mut plans);
        Programs::of(words, plans).expect("the leagues are the same")
    }

    /// Every course the events of league `h` name.
    pub(in crate::events) fn courses_of(&self, h: Hall) -> Vec<&str> {
        let of = self.0.plans.iter().filter(|p| p.0 == h);
        of.flat_map(|p| &p.1.rounds).flat_map(|r| &r.courses).map(|c| c.id.as_str()).collect()
    }

    /// Every course of a race by the clock, and its minutes.
    pub(in crate::events) fn by_the_clock(&self) -> Vec<(&str, u16)> {
        let of = self.0.plans.iter().flat_map(|p| &p.1.rounds).filter_map(|r| Some((r.minutes?, &r.courses)));
        of.flat_map(|(m, c)| c.iter().map(move |c| (c.id.as_str(), m))).collect()
    }

    /// Every course and car the plans name.
    pub(in crate::events) fn named(&self) -> (Vec<&str>, Vec<&str>) {
        let p = &self.0.plans;
        let courses = p.iter().flat_map(|p| &p.1.rounds).flat_map(|r| &r.courses).map(|c| c.id.as_str()).collect();
        (courses, p.iter().flat_map(|p| &p.1.prizes).map(String::as_str).collect())
    }
}
