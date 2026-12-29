use super::*;

fn hall() -> EventHall {
    let row = |id: &str, refused: Option<&str>, cars: &[bool]| Row {
        id: id.into(),
        name: id.into(),
        refused: refused.map(str::to_string),
        cars: cars.iter().map(|&given| PrizeCar { given, ..Default::default() }).collect(),
        ..Row::default()
    };
    let tab = |name: &str, rows| Tab { name: name.into(), rows, ..Tab::default() };
    let mut h = EventHall::default();
    h.open(
        Model {
            tabs: vec![
                tab("One", vec![row("a", None, &[]), row("b", Some("No."), &[true, false, false])]),
                tab("Two", (0..9).map(|k| row(&format!("c{k}"), None, &[])).collect()),
            ],
            ..Model::default()
        },
        0.0,
    );
    h
}

#[test]
fn an_event_is_entered_only_when_the_car_may() {
    let mut h = hall();
    let mut go = |a| h.apply(a, Source::Pad(0), 1.0);
    assert_eq!(go(MenuAction::Select), Outcome::Enter("a".into()));
    assert_eq!(go(MenuAction::Move(Dir::Down)), Outcome::Stay);
    assert_eq!(go(MenuAction::Select), Outcome::Stay, "refused");
    assert_eq!(go(MenuAction::Back), Outcome::Leave);
    assert_eq!(h.car, 1, "the first prize not given yet");
    h.apply(MenuAction::ButtonY, Source::Pad(0), 1.0);
    h.apply(MenuAction::ButtonY, Source::Pad(0), 1.0);
    assert_eq!(h.car, 0);
}

#[test]
fn a_titles_pages_stay_together() {
    let tab = |game: &str, id: &str| Tab {
        game: game.into(),
        rows: vec![Row { id: id.into(), ..Row::default() }],
        ..Tab::default()
    };
    let mut h = EventHall::default();
    let tabs = vec![tab("2", "a"), tab("2", "b"), tab("3", "c"), tab("4", "d"), tab("4", "e")];
    h.open(Model { tabs, ..Model::default() }, 0.0);
    let mut go = |a| {
        h.apply(a, Source::Pad(0), 1.0);
        (h.tab, h.shown())
    };
    let (right, left) = (MenuAction::Move(Dir::Right), MenuAction::Move(Dir::Left));
    assert_eq!(go(right), (1, 0..2));
    assert_eq!(go(right), (1, 0..2), "the title's last page");
    assert_eq!(go(MenuAction::ButtonX), (2, 2..3));
    assert_eq!(go(left), (2, 2..3));
    assert_eq!(go(right), (2, 2..3));
    assert_eq!(go(MenuAction::ButtonX), (3, 3..5));
    assert_eq!(go(MenuAction::PageNext), (4, 3..5));
    assert_eq!(go(MenuAction::PagePrev), (3, 3..5));
    assert_eq!(go(left), (3, 3..5));
    assert_eq!(go(MenuAction::ButtonX), (0, 0..2));
    h.script("show e", 2.0).unwrap();
    assert_eq!(h.tab_rects().iter().map(|(i, _)| *i).collect::<Vec<_>>(), [3, 4]);
    let [x, y, ..] = at::GAME;
    assert_eq!(h.hit((x + 5.0, y + 5.0)), Some(Hit::Game));
}

#[test]
fn a_league_goes_through_its_list_a_screen_at_a_time() {
    let mut h = hall();
    h.open(Model { hall: Hall::Open, ..(*h.model).clone() }, 0.0);
    h.apply(MenuAction::Move(Dir::Right), Source::Pad(0), 1.0);
    let mut go = |a| {
        h.apply(a, Source::Pad(0), 1.0);
        (h.tab, h.sel)
    };
    assert_eq!(go(MenuAction::PageNext), (1, ROWS.vis()));
    assert_eq!(go(MenuAction::PageNext), (1, 8), "the last one");
    assert_eq!(go(MenuAction::PagePrev), (1, 8 - ROWS.vis()));
    assert_eq!(go(MenuAction::PagePrev), (1, 0), "never another page");
}

#[test]
fn pages_lists_and_the_way_back() {
    let mut h = hall();
    for a in [MenuAction::Move(Dir::Right), MenuAction::Move(Dir::Right)] {
        h.apply(a, Source::Pad(0), 1.0);
    }
    assert_eq!((h.tab, h.sel), (1, 0));
    for _ in 0..20 {
        h.apply(MenuAction::Move(Dir::Down), Source::Pad(0), 1.0);
    }
    assert_eq!(h.sel, 8);
    assert!(h.row_rects().iter().any(|(i, _)| *i == 8));
    // back from a race: the same event
    let m = (*h.model).clone();
    h.close();
    h.open(m, 2.0);
    assert_eq!(h.row().map(|r| r.id.as_str()), Some("c8"));
    // a row in front of it, as a saved race's, and gone again
    let m = (*h.model).clone();
    let mut more = m.clone();
    let tab = h.tab;
    more.tabs[tab].rows.insert(0, Row { id: "saved".into(), ..Row::default() });
    h.open(more, 2.0);
    assert_eq!(h.row().map(|r| r.id.as_str()), Some("c8"));
    h.open(m, 2.0);
    assert_eq!(h.row().map(|r| r.id.as_str()), Some("c8"));
    assert_eq!(h.script("enter c3", 3.0), Ok(Outcome::Enter("c3".into())));
    assert!(h.script("enter b", 3.0).unwrap_err().contains("No."));
    assert!(h.script("enter zz", 3.0).is_err());
    // another hall starts at its first event
    h.open(Model { hall: Hall::Rally, ..Model::default() }, 4.0);
    assert_eq!((h.tab, h.sel, h.row()), (0, 0, None));
    for x in Hall::ALL {
        assert_eq!(Hall::parse(x.screen()), Some(x));
    }
}
