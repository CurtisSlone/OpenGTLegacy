use super::*;

#[test]
fn input_lines_read_back_the_same() {
    let mut i = TickInput {
        pads_after: 2,
        ..Default::default()
    };
    i.pads[0] = PadRead::States(vec![
        PadSnapshot {
            a: true,
            start: true,
            lx: -32768,
            ly: 32767,
            ..Default::default()
        },
        PadSnapshot::default(),
    ]);
    i.pads[2] = PadRead::Empty;
    i.action(
        MenuAction::PointerMove {
            x: 890.123_4,
            y: 1.0e-7,
        },
        Source::Mouse,
    );
    i.action(MenuAction::PointerWheel(-1.0), Source::Mouse);
    i.action(MenuAction::Move(Dir::Left), Source::Pad(3));
    i.action(MenuAction::PointerPress(PointerButton::Secondary), Source::Mouse);
    i.action(MenuAction::PointerRelease, Source::Mouse);
    i.action(MenuAction::PagePrev, Source::Keyboard);
    i.command(GameCommand::Note("XInput: no dll, try again".into(), 8.0));
    i.command(GameCommand::Dealers("car gt2 AB123".into()));
    i.command(GameCommand::Garage("sort power".into()));
    i.command(GameCommand::Garage("part buy turbo 3 only".into()));
    i.command(GameCommand::Career("earn 2500".into()));
    i.command(GameCommand::GarageLoad(Box::new(crate::garage::Garage::test(&["gt2-nr33n", "gt4-x1"]))));
    i.command(GameCommand::DriveCurrent("-".into()));
    i.command(GameCommand::LeaveRace("course gt2-x: no such record".into()));
    i.command(GameCommand::ScreenBack);
    i.command(GameCommand::FullScreen(true));
    i.items.push(InputItem::Key(DriveKey::LookBack, true));
    i.items.push(InputItem::PlayerKey(3, DriveKey::Throttle, false));
    i.items.push(InputItem::KeyPressed(engine_controller::keys::Key::Numpad5));
    i.items.extend(crate::music::Skip::ALL.map(InputItem::Music));
    i.command(GameCommand::MySongs(3));
    i.command(GameCommand::Quit);
    let mut text = format!("{MAGIC}\n");
    for l in input_lines(7, &i) {
        text.push_str(&l);
        text.push('\n');
    }
    let r = Recording::parse(&text, Path::new(".")).unwrap();
    assert_eq!(r.inputs.get(&7), Some(&i));
    assert_eq!(r.ticks(), 7);
    assert!(input_lines(8, &TickInput::default()).is_empty());
}

/// A recording made with a player's own mod says so, and a replay names the mod that is another edit now.
#[test]
fn a_changed_mod_is_named() {
    let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
    let now = vec![("blue".to_string(), "1111".to_string(), "Blue Test".to_string()), ("red".to_string(), "2222".to_string(), "Red".to_string())];
    assert!(Recording::mods_changed(&[pair("blue", "1111"), pair("red", "2222")], &now).is_empty());
    let said = Recording::mods_changed(&[pair("blue", "9999"), pair("gone", "3333")], &now);
    assert_eq!(said.len(), 2);
    assert!(said[0].starts_with("the mod Blue Test was changed after this recording") && said[1].contains("the mod gone"), "{said:?}");
    // Two games' mods may have one tag: each is compared with its own game's, and a changed one is named.
    let three = |a: &str, b: &str, c: &str| (a.to_string(), b.to_string(), c.to_string());
    let now = vec![three("gt2:sky", "1111", "Sky Two"), three("gt4:sky", "2222", "Sky Four")];
    assert!(Recording::mods_changed(&[pair("gt2:sky", "1111"), pair("gt4:sky", "2222")], &now).is_empty());
    let said = Recording::mods_changed(&[pair("gt2:sky", "1111"), pair("gt4:sky", "8888"), pair("gt3:sky", "1111")], &now);
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(said[0].starts_with("the mod Sky Four was changed") && said[1] == "the mod sky of this recording is not installed, or is another mod now", "{said:?}");
    // (a key with no game, as written before the game was in it, still compares by its tag)
    assert!(Recording::mods_changed(&[pair("sky", "1111")], &now).is_empty());
    assert_eq!(Recording::mods_changed(&[pair("sky", "7777")], &now).len(), 1);
    assert_eq!(crate::arcade::edit_key("gt4-niss0034~sky").as_deref(), Some("gt4:sky"));
    assert_eq!((crate::arcade::edit_key("gt2-nr34n~sky").as_deref(), crate::arcade::edit_key("gt2-nr34n")), (Some("gt2:sky"), None));
}

#[test]
fn fnv1a_is_the_reference() {
    assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
    assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
}
