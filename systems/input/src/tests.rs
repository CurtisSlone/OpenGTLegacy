use super::*;

#[test]
fn stick_deadzone_and_axis() {
    assert_eq!(stick_dir(0, 0, MENU_DEADZONE), None);
    assert_eq!(stick_dir(15_000, 0, MENU_DEADZONE), None, "inside the deadzone");
    // round, not square: 12,000 on both axes is 16,970 out
    assert_eq!(stick_dir(12_000, 12_001, MENU_DEADZONE), Some(Dir::Up));
    assert_eq!(stick_dir(20_000, -3_000, MENU_DEADZONE), Some(Dir::Right));
    assert_eq!(stick_dir(-32_768, 0, MENU_DEADZONE), Some(Dir::Left));
    assert_eq!(stick_dir(1_000, -32_768, MENU_DEADZONE), Some(Dir::Down));
}

#[test]
fn repeat_steps_at_press_then_delay_then_rate() {
    let mut r = Repeat::new(0.4, 0.1);
    assert_eq!(r.update(Some(Dir::Down), 0.0), vec![Dir::Down]);
    assert!(r.update(Some(Dir::Down), 0.2).is_empty());
    assert!(r.update(Some(Dir::Down), 0.39).is_empty());
    assert_eq!(r.update(Some(Dir::Down), 0.40), vec![Dir::Down]);
    assert!(r.update(Some(Dir::Down), 0.45).is_empty());
    assert_eq!(r.update(Some(Dir::Down), 0.50), vec![Dir::Down]);
    // a long frame: several steps, capped
    assert_eq!(r.update(Some(Dir::Down), 0.80).len(), 3);
    assert_eq!(r.update(Some(Dir::Down), 5.0).len(), 4);
    assert!(r.update(Some(Dir::Down), 5.01).is_empty(), "no backlog after the cap");
    // release, then a new direction steps at once
    assert!(r.update(None, 5.1).is_empty());
    assert_eq!(r.update(Some(Dir::Left), 5.2), vec![Dir::Left]);
    assert_eq!(r.update(Some(Dir::Up), 5.21), vec![Dir::Up], "a change of direction");
}

#[test]
fn pad_buttons_fire_on_the_press_only() {
    let mut m = PadMapper::default();
    let a = PadSnapshot {
        a: true,
        ..Default::default()
    };
    assert_eq!(m.update(&a, 0.0), vec![MenuAction::Select]);
    assert!(m.update(&a, 0.5).is_empty(), "held A does not repeat");
    assert!(m.update(&PadSnapshot::default(), 0.6).is_empty());
    let rb = PadSnapshot {
        rb: true,
        b: true,
        ..Default::default()
    };
    assert_eq!(m.update(&rb, 0.7), vec![MenuAction::Back, MenuAction::PageNext]);
}

/// RACEFIX: every button gives one action at most, and Back goes back as B does (the pause menu's Settings and
/// the pause itself); Start is Start.
#[test]
fn each_pad_button_gives_one_action() {
    let one = |f: fn(&mut PadSnapshot)| {
        let mut s = PadSnapshot::default();
        f(&mut s);
        PadMapper::default().update(&s, 0.0)
    };
    type Row = (&'static str, fn(&mut PadSnapshot), Option<MenuAction>);
    let table: [Row; 14] = [
        ("a", |s| s.a = true, Some(MenuAction::Select)),
        ("b", |s| s.b = true, Some(MenuAction::Back)),
        ("back", |s| s.back = true, Some(MenuAction::Back)),
        ("start", |s| s.start = true, Some(MenuAction::Start)),
        ("lb", |s| s.lb = true, Some(MenuAction::PagePrev)),
        ("rb", |s| s.rb = true, Some(MenuAction::PageNext)),
        ("up", |s| s.up = true, Some(MenuAction::Move(Dir::Up))),
        ("down", |s| s.down = true, Some(MenuAction::Move(Dir::Down))),
        ("left", |s| s.left = true, Some(MenuAction::Move(Dir::Left))),
        ("right", |s| s.right = true, Some(MenuAction::Move(Dir::Right))),
        ("x", |s| s.x = true, Some(MenuAction::ButtonX)),
        ("y", |s| s.y = true, Some(MenuAction::ButtonY)),
        // driving only
        ("l3", |s| s.l3 = true, None),
        ("r3", |s| s.r3 = true, None),
    ];
    for (name, f, want) in table {
        assert_eq!(one(f), want.into_iter().collect::<Vec<_>>(), "{name}");
    }
    // Back fires on the press only, like the other buttons
    let mut m = PadMapper::default();
    let back = PadSnapshot {
        back: true,
        ..Default::default()
    };
    assert_eq!(m.update(&back, 0.0), vec![MenuAction::Back]);
    assert!(m.update(&back, 0.5).is_empty());
}

#[test]
fn pad_direction_dpad_before_stick() {
    let mut m = PadMapper::default();
    let s = PadSnapshot {
        left: true,
        lx: 30_000,
        ..Default::default()
    };
    assert_eq!(m.update(&s, 0.0), vec![MenuAction::Move(Dir::Left)]);
    let s = PadSnapshot {
        lx: 30_000,
        ..Default::default()
    };
    assert_eq!(m.update(&s, 0.1), vec![MenuAction::Move(Dir::Right)]);
    assert!(m.update(&s, 0.2).is_empty());
    assert_eq!(
        m.update(&s, 0.6),
        vec![MenuAction::Move(Dir::Right)],
        "repeat after the delay"
    );
}

#[test]
fn keys() {
    assert_eq!(key_action(MenuKey::Space), MenuAction::Select);
    assert_eq!(key_action(MenuKey::Backspace), MenuAction::Back);
    assert_eq!(key_action(MenuKey::PageDown), MenuAction::PageNext);
    assert_eq!(key_action(MenuKey::Q), MenuAction::PagePrev);
    assert_eq!(key_action(MenuKey::Up), MenuAction::Move(Dir::Up));
    assert_eq!(key_action(MenuKey::Tab), MenuAction::ButtonX);
    assert_eq!(key_action(MenuKey::F), MenuAction::ButtonY);
}
