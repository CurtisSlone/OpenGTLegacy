use super::*;

fn page(ask_exit: bool, refused: Option<&str>) -> PreRacePage {
    let row = |key, dim| Row { key, label: "Row".into(), value: String::new(), dim };
    let mut p = PreRacePage::default();
    p.set_model(Model {
        rows: vec![
            row(Key::Start, refused.is_some()),
            row(Key::Settings(0), true),
            row(Key::Transmission(0), false),
            row(Key::Traction, false),
            row(Key::Exit, false),
        ],
        refused: refused.map(str::to_string),
        ask_exit,
        ..Model::default()
    });
    p
}

#[test]
fn one_press_races_and_circle_goes_back() {
    let mut p = page(false, None);
    assert_eq!(p.apply(MenuAction::Select, Source::Keyboard), Outcome::Start);
    assert_eq!(p.apply(MenuAction::Back, Source::Keyboard), Outcome::Exit);
    p.apply(MenuAction::Move(Dir::Down), Source::Keyboard);
    assert_eq!(p.apply(MenuAction::Select, Source::Keyboard), Outcome::Stay, "dimmed settings");
    p.apply(MenuAction::Move(Dir::Down), Source::Keyboard);
    assert_eq!(p.apply(MenuAction::Move(Dir::Left), Source::Keyboard), Outcome::Step(Key::Transmission(0), -1));
    assert_eq!(p.apply(MenuAction::Start, Source::Pad(0)), Outcome::Start, "START races from any row");
}

#[test]
fn a_car_outside_the_rules_cannot_start() {
    let mut p = page(false, Some("300 hp at most."));
    for a in [MenuAction::Select, MenuAction::Start] {
        assert_eq!(p.apply(a, Source::Pad(0)), Outcome::Stay);
    }
}

#[test]
fn a_championship_is_left_only_from_its_row() {
    let mut p = page(true, None);
    assert_eq!(p.apply(MenuAction::Back, Source::Pad(0)), Outcome::Stay);
    assert_eq!(p.row().unwrap().key, Key::Exit);
    assert_eq!(p.clone().apply(MenuAction::Select, Source::Pad(0)), Outcome::Exit);
    assert_eq!(p.apply(MenuAction::Back, Source::Pad(0)), Outcome::Stay);
    assert_eq!(p.sel, 0);
}

#[test]
fn the_mouse_has_every_row() {
    let mut p = page(false, None);
    let r = p.row_rects();
    assert!(r.iter().all(|r| r[1] + r[3] <= at::BOTTOM));
    let mid = |r: [f32; 4]| MenuAction::PointerMove { x: r[0] + 9.0, y: r[1] + 9.0 };
    p.apply(mid(r[2]), Source::Mouse);
    assert_eq!(p.sel, 2);
    let press = MenuAction::PointerPress(PointerButton::Primary);
    assert_eq!(p.apply(press, Source::Mouse), Outcome::Step(Key::Transmission(0), 1));
    p.apply(mid(at::BACK), Source::Mouse);
    assert_eq!(p.apply(press, Source::Mouse), Outcome::Exit);
    // the highlight stays on its row when the rows change
    let mut m = (*p.model).clone();
    m.rows.remove(1);
    p.sel = 2;
    p.set_model(m);
    assert_eq!(p.row().unwrap().key, Key::Transmission(0));
}
