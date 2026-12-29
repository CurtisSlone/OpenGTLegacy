//! The page before a race in the running game, on the installed roots (`GTL_INSTALLED`, default `~/.cache/gt-legacy/ovol`).

use menu::prerace::Key;
use physics::PhysicsModel;
use cardb::setup;

use crate::events::book::{Book, Facts};
use crate::mixed::live::game_with;
use crate::pad::players::Transmission;
use crate::record::{Recorder, Recording, replay};
use crate::script::Run;
use crate::tests::support::{LAYOUT, roots};
use crate::state::{GameState, LoadJob};
use crate::{Game, garage};

/// A championship GT2 has no power limit on, and a car that may enter it.
const EVENT: &str = "gt2-event-gt305";
const CAR: &str = "gt2-nr33n";
/// From the menu into Arcade Mode.
const IN: &str = "pad left\nwait 0.3\npad down\nwait 1\npad right\nwait 1\n";
const PADS: &str = "padstate a 40\npadstate a,lx=-9000 15\npadstate b 10\npadstate a 20\n";

fn rows(r: &Run) -> Vec<(Key, String, bool)> {
    let p = r.game.pre.as_ref().expect("the page");
    p.page.model.rows.iter().map(|r| (r.key, r.value.clone(), r.dim)).collect()
}

/// The highlight to row `k`.
fn go(r: &mut Run, k: Key) {
    let p = &r.game.pre.as_ref().expect("the page").page;
    let to = p.model.rows.iter().position(|r| r.key == k).unwrap_or_else(|| panic!("no row {k:?}: {:?}", rows(r)));
    let by = to as i32 - p.sel as i32;
    let key = if by < 0 { "key up\nwait 0.1\n" } else { "key down\nwait 0.1\n" };
    r.script(&key.repeat(by.unsigned_abs() as usize)).unwrap();
    assert_eq!(r.game.pre.as_ref().unwrap().page.row().map(|r| r.key), Some(k));
}

fn opponents(r: &Run) -> Vec<Option<String>> {
    r.game.race.as_ref().expect("a race").field.iter().skip(1).map(|e| e.id.clone()).collect()
}

fn to_event(r: &mut Run, hall: &str, id: &str) {
    r.script(&format!("events open {hall}\nwait 0.5\nevents show {id}\nkey enter\nwait 1\n")).unwrap();
    assert_eq!(r.game.state, GameState::PreRace, "{id}");
}

fn to_arcade(r: &mut Run, car: &str, mode: &str) {
    r.script(&format!("{IN}arcade mode {mode}\narcade course gt2-laguna\narcade car {car}\n")).unwrap();
    assert_eq!(r.game.state, GameState::Arcade);
    r.script("pad start\nwait 0.2\nwait 1\n").unwrap();
    assert_eq!(r.game.state, GameState::PreRace, "{car} {mode}");
}

/// A garage car with a racing suspension and full custom gears.
fn tuned(physics: &str) -> Run {
    let mut r = game_with(physics, "on", &[CAR]);
    r.game.garage.progress.credits = 5_000_000;
    r.script("connect 0\nwait 1\ngarage part standard suspension 3 fit\ngarage part standard tcs 1 fit\ngarage part standard asc 1 fit\nwait 0.5\n").unwrap();
    r
}

/// Its settings opened and the first one moved up; then out.
fn change_a_setting(r: &mut Run) {
    go(r, Key::Settings(0));
    r.script("key enter\nwait 0.3\n").unwrap();
    assert!(r.game.menu.gtauto.is_open());
    // (a value that can move: some cars' springs cannot)
    for _ in 0..20 {
        let g = &r.game.menu.gtauto;
        if g.setting().and_then(|s| s.cells.get(g.cell)).is_some_and(|c| c.value < c.max) {
            break;
        }
        r.script("key down\nwait 0.1\n").unwrap();
    }
    r.script("key right\nkey right\nkey left\nkey right\nwait 0.2\nkey escape\nwait 0.3\n").unwrap();
    assert!(!r.game.menu.gtauto.is_open());
}

#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn a_garage_cars_setting_is_raced_and_kept_and_the_grid_stays() {
    let mut r = tuned("classic");
    let day = r.game.garage.progress.day;
    to_event(&mut r, "special", EVENT);
    assert_eq!(r.game.garage.progress.day, day, "nothing passes before the start");
    let grid = r.game.pre.as_ref().unwrap().page.model.grid.clone();
    assert_eq!((grid.len(), grid.iter().filter(|c| c.player).count()), (6, 1));
    let before = r.game.request.clone().unwrap();
    change_a_setting(&mut r);
    let after = r.game.request.clone().unwrap();
    assert_ne!(before.garage, after.garage, "the race takes it");
    assert_eq!(before.field, after.field);
    // an aid the car has, on the page itself: the same setting
    for k in [Key::Traction, Key::Stability] {
        go(&mut r, k);
        let before = (rows(&r), r.game.garage.cars[0].setup);
        r.script("key left\nwait 0.1\n").unwrap();
        assert!(rows(&r) != before.0 && r.game.garage.cars[0].setup != before.1, "{:?}", rows(&r));
    }
    assert_eq!(r.game.request.as_ref().unwrap().field, before.field);
    let after = r.game.request.clone().unwrap();
    go(&mut r, Key::Transmission(0));
    // the songs' combination is nothing else here
    let (place, asks) = (r.game.pre.as_ref().unwrap().page.place(), r.game.music.asks.skips);
    r.script("pad next\nwait 0.2\npad previous\nwait 0.2\n").unwrap();
    assert_eq!((r.game.state, r.game.pre.as_ref().unwrap().page.place()), (GameState::PreRace, place));
    assert_eq!(r.game.music.asks.skips, [asks[0] + 1, asks[1] + 1]);
    r.script("key right\nwait 0.1\n").unwrap();
    assert_eq!(r.game.session.controls.players[0].transmission, Transmission::Manual);
    r.script("pad start\nwait 0.2\nwait 1\n").unwrap();
    let s = r.game.race.as_ref().expect("the race");
    assert_eq!(s.request.garage, after.garage);
    assert_eq!(s.controls.players[0].transmission, Transmission::Manual);
    assert!(r.game.garage.progress.day > day && r.game.pre.is_none());
    // the grid as the page had it
    let shown: Vec<&str> = grid.iter().filter(|c| !c.player).map(|c| c.name.as_str()).collect();
    let mut raced: Vec<String> = s.field.iter().skip(1).map(|e| s.car_name(e)).collect();
    let mut shown: Vec<String> = shown.into_iter().map(str::to_string).collect();
    raced.sort();
    shown.sort();
    assert_eq!(raced, shown);
    // the save has it
    let g = &r.game.garage;
    assert_eq!(g.cars[0].setup, after.garage.as_ref().map(|c| c.setup));
    let kept = garage::file::decode(&garage::file::encode(g)).unwrap();
    assert_eq!(kept.cars[0].setup, g.cars[0].setup);
    // a Restart goes back to the start, not to the page
    r.script("key escape\nwait 0.2\nkey down\nkey enter\nwait 1\n").unwrap();
    assert!(matches!(r.game.state, GameState::Race(_)));
    // the next round has the page again
    r.script("autopilot on\nresults\nwait 1\nkey enter\nwait 1\n").unwrap();
    assert_eq!(r.game.state, GameState::PreRace);
    let p = r.game.pre.as_ref().unwrap();
    assert!(p.page.model.ask_exit && p.page.model.title.contains("race 2"), "{}", p.page.model.title);
    r.script("key escape\nwait 0.2\n").unwrap();
    assert_eq!(r.game.state, GameState::PreRace);
    r.script("key enter\nwait 0.5\n").unwrap();
    assert!(r.game.state == GameState::Menu && r.game.running.is_none() && r.game.menu.events.is_open());
}

#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn exit_costs_nothing_and_the_same_grid_waits() {
    let mut r = tuned("classic");
    let (progress, cars) = (r.game.garage.progress, r.game.garage.cars.clone());
    let mut grids = Vec::new();
    for _ in 0..2 {
        to_event(&mut r, "special", EVENT);
        grids.push(r.game.pre.as_ref().unwrap().page.model.grid.clone());
        r.script("key escape\nwait 0.5\n").unwrap();
        assert!(r.game.state == GameState::Menu && r.game.menu.events.is_open());
        assert_eq!(r.game.menu.events.row().map(|r| r.id.as_str()), Some(EVENT));
        assert!(r.game.running.is_none() && r.game.pre.is_none() && r.game.request.is_none());
    }
    assert_eq!(grids[0], grids[1]);
    assert_eq!((r.game.garage.progress, &r.game.garage.cars), (progress, &cars));
    assert_eq!(r.game.garage.events.results.len(), 0);
    // the Arcade: the same rivals, and no last race
    r.script("key escape\nwait 0.5\n").unwrap();
    to_arcade(&mut r, CAR, "single");
    let first = r.game.pre.as_ref().unwrap().page.model.grid.clone();
    r.script("pad y\nwait 0.2\nwait 1\n").unwrap();
    let other = r.game.pre.as_ref().unwrap().page.model.grid.clone();
    assert_ne!(first, other, "Triangle: other rivals");
    r.script("key escape\nwait 0.5\n").unwrap();
    let a = r.game.arcade.as_ref().unwrap();
    assert!(r.game.state == GameState::Arcade && a.last.is_none());
    r.script("pad start\nwait 0.2\nwait 1\n").unwrap();
    assert_eq!(r.game.pre.as_ref().unwrap().page.model.grid, other, "the rivals shown last");
    r.script("pad start\nwait 0.2\nwait 1\n").unwrap();
    assert_eq!(opponents(&r).len(), 5);
}

#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn an_arcade_cars_setting_is_for_the_race_only() {
    // (cars that come with something to set)
    let mut adjusted = 0;
    for (car, mode) in [("gt2-t2g8r", "single"), ("gt4-niss0088", "time"), ("gt4-cizt0001", "time"), ("gt4-peug0001", "time")] {
        let mut r = game_with("classic", "on", &[CAR]);
        r.script("connect 0\nwait 1\n").unwrap();
        let garage = r.game.garage.clone();
        to_arcade(&mut r, car, mode);
        let all = rows(&r);
        println!("{car}: {all:?}");
        let before = r.game.request.clone().unwrap();
        assert!(before.garage.is_none() && before.own_setup.is_none(), "untouched, it races as it always did");
        if all.iter().any(|(k, _, dim)| *k == Key::Settings(0) && *dim) {
            go(&mut r, Key::Settings(0));
            r.script("key enter\nwait 0.3\npad start\nwait 0.2\nwait 1\n").unwrap();
            assert!(!r.game.menu.gtauto.is_open());
            assert!(matches!(r.game.state, GameState::Race(_)));
            continue;
        }
        adjusted += 1;
        change_a_setting(&mut r);
        let q = r.game.request.clone().unwrap();
        assert!(q.garage.is_some() || q.own_setup.is_some(), "{car}");
        assert_eq!(q.field, before.field);
        r.script("pad start\nwait 0.2\nwait 1\n").unwrap();
        let s = r.game.race.as_ref().expect("the race");
        assert_eq!((&s.request.garage, &s.request.own_setup), (&q.garage, &q.own_setup));
        assert_eq!(r.game.garage, garage, "nothing of it is the career's");
        // the next race has the car as it comes
        quit(&mut r);
        assert_eq!(r.game.state, GameState::PreRace);
        let back = r.game.request.as_ref().unwrap();
        assert_eq!((&back.garage, &back.own_setup), (&q.garage, &q.own_setup), "{car}: the page still has its settings");
        r.script("key escape\nwait 0.5\n").unwrap();
        assert_eq!(r.game.state, GameState::Arcade);
        r.script("pad start\nwait 0.2\nwait 1\n").unwrap();
        let q = r.game.request.as_ref().unwrap();
        assert!(q.garage.is_none() && q.own_setup.is_none());
    }
    assert!(adjusted > 0, "no Arcade car with a setting");
}

/// An untouched Arcade car as the page works on it is the car the Arcade races: the first step changes one setting only.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn an_arcade_car_on_the_page_is_the_one_the_arcade_races() {
    for car in [CAR, "gt2-t2g8r", "gt4-niss0088"] {
        let mut g = garage::Garage::test(&[car]);
        let stock = crate::DriveRequest { course: Some("gt2-laguna".into()), car: Some(car.into()), mode: crate::race::RaceMode::TimeTrial, ..Default::default() };
        let shop = garage::shop::Shop::open(&roots()).unwrap();
        g.cars[0].setup = Some(shop.setup(&g.cars[0]).unwrap());
        let mut own = g.drive_request("gt2-laguna").unwrap();
        (own.mode, own.car) = (crate::race::RaceMode::TimeTrial, Some(car.into()));
        let c = crate::pad::Controls::default();
        let build = |q| crate::race::build(&roots(), q, &c).unwrap().model.dump();
        assert_eq!(build(&stock), build(&own), "{car}");
        println!("{car}: {} bytes of set-up, the same race", setup::SETUP_SIZE);
    }
}

#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn a_car_put_outside_the_rules_cannot_start() {
    let mut r = tuned("classic");
    let parts = ["standard turbo 4 fit"];
    // an event that takes the car as it is and not with a turbo
    let book = Book::read(&roots()[..1]);
    let shop = garage::shop::Shop::open(&roots()).unwrap();
    let mut hot = r.game.garage.clone();
    for p in parts {
        println!("{p}: {:?}", hot.part_step(&shop, p));
    }
    let of = |g: &garage::Garage| Facts::of(&shop, &g.cars[0], r.game.menu.garage.rows().first()).unwrap();
    let (cool_f, hot_f) = (of(&r.game.garage), of(&hot));
    let (hall, id) = [menu::events::Hall::League, menu::events::Hall::Special]
        .into_iter()
        .flat_map(|h| book.hall(h, &r.game.garage, Some(&cool_f), String::new(), menu::garage::Units::default(), &r.game.session.controls).tabs.into_iter().flat_map(move |t| t.rows.into_iter().map(move |r| (h, r.id))))
        .find(|(h, id)| {
            let e = book.event(id).unwrap();
            let may = |g: &garage::Garage, f: &Facts| book.may_enter_in(*h, e, g, Some(f), menu::garage::Units::default()).is_ok();
            may(&r.game.garage, &cool_f) && !may(&hot, &hot_f)
        })
        .expect("an event with a power limit");
    r.script(&format!("events open {}\n", if hall == menu::events::Hall::League { "league" } else { "special" })).unwrap();
    println!("{hall:?} {id}");
    r.script(&format!("wait 0.5\nevents show {id}\nkey enter\nwait 1\n")).unwrap();
    assert_eq!(r.game.state, GameState::PreRace);
    let day = r.game.garage.progress.day;
    for p in parts {
        r.script(&format!("garage part {p}\n")).unwrap();
    }
    r.script("wait 0.5\npad start\nwait 0.2\nwait 1\n").unwrap();
    assert_eq!((r.game.state, r.game.garage.progress.day), (GameState::PreRace, day));
    let m = &r.game.pre.as_ref().unwrap().page.model;
    println!("refused: {:?}", m.refused);
    assert!(m.refused.is_some() && m.rows[0].dim);
    r.script("key enter\nwait 1\n").unwrap();
    assert_eq!(r.game.state, GameState::PreRace);
    // back as it was, it starts
    r.script("garage part stock turbo\nwait 0.2\nkey down\nkey enter\nkey escape\npad start\nwait 0.2\nwait 1\n").unwrap();
    assert!(matches!(r.game.state, GameState::Race(_)), "{:?}", r.game.state);
}

/// Recorded with a setting, the aids and the gearbox changed on the page, with other rivals asked for and one race left:
/// replays exactly. With the option off the same keys go straight into the race.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn a_race_changed_on_the_page_replays_exact() {
    for physics in ["classic", "modern"] {
        let dir = std::env::temp_dir().join(format!("gtl-pre-race-{physics}-{}", std::process::id()));
        let mut r = tuned(physics);
        // (the recording starts with the garage as it is)
        let mut session = r.game.session.clone();
        session.garage = r.game.garage.clone();
        r = Run::new(Game::new(session, menu::Layout::from_json(LAYOUT).unwrap()), None, &crate::script::Options { display_hz: 30, size: (1920, 1080), out: std::env::temp_dir() }, |_| {});
        r.recorder = Some(Recorder::create(&dir, &r.game.session, LAYOUT, &[]).unwrap());
        r.script("connect 0\nwait 1\n").unwrap();
        to_event(&mut r, "special", EVENT);
        r.script("key escape\nwait 0.5\n").unwrap();
        to_event(&mut r, "special", EVENT);
        change_a_setting(&mut r);
        go(&mut r, Key::Traction);
        r.script("key left\nwait 0.2\n").unwrap();
        go(&mut r, Key::Transmission(0));
        r.script("key enter\nwait 0.2\npad start\nwait 0.2\nwait 1\n").unwrap();
        r.script(PADS).unwrap();
        let setup = r.game.race.as_ref().expect("the race").request.garage.clone();
        // the race quit, a setting changed and started again; quit again and left
        quit(&mut r);
        assert_eq!(r.game.state, GameState::PreRace);
        change_a_setting(&mut r);
        r.script("pad start\nwait 0.2\nwait 1\n").unwrap();
        assert_ne!(r.game.race.as_ref().expect("the race").request.garage, setup, "the new setting");
        r.script(PADS).unwrap();
        quit(&mut r);
        r.script("key escape\nwait 0.2\nkey enter\nwait 1\n").unwrap();
        assert!(r.game.state == GameState::Menu && r.game.menu.events.is_open());
        r.script("key escape\nwait 0.5\n").unwrap();
        // then an Arcade one with other rivals
        to_arcade(&mut r, "gt2-t2g8r", "single");
        r.script("pad y\nwait 0.2\nwait 1\n").unwrap();
        change_a_setting(&mut r);
        r.script("pad start\nwait 0.2\nwait 1\n").unwrap();
        r.script(PADS).unwrap();
        let path = r.recorder.as_ref().unwrap().path().to_path_buf();
        r.recorder.take().unwrap().end().unwrap();
        let rec = Recording::read(&path).unwrap();
        assert!(rec.controls.pre_race && rec.fields.len() >= 3, "{}", rec.fields.len());
        let layout = menu::Layout::from_json(&std::fs::read_to_string(&rec.layout).unwrap()).unwrap();
        let rep = replay(&rec, Game::new(rec.session(None), layout), &mut []);
        assert!(rep.exact(), "{physics}: {:?}", rep.diverged);
        assert_eq!(opponents(&r), rep.game.race.as_ref().unwrap().field.iter().skip(1).map(|e| e.id.clone()).collect::<Vec<_>>());
        assert_eq!(rep.game.garage, r.game.garage);
        assert!(setup.is_some());
        println!("{physics}: {} ticks, {} hashes, EXACT", rec.ticks(), rep.checked);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn with_the_page_off_and_for_a_script_the_old_way_stays() {
    let mut r = tuned("classic");
    r.script(&format!("events open special\nwait 0.5\nevents enter {EVENT}\nwait 1\n")).unwrap();
    assert!(matches!(r.game.state, GameState::Race(_)), "a script's entry goes straight in");
    quit(&mut r);
    assert!(r.game.state == GameState::Menu && r.game.menu.events.is_open(), "and back to the hall");
    let mut r = tuned("classic");
    r.game.session.controls.set("pre-race", "off").unwrap();
    r.script(&format!("events open special\nwait 0.5\nevents show {EVENT}\nkey enter\nwait 1\n")).unwrap();
    assert!(matches!(r.game.state, GameState::Race(_)) && r.game.pre.is_none());
    quit(&mut r);
    assert!(r.game.state == GameState::Menu && r.game.menu.events.is_open());
    let mut r = game_with("classic", "on", &[CAR]);
    r.script(&format!("connect 0\nwait 1\n{IN}arcade course gt2-laguna\narcade car gt2-t2g8r\narcade start\nwait 1\n")).unwrap();
    assert!(r.game.arcade.as_ref().unwrap().grid);
    r.script("key enter\nwait 1\n").unwrap();
    assert!(matches!(r.game.state, GameState::Race(_)), "a script's grid starts its race");
    quit(&mut r);
    assert_eq!(r.game.state, GameState::Arcade);
    assert_ne!(r.game.state, GameState::Loading(LoadJob::PreRace));
}

/// Two players: a transmission each, for as long as the lobby is open.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn split_screens_players_have_their_rows() {
    let mut r = game_with("classic", "on", &[CAR]);
    let script = format!("connect 0\nwait 1\n{IN}arcade course gt2-laguna\narcade car gt2-t2g8r\narcade mode split\nwait 0.5\npad a\nwait 0.5\narcade lobby car 2 gt2-nr33n\narcade lobby ready 1\narcade lobby ready 2\nwait 0.2\npad start\nwait 1\n");
    r.script(&script).unwrap();
    assert_eq!(r.game.state, GameState::PreRace, "{}", r.dump());
    let all = rows(&r);
    println!("{all:?}");
    assert_eq!(all.len(), 6);
    go(&mut r, Key::Transmission(1));
    r.script("key right\nwait 0.2\npad start\nwait 0.2\nwait 1\n").unwrap();
    let s = r.game.race.as_ref().expect("the race");
    let gears: Vec<Transmission> = s.controls.players[..2].iter().map(|p| p.transmission).collect();
    assert_eq!((s.racing, gears), (2, vec![Transmission::Automatic, Transmission::Manual]));
    // Quit race: the page with the same players, cars and transmissions, and its Exit to the lobby
    let raced = opponents(&r);
    quit(&mut r);
    assert_eq!(r.game.state, GameState::PreRace);
    assert_eq!(rows(&r), all.iter().cloned().map(|(k, v, d)| (k, if k == Key::Transmission(1) { "Manual".into() } else { v }, d)).collect::<Vec<_>>());
    start(&mut r);
    assert_eq!(opponents(&r), raced);
    quit(&mut r);
    r.script("key escape\nwait 0.5\n").unwrap();
    assert!(r.game.state == GameState::Arcade && r.game.arcade.as_ref().unwrap().lobby.as_ref().is_some_and(|l| l.seats.len() == 2));
}

/// The race quit by the pause menu.
fn quit(r: &mut Run) {
    assert!(matches!(r.game.state, GameState::Race(_)), "{:?}", r.game.state);
    r.script("key escape\nwait 0.2\nkey up\nkey enter\nwait 1\n").unwrap();
    assert!(r.game.race.is_none());
}

fn start(r: &mut Run) {
    r.script("pad start\nwait 0.2\nwait 1\n").unwrap();
    assert!(matches!(r.game.state, GameState::Race(_)), "{:?}", r.game.state);
}

/// Quit race comes back to the page with the same race, and a start from there is a Restart: one day for the entry however
/// often, nothing paid, the same opponents with the same drivers. Exit is the hall, with the day spent.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn quit_race_is_back_on_the_page_for_one_day() {
    // a single event, and a championship of a league
    for (car, hall, id, rounds) in [(CAR, "league", "gt2-event-gbl0002", 0), ("gt2-brmcn", "open", "gtl-event-open-sunday", 1)] {
        for physics in ["classic", "modern"] {
            let mut r = game_with(physics, "on", &[car]);
            r.script("connect 0\nwait 1\ngarage part standard suspension 3 fit\nwait 0.5\n").unwrap();
            let (day, credits) = (r.game.garage.progress.day, r.game.garage.progress.credits);
            to_event(&mut r, hall, id);
            if rows(&r).iter().any(|(k, _, dim)| *k == Key::Settings(0) && !dim) {
                change_a_setting(&mut r);
            }
            go(&mut r, Key::Transmission(0));
            r.script("key right\nwait 0.1\n").unwrap();
            let grid = r.game.pre.as_ref().unwrap().page.model.grid.clone();
            let mut first = None;
            for _ in 0..3 {
                start(&mut r);
                let spent = r.game.garage.progress.day;
                assert!(spent > day);
                let s = r.game.race.as_ref().unwrap();
                let race = (spent, s.request.clone(), opponents(&r));
                assert_eq!(s.controls.players[0].transmission, Transmission::Manual);
                r.script(PADS).unwrap();
                let first = first.get_or_insert_with(|| race.clone());
                assert_eq!(*first, race, "{id}: one day, one car, one field, one set of drivers");
                quit(&mut r);
                assert_eq!(r.game.state, GameState::PreRace);
                let p = r.game.pre.as_ref().unwrap();
                assert_eq!((&p.page.model.grid, p.page.sel), (&grid, 0));
                assert_eq!(p.page.model.ask_exit, rounds == 1);
                assert_eq!(r.game.running.as_ref().map(|x| x.round), Some(rounds));
            }
            let metres = r.game.garage.cars[0].mileage_m;
            assert!(metres > Some(0), "what was driven is on the car: {metres:?}");
            r.script("key escape\nwait 0.5\n").unwrap();
            if rounds == 1 {
                assert_eq!(r.game.state, GameState::PreRace, "the Exit row first");
                r.script("key enter\nwait 0.5\n").unwrap();
            }
            assert!(r.game.state == GameState::Menu && r.game.menu.events.is_open() && r.game.running.is_none());
            assert!(r.game.waiting.is_none() && !r.dump().contains("\npre-race"));
            let g = &r.game.garage;
            assert_eq!((g.progress.day, g.progress.credits), (first.unwrap().0, credits));
            assert_eq!(g.events.results.len(), 0);
            println!("{id} {physics}: {metres:?} m, day {} to {}", day, g.progress.day);
        }
    }
}

/// A later round quit: its own page, the points kept, and the championship still goes on to the round after it.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn a_championship_round_quit_keeps_the_points() {
    let mut r = tuned("classic");
    to_event(&mut r, "special", EVENT);
    start(&mut r);
    let day = r.game.garage.progress.day;
    r.script("autopilot on\nresults\nwait 1\nkey enter\nwait 1\n").unwrap();
    assert_eq!(r.game.state, GameState::PreRace);
    let points = r.game.running.as_ref().unwrap().points.clone();
    let (credits, grid) = (r.game.garage.progress.credits, r.game.pre.as_ref().unwrap().page.model.grid.clone());
    assert!(points.iter().sum::<i64>() > 0);
    for _ in 0..2 {
        start(&mut r);
        r.script(PADS).unwrap();
        quit(&mut r);
        let (run, p) = (r.game.running.as_ref().unwrap(), r.game.pre.as_ref().expect("the page"));
        assert_eq!((run.round, run.paid, &run.points), (2, false, &points));
        assert!(p.page.model.title.contains("race 2") && p.page.model.grid == grid);
        assert_eq!((r.game.garage.progress.day, r.game.garage.progress.credits), (day, credits));
    }
    start(&mut r);
    r.script("autopilot on\nresults\nwait 1\nkey enter\nwait 1\n").unwrap();
    let run = r.game.running.as_ref().unwrap();
    assert_eq!((r.game.state, run.round), (GameState::PreRace, 3));
    assert!(run.points.iter().sum::<i64>() > points.iter().sum());
    // left there
    r.script("key escape\nwait 0.2\nkey enter\nwait 0.5\n").unwrap();
    assert!(r.game.state == GameState::Menu && r.game.running.is_none());
}

/// The Arcade's: back to the page, and its Exit to the card with the next rivals, as a quit always left it. A time trial with
/// a lap done goes to its results.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn an_arcade_race_quit_is_back_on_the_page() {
    let mut r = game_with("classic", "on", &[CAR]);
    r.script("connect 0\nwait 1\n").unwrap();
    to_arcade(&mut r, "gt2-t2g8r", "single");
    change_a_setting(&mut r);
    let grid = r.game.pre.as_ref().unwrap().page.model.grid.clone();
    start(&mut r);
    let race = (r.game.race.as_ref().unwrap().request.clone(), opponents(&r));
    quit(&mut r);
    assert_eq!((r.game.state, &r.game.pre.as_ref().unwrap().page.model.grid), (GameState::PreRace, &grid));
    start(&mut r);
    assert_eq!((r.game.race.as_ref().unwrap().request.clone(), opponents(&r)), race);
    // the pause menu's other physics: the page says it, the grid stays
    r.script("key escape\nwait 0.2\nkey up\nkey up\nkey enter\nwait 1\n").unwrap();
    quit(&mut r);
    let m = &r.game.pre.as_ref().unwrap().page.model;
    let physics = profiles::name(&r.game.session.controls.physics);
    assert!(m.grid == grid && m.facts.contains(&("Physics".into(), physics.into())), "{:?}", m.facts);
    // other rivals have drivers of their own
    r.script("pad y\nwait 0.2\nwait 1\n").unwrap();
    let other = r.game.pre.as_ref().unwrap().page.model.grid.clone();
    assert!(other != grid && r.game.request.as_ref().unwrap().drivers.is_none());
    start(&mut r);
    quit(&mut r);
    assert_eq!(r.game.pre.as_ref().unwrap().page.model.grid, other);
    r.script("key escape\nwait 0.5\n").unwrap();
    assert!(r.game.state == GameState::Arcade && r.game.arcade.as_ref().unwrap().last.is_some() && r.game.waiting.is_none());
    r.script("pad start\nwait 0.2\nwait 1\n").unwrap();
    assert_ne!(r.game.pre.as_ref().unwrap().page.model.grid, other, "a new race, new rivals");
    r.script("key escape\nwait 0.5\n").unwrap();
    // a time trial and a rally, with no lap done, then with one
    for mode in ["time", "rally"] {
        r.script(&format!("arcade mode {mode}\nwait 0.2\npad start\nwait 0.2\nwait 1\n")).unwrap();
        assert_eq!(r.game.state, GameState::PreRace, "{mode}");
        start(&mut r);
        quit(&mut r);
        assert_eq!(r.game.state, GameState::PreRace, "{mode}");
        start(&mut r);
        r.game.race.as_mut().unwrap().model.world_mut().cars.laps.rows[0].lap = 2;
        quit_with_a_lap(&mut r);
        r.script("key enter\nwait 1\n").unwrap();
        assert!(r.game.state == GameState::Arcade && r.game.waiting.is_none(), "{mode}: {:?}", r.game.state);
    }
}

fn quit_with_a_lap(r: &mut Run) {
    r.script("key escape\nwait 0.2\nkey up\nkey enter\nwait 1\n").unwrap();
    assert_eq!(r.game.state, GameState::Results);
}

/// On Hard the page names the cars that race, and says which of them have brand parts.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn the_grid_says_which_opponents_are_tuned() {
    let mut r = game_with("classic", "on", &["gt1-car-215"]);
    r.game.session.controls.set("difficulty", "hard").unwrap();
    r.script("connect 0\nwait 1\n").unwrap();
    to_event(&mut r, "open", "gtl-event-open-eighties");
    let mut shown: Vec<String> = r.game.pre.as_ref().unwrap().page.model.grid.iter().filter(|c| !c.player).map(|c| c.name.clone()).collect();
    r.script("pad start\nwait 0.2\nwait 1\n").unwrap();
    let s = r.game.race.as_ref().expect("the race");
    let field = s.request.field.clone().unwrap();
    let mut raced: Vec<String> = (s.field.iter().skip(1).zip(&field))
        .map(|(e, f)| {
            let tuned = matches!(f, crate::mixed::Rival::Car { parts, .. } if !parts.is_empty());
            format!("{}{}", s.car_name(e), if tuned { " (tuned)" } else { "" })
        })
        .collect();
    shown.sort();
    raced.sort();
    println!("{shown:?}");
    assert_eq!(shown, raced);
    assert!(shown.iter().any(|n| n.ends_with(" (tuned)")));
}
