use super::*;

fn row(id: &str, title: &str, maker: &str, power: f64, mass: f64) -> Row {
    Row {
        id: id.into(),
        root: None,
        title: title.into(),
        name: id.into(),
        maker: Some(maker.into()),
        maker_name: maker.to_ascii_uppercase(),
        year: None,
        power_w: Some(power),
        mass_kg: Some(mass),
        layout: None,
        body: None,
        body_id: None,
        parts_owned: 0,
        tuned: false,
        color: None,
        wheel: None,
        price: Some(10_000),
        mileage_m: None,
    }
}

fn screen() -> GarageScreen {
    let mut g = GarageScreen::new();
    let mut rows = vec![
        row("gt2-a", "gt2", "nissan", 200_000.0, 1400.0),
        row("gt4-b", "gt4", "toyota", 300_000.0, 1200.0),
        row("gt2-c", "gt2", "toyota", 100_000.0, 1000.0),
    ];
    for k in 0..20 {
        rows.push(row(&format!("gt3-x{k:02}"), "gt3", "honda", 50_000.0, 900.0));
    }
    g.set_rows(rows, Some(1));
    g.open(0.0);
    g
}

#[test]
fn it_opens_on_the_current_car_and_a_makes_another_current() {
    let mut g = screen();
    assert_eq!((g.selected_car(), g.wanted), (Some(1), Some(1)));
    g.apply(MenuAction::Move(Dir::Down), Source::Pad(0), 1.0);
    assert_eq!((g.selected_car(), g.wanted_since), (Some(2), 1.0));
    assert_eq!(g.apply(MenuAction::Select, Source::Pad(0), 2.0), Outcome::Current(2));
    assert_eq!(g.apply(MenuAction::Move(Dir::Left), Source::Keyboard, 2.0), Outcome::Leave);
    assert_eq!(g.apply(MenuAction::Back, Source::Pad(0), 2.0), Outcome::Leave);
}

#[test]
fn sort_and_filter_by_maker_and_title() {
    let mut g = screen();
    // up from the first row: the sort button; A turns it
    g.apply(MenuAction::PagePrev, Source::Pad(0), 0.0);
    g.apply(MenuAction::Move(Dir::Up), Source::Pad(0), 0.0);
    assert_eq!(g.focus, Focus::Chip(0));
    g.apply(MenuAction::Select, Source::Pad(0), 0.0);
    assert_eq!(g.sort, Sort::Name);
    // power: most first
    g.script("sort power", 0.0).unwrap();
    assert_eq!(&g.shown()[..3], &[1, 0, 2]);
    // the maker button: makers by name (HONDA, NISSAN, TOYOTA)
    g.apply(MenuAction::Move(Dir::Right), Source::Pad(0), 0.0);
    assert_eq!(g.focus, Focus::Chip(1));
    for _ in 0..3 {
        g.apply(MenuAction::Select, Source::Pad(0), 0.0);
    }
    assert_eq!(g.maker.as_deref(), Some("toyota"));
    assert_eq!(g.shown(), vec![1, 2]);
    g.apply(MenuAction::PagePrev, Source::Pad(0), 0.0);
    assert_eq!(g.maker.as_deref(), Some("nissan"));
    // the title button with the maker cleared
    g.script("maker all", 0.0).unwrap();
    g.script("title gt2", 0.0).unwrap();
    assert_eq!(g.shown(), vec![0, 2]);
    g.focus = Focus::Chip(2);
    g.apply(MenuAction::Select, Source::Pad(0), 0.0);
    assert_eq!(g.title.as_deref(), Some("gt3"));
    // a car the filters hide: `car ID` clears them
    g.script("car gt4-b", 0.0).unwrap();
    assert_eq!((g.title.clone(), g.selected_car()), (None, Some(1)));
    assert_eq!(g.script("current gt2-a", 0.0).unwrap(), Outcome::Current(0));
}

#[test]
fn the_mouse_picks_rows_and_buttons() {
    let mut g = screen();
    let (i, r) = g.row_rects()[2];
    g.apply(MenuAction::PointerMove { x: r[0] + 5.0, y: r[1] + 5.0 }, Source::Mouse, 0.0);
    assert_eq!(g.sel, i);
    assert_eq!(
        g.apply(MenuAction::PointerPress(PointerButton::Primary), Source::Mouse, 0.0),
        Outcome::Current(2)
    );
    let c = GarageScreen::chip_rects()[0];
    g.apply(MenuAction::PointerMove { x: c[0] + 5.0, y: c[1] + 5.0 }, Source::Mouse, 0.0);
    g.apply(MenuAction::PointerPress(PointerButton::Primary), Source::Mouse, 0.0);
    assert_eq!(g.sort, Sort::Name);
    // the wheel scrolls the list
    g.apply(MenuAction::PointerWheel(-1.0), Source::Mouse, 0.0);
    assert_eq!(g.top, 3);
    assert_eq!(
        g.apply(MenuAction::PointerPress(PointerButton::Secondary), Source::Mouse, 0.0),
        Outcome::Leave
    );
}

#[test]
fn an_empty_garage_offers_its_imports() {
    let mut g = GarageScreen::new();
    g.set_imports(vec![
        ImportRow { name: "a.mcd".into(), cars: 3, credits: Some(10), refused: None },
        ImportRow { name: "b.gt2s".into(), cars: 0, credits: None, refused: None },
    ]);
    g.open(0.0);
    assert_eq!(g.hit((at::X + 5.0, at::CHIP_Y + 5.0)), None, "no buttons on an empty garage");
    g.apply(MenuAction::Move(Dir::Down), Source::Pad(0), 0.0);
    assert_eq!(g.apply(MenuAction::Select, Source::Pad(0), 0.0), Outcome::Import(1));
    assert_eq!(g.script("import 0", 0.0).unwrap(), Outcome::Import(0));
    assert!(g.script("import 2", 0.0).is_err());
}

#[test]
fn a_garage_with_cars_still_offers_its_imports() {
    let mut g = screen();
    let before = g.place();
    g.set_imports(vec![
        ImportRow { name: "a.mcd".into(), cars: 3, credits: Some(10), refused: None },
        ImportRow { name: "b.gt2s".into(), cars: 1, credits: None, refused: None },
    ]);
    assert!(!g.place().contains("importing"), "the dump's text is the old one: {}", g.place());
    assert_eq!(before.replace("imports 0", "imports 2"), g.place());
    // the fourth button, by pad
    g.focus = Focus::Chip(2);
    g.apply(MenuAction::Move(Dir::Right), Source::Pad(0), 0.0);
    assert_eq!(g.focus, Focus::Chip(IMPORT_CHIP));
    // LB and RB turn values: this button has none
    g.apply(MenuAction::PageNext, Source::Pad(0), 0.0);
    assert!(!g.importing);
    g.apply(MenuAction::Select, Source::Pad(0), 0.0);
    assert!(g.importing && g.place().ends_with(" importing"));
    assert_eq!((g.len(), g.selected_car(), g.wanted), (2, None, None));
    g.apply(MenuAction::Move(Dir::Down), Source::Pad(0), 0.0);
    assert_eq!(g.apply(MenuAction::Select, Source::Pad(0), 0.0), Outcome::Import(1));
    // B: the cars again, not out of the page
    assert_eq!(g.apply(MenuAction::Back, Source::Pad(0), 0.0), Outcome::Stay);
    assert_eq!((g.importing, g.focus, g.wanted), (false, Focus::Chip(IMPORT_CHIP), Some(1)));
    assert_eq!(g.apply(MenuAction::Back, Source::Pad(0), 0.0), Outcome::Leave);
    // the mouse: the button, then a right click back
    let c = GarageScreen::chip_rects()[IMPORT_CHIP];
    g.apply(MenuAction::PointerMove { x: c[0] + 5.0, y: c[1] + 5.0 }, Source::Mouse, 0.0);
    g.apply(MenuAction::PointerPress(PointerButton::Primary), Source::Mouse, 0.0);
    assert!(g.importing);
    g.apply(MenuAction::PointerPress(PointerButton::Secondary), Source::Mouse, 0.0);
    assert!(!g.importing);
    // the cars changed (an import done): the cars are shown
    g.show_imports();
    g.set_rows(vec![row("gt2-a", "gt2", "nissan", 1.0, 1.0)], Some(0));
    assert_eq!((g.importing, g.selected_car()), (false, Some(0)));
}

#[test]
fn x_asks_what_a_car_brings_and_the_sheet_sells_it() {
    let quote = Quote { price: 20_000, mileage_m: Some(1_000), parts: 2, get: 5_500, credits: 10 };
    let mut g = screen();
    let before = g.place();
    assert_eq!(g.apply(MenuAction::ButtonX, Source::Pad(0), 0.0), Outcome::AskSell(1));
    assert_eq!(g.place(), before, "nothing until the game answers");
    g.ask_sell(1, quote.clone());
    assert!(g.place().contains(" sell Sheet"));
    // the focus starts on Cancel
    assert_eq!(g.apply(MenuAction::Select, Source::Pad(0), 0.0), Outcome::Stay);
    assert_eq!((g.sheet().is_none(), g.place()), (true, before.clone()));
    g.ask_sell(1, quote.clone());
    assert_eq!(g.apply(MenuAction::Back, Source::Pad(0), 0.0), Outcome::Stay);
    g.ask_sell(1, quote.clone());
    // the list does not move under the sheet
    g.apply(MenuAction::Move(Dir::Down), Source::Pad(0), 0.0);
    assert_eq!(g.sel, 1);
    g.apply(MenuAction::Move(Dir::Left), Source::Pad(0), 0.0);
    assert_eq!(g.apply(MenuAction::Select, Source::Pad(0), 0.0), Outcome::Sell(1));
    // the mouse: the button on the picture, then Sell
    let b = [at::PANEL[0] + at::PANEL[2] - 100.0, at::PANEL[1] + at::PANEL[3] - 40.0];
    g.apply(MenuAction::PointerMove { x: b[0], y: b[1] }, Source::Mouse, 0.0);
    assert_eq!(g.hover, Some(Hit::Sell));
    let press = MenuAction::PointerPress(PointerButton::Primary);
    assert_eq!(g.apply(press, Source::Mouse, 0.0), Outcome::AskSell(1));
    g.ask_sell(1, quote);
    g.apply(MenuAction::PointerMove { x: at::X + 60.0, y: at::TOP + 400.0 }, Source::Mouse, 0.0);
    assert_eq!(g.hover, Some(Hit::Answer(true)));
    assert_eq!(g.apply(press, Source::Mouse, 0.0), Outcome::Sell(1));
    // with the import list up, or on a button, there is no car to sell
    g.show_imports();
    assert_eq!(g.apply(MenuAction::ButtonX, Source::Pad(0), 0.0), Outcome::Stay);
    g.back_to_cars();
    assert_eq!(g.apply(MenuAction::ButtonX, Source::Pad(0), 0.0), Outcome::Stay);
    assert_eq!(g.script("sell gt2-c", 0.0).unwrap(), Outcome::Sell(2));
}

#[test]
fn numbers_as_shown() {
    assert_eq!(distance_text(1_609, Units::Us), "0 mi");
    assert_eq!(distance_text(1_609_344, Units::Us), "1,000 mi");
    assert_eq!(distance_text(12_345_999, Units::Metric), "12,345 km");
    assert_eq!(power_text(205_800.0), "276 hp");
    assert_eq!(mass_text(1540.0, Units::Us), "3,395 lbs.");
    assert_eq!(mass_text(1540.0, Units::Metric), "1,540 kg");
    assert_eq!(thousands(-1_234_567), "-1,234,567");
}
