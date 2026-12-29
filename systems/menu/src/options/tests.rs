use super::*;

fn row(key: &'static str, kind: Kind) -> Row {
    Row { key, name: key.into(), value: "v".into(), note: String::new(), kind }
}

fn screen() -> OptionsScreen {
    let mut s = OptionsScreen::default();
    let many = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m"];
    s.set_model(Model {
        tabs: vec![
            Tab::of("One", vec![row("pick", Kind::Choice), row("level", Kind::Level(50))]),
            Tab::of("Two", many.map(|k| row(k, Kind::Bind)).to_vec()),
        ],
        ..Model::default()
    });
    s.open();
    s
}

#[test]
fn rows_tabs_and_what_they_ask_for() {
    use MenuAction::*;
    let pad = Source::Pad(0);
    let mut s = screen();
    assert_eq!(s.apply(Select, pad), Outcome::Step { key: "pick", by: 1, round: true });
    assert_eq!(s.apply(Move(Dir::Left), pad), Outcome::Step { key: "pick", by: -1, round: false });
    s.apply(Move(Dir::Up), pad);
    assert_eq!(s.focus, Focus::Tabs);
    s.apply(Move(Dir::Right), pad);
    s.apply(Move(Dir::Down), pad);
    assert_eq!((s.tab, s.focus, s.sel), (1, Focus::Rows, 0));
    assert_eq!(s.apply(Select, pad), Outcome::Listen("a"));
    assert_eq!(s.apply(Move(Dir::Right), pad), Outcome::Stay);
    // the list scrolls with the highlight
    for _ in 0..20 {
        s.apply(Move(Dir::Down), pad);
    }
    assert_eq!(s.sel, 12);
    assert!(s.row_rect(12).is_some() && s.row_rect(0).is_none());
    s.apply(PagePrev, pad);
    assert_eq!((s.tab, s.sel), (0, 0));
    assert_eq!(s.apply(Back, pad), Outcome::Leave);
}

#[test]
fn a_tab_with_sheets_has_a_selector() {
    use MenuAction::*;
    let pad = Source::Pad(0);
    let mut s = screen();
    let sheet = |name, keys: &[&'static str]| Sheet {
        name,
        value: String::new(),
        rows: keys.iter().map(|k| row(k, Kind::Choice)).collect(),
    };
    let mut m = (*s.model).clone();
    m.tabs.push(Tab { name: "Three", sheets: vec![sheet("A", &["a1", "a2"]), sheet("B", &["b1"])], note: "" });
    s.set_model(m);
    for _ in 0..2 {
        s.apply(PageNext, pad);
    }
    assert_eq!((s.tab, s.focus, s.row().map(|r| r.key)), (2, Focus::Picks, Some("a1")));
    assert_eq!(s.apply(Move(Dir::Right), pad), Outcome::Stay);
    assert_eq!((s.pick, s.row().map(|r| r.key)), (1, Some("b1")));
    s.apply(Move(Dir::Right), pad);
    assert_eq!(s.pick, 1, "the last");
    s.apply(Move(Dir::Down), pad);
    assert_eq!(s.apply(Select, pad), Outcome::Step { key: "b1", by: 1, round: true });
    s.apply(Move(Dir::Up), pad);
    assert_eq!(s.focus, Focus::Picks);
    s.apply(Move(Dir::Up), pad);
    assert_eq!(s.focus, Focus::Tabs);
    // another tab has its one sheet, and this one comes back as it was left
    s.apply(Move(Dir::Left), pad);
    assert_eq!(s.rows().len(), 13);
    s.apply(Move(Dir::Right), pad);
    assert_eq!(s.row().map(|r| r.key), Some("b1"));
    // the mouse: the first box, then its first row under the selector
    let mut click = |x: f32, y: f32| {
        s.apply(PointerMove { x, y }, Source::Mouse);
        s.apply(PointerPress(PointerButton::Primary), Source::Mouse)
    };
    assert_eq!(click(at::X + 5.0, at::TOP + 5.0), Outcome::Stay);
    assert_eq!(click(at::X + 5.0, at::TOP + at::PICK_STEP + 5.0), Outcome::Step { key: "a1", by: 1, round: true });
    assert_eq!(s.pick, 0);
    for _ in 0..2 {
        s.apply(Move(Dir::Up), pad);
    }
    s.apply(Move(Dir::Down), pad);
    assert_eq!((s.focus, s.apply(Move(Dir::Left), pad)), (Focus::Picks, Outcome::Leave));
}

#[test]
fn the_mouse_picks_tabs_rows_and_arrows() {
    let mut s = screen();
    let press = MenuAction::PointerPress(PointerButton::Primary);
    let mut click = |x: f32, y: f32| {
        s.apply(MenuAction::PointerMove { x, y }, Source::Mouse);
        s.apply(press, Source::Mouse)
    };
    assert_eq!(click(at::X + 5.0, at::TOP + 5.0), Outcome::Step { key: "pick", by: 1, round: true });
    let right = at::X + at::ROW_W - 5.0;
    assert_eq!(click(right, at::TOP + at::ROW_STEP + 5.0), Outcome::Step { key: "level", by: 1, round: false });
    assert_eq!(
        click(at::X + at::VALUE_X + 5.0, at::TOP + at::ROW_STEP + 5.0),
        Outcome::Step { key: "level", by: -1, round: false }
    );
    assert_eq!(click(at::X + at::TAB_W + 20.0, at::TAB_Y + 5.0), Outcome::Stay);
    assert_eq!(s.tab, 1);
}

#[test]
fn a_page_of_one_list_has_no_tabs() {
    use MenuAction::*;
    let pad = Source::Pad(0);
    let mut s = OptionsScreen::default();
    s.set_model(Model::page("Library", vec![row("main", Kind::Act), row("gt2", Kind::Show)], Vec::new()));
    s.open();
    s.apply(Move(Dir::Up), pad);
    assert_eq!((s.focus, s.sel), (Focus::Rows, 0));
    assert_eq!(s.apply(Select, pad), Outcome::Act("main"));
    s.apply(Move(Dir::Down), pad);
    assert_eq!(s.apply(Select, pad), Outcome::Stay);
    assert!(s.hit((at::X + 5.0, at::TAB_Y + 5.0)).is_none(), "no tab to click");
    assert_eq!(s.apply(Back, pad), Outcome::Leave);
}
