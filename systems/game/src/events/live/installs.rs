//! Tests of the Master League with few titles installed, and with a save from before its program.

use super::game_on;
use crate::events::programs;
use crate::garage::file;
use crate::mixed::live::game;

/// With GT2 alone, and with GT2 and one other game, the Master page lists its 15 events, and each either gets a full
/// field of cars that may enter it, without the player's own car where enough others are installed, or says that no car
/// for it is installed and cannot be entered: the Formula Championship without GT3 and GT4.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn the_master_league_on_few_games() {
    use crate::mixed::data::{Pool, Profile};
    const FORMULA: &str = "gtl-event-master-formula";
    const NO: &str = "No car for this event is installed.";
    for titles in [&["gt2"][..], &["gt2", "gt1"], &["gt2", "gt3"], &["gt2", "gt4"]] {
        let mut r = game_on(titles, "professional", "gt2-t2g8r");
        r.script("connect 0\nwait 1\nevents open master\nwait 0.3\n").unwrap();
        let rows: Vec<_> = r.game.menu.events.model.tabs.iter().flat_map(|t| &t.rows).cloned().collect();
        assert_eq!(rows.len(), 15, "{titles:?}");
        let none = !titles.contains(&"gt3") && !titles.contains(&"gt4");
        for x in &rows {
            let no = x.refused.as_deref() == Some(NO);
            assert_eq!(no, none && x.id == FORMULA, "{titles:?} {}: {:?}", x.id, x.refused);
            assert!(
                !x.refused.as_deref().is_some_and(|w| w.contains("Not yet")),
                "{titles:?} {}: {:?}",
                x.id,
                x.refused
            );
            assert_eq!(x.cars.len(), usize::from(!no), "{titles:?} {}: a prize car", x.id);
        }
        if none {
            r.script(&format!("events enter {FORMULA}\nwait 1\n")).unwrap();
            assert!(r.game.race.is_none() && r.game.running.is_none() && r.game.menu.events.is_open(), "{titles:?}");
        }
        // every other event has a field on these installs
        let on = r.game.session.roots.clone();
        let (o, classic) = crate::mixed::classic_of(&on).unwrap();
        let pool = Pool::read(&on);
        let maker = &mut crate::mixed::entry::Maker::new(&on, &o, &classic).unwrap();
        let book = r.game.event_book.as_ref().unwrap();
        for e in book.events.iter().filter(|e| e.id.starts_with("gtl-event-master-")) {
            if e.races.is_empty() {
                assert!(none && e.id == FORMULA, "{titles:?} {}", e.id);
                continue;
            }
            let count = usize::from(crate::events::title::cars(&e.races[0])) - 1;
            let want = crate::mixed::pick::Wants::of_title(e, &pool).unwrap();
            // (the player in the car nearest the middle of those that may enter)
            let may: Vec<_> =
                pool.cars.iter().filter(|c| want.admits(c) && c.pace[Profile::Modern as usize].is_some()).collect();
            assert!(!may.is_empty(), "{titles:?} {}: no car may enter", e.id);
            let own = may[may.len() / 2];
            let names: std::collections::BTreeSet<_> = may.iter().map(|c| (&c.maker, &c.model)).collect();
            for seed in 0..6 {
                let d = crate::mixed::title::draw_on_for(
                    maker,
                    &on,
                    &pool,
                    e,
                    count,
                    seed,
                    Profile::Modern,
                    true,
                    Some(&own.id),
                )
                .unwrap();
                assert_eq!(d.field.len(), count, "{titles:?} {}", e.id);
                let rivals_not = career::param_text(&e.params, crate::events::programs::RIVALS_NOT);
                if let Some(tag) = rivals_not.filter(|_| seed < 2) {
                    let more =
                        crate::grid::for_event(&on, e, None, &d.field, Some(&own.id), 10, seed, Profile::Modern, true)
                            .unwrap();
                    assert!(!more.is_empty(), "{titles:?} {}", e.id);
                    for r in d.field.iter().chain(&more) {
                        let crate::mixed::Rival::Car { id, .. } = r else { panic!("{}: a car of the pool", e.id) };
                        let c = pool.cars.iter().find(|c| c.id == *id).expect("in the pool");
                        assert!(!c.tags.iter().any(|t| t == tag), "{titles:?} {}: {id}", e.id);
                    }
                }
                let ids: Vec<&str> = d
                    .field
                    .iter()
                    .map(|f| if let crate::mixed::Rival::Car { id, .. } = f { id.as_str() } else { "" })
                    .collect();
                let twin = |id: &str| {
                    let car = pool.cars.iter().find(|c| c.id == id);
                    car.is_some_and(|c| (&c.maker, &c.model) == (&own.maker, &own.model))
                };
                // (a class with more names than places has a field without the player's)
                if names.len() > count + 3 {
                    assert!(!ids.iter().any(|id| twin(id)), "{titles:?} {}: {} among {ids:?}", e.id, own.id);
                }
            }
            println!("{titles:?} {}: {} cars of {} names may enter", e.id, may.len(), names.len());
        }
    }
}

/// A copy of a save from before the Master League had its program loads with its wins and credits, and the Master page
/// shows its 15 events, none of them won (`MASTER_SAVE`: the save file; default the copy under
/// `~/.cache/gt-legacy/master/saves`).
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED) and a save"]
fn an_older_save_shows_the_master_league_unwon() {
    let home = std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let path = std::env::var_os("MASTER_SAVE")
        .map_or_else(|| home.join(".cache/gt-legacy/master/saves").join(file::FILE), Into::into);
    let saved = file::decode(&std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))).unwrap();
    assert_eq!(&file::decode(&file::encode(&saved)).unwrap(), &saved, "the save");
    let mut r = game("classic", "on");
    r.game.garage = saved.clone();
    r.game.session.garage = saved.clone();
    r.script("connect 0\nwait 1\nevents open master\nwait 0.3\n").unwrap();
    let rows: Vec<_> = r.game.menu.events.model.tabs.iter().flat_map(|t| &t.rows).collect();
    assert_eq!((rows.len(), rows.iter().filter(|x| x.won).count()), (15, 0));
    assert!(rows.iter().all(|x| programs::is_own(&x.id)));
    let g = &r.game.garage;
    assert_eq!(
        (g.progress.credits, g.events.results.len(), g.cars.len()),
        (saved.progress.credits, saved.events.results.len(), saved.cars.len())
    );
    println!("{} credits, {} results, {} cars: as saved", g.progress.credits, g.events.results.len(), g.cars.len());
}
