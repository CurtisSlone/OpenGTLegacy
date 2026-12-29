//! Tests of what the event halls and the league pages list on the four installs.

use crate::events::programs::{self, Programs};
use crate::mixed::live::game;
use crate::script::Run;
use crate::tests::support::roots;

/// What a hall lists, and what cannot be entered, in words.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn the_halls_list_every_title() {
    let mut r = game("classic", "on");
    // (as a recording from before the leagues' own programs has them)
    r.game.session.programs = Programs::none();
    r.script("connect 0\nwait 1\n").unwrap();
    let mut seen = 0;
    for hall in ["league", "special", "endurance", "rally"] {
        r.script(&format!("events open {hall}\nwait 0.2\n")).unwrap();
        for t in &r.game.menu.events.model.tabs {
            let refused =
                |w: &str| t.rows.iter().filter(|x| x.refused.as_deref().is_some_and(|r| r.contains(w))).count();
            println!("{hall}: {} / {}: {} events, {} not yet", t.game, t.name, t.rows.len(), refused("Not yet"));
            assert_eq!(refused("cannot be read"), 0);
            for x in &t.rows {
                assert!(!x.name.contains("-event-") && !x.facts.is_empty(), "{}: {}", x.id, x.name);
            }
            seen += t.rows.iter().filter(|x| !x.id.starts_with("gt2-")).count();
        }
        r.script("key escape\nwait 0.2\n").unwrap();
    }
    assert_eq!(seen, 600, "every race, championship, rally and mission of GT1, GT3 and GT4, and Special Stage City's");
    // the leagues: every one of these in exactly one league, but the missions
    let ids = |r: &Run, all: bool| -> Vec<String> {
        let tabs = &r.game.menu.events.model.tabs;
        tabs.iter()
            .filter(|t| !all || t.game == "All games")
            .flat_map(|t| t.rows.iter().map(|x| x.id.clone()))
            .collect()
    };
    let mut halls = Vec::new();
    for hall in ["league", "special", "endurance", "rally"] {
        r.script(&format!("events open {hall}\nwait 0.2\n")).unwrap();
        halls.extend(ids(&r, false));
        r.script("key escape\nwait 0.2\n").unwrap();
    }
    let mut leagues = Vec::new();
    for hall in ["open", "amateur", "professional", "master", "long"] {
        let from = std::time::Instant::now();
        r.script(&format!("events open {hall}\nwait 0.1\n")).unwrap();
        let took = from.elapsed();
        for t in &r.game.menu.events.model.tabs {
            println!("{hall}: {} / {}: {} events", t.game, t.name, t.rows.len());
        }
        let (all, mut each) = (ids(&r, true), ids(&r, false).split_off(ids(&r, true).len()));
        println!("{hall}: {} events, opened (with 0.1 s of menu) in {took:?}", all.len());
        let mut sorted = all.clone();
        sorted.sort();
        each.sort();
        assert_eq!(sorted, each, "{hall}: each game's own pages hold the same events");
        leagues.extend(all);
        r.script("wait 0.2\nkey escape\nwait 0.2\n").unwrap();
    }
    let n = leagues.len();
    leagues.sort();
    leagues.dedup();
    assert_eq!(leagues.len(), n, "no event twice");
    halls.sort();
    halls.dedup();
    let left: Vec<_> = halls.iter().filter(|x| leagues.binary_search(x).is_err()).collect();
    println!("{n} events in the leagues; only in the old halls: {left:?}");
    assert!(
        left.iter().all(|x| x.starts_with("gt4-event-")) && left.len() == 39,
        "GT4's missions only: {}",
        left.len()
    );
    assert!(leagues.iter().all(|x| halls.binary_search(x).is_ok()), "nothing the old halls do not list");
    let book = r.game.event_book.as_ref().unwrap();
    let lists = roots().len();
    println!("{} events and {} awards of {lists} installs", book.events.len(), book.awards.len());
}

/// The leagues' own programs on the four installs: every course and car the file names is there, every event has all
/// its races and a field of cars that may enter it, in both physics, and no page names a game or asks for a license.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn the_leagues_with_a_program_show_it() {
    use crate::mixed::data::{Pool, Profile};
    use ovol::models::container::kind::Kind;
    let shipped = Programs::default();
    let (courses, cars) = shipped.named();
    let on = |id: &str, kind| crate::race::root_with(&roots(), id, kind).is_some();
    let no_line = |c: &str| crate::race::imported_course(c) && !on(c, Kind::RaceLines);
    let lost: Vec<_> = courses.iter().filter(|c| !on(c, Kind::Physics) && !on(c, Kind::Course) || no_line(c)).collect();
    assert!(lost.is_empty(), "courses: {lost:?}");
    let lost: Vec<_> = cars.iter().filter(|c| !on(c, Kind::Car)).collect();
    assert!(lost.is_empty(), "cars: {lost:?}");

    let mut r = game("classic", "on");
    r.script("connect 0\nwait 1\n").unwrap();
    for (hall, count) in [("open", 23), ("amateur", 23), ("professional", 22), ("master", 15), ("long", 14)] {
        r.script(&format!("events open {hall}\nwait 0.2\n")).unwrap();
        let m = &r.game.menu.events.model;
        let rows: Vec<_> = m.tabs.iter().flat_map(|t| &t.rows).collect();
        assert_eq!(rows.len(), count, "{hall}");
        for t in &m.tabs {
            println!("{hall}, {}: {:?}", t.name, t.rows.iter().map(|x| (&x.name, &x.sub)).collect::<Vec<_>>());
            assert!(t.game.is_empty());
        }
        for x in rows {
            assert!(x.license.is_empty() && programs::is_own(&x.id) && x.cars.len() == 1, "{}", x.id);
            assert!(
                !x.refused.as_deref().is_some_and(|w| w.contains("License") || w.contains("Not yet")),
                "{:?}",
                x.refused
            );
        }
        r.script("key escape\nwait 0.5\n").unwrap();
    }
    let (o, classic) = crate::mixed::classic_of(&roots()).unwrap();
    let pool = Pool::read(&roots());
    let maker = &mut crate::mixed::entry::Maker::new(&r.game.session.roots, &o, &classic).unwrap();
    let book = r.game.event_book.as_ref().unwrap();
    let of = |id: &str| pool.cars.iter().find(|c| c.id == id).unwrap();
    let mut same = Vec::new();
    // (the four games have three formula cars: its field is those three, some of them twice)
    const FEW: [&str; 1] = ["gtl-event-master-formula"];
    for e in book.events.iter().filter(|e| programs::is_own(&e.id)) {
        assert_eq!(
            book.courses.keys().filter(|c| e.races.iter().any(|r| r.course.as_ref() == Some(c))).count(),
            e.races.len(),
            "{}",
            e.id
        );
        let count = usize::from(crate::events::title::cars(&e.races[0])) - 1;
        for profile in Profile::ALL {
            let mut names = std::collections::BTreeSet::new();
            let mut titles = std::collections::BTreeSet::new();
            for seed in 0..12 {
                let d = crate::mixed::title::draw_on(maker, &roots(), &pool, e, count, seed, profile, true).unwrap();
                assert_eq!(d.field.len(), count, "{}", e.id);
                let field: Vec<_> = d.field.iter().map(|f| {
                    let crate::mixed::Rival::Car { id, .. } = f else { panic!("{f:?}") };
                    of(id)
                }).collect();
                let laps: Vec<f64> = field.iter().map(|c| c.pace[profile as usize].unwrap().lap_s()).collect();
                if seed < 2 {
                    let line: Vec<_> =
                        field.iter().zip(&laps).map(|(c, s)| format!("{} {} {s:.1}", c.title, c.name)).collect();
                    println!("{} {}: {}", e.id, profile.name(), line.join(" | "));
                }
                names.extend(field.iter().map(|c| c.name.clone()));
                titles.extend(field.iter().map(|c| c.title.clone()));
            }
            println!("{} {}: {} cars of {titles:?} in 12 fields", e.id, profile.name(), names.len());
            let few = names.len() <= count && !FEW.contains(&e.id.as_str());
            same.extend(few.then(|| (e.id.clone(), profile.name())));
        }
    }
    assert!(same.is_empty(), "always the same field: {same:?}");
}

/// A recording keeps the programs it was made with: from before Amateur had one, the league lists the discs' events.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn a_league_without_a_program_lists_the_discs_events() {
    let shipped = Programs::default();
    let open = shipped.edited(|plans| plans.retain(|p| p.league == "open"));
    let mut r = game("classic", "on");
    r.game.session.programs = open;
    r.script("connect 0\nwait 1\nevents open amateur\nwait 0.2\n").unwrap();
    let tabs = &r.game.menu.events.model.tabs;
    let all: Vec<_> = tabs.iter().filter(|t| t.game == "All games").flat_map(|t| &t.rows).collect();
    assert!(all.len() > 100 && all.iter().all(|x| !programs::is_own(&x.id)), "{}", all.len());
    // and from before Master had one: its hall lists the discs' events, Professional its own
    let lower = ["open", "amateur", "professional"];
    let before = shipped.edited(|plans| plans.retain(|p| lower.contains(&p.league.as_str())));
    assert_ne!(before, shipped);
    let mut r = game("classic", "on");
    r.game.session.programs = before;
    r.script("connect 0\nwait 1\nevents open master\nwait 0.2\n").unwrap();
    let rows: Vec<_> = r.game.menu.events.model.tabs.iter().flat_map(|t| &t.rows).collect();
    assert!(rows.len() > 50 && rows.iter().all(|x| !programs::is_own(&x.id)), "{}", rows.len());
    r.script("key escape\nwait 0.5\nevents open professional\nwait 0.2\n").unwrap();
    let rows: Vec<_> = r.game.menu.events.model.tabs.iter().flat_map(|t| &t.rows).collect();
    assert!(rows.len() >= 20 && rows.iter().all(|x| programs::is_own(&x.id)), "{}", rows.len());
}
