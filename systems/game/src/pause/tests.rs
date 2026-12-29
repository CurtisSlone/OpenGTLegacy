use super::*;

const UP: MenuAction = MenuAction::Move(Dir::Up);
const DOWN: MenuAction = MenuAction::Move(Dir::Down);

#[test]
fn the_first_page_wraps_and_chooses() {
    let mut m = PauseMenu::default();
    let u = hud::Units::Mph;
    assert_eq!(m.apply(MenuAction::Select, true, u, true), PauseChoice::Continue);
    assert_eq!(m.apply(DOWN, true, u, true), PauseChoice::Stay);
    assert_eq!(m.apply(MenuAction::Select, true, u, true), PauseChoice::Restart);
    // up from Continue wraps to Quit race
    let mut m = PauseMenu::default();
    m.apply(UP, true, u, true);
    assert_eq!(m.apply(MenuAction::Select, true, u, true), PauseChoice::Quit);
    // the physics row: fourth when the drive allows it, gone otherwise
    let mut m = PauseMenu::default();
    for _ in 0..3 {
        m.apply(DOWN, true, u, true);
    }
    assert_eq!(m.apply(MenuAction::Select, true, u, true), PauseChoice::SwitchPhysics);
    let mut m = PauseMenu::default();
    for _ in 0..3 {
        m.apply(DOWN, false, u, true);
    }
    assert_eq!(m.apply(MenuAction::Select, false, u, true), PauseChoice::Quit);
    assert_eq!(m.apply(MenuAction::Back, false, u, true), PauseChoice::Continue);
    assert_eq!(m.apply(MenuAction::Start, false, u, true), PauseChoice::Continue);
}

#[test]
fn settings_change_units_and_the_hud_and_go_back() {
    let mut m = PauseMenu::default();
    let u = hud::Units::Mph;
    m.apply(DOWN, true, u, true);
    m.apply(DOWN, true, u, true);
    assert_eq!(m.apply(MenuAction::Select, true, u, true), PauseChoice::Stay);
    assert_eq!(m.page, PausePage::Settings);
    assert_eq!(
        m.apply(MenuAction::Move(Dir::Right), true, u, true),
        PauseChoice::Units(hud::Units::Kmh)
    );
    m.apply(DOWN, true, u, true);
    assert_eq!(m.apply(MenuAction::Select, true, u, true), PauseChoice::Hud(false));
    m.apply(DOWN, true, u, true);
    assert_eq!(m.apply(MenuAction::Select, true, u, true), PauseChoice::Stay);
    assert_eq!((m.page, m.cursor), (PausePage::Main, 2));
    m.page = PausePage::Settings;
    assert_eq!(m.apply(MenuAction::Back, true, u, true), PauseChoice::Stay);
    assert_eq!(m.page, PausePage::Main);
}

/// RACEFIX: the pad in the pause menu, through the pad's own mapping: each button one action; Back (and B) leaves
/// Settings, then the pause; Start leaves the pause from either page.
#[test]
fn the_pads_buttons_work_the_pause_menu() {
    let u = hud::Units::Mph;
    let press = |f: fn(&mut engine_controller::PadSnapshot)| {
        let mut s = engine_controller::PadSnapshot::default();
        f(&mut s);
        input::PadMapper::default().update(&s, 0.0)
    };
    let back = press(|s| s.back = true);
    let b = press(|s| s.b = true);
    let start = press(|s| s.start = true);
    let a = press(|s| s.a = true);
    for (name, acts) in [("back", &back), ("b", &b), ("start", &start), ("a", &a)] {
        assert_eq!(acts.len(), 1, "{name}: one action");
    }
    let settings = || {
        let mut m = PauseMenu::default();
        m.apply(DOWN, true, u, true);
        m.apply(DOWN, true, u, true);
        m.apply(a[0], true, u, true);
        assert_eq!(m.page, PausePage::Settings);
        m
    };
    for leave in [back[0], b[0]] {
        let mut m = settings();
        assert_eq!(m.apply(leave, true, u, true), PauseChoice::Stay);
        assert_eq!((m.page, m.cursor), (PausePage::Main, 2), "back on Settings' row");
        assert_eq!(
            m.apply(leave, true, u, true),
            PauseChoice::Continue,
            "then out of the pause"
        );
    }
    let mut m = settings();
    assert_eq!(m.apply(start[0], true, u, true), PauseChoice::Continue);
    let mut m = PauseMenu::default();
    assert_eq!(m.apply(start[0], true, u, true), PauseChoice::Continue);
}
