//! Tests of the game's own events: raced and replayed, and program changes that leave saves and recordings alone.

use physics::{Level, PhysicsModel};

use super::{driven, enter};
use crate::events::programs::Programs;
use crate::garage::{Came, file};
use crate::mixed::live::game_with;
use crate::record::{Recorder, Recording, replay};
use crate::tests::support::{LAYOUT, roots};
use crate::{Game, state::GameState};

/// Events of the game's own from the hall to their second race; and entered, driven by the pad and recorded, their
/// recordings played back (the autopilot is the script's, which no recording holds). The snow rally is refused
/// without dirt tires.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn an_event_of_our_own_is_raced_and_replays() {
    let dir = std::env::temp_dir().join(format!("gtl-league-{}", std::process::id()));
    for (hall, id, car, rivals, rounds) in [
        ("open", "gtl-event-open-sunday", "gt4-niss0020", 5, 5),
        ("amateur", "gtl-event-amateur-japan", "gt2-nr33n", 5, 5),
        ("amateur", "gtl-event-amateur-snow", "gt4-mits0027", 1, 3),
        ("professional", "gtl-event-pro-gt300", "gt4-asl-0001", 5, 5),
        ("master", "gtl-event-master-gt500", "gt4-niss0024", 5, 7),
        ("master", "gtl-event-master-final", "gt2-t2g8r", 5, 10),
    ] {
        for physics in ["classic", "modern"] {
            let entered = |record: bool| {
                let mut r = game_with(physics, "on", &[car]);
                r.game.garage.progress.credits = 100_000;
                r.game.session.garage = r.game.garage.clone();
                if record {
                    r.recorder = Some(Recorder::create(&dir, &r.game.session, LAYOUT, &[]).unwrap());
                }
                r.script("connect 0\nwait 1\n").unwrap();
                r.script(&enter(hall, id)).unwrap();
                if rivals == 1 {
                    let row = r.game.menu.events.row().expect("still in the hall").clone();
                    assert!(
                        r.game.race.is_none() && row.refused.as_deref().is_some_and(|w| w.contains("needs dirt tires"))
                    );
                    r.script("key escape\nwait 0.5\ngarage part roll PK tires 7\n").unwrap();
                    r.script(&enter(hall, id)).unwrap();
                }
                let run = r.game.running.as_ref().expect("entered without a license");
                assert_eq!((run.round, run.rounds, run.field.as_ref().map(Vec::len)), (1, rounds, Some(rivals)));
                r
            };
            let mut r = entered(false);
            driven(&mut r);
            r.script("key enter\nwait 3\n").unwrap();
            assert_eq!(r.game.running.as_ref().map(|x| x.round), Some(2));

            let mut r = entered(true);
            r.script("padstate a 12\npadstate a,lx=-9000 5\npadstate b 2\n").unwrap();
            assert!(r.dump().contains(id));
            let path = r.recorder.as_ref().unwrap().path().to_path_buf();
            r.recorder.take().unwrap().end().unwrap();
            let rec = Recording::read(&path).unwrap();
            assert_eq!((rec.programs.is_empty(), rec.fields.len()), (false, 1));
            let layout = menu::Layout::from_json(&std::fs::read_to_string(&rec.layout).unwrap()).unwrap();
            let rep = replay(&rec, Game::new(rec.session(None), layout), &mut []);
            assert!(rep.exact(), "{id} {physics}: {:?}", rep.diverged);
            println!("{id} {physics}: {} ticks, {} hashes, EXACT", rec.ticks(), rep.checked);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

/// The Mini Trophy's second round went from Paris to Tsukuba. A save in which it was won still loads and shows it
/// won, its championship goes on to Tsukuba, and a recording from before keeps its own plans, Paris and all.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn the_mini_trophys_new_round_leaves_saves_and_recordings_alone() {
    const ID: &str = "gtl-event-open-mini";
    const CAR: &str = "gt4-mini0002";
    let shipped = Programs::default();
    let old = shipped.edited(|plans| {
        let mini = plans.iter_mut().find(|p| p.event.id == ID).unwrap();
        assert_eq!(mini.rounds[1].courses[0].id, "gt4-tsukuba");
        mini.rounds[1].courses[0].id = "gt4-paris-tarmac".into();
    });
    assert_ne!(old, shipped);
    let second = |g: &Game| g.event_book.as_ref().unwrap().event(ID).unwrap().races[1].course.clone().unwrap();

    let mut r = game_with("classic", "on", &[CAR]);
    r.game.garage.events.finished(ID, 1, &["gt4-mrcs0001".into()]);
    let saved = file::encode(&r.game.garage);
    r.game.garage = file::decode(&saved).unwrap();
    assert_eq!(r.game.garage.events.results[ID].wins, 1);
    r.game.session.garage = r.game.garage.clone();
    r.script("connect 0\nwait 1\nevents open open\nwait 0.5\n").unwrap();
    let row = r.game.menu.events.model.tabs.iter().flat_map(|t| &t.rows).find(|x| x.id == ID).unwrap();
    assert!(row.won, "{row:?}");
    assert_eq!(second(&r.game), "gt4-tsukuba");
    r.script(&format!("events enter {ID}\nwait 1\n")).unwrap();
    driven(&mut r);
    r.script("key enter\nwait 3\n").unwrap();
    assert_eq!(r.game.running.as_ref().map(|x| (x.round, x.rounds)), Some((2, 4)));
    assert_eq!(r.game.race.as_ref().unwrap().event_name, "Mini Trophy, race 2 of 4");

    let dir = std::env::temp_dir().join(format!("gtl-mini-{}", std::process::id()));
    let mut r = game_with("classic", "on", &[CAR]);
    r.game.session.programs = old.clone();
    r.recorder = Some(Recorder::create(&dir, &r.game.session, LAYOUT, &[]).unwrap());
    r.script("connect 0\nwait 1\n").unwrap();
    r.script(&enter("open", ID)).unwrap();
    r.script("padstate a 12\npadstate a,lx=-9000 5\npadstate b 2\n").unwrap();
    assert_eq!(second(&r.game), "gt4-paris-tarmac");
    let path = r.recorder.as_ref().unwrap().path().to_path_buf();
    r.recorder.take().unwrap().end().unwrap();
    let rec = Recording::read(&path).unwrap();
    assert_eq!(rec.programs, old);
    let layout = menu::Layout::from_json(&std::fs::read_to_string(&rec.layout).unwrap()).unwrap();
    let again = Game::new(rec.session(None), layout);
    let rep = replay(&rec, again, &mut []);
    assert!(rep.exact(), "{:?}", rep.diverged);
    println!("{} ticks, {} hashes, EXACT on the old file", rec.ticks(), rep.checked);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The programs as they were before the Sunday Cup got its fourth and fifth race.
fn with_the_short_sunday_cup(shipped: &Programs) -> Programs {
    shipped.edited(|plans| plans.iter_mut().find(|p| p.event.id == "gtl-event-open-sunday").unwrap().rounds.truncate(3))
}

/// The championships got more races. A save made after the first race of three loads with the credits it paid, and the
/// championship, which no save holds, is entered again from its first race and ends after the fifth. One won before
/// stays won. A recording from before keeps its own plans, and its three races.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn a_championship_with_more_races_leaves_saves_and_recordings_alone() {
    const ID: &str = "gtl-event-open-sunday";
    const CAR: &str = "gt4-niss0020";
    let shipped = Programs::default();
    let old = with_the_short_sunday_cup(&shipped);
    let place = |g: &Game| g.running.as_ref().map(|x| (x.round, x.rounds, x.points.len()));
    let with = |programs: &Programs| {
        let mut r = game_with("classic", "on", &[CAR]);
        r.game.session.programs = programs.clone();
        r
    };

    // under way: after its first race, the second one loaded
    let mut r = with(&old);
    r.script("connect 0\nwait 1\n").unwrap();
    r.script(&enter("open", ID)).unwrap();
    assert_eq!(place(&r.game), Some((1, 3, 0)));
    driven(&mut r);
    r.script("key enter\nwait 3\n").unwrap();
    assert_eq!(place(&r.game), Some((2, 3, 6)));
    let saved = file::encode(&r.game.garage);
    let credits = r.game.garage.progress.credits;

    let mut r = with(&shipped);
    r.game.garage = file::decode(&saved).unwrap();
    assert_eq!((r.game.garage.progress.credits, r.game.garage.events.best(ID)), (credits, None));
    r.game.session.garage = r.game.garage.clone();
    r.script("connect 0\nwait 1\n").unwrap();
    assert_eq!(place(&r.game), None);
    r.script(&enter("open", ID)).unwrap();
    for round in 1..=5 {
        assert_eq!(place(&r.game), Some((round, 5, if round == 1 { 0 } else { 6 })));
        let said = driven(&mut r);
        assert_eq!(
            said.iter().any(|l| l.contains("championship") || l.contains("champion with")),
            round == 5,
            "{said:?}"
        );
        r.script("key enter\nwait 3\n").unwrap();
    }
    assert_eq!((place(&r.game), r.game.garage.events.best(ID).is_some()), (None, true));

    // won with three races
    let mut r = with(&shipped);
    r.game.garage.events.finished(ID, 1, &["gt2-brmcn".into()]);
    r.game.garage = file::decode(&file::encode(&r.game.garage)).unwrap();
    r.game.session.garage = r.game.garage.clone();
    r.script("connect 0\nwait 1\nevents open open\nwait 0.5\n").unwrap();
    let row = r.game.menu.events.model.tabs.iter().flat_map(|t| &t.rows).find(|x| x.id == ID).unwrap();
    assert!(row.won && row.cars[0].given && row.sub == "5 races", "{row:?}");

    let dir = std::env::temp_dir().join(format!("gtl-sunday-{}", std::process::id()));
    let mut r = with(&old);
    r.recorder = Some(Recorder::create(&dir, &r.game.session, LAYOUT, &[]).unwrap());
    r.script("connect 0\nwait 1\n").unwrap();
    r.script(&enter("open", ID)).unwrap();
    r.script("padstate a 12\npadstate a,lx=-9000 5\npadstate b 2\n").unwrap();
    let path = r.recorder.as_ref().unwrap().path().to_path_buf();
    r.recorder.take().unwrap().end().unwrap();
    let rec = Recording::read(&path).unwrap();
    assert_eq!(rec.programs, old);
    let layout = menu::Layout::from_json(&std::fs::read_to_string(&rec.layout).unwrap()).unwrap();
    let mut again = Game::new(rec.session(None), layout);
    assert_eq!(again.event_book().event(ID).map(|e| e.races.len()), Some(3));
    let rep = replay(&rec, again, &mut []);
    assert!(rep.exact(), "{:?}", rep.diverged);
    println!("{} ticks, {} hashes, EXACT on the old file", rec.ticks(), rep.checked);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The World Championship on the Master level, all ten rounds, each on the course the file names: every win and the
/// title are paid, the prize car is in the garage and the hall is back. The first round is against the field as drawn;
/// from the second on the opponents are the Sunday Cup's, so that the script's autopilot, which is no match for the
/// real field, wins.
#[test]
#[ignore = "needs the four installed OVol roots (GTL_INSTALLED)"]
fn a_championship_of_ten_rounds_to_its_prize() {
    const ID: &str = "gtl-event-master-final";
    let mut r = game_with("master", "on", &["gt2-t2g8r"]);
    r.script("connect 0\nwait 1\n").unwrap();
    let book = crate::events::book::Book::with(&roots(), &Programs::default());
    let e = book.event(ID).expect("the World Championship").clone();
    assert_eq!(e.races.len(), 10);
    let before = r.game.garage.progress;
    let from = std::time::Instant::now();
    r.script(&enter("master", ID)).unwrap();
    let field = r.game.running.as_ref().and_then(|x| x.field.clone()).expect("a drawn field");
    assert!(!field.iter().any(|f| matches!(f, crate::mixed::Rival::Car { id, .. } if id == "gt2-t2g8r")), "{field:?}");
    let sunday = book.event("gtl-event-open-sunday").expect("the Sunday Cup");
    let slow =
        crate::mixed::title::draw(&roots(), sunday, 5, 1, crate::mixed::data::Profile::Modern, true).unwrap().field;
    let mut won = 0i64;
    for round in 1..=10u8 {
        let run = r.game.running.as_ref().expect("the event");
        assert_eq!(
            (run.round, run.rounds, run.field.as_ref()),
            (round, 10, Some(if round == 1 { &field } else { &slow }))
        );
        let s = r.game.race.as_ref().unwrap();
        assert_eq!(
            e.races[usize::from(round) - 1].course.as_deref(),
            Some(s.request.course.as_deref().unwrap()),
            "round {round}"
        );
        assert_eq!(s.controls.physics, profiles::choice(Level::Master), "round {round}");
        driven(&mut r);
        let s = r.game.race.as_ref().unwrap();
        won += i64::from(s.place(0) == Some(1));
        println!(
            "round {round} on {}: place {:?}, {:.0} s of the race, {:.0} s here",
            s.course_stem,
            s.place(0),
            s.model.race().clock,
            from.elapsed().as_secs_f64()
        );
        r.game.running.as_mut().expect("the event").field = Some(slow.clone());
        r.script("key enter\nwait 3\n").unwrap();
    }
    assert_eq!(r.game.state, GameState::Menu);
    assert!(r.game.running.is_none() && r.game.menu.events.is_open());
    let g = &r.game.garage;
    println!(
        "{won} of 10 won; {} credits more; cars {:?}",
        g.progress.credits - before.credits,
        g.cars.iter().map(|c| &c.id).collect::<Vec<_>>()
    );
    assert!(won >= 9, "{won} rounds won");
    assert_eq!((g.events.best(ID), g.events.wins(ID), g.cars.len(), g.cars[1].came), (Some(1), 1, 2, Came::Prize));
    assert_eq!(g.cars[1].id.split('~').next(), Some("gt4-niss0067"));
    assert!(g.progress.credits >= before.credits + 500_000 + 50_000 * won);
    let row = r.game.menu.events.row().expect("the event").clone();
    assert_eq!((row.id.as_str(), row.won), (ID, true));
    assert_eq!(&file::decode(&file::encode(g)).unwrap(), g, "the save");
}
