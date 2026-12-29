use super::*;
use ovol::models::records::event::{EventKind, Param, Prize, Rewards};
use ovol::models::records::value::Value;

fn event(id: &str, cars: &[&str]) -> Event {
    Event {
        id: id.into(),
        names: Vec::new(),
        kind: EventKind::Race,
        group: Some("G".into()),
        order: 0,
        races: Vec::new(),
        license: None,
        requires: Vec::new(),
        rules: Vec::new(),
        rewards: Rewards {
            credits_by_place: vec![100, 50],
            prizes: cars
                .iter()
                .map(|c| Prize { car: c.to_string(), condition: "win".into(), pick: "random_one".into() })
                .collect(),
            params: vec![Param { name: "scale".into(), value: Value::Int(100) }],
            ..Rewards::default()
        },
        params: Vec::new(),
        rows: Vec::new(),
    }
}

fn run(book: &Book, g: &mut Garage, k: usize, place: u32) -> Settled {
    settle(book, g, &book.events[k], Finish::Race { place }, &|_, d| Some(d % 3), None).unwrap()
}

#[test]
fn one_car_is_given_once_and_money_every_time() {
    let book = Book { events: vec![event("a", &["x"]), event("b", &["x"])], ..Book::default() };
    let mut g = Garage::default();
    let start = g.progress.credits;
    assert_eq!(run(&book, &mut g, 0, 2), Settled { credits: 5_000, ..Settled::default() });
    assert_eq!(run(&book, &mut g, 0, 1).car.as_deref(), Some("x"));
    assert_eq!(run(&book, &mut g, 0, 1), Settled { credits: 10_000, ..Settled::default() });
    assert_eq!(g.progress.credits, start + 25_000);
    // the same car in another event is that event's own prize
    assert_eq!(run(&book, &mut g, 1, 1).car.as_deref(), Some("x"));
    assert_eq!(g.cars.len(), 2);
    assert!(g.cars.iter().all(|c| c.came == Came::Prize && c.color.is_some_and(|c| c < 3)));
    assert_eq!((g.events.best("a"), g.events.wins("a")), (Some(1), 2));
    assert_eq!(run(&book, &mut g, 0, 5), Settled::default(), "past the table");
}

/// An event with no car gives a part on its first win and never the same first again; a career that won it before
/// parts were prizes still gets it.
#[test]
fn a_first_win_gives_a_part() {
    let book = Book { events: vec![event("a", &[]), event("gt2-event-dot0003", &[])], ..Book::default() };
    let mut g = Garage::default();
    g.events.seed = 4;
    let all = |offers| Some(ToWin { offers, today: career::parts::roll::Today { vendors: true, makers: true } });
    let win = |g: &mut Garage, k: usize, place, parts| {
        settle(&book, g, &book.events[k], Finish::Race { place }, &|_, _| None, parts).unwrap().part
    };
    assert_eq!(win(&mut g, 0, 1, None), None, "the option is off");
    assert_eq!(win(&mut g, 0, 2, all(&[])), None, "not won");
    let w = win(&mut g, 0, 1, all(&[("clutch", 1), ("clutch", 2)])).unwrap();
    assert_eq!((w.kind, w.stage, g.loose.len(), g.loose[0].paid), ("clutch", 1, 1, None));
    assert_eq!(g.events.results["a"].given, [prize::FIRST]);
    // a rally's kit piece, and what is kept reads back from the save
    let w = win(&mut g, 1, 1, all(&[])).unwrap();
    assert!(w.make.kit.is_some() && g.events.results["gt2-event-dot0003"].given == [w.make.kit.unwrap().word()]);
    assert_eq!(crate::garage::file::decode(&crate::garage::file::encode(&g)).unwrap(), g);
}

#[test]
fn a_shared_list_gives_each_car_once() {
    let pool = ["x", "y", "z"];
    let book = Book { events: (0..5).map(|k| event(&format!("e{k}"), &pool)).collect(), ..Book::default() };
    for seed in 0..20 {
        let mut g = Garage::default();
        g.events.seed = seed;
        let mut got: Vec<String> = (0..5).filter_map(|k| run(&book, &mut g, k, 1).car).collect();
        got.sort();
        assert_eq!(got, pool, "seed {seed}");
        assert!(left(&book, &g, &book.events[0]).is_empty());
    }
}

/// GT4's and GT3's way: the car when every race of the set is won, once; a race that cannot be driven yet is not
/// asked for; what is kept reads back from the save.
#[test]
fn a_set_gives_its_car_when_all_are_won() {
    use ovol::models::records::event::{Award, Race};
    let mut events: Vec<Event> = ["gt4-a-1", "gt4-a-2", "gt4-a-3", "gt4-a-4"].map(|id| event(id, &[])).into();
    for e in &mut events {
        let course = Some("gt4-x".to_string());
        let (courses, opponents, targets, params) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        e.races = vec![Race { course, courses, laps: Some(2), opponents, targets, params }];
    }
    events[3].kind = EventKind::Challenge;
    let ids = Value::List(events.iter().map(|e| Value::Text(e.id.clone())).collect());
    let param = |name: &str, value| Param { name: name.into(), value };
    let award = Award {
        id: "gt4-award-a".into(),
        names: Vec::new(),
        condition: vec![param("events", ids), param("requires_place", Value::Int(1))],
        rewards: Rewards {
            prizes: vec![Prize { car: "gt4-p".into(), condition: "complete".into(), pick: "all".into() }],
            ..Rewards::default()
        },
        rows: Vec::new(),
    };
    let book = Book { events, awards: vec![award], ..Book::default() };
    let mut g = Garage::default();
    assert_eq!(book.awards_of("gt4-a-2").len(), 1);
    for (k, place, sets, won) in
        [(0, 1, 0, 1), (1, 2, 0, 1), (0, 1, 0, 1), (1, 1, 0, 2), (2, 1, 1, 3), (2, 1, 0, 3), (0, 1, 0, 3)]
    {
        assert_eq!(run(&book, &mut g, k, place).sets.len(), sets, "race {k} place {place}");
        assert_eq!(book.award_won(&book.awards[0], &g), (won, 3));
    }
    assert_eq!((g.cars.len(), g.cars[0].id.as_str(), g.cars[0].came), (1, "gt4-p", Came::Prize));
    assert_eq!(crate::garage::file::decode(&crate::garage::file::encode(&g)).unwrap(), g);
}

#[test]
fn a_round_pays_money_and_the_title_the_car() {
    let mut e = event("s", &["x"]);
    e.kind = EventKind::Series;
    e.rewards.prizes[0].condition = "series_win".into();
    e.rewards.bonus = Some(1_000);
    let book = Book { events: vec![e.clone()], ..Book::default() };
    let mut g = Garage::default();
    let none = |_: &str, _: u32| None;
    let r = settle(&book, &mut g, &e, Finish::Round { place: 1 }, &none, None).unwrap();
    assert_eq!((r, g.events.best("s")), (Settled { credits: 10_000, ..Settled::default() }, None));
    let r = settle(&book, &mut g, &e, Finish::Series { standing: 1 }, &none, Some(ToWin { offers: &[], today: career::parts::roll::Today { vendors: true, makers: true } })).unwrap();
    assert_eq!((r.credits, r.car.as_deref()), (100_000, Some("x")));
    // a title's part is a Works one, in the garage on no car
    let won = r.part.expect("a title's part");
    assert_eq!((won.make.grade(), &g.loose[0].make), (career::parts::Grade::Works, &Some(won.make.clone())));
    assert_eq!((g.events.best("s"), g.events.wins("s")), (Some(1), 1));
}
