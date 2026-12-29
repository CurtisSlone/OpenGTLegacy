//! Mixed fields in the running game, on the installed roots (`GTL_INSTALLED`, default `~/.cache/gt-legacy/ovol`).

use std::path::PathBuf;

use career::license::TestResult;

use super::{Rival, words};
use crate::events::book::Book;
use crate::record::{Recorder, Recording, replay};
use crate::script::{Options, Run};
use crate::tests::support::{LAYOUT, roots};
use crate::{Game, Session};

/// A game at 30 Hz with two cars and every license.
pub(crate) fn game(physics: &str, mixed: &str) -> Run {
    game_with(physics, mixed, &["gt2-nr33n", "gt4-cizt0001"])
}

/// [`game`] with the cars `cars`, the first of them the current one.
pub(crate) fn game_with(physics: &str, mixed: &str, cars: &[&str]) -> Run {
    let mut controls = crate::pad::Controls::default();
    controls.set("physics", physics).unwrap();
    controls.set("mixed-fields", mixed).unwrap();
    // (the physics asked for, in the leagues too)
    controls.set("league-physics", "own").unwrap();
    let mut garage = crate::garage::Garage::test(cars);
    for l in &Book::read(&roots()[..1]).licenses {
        for t in &l.tests {
            garage.events.tests.insert(t.clone(), TestResult { grade: Some(0), best: Some((60_000, 100)), near_misses: 0 });
        }
    }
    // (a save to run the game by hand from)
    if let Some(dir) = std::env::var_os("MIXED_SAVE").map(PathBuf::from) {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(crate::garage::file::FILE), crate::garage::file::encode(&garage)).unwrap();
    }
    let session = Session { roots: roots(), skip_title: true, controls, garage, ..Default::default() };
    let layout = menu::Layout::from_json(LAYOUT).unwrap();
    let o = Options { display_hz: 30, size: (1920, 1080), out: std::env::temp_dir() };
    Run::new(Game::new(session, layout), None, &o, |_| {})
}

const ENTER: &str = "connect 0\nwait 1\nevents open special\nwait 0.5\nevents enter gt2-event-gt305\nwait 1\n";

fn raced(r: &Run) -> Vec<String> {
    raced_by(&r.game)
}

fn raced_by(g: &Game) -> Vec<String> {
    let s = g.race.as_ref().expect("a race");
    assert_eq!(s.field.len(), 6);
    assert_eq!(s.draw.field.len(), 5);
    for (e, d) in s.field.iter().skip(1).zip(&s.draw.field) {
        assert_eq!(e.id.as_deref(), Some(d.id.as_str()));
        assert!(s.names.contains_key(&d.id), "{} has no name", d.id);
    }
    s.field.iter().skip(1).filter_map(|e| e.id.clone()).collect()
}

#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn a_championship_keeps_its_field() {
    let mut r = game("classic", "on");
    r.script(ENTER).unwrap();
    let first = raced(&r);
    let field = r.game.running.as_ref().and_then(|x| x.field.clone()).expect("a drawn field");
    let cars: Vec<String> =
        field.iter().filter_map(|f| if let Rival::Car { id, .. } = f { Some(id.clone()) } else { None }).collect();
    assert_eq!(cars.len(), 5, "{}", words(&field));
    assert_eq!(first, cars);
    r.script("autopilot on\nresults\nwait 1\nkey enter\nwait 3\n").unwrap();
    let run = r.game.running.as_ref().expect("the second round");
    assert_eq!((run.round, run.field.as_ref()), (2, Some(&field)));
    assert_eq!((raced(&r), run.points.len()), (first, 6));
    assert!(r.dump().contains(&words(&field)));
    let s = r.game.race.as_ref().unwrap();
    println!("{}: {}, then the same on {}", s.event_name, words(&field), s.course_stem);
    for line in s.result_table() {
        println!("  {line:?}");
    }
}

#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn a_recorded_mixed_race_replays_exact() {
    let mut tried = 0;
    for physics in ["classic", "modern"] {
        let dir = std::env::temp_dir().join(format!("gtl-game-mixed-{physics}-{}", std::process::id()));
        let mut r = game(physics, "on");
        r.recorder = Some(Recorder::create(&dir, &r.game.session, LAYOUT, &[]).unwrap());
        r.script(ENTER).unwrap();
        let cars = raced(&r);
        r.script("padstate a 20\npadstate a,lx=-9000 5\npadstate b 2\n").unwrap();
        let path = r.recorder.as_ref().unwrap().path().to_path_buf();
        r.recorder.take().unwrap().end().unwrap();
        let rec = Recording::read(&path).unwrap();
        assert_eq!(rec.fields.len(), 1);
        assert_eq!(rec.missing_cars(&roots()), Vec::<String>::new());
        let layout = menu::Layout::from_json(&std::fs::read_to_string(&rec.layout).unwrap()).unwrap();
        // the field is the recording's, not drawn again: the figures may change after it
        let rep = replay(&rec, Game::new(rec.session(None), layout.clone()), &mut []);
        assert!(rep.exact(), "{physics}: {:?}", rep.diverged);
        assert!(rep.game.drawn_field.is_some());
        println!("{physics}: {} ticks, {} hashes, EXACT, against {cars:?}", rec.ticks(), rep.checked);
        // an install without one of its cars' titles: said by name
        let _ = std::fs::remove_dir_all(&dir);
        let Some(other) = cars.iter().find(|c| !c.starts_with("gt2-")) else { continue };
        tried += 1;
        let title = other.split('-').next().unwrap();
        let few: Vec<PathBuf> = roots().into_iter().filter(|p| !p.ends_with(title)).collect();
        let missing = rec.missing_cars(&few);
        assert!(!missing.is_empty() && missing.iter().all(|m| m.starts_with(title)), "{missing:?}");
        let req = r.game.request.clone().unwrap();
        let e = crate::race::build(&few, &req, &rec.controls).expect_err("no race without them");
        assert!(missing.iter().any(|m| e.contains(m.as_str())) && e.contains("not installed"), "{e}");
    }
    assert!(tried > 0, "no field with another title's car");
}

const ARCADE: &str = "connect 0\nwait 0.5\npad left\nwait 0.3\npad down\nwait 1\npad right\nwait 1\n\
    arcade course gt2-laguna\narcade car gt2-nr33n\narcade mode single\narcade laps 2\narcade start\nwait 1\n";

/// The starting grid's cars, the front first.
fn on_the_grid(r: &Run) -> Vec<String> {
    r.game.arcade.as_ref().expect("the race card").rivals.iter().map(|x| x.0.clone()).collect()
}

#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn the_arcade_races_the_cars_its_grid_showed() {
    for physics in ["classic", "modern"] {
        let dir = std::env::temp_dir().join(format!("gtl-game-mixed-arcade-{physics}-{}", std::process::id()));
        let mut r = game(physics, "on");
        r.recorder = Some(Recorder::create(&dir, &r.game.session, LAYOUT, &[]).unwrap());
        r.script(ARCADE).unwrap();
        let mut shown = on_the_grid(&r);
        shown.reverse();
        r.script("arcade go\nwait 1\n").unwrap();
        let cars = raced(&r);
        assert_eq!(cars, shown, "the race's cars are the grid's");
        assert!(cars.iter().any(|c| !c.starts_with("gt2-")), "{cars:?}");
        let field = r.game.request.as_ref().and_then(|q| q.field.clone()).expect("a drawn field");
        // started again from the pause menu: the same cars
        r.script("padstate a 10\n").unwrap();
        let driven = r.game.race.as_ref().unwrap().driven_m;
        r.script("key escape\nwait 0.5\nkey down\nwait 0.3\nkey enter\nwait 3\n").unwrap();
        assert!(r.game.race.as_ref().unwrap().driven_m < driven, "a new start");
        r.script("padstate a 20\npadstate a,lx=-9000 5\npadstate b 2\n").unwrap();
        assert_eq!(raced(&r), cars);
        let path = r.recorder.as_ref().unwrap().path().to_path_buf();
        r.recorder.take().unwrap().end().unwrap();
        let mut rec = Recording::read(&path).unwrap();
        assert_eq!(rec.fields.values().collect::<Vec<_>>(), [&field, &field], "the grid's and the race's");
        let layout = menu::Layout::from_json(&std::fs::read_to_string(&rec.layout).unwrap()).unwrap();
        let rep = replay(&rec, Game::new(rec.session(None), layout.clone()), &mut []);
        assert!(rep.exact(), "{physics}: {:?}", rep.diverged);
        println!("{physics}: {} ticks, {} hashes, EXACT, against {cars:?}", rec.ticks(), rep.checked);
        // a recording from before the Arcade had mixed fields: GT2's own
        rec.fields.clear();
        let rep = replay(&rec, Game::new(rec.session(None), layout), &mut []);
        assert!(raced_by(&rep.game).iter().all(|c| c.starts_with("gt2-")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn the_arcade_with_the_option_off_has_gt2s_own_field() {
    let mut r = game("classic", "off");
    r.script(ARCADE).unwrap();
    let mut shown = on_the_grid(&r);
    shown.reverse();
    r.script("arcade go\nwait 1\n").unwrap();
    assert_eq!(raced(&r), shown);
    assert!(shown.iter().all(|c| c.starts_with("gt2-")), "{shown:?}");
    assert_eq!(r.game.request.as_ref().map(|q| q.field.clone()), Some(None), "nothing new in the request");
    assert!(r.game.drawn_field.is_none() && !r.dump().contains(", field: "));
}

#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn off_is_gt2s_own_field() {
    let mut r = game("classic", "off");
    r.script(ENTER).unwrap();
    assert!(raced(&r).iter().all(|c| c.starts_with("gt2-")));
    assert_eq!(r.game.request.as_ref().and_then(|q| q.field.clone()), Some(Vec::new()));
    assert!(!r.dump().contains(", field: "), "the dumps from before keep their text");
}

/// The race of own event `id` with the difficulty at `word`, on its first corner's way.
fn hard_race(r: &mut Run, hall: &str, id: &str, word: &str) {
    r.game.session.controls.set("difficulty", word).unwrap();
    r.script(&format!("connect 0\nwait 1\nevents open {hall}\nwait 0.5\nevents enter {id}\nwait 1\n")).unwrap();
}

#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn a_race_by_the_difficulty_lines_up_the_quickest_and_replays_exact() {
    use crate::mixed::data::{Pool, Profile};
    let (o, classic) = super::classic_of(&roots()).unwrap();
    let roots = roots();
    let maker = super::entry::Maker::new(&roots, &o, &classic).unwrap();
    let pool = Pool::read(&roots);
    for word in ["normal", "hard"] {
        let dir = std::env::temp_dir().join(format!("gtl-game-difficulty-{word}-{}", std::process::id()));
        let mut r = game_with("classic", "on", &["gt1-car-215"]);
        r.recorder = Some(Recorder::create(&dir, &r.game.session, LAYOUT, &[]).unwrap());
        hard_race(&mut r, "open", "gtl-event-open-eighties", word);
        let req = r.game.request.clone().unwrap();
        let field = req.field.clone().unwrap();
        assert_eq!(crate::mixed::parse(&words(&field)).unwrap(), field);
        let s = r.game.race.as_ref().expect("a race");
        assert!(s.model.world().race.drivers.is_some());
        // (a car with parts races as the same car with the same parts in a garage)
        let shop = maker.shop().unwrap();
        let mut laps = Vec::new();
        let mut tuned = 0;
        for (k, f) in field.iter().enumerate() {
            let Rival::Car { id, parts, .. } = f else { panic!("{f:?}") };
            let own = super::kit::owned(shop, id, parts).unwrap();
            let car = maker.of_garage(&own_root(&pool, id), &own, 0, Default::default()).unwrap();
            let raced = &s.model.world().cars;
            assert_eq!(raced.body.rows.len(), field.len() + 1);
            assert_eq!(s.draw.field[k].id, *id);
            let stock = pool.cars.iter().find(|c| c.id == *id).unwrap().pace[Profile::Classic as usize].unwrap().lap_s();
            laps.push(stock * if parts.is_empty() { 1.0 } else { maker.lap_with(id, parts, Profile::Classic).unwrap() });
            tuned += usize::from(!parts.is_empty());
            let (hp, kg) = (car.raced.hp(), car.raced.kg);
            println!("{word} {id}: {hp} hp, {kg} kg, {:.1} s, {} parts", laps[k], parts.len());
        }
        assert!(tuned > 0 && laps.windows(2).all(|w| w[0] >= w[1] - 1e-9), "{laps:?}");
        r.script("padstate a 20\npadstate a,lx=-9000 5\npadstate b 2\n").unwrap();
        let path = r.recorder.as_ref().unwrap().path().to_path_buf();
        r.recorder.take().unwrap().end().unwrap();
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        println!("{}", text.lines().filter(|l| l.contains('@') || l.contains('+')).collect::<Vec<_>>().join("\n"));
        let rec = Recording::read(&path).unwrap();
        let layout = menu::Layout::from_json(&std::fs::read_to_string(&rec.layout).unwrap()).unwrap();
        let rep = replay(&rec, Game::new(rec.session(None), layout), &mut []);
        assert!(rep.exact(), "{word}: {:?}", rep.diverged);
        assert_eq!(rep.game.request.as_ref().and_then(|q| q.field.clone()), Some(field));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

fn own_root(pool: &super::data::Pool, id: &str) -> PathBuf {
    pool.cars.iter().find(|c| c.id == id).unwrap().root.clone()
}

#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn easy_has_the_field_and_the_driving_from_before_the_setting() {
    let of = |word: Option<&str>| {
        let mut r = game_with("classic", "on", &["gt1-car-215"]);
        match word {
            Some(w) => hard_race(&mut r, "open", "gtl-event-open-eighties", w),
            None => {
                r.game.session.controls.difficulty = None;
                r.script("connect 0\nwait 1\nevents open open\nwait 0.5\nevents enter gtl-event-open-eighties\nwait 1\n").unwrap();
            }
        }
        r.script("padstate a 300\n").unwrap();
        let s = r.game.race.as_ref().expect("a race");
        let at: Vec<_> = s.model.world().cars.body.rows.iter().map(|b| format!("{:?}", b.position)).collect();
        (words(&r.game.request.as_ref().unwrap().field.clone().unwrap()), at)
    };
    let before = of(None);
    assert_eq!(of(Some("easy")), before);
    assert!(!before.0.contains('+'));
    assert_ne!(of(Some("normal")).0, before.0);
}
