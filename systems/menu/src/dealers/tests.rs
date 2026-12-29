use super::*;
use data::Car;

fn car(id: &str, title: &str, maker: Option<&str>, hidden: bool) -> Car {
    Car {
        root: 0,
        id: id.into(),
        title: title.into(),
        name: id.into(),
        maker: maker.map(str::to_string),
        hidden,
        ..Car::default()
    }
}

/// A screen over a made-up lineup: Nissan (cars from three titles), Toyota, Aston Martin (one hidden car),
/// and 30 more makers so the list scrolls.
fn screen() -> Dealers {
    let mut cars = vec![
        car("gt1-n1", "gt1", Some("nissan"), false),
        car("gt2-n2", "gt2", Some("nissan"), false),
        car("gt2-n3", "gt2", Some("nismo"), false),
        car("gt4-n4", "gt4", Some("nissan"), false),
        car("gt4-n5", "gt4", Some("nissan"), true),
        car("gt2-t1", "gt2", Some("toyota"), false),
        car("gt3-t3", "gt3", Some("toyota"), false),
        car("gt4-t4", "gt4", Some("toyota"), false),
        car("gt4-a1", "gt4", Some("aston-martin"), true),
        car("gt4-x1", "gt4", None, false),
    ];
    let table = MakerTable::new(Some(&shared_record()));
    for (extra, id) in [
        "ac",
        "alfa-romeo",
        "audi",
        "bmw",
        "chevrolet",
        "dodge",
        "fiat",
        "ford",
        "honda",
        "jaguar",
        "lancia",
        "lotus",
        "mazda",
        "mitsubishi",
        "opel",
        "peugeot",
        "renault",
        "subaru",
        "suzuki",
        "tvr",
        "volkswagen",
        "volvo",
        "ruf",
        "lister",
        "mini",
        "pagani",
        "panoz",
        "shelby",
        "spyker",
        "cizeta",
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(table.dealer_of(id).map(|r| r.id.as_str()), Some(id), "{id}");
        cars.push(car(&format!("gt4-e{extra}"), "gt4", Some(id), false));
    }
    let lineup = Lineup::build(cars, &table);
    let mut d = Dealers::new(Vec::new());
    d.data = Some(std::sync::Arc::new(Loaded {
        lineup,
        roots: Vec::new(),
        makers: table,
        lots: None,
        older: Vec::new(),
    }));
    d.dealer = d.listed()[0];
    d.open = true;
    d
}

fn name(d: &Dealers) -> String {
    d.lineup().unwrap().dealers[d.dealer].name.clone()
}

/// The panel follows the highlight (no A): opening a dealer wants its first car, each move wants the car
/// moved to, GT3 and GT4 cars as GT2's; the mouse's hover too.
#[test]
fn the_highlighted_car_is_the_one_shown() {
    let mut d = screen();
    let toyota = d
        .listed()
        .iter()
        .position(|&k| d.lineup().unwrap().dealers[k].id == "toyota")
        .unwrap();
    d.select_listed(toyota);
    assert_eq!(d.wanted, None, "nothing wanted in the list");
    d.apply(MenuAction::Select, Source::Pad(0));
    let id = |d: &Dealers| d.wanted.map(|c| d.lineup().unwrap().cars[c].id.clone());
    assert_eq!(id(&d).as_deref(), Some("gt2-t1"));
    d.apply(MenuAction::Move(Dir::Down), Source::Pad(0));
    assert_eq!(id(&d).as_deref(), Some("gt3-t3"));
    d.apply(MenuAction::Move(Dir::Down), Source::Keyboard);
    assert_eq!(id(&d).as_deref(), Some("gt4-t4"));
    let title = |d: &Dealers| d.wanted.map(|c| d.lineup().unwrap().cars[c].title.clone());
    assert_eq!(title(&d).as_deref(), Some("gt4"));
    // the mouse over the GT3 row: that car
    let (i, r) = d
        .row_rects()
        .into_iter()
        .find(|&(i, _)| {
            d.rows()[i] == Row::Car(d.lineup().unwrap().cars.iter().position(|c| c.id == "gt3-t3").unwrap())
        })
        .unwrap();
    d.apply(
        MenuAction::PointerMove {
            x: r[0] + 5.0,
            y: r[1] + 5.0,
        },
        Source::Mouse,
    );
    assert_eq!((d.car_row, id(&d).as_deref()), (i, Some("gt3-t3")));
    // the script's `car ID` wants it too
    d.script("car gt4-t4").unwrap();
    assert_eq!(id(&d).as_deref(), Some("gt4-t4"));
}

/// A highlight moving on quickly loads nothing on the way; a car loads once the highlight rests on it.
#[test]
fn the_panel_loads_once_the_highlight_rests() {
    // nothing shown yet: at once
    assert!(settle(false, 5.0, 5.0));
    // a car shown: the highlight moved at 5.0; not before it rested SETTLE
    assert!(!settle(true, 5.0, 5.0 + SETTLE * 0.5));
    assert!(settle(true, 5.0, 5.0 + 2.0 * SETTLE));
    // the time a move is noted at: a move to another car restarts it, a move that keeps the car does not
    let mut d = screen();
    let toyota = d
        .listed()
        .iter()
        .position(|&k| d.lineup().unwrap().dealers[k].id == "toyota")
        .unwrap();
    d.select_listed(toyota);
    d.apply_at(MenuAction::Select, Source::Pad(0), 1.0);
    assert_eq!((d.level, d.wanted_since), (Level::Dealer, 1.0));
    d.apply_at(MenuAction::Move(Dir::Down), Source::Pad(0), 2.0);
    assert_eq!(d.wanted_since, 2.0);
    d.apply_at(MenuAction::Start, Source::Pad(0), 3.0);
    assert_eq!(d.wanted_since, 2.0, "the same car still highlighted");
    d.script_at("car gt4-t4", 4.0).unwrap();
    assert_eq!(d.wanted_since, 4.0);
}

/// X opens the exclusives of the car the page is on: a part that cannot be bought says why, one that can asks first,
/// and the page's place text is what it was while the window is shut.
#[test]
fn the_exclusives_open_ask_and_buy() {
    use exclusive::{Shelf, ShelfRow};
    let mut d = screen();
    let shelf = |car: &str| {
        let row = |name: &str, refused: Option<&str>| ShelfRow {
            name: name.into(),
            part: "Turbo stage 3".into(),
            license: "A".into(),
            gives: Vec::new(),
            price: refused.is_none().then_some(9_000),
            owned: 0,
            refused: refused.map(str::to_string),
        };
        let rows = vec![row("One", Some("Sold out.")), row("Two", None), row("Three", None)];
        Shelf { car: car.into(), line: "Supra".into(), days: 4, rows }
    };
    d.script("car gt2-t1").unwrap();
    assert_eq!(d.shelf_car(), Some("gt2-t1"));
    // nothing for this car: X does nothing
    d.apply(MenuAction::ButtonX, Source::Pad(0));
    assert_eq!(d.window, None);
    let was = d.place();
    // (one for another car is not this car's)
    d.set_shelf(Some(shelf("gt3-t3")));
    d.apply(MenuAction::ButtonX, Source::Pad(0));
    assert_eq!((d.window.is_none(), d.place()), (true, was.clone()));
    d.set_shelf(Some(shelf("gt2-t1")));
    assert_eq!(d.place(), was);
    d.apply(MenuAction::ButtonX, Source::Pad(0));
    assert!(d.window.is_some() && d.place().contains("exclusives gt2-t1"));
    // refused: the reason, no question
    assert_eq!(d.apply(MenuAction::Select, Source::Pad(0)), Outcome::Stay);
    let w = d.window.clone().unwrap();
    assert_eq!((w.ask, w.note.as_deref()), (None, Some("Sold out.")));
    // the next one asks; No, then B, then Yes
    d.apply(MenuAction::Move(Dir::Down), Source::Pad(0));
    d.apply(MenuAction::Select, Source::Pad(0));
    assert_eq!(d.window.as_ref().unwrap().ask, Some(true));
    d.apply(MenuAction::Move(Dir::Right), Source::Pad(0));
    assert_eq!(d.apply(MenuAction::Select, Source::Pad(0)), Outcome::Stay);
    assert_eq!(d.window.as_ref().unwrap().ask, None);
    d.apply(MenuAction::Select, Source::Pad(0));
    d.apply(MenuAction::Back, Source::Pad(0));
    assert_eq!(d.window.as_ref().unwrap().ask, None);
    d.apply(MenuAction::Select, Source::Pad(0));
    let buy = d.apply(MenuAction::Select, Source::Pad(0));
    assert_eq!(buy, Outcome::BuyExclusive { car: "gt2-t1".into(), part: 1 });
    d.exclusive_bought(Ok("Two".into()));
    let w = d.window.clone().unwrap();
    assert!(w.ask.is_none() && w.note.unwrap().starts_with("Bought Two."));
    // B closes the window, then goes back to the list
    d.apply(MenuAction::Back, Source::Pad(0));
    assert!(d.window.is_none() && d.level == Level::Dealer);
    d.apply(MenuAction::Back, Source::Pad(0));
    assert_eq!((d.level, d.shelf_car()), (Level::List, None));
}

#[test]
fn the_list_scrolls_and_opens_a_dealer() {
    let mut d = screen();
    let listed = d.listed();
    // Aston Martin has only a hidden car: not listed until Start
    assert!(
        !listed
            .iter()
            .any(|&k| d.lineup().unwrap().dealers[k].id == "aston-martin")
    );
    assert_eq!(name(&d), "AC");
    let vis = LIST.vis();
    for _ in 0..vis + 2 {
        d.apply(MenuAction::Move(Dir::Down), Source::Keyboard);
    }
    assert_eq!(d.listed_pos(), vis + 2);
    assert!(d.list_top >= 3 && d.listed_pos() < d.list_top + vis, "in view");
    // a page down and back up
    d.apply(MenuAction::PageNext, Source::Pad(0));
    assert_eq!(d.listed_pos(), 2 * vis + 2);
    d.apply(MenuAction::PagePrev, Source::Pad(0));
    assert_eq!(d.listed_pos(), vis + 2);
    // the last one is Other
    for _ in 0..100 {
        d.apply(MenuAction::Move(Dir::Down), Source::Keyboard);
    }
    assert_eq!(d.lineup().unwrap().dealers[d.dealer].id, OTHER);
    // to Nissan, open it: its cars by title, the "not in game" one hidden
    let nissan = d
        .listed()
        .iter()
        .position(|&k| d.lineup().unwrap().dealers[k].id == "nissan")
        .unwrap();
    d.select_listed(nissan);
    d.apply(MenuAction::Select, Source::Pad(0));
    assert_eq!(d.level, Level::Dealer);
    let rows = d.rows();
    let l = d.lineup().unwrap();
    let shown: Vec<String> = rows
        .iter()
        .map(|r| match r {
            Row::Title(t, n) => format!("{t}:{n}"),
            Row::Car(c) => l.cars[*c].id.clone(),
        })
        .collect();
    assert_eq!(
        shown,
        ["gt1:1", "gt1-n1", "gt2:2", "gt2-n2", "gt2-n3", "gt4:1", "gt4-n4"]
    );
    assert_eq!(d.car_row, 1, "the first car, not the heading");
    // down past a heading: the next car
    d.apply(MenuAction::Move(Dir::Down), Source::Pad(0));
    d.apply(MenuAction::Move(Dir::Down), Source::Pad(0));
    d.apply(MenuAction::Move(Dir::Down), Source::Pad(0));
    assert_eq!(d.rows()[d.car_row], Row::Car(3), "gt4-n4");
    // left: the GT2 group's first car, then GT1's; right: GT2's, then GT4's
    d.apply(MenuAction::Move(Dir::Left), Source::Pad(0));
    assert_eq!(d.car_row, 3);
    d.apply(MenuAction::Move(Dir::Left), Source::Pad(0));
    assert_eq!(d.car_row, 1);
    d.apply(MenuAction::Move(Dir::Right), Source::Pad(0));
    assert_eq!(d.car_row, 3);
    d.apply(MenuAction::Move(Dir::Right), Source::Pad(0));
    assert_eq!(d.car_row, 6);
    // A asks for the car
    d.apply(MenuAction::Select, Source::Pad(0));
    assert_eq!(d.wanted, Some(3));
    // Start: the hidden car shows, the selection stays on the same car
    d.apply(MenuAction::Start, Source::Pad(0));
    assert!(d.show_hidden);
    assert_eq!(d.rows()[d.car_row], Row::Car(3));
    assert!(d.rows().contains(&Row::Car(4)));
    // RB: the next dealer's page
    d.apply(MenuAction::PageNext, Source::Pad(0));
    assert_eq!(d.level, Level::Dealer);
    assert_eq!(name(&d), "Opel");
    // B: the list, on that dealer; B again: closed
    d.apply(MenuAction::Back, Source::Pad(0));
    assert_eq!((d.level, name(&d).as_str()), (Level::List, "Opel"));
    d.apply(MenuAction::Back, Source::Pad(0));
    assert!(!d.is_open());
}

#[test]
fn the_mouse_selects_scrolls_and_goes_back() {
    let mut d = screen();
    let (_, r) = d.row_rects()[2];
    d.apply(
        MenuAction::PointerMove {
            x: r[0] + 100.0,
            y: r[1] + 10.0,
        },
        Source::Mouse,
    );
    assert_eq!(d.listed_pos(), 2);
    assert_eq!(d.cursor().map(|c| c.1), Some(true));
    // the wheel toward the player: three rows down, the selection kept
    d.apply(MenuAction::PointerWheel(-1.0), Source::Mouse);
    assert_eq!(d.list_top, 3);
    assert_eq!(d.listed_pos(), 2);
    // a click opens the row under the pointer (now another dealer)
    d.apply(MenuAction::PointerPress(PointerButton::Primary), Source::Mouse);
    assert_eq!(d.level, Level::Dealer);
    assert_eq!(d.listed_pos(), 5);
    // the back button, then a right click
    let b = at::BACK;
    d.apply(
        MenuAction::PointerMove {
            x: b[0] + 5.0,
            y: b[1] + 5.0,
        },
        Source::Mouse,
    );
    assert_eq!(d.hover, Some(Hit::Back));
    d.apply(MenuAction::PointerPress(PointerButton::Primary), Source::Mouse);
    assert_eq!(d.level, Level::List);
    d.apply(MenuAction::PointerPress(PointerButton::Secondary), Source::Mouse);
    assert!(!d.is_open());
}

/// C2: A on a car that is for sale opens the sheet; Buy asks the game once, a refusal keeps the sheet, a purchase
/// with a current car asks to get in; a car that is not for sale opens nothing.
#[test]
fn the_sheet_buys_asks_and_backs_out() {
    use buy::{Focus, Step};
    use ovol::models::records::car::Paint;
    let mut d = screen();
    let pad = Source::Pad(0);
    d.script("car gt2-n2").unwrap();
    d.apply(MenuAction::Select, pad);
    assert!(d.sheet.is_none(), "not for sale");
    assert!(!d.place().contains("sheet"), "older dumps keep their text");
    let data = std::sync::Arc::get_mut(d.data.as_mut().unwrap()).unwrap();
    data.lineup.cars[1].sale = Sale::For(26_980);
    d.apply(MenuAction::Select, pad);
    let s = d.sheet.as_mut().unwrap();
    assert_eq!((s.price, s.focus), (26_980, Focus::Yes), "no paints read: straight to Buy");
    let paint = |c: &str| Paint {
        name: c.into(),
        code: c.into(),
        variant: 0,
    };
    s.paints = std::sync::Arc::new(vec![paint("r"), paint("b"), paint("w")]);
    s.focus = Focus::Paint;
    // the color chips: one per paint; the third clicked picks the third paint, Buy moves down under them
    assert!(s.chips.is_empty());
    s.chips = std::sync::Arc::new(vec![[200, 0, 0], [0, 0, 200], [250; 3]]);
    let r = Dealers::chip_rects(s)[2];
    let mut e = d.clone();
    e.apply(MenuAction::PointerMove { x: r[0] + 3.0, y: r[1] + 3.0 }, Source::Mouse);
    assert_eq!(e.hover, Some(Hit::Chip(2)));
    e.apply(MenuAction::PointerPress(PointerButton::Primary), Source::Mouse);
    assert_eq!((e.sheet.as_ref().unwrap().paint, e.shown_color()), (2, Some(u32::from('w'))));
    d.sheet.as_mut().unwrap().chips = Default::default();
    // the paint turns round both ways, and the panel is asked for it
    d.apply_at(MenuAction::Move(Dir::Left), pad, 7.0);
    assert_eq!((d.sheet.as_ref().unwrap().paint, d.wanted_since), (2, 7.0));
    assert_eq!(d.shown_color(), Some(u32::from('w')));
    d.apply(MenuAction::PageNext, pad);
    d.apply(MenuAction::PageNext, pad);
    assert_eq!(d.sheet.as_ref().unwrap().paint, 1);
    // Down to Buy, Right to Cancel, Left back
    for (m, f) in [(Dir::Down, Focus::Yes), (Dir::Right, Focus::No), (Dir::Left, Focus::Yes)] {
        assert_eq!(d.apply(MenuAction::Move(m), pad), Outcome::Stay);
        assert_eq!(d.sheet.as_ref().unwrap().focus, f);
    }
    let want = Outcome::Buy {
        id: "gt2-n2".into(),
        paint: 1,
    };
    assert_eq!(d.apply(MenuAction::Select, pad), want);
    d.refused("no".into());
    assert_eq!(d.sheet.as_ref().unwrap().step, Step::Ask { refused: Some("no".into()) });
    assert_eq!(d.apply(MenuAction::Select, pad), want);
    d.bought(Some("Old car".into()));
    assert_eq!(d.apply(MenuAction::PageNext, pad), Outcome::Stay);
    assert_eq!(d.sheet.as_ref().unwrap().paint, 1, "bought: the paint is settled");
    assert_eq!(d.apply(MenuAction::Select, pad), Outcome::GetIn);
    assert!(d.sheet.is_none());
    // B backs out to the cars; the mouse: Buy's button, then the back button
    d.apply(MenuAction::Select, pad);
    d.apply(MenuAction::Back, pad);
    assert!(d.sheet.is_none() && d.level == Level::Dealer);
    d.apply(MenuAction::Select, pad);
    let to = |x: f32, y: f32| MenuAction::PointerMove { x, y };
    let click = MenuAction::PointerPress(PointerButton::Primary);
    d.apply(to(at::X + 100.0, at::TOP + 400.0), Source::Mouse);
    assert_eq!(d.hover, Some(Hit::Sheet(Focus::Yes)));
    assert!(matches!(d.apply(click, Source::Mouse), Outcome::Buy { .. }));
    d.bought(None);
    d.apply(to(at::BACK[0] + 5.0, at::BACK[1] + 5.0), Source::Mouse);
    assert_eq!(d.apply(click, Source::Mouse), Outcome::Stay);
    assert!(d.sheet.is_none() && d.level == Level::Dealer && d.is_open());
}

/// Used Cars: the same page over the day's lot: makers with cars that day, no title headings, the row's own
/// paint and price in the sheet, and the Dealerships as they were after it.
#[test]
fn the_used_lot_is_by_maker_in_its_own_paint() {
    use ovol::models::records::used_lots::{UsedLotCar, UsedLots, UsedRow};
    let mut d = screen();
    d.open = false;
    let pad = Source::Pad(0);
    let of = |c: &str| UsedLotCar { car: c.into(), hidden: 0 };
    let row = |car, price| UsedRow { car, price, paint: 0 };
    let data = std::sync::Arc::get_mut(d.data.as_mut().unwrap()).unwrap();
    data.lots = Some(UsedLots {
        days_per_lot: 10,
        cars: vec![of("gt2-n2"), of("gt2-n3"), of("gt2-t1")],
        lots: vec![vec![row(2, 500)], vec![row(0, 900), row(2, 700), row(1, 800), row(0, 600)]],
    });
    let before = d.place();
    d.open_used(13);
    assert!(d.place().contains(" used lot Some(1) days 7"), "{}", d.place());
    assert_eq!(d.listed().len(), 2, "the day's makers");
    d.script("dealer nissan").unwrap();
    d.apply(MenuAction::Select, pad);
    let prices = |d: &Dealers| -> Vec<u32> {
        d.rows()
            .iter()
            .map(|r| match r {
                Row::Car(c) => d.lineup().unwrap().cars[*c].sale.price().unwrap(),
                Row::Title(..) => panic!("no headings"),
            })
            .collect()
    };
    assert_eq!(prices(&d), [600, 900, 800], "by name, then by price");
    d.apply(MenuAction::Start, pad);
    assert!(!d.show_hidden, "nothing to show or hide");
    d.apply(MenuAction::Move(Dir::Right), pad);
    assert_eq!(d.car_row, 2, "a page down");
    d.apply(MenuAction::Move(Dir::Left), pad);
    assert_eq!(d.car_row, 0);
    d.turn_lot(1);
    assert_eq!(prices(&d).len(), 3, "an open page keeps its lot");
    // A, A: the lot's row 3 is asked for
    d.apply(MenuAction::Select, pad);
    assert_eq!(d.sheet.as_ref().map(|s| s.price), Some(600));
    assert_eq!(d.apply(MenuAction::Select, pad), Outcome::BuyUsed { row: 3 });
    assert_eq!(d.used_offer(3).unwrap().price, 600);
    assert!(d.used_offer(9).is_err());
    d.bought(None);
    d.apply(MenuAction::Select, pad);
    // RB: the next maker; out, and the lot of another day
    d.apply(MenuAction::PageNext, pad);
    assert_eq!(name(&d), "Toyota");
    d.apply(MenuAction::Back, pad);
    d.apply(MenuAction::Back, pad);
    d.open_used(5);
    assert_eq!((d.listed().len(), name(&d).as_str()), (1, "Toyota"));
    d.apply(MenuAction::Back, pad);
    // the Dealerships: every maker again, nothing of the lot in the dump
    d.open();
    assert_eq!(name(&d), "Toyota");
    assert!(!d.place().contains("used"), "{}", d.place());
    assert_eq!(before.contains("used"), d.place().contains("used"));
}

#[test]
fn the_used_cars_tile_opens_the_lot() {
    let l = Layout::from_json(include_str!("../../../../assets/menu/gt-menu-v2.json")).unwrap();
    let cars = l.page_index("Buy Cars").unwrap();
    let t = l.pages[cars].tiles.iter().find(|t| t.id == "used").unwrap();
    assert_eq!(t.screen.as_deref(), Some(used::SCREEN));
}

#[test]
fn the_cars_tile_opens_this_screen() {
    let l = Layout::from_json(include_str!("../../../../assets/menu/gt-menu-v2.json")).unwrap();
    let cars = l.page_index("Buy Cars").unwrap();
    let t = l.pages[cars].tiles.iter().position(|t| t.id == "dealers").unwrap();
    assert_eq!(l.pages[cars].tiles[t].screen.as_deref(), Some(SCREEN));
    let mut m = Menu::new(&l);
    m.go_page(&l, cars, 0.0);
    m.selected[cars] = t;
    m.apply(&l, MenuAction::Select, Source::Pad(0), 1.0);
    assert_eq!(m.take_screens(), vec![SCREEN.to_string()]);
}

/// The makers record every installer writes (from the repository's assets/insert/makers.yaml), for the tests.
pub(in crate::dealers) fn shared_record() -> ovol::models::records::meta::Makers {
    assets::repository_decided().unwrap().makers
}
