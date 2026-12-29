use super::*;

#[test]
fn the_keys_of_the_songs_skip_unless_the_player_drives_with_them() {
    let mut d = KeyDesk::default();
    let mut w = KeyWants::of(&Controls::default(), false);
    let next = InputItem::Music(Skip::Next);
    assert_eq!(d.event(&w, "Period", true, false), [InputItem::Music(Skip::Next)]);
    assert_eq!(d.event(&w, "Period", true, true), [], "held: once");
    assert_eq!(d.event(&w, "Period", false, false), []);
    assert_eq!(d.event(&w, "Comma", true, false), [InputItem::Music(Skip::Previous)]);
    w.text = true;
    assert!(!d.event(&w, "Period", true, false).contains(&next), "a point in a name");
    w.text = false;
    if let Some(k) = &mut w.keys {
        k.set("throttle=Period").unwrap();
    }
    let v = KeyDesk::default().event(&w, "Period", true, false);
    assert!(!v.is_empty() && !v.contains(&next), "{v:?}");
}

const T: DriveKey = DriveKey::Throttle;

const ONE: [bool; 4] = [true, false, false, false];
const TWO: [bool; 4] = [true, true, false, false];
const NO: [bool; 4] = [false; 4];

#[test]
fn the_keys_as_they_come_read_back() {
    let mut back = KeyMap([[None; 2]; DriveKey::ALL.len()]);
    back.set(&KeyMap::default().text()).unwrap();
    assert_eq!(back, KeyMap::default());
    // today's keys for player 1
    let one = KeyMap::default();
    for (k, d) in [
        (Key::ArrowUp, T),
        (Key::KeyW, T),
        (Key::KeyS, DriveKey::Brake),
        (Key::KeyA, DriveKey::Left),
        (Key::ArrowRight, DriveKey::Right),
        (Key::KeyE, DriveKey::ShiftUp),
        (Key::KeyQ, DriveKey::ShiftDown),
        (Key::Space, DriveKey::Handbrake),
        (Key::KeyR, DriveKey::Reverse),
        (Key::KeyH, DriveKey::Hud),
        (Key::KeyV, DriveKey::View),
    ] {
        assert_eq!(one.drive(k), Some(d));
    }
}

#[test]
fn a_key_line_takes_the_keys_it_names() {
    let mut m = KeyMap::default();
    m.set("throttle=KeyT, brake=none").unwrap();
    assert_eq!((m.name(T).as_str(), m.name(DriveKey::Brake).as_str()), ("T", "Not set"));
    assert_eq!(m.drive(Key::KeyE), Some(DriveKey::ShiftUp));
    // a key of a control the line does not name is taken from it
    m.set("throttle=KeyE").unwrap();
    assert_eq!((m.drive(Key::KeyE), m.name(DriveKey::ShiftUp).as_str()), (Some(T), "Not set"));
    for bad in ["throttle", "jump=KeyT", "throttle=Escape", "throttle=KeyT,brake=KeyT", "left=KeyA+KeyB+KeyC"] {
        assert!(KeyMap::default().set(bad).is_err(), "{bad}");
    }
}

#[test]
fn the_keyboard_is_one_players() {
    let mut c = Controls::default();
    assert_eq!(c.keyboard(), Some(0), "player 1 has it beside the controller until it chooses");
    // player 2 takes it: player 1 keeps the controller it drives with
    assert_eq!(
        c.claim(1, DeviceSet::KEYBOARD, ONE).unwrap().unwrap(),
        "Player 1 lost the keyboard and has controller 1 now",
    );
    assert_eq!((c.players[0].devices, c.keyboard()), (DeviceSet::pad(0), Some(1)));
    // player 3 takes it: the second controller for player 2, then (none left) nothing for player 3
    c.claim(2, DeviceSet::KEYBOARD, TWO).unwrap();
    assert_eq!(c.players[1].devices, DeviceSet::pad(1));
    assert_eq!(
        c.claim(3, DeviceSet::KEYBOARD, TWO).unwrap().unwrap(),
        "Player 3 lost the keyboard and has no device now",
    );
    assert_eq!(
        c.players.map(|p| p.devices),
        [DeviceSet::pad(0), DeviceSet::pad(1), DeviceSet::NONE, DeviceSet::KEYBOARD],
    );
    // player 1 always gets it
    assert!(
        c.claim(0, DeviceSet::KEYBOARD, TWO)
            .unwrap()
            .unwrap()
            .starts_with("Player 4 lost the keyboard and has controller 1"),
    );
}

#[test]
fn player_1_is_never_without_a_device() {
    // no controller for player 1 to go to: the keyboard stays, and nothing changed
    for device in [DeviceSet::ANY, DeviceSet::KEYBOARD] {
        let mut c = Controls::default();
        c.players[0].devices = device;
        let was = c.clone();
        assert!(c.claim(1, DeviceSet::KEYBOARD, NO).unwrap_err().starts_with("Player 1 needs the keyboard"));
        assert!(c.choose_pad(0, NO).is_err());
        assert_eq!(c, was);
    }
    // player 1's only controller taken: the keyboard, or not when somebody else has that
    let mut c = Controls::default();
    c.claim(0, DeviceSet::pad(0), ONE).unwrap();
    c.claim(1, DeviceSet::pad(0), ONE).unwrap();
    assert_eq!((c.players[0].devices, c.players[1].devices), (DeviceSet::KEYBOARD, DeviceSet::pad(0)));
    let mut c = Controls::default();
    c.claim(0, DeviceSet::pad(0), ONE).unwrap();
    c.claim(1, DeviceSet::KEYBOARD, ONE).unwrap();
    assert!(c.claim(2, DeviceSet::pad(0), ONE).unwrap_err().starts_with("Player 1 needs that controller"));
    // every chain of choices leaves player 1 with a device and each device with one player
    for there in [NO, ONE, TWO, [true; 4]] {
        let mut c = Controls::default();
        for k in 0..4000usize {
            let (p, what) = (k * 7 % 4, k * k % 11 % 7);
            let _ = match what {
                0..=3 if there[what] => c.claim(p, DeviceSet::pad(what as u8), there),
                4 => c.choose_pad(p, there),
                5 if p > 0 => c.claim(p, DeviceSet::NONE, there),
                _ => c.claim(p, DeviceSet::KEYBOARD, there),
            };
            let ok = c.players[0].on_keyboard() || c.slot_of(0, there).is_some();
            assert!(ok, "{there:?} {k}: {:?}", c.players.map(|p| p.devices));
            assert!(c.clone().tidy().is_empty(), "{there:?} {k}");
        }
    }
}

#[test]
fn a_used_key_changes_places_in_one_players_keys() {
    let mut c = Controls::default();
    let said = c.bind_key(0, DriveKey::Handbrake, Key::KeyR).unwrap();
    assert_eq!(said, "R was Reverse, which is on Space now");
    // the same key again changes nothing else
    assert_eq!(c.bind_key(0, DriveKey::Handbrake, Key::KeyR), None);
    assert_eq!(c.players[0].keys.name(DriveKey::Handbrake), "R");
    // setting one of a control's two keys leaves that one
    assert_eq!(c.bind_key(0, T, Key::KeyW), None);
    assert_eq!(c.players[0].keys.name(T), "W");
}

#[test]
fn a_controller_is_one_players() {
    let mut c = Controls::default();
    let there = [true, true, false, false];
    assert_eq!(c.slot_of(0, there), Some(0));
    assert_eq!(c.choose_pad(1, there), Ok(None));
    assert_eq!(c.slot_of(1, there), Some(1), "the one player 1 does not play with");
    c.players[1].devices = DeviceSet::NONE;
    assert_eq!(c.claim(1, DeviceSet::pad(0), there), Ok(None));
    assert_eq!((c.slot_of(0, there), c.slot_of(1, there)), (Some(1), Some(0)), "any: the first that is free");
    // player 3 takes player 2's; player 2 has none; then player 2 has another and 3 and 2 change places
    assert_eq!(
        c.claim(2, DeviceSet::pad(0), there).unwrap().unwrap(),
        "Player 2 lost that controller and has no device now",
    );
    c.players[1].devices = DeviceSet::pad(3);
    assert_eq!(
        c.claim(1, DeviceSet::pad(0), there).unwrap().unwrap(),
        "Player 3 lost that controller and has controller 4 now",
    );
    assert_eq!((c.players[1].devices, c.players[2].devices), (DeviceSet::pad(0), DeviceSet::pad(3)));
    // none is free: the place of the next that comes
    assert_eq!(c.choose_pad(3, there).unwrap().unwrap(), "Connect a controller for Player 4");
    assert_eq!(c.players[3].devices, DeviceSet::pad(2));
}

#[test]
fn a_controller_back_in_another_slot_goes_to_who_waits() {
    let mut c = Controls::default();
    c.players[0].devices = DeviceSet::pad(1);
    c.players[1].devices = DeviceSet::pad(0);
    let mut d = Desk::default();
    // the start: both there, each in its slot, whatever came first
    assert!(d.changed(&mut c, &[0], [true, false, false, false], 0.1).is_empty());
    assert!(d.changed(&mut c, &[1], [true, true, false, false], 0.2).is_empty());
    assert!(d.changed(&mut c, &[], [true, true, false, false], 2.0).is_empty());
    // player 1's goes; a third that was there all along is not taken, one that comes is
    assert!(d.changed(&mut c, &[2], [true, true, true, false], 3.0).is_empty());
    assert!(d.changed(&mut c, &[], [true, false, true, false], 4.0).is_empty());
    assert!(d.changed(&mut c, &[], [true, false, true, false], 5.0).is_empty());
    assert_eq!(d.changed(&mut c, &[3], [true, false, true, true], 6.0), vec![(0, 3)]);
    assert_eq!(c.players[0].devices, DeviceSet::pad(3));
    // one controller after a restart, in the wrong slot
    let mut c = Controls::default();
    c.players[0].devices = DeviceSet::pad(2);
    let mut d = Desk::default();
    assert!(d.changed(&mut c, &[0], [true, false, false, false], 0.1).is_empty());
    assert_eq!(d.changed(&mut c, &[], [true, false, false, false], 1.6), vec![(0, 0)]);
    // player 1 on "any" keeps the only one; the second goes to player 2
    let mut c = Controls::default();
    c.players[1].devices = DeviceSet::pad(3);
    let mut d = Desk::default();
    assert!(d.changed(&mut c, &[0], [true, false, false, false], 2.0).is_empty());
    assert_eq!(d.changed(&mut c, &[1], [true, true, false, false], 3.0), vec![(1, 1)]);
}

#[test]
fn a_held_key_comes_up_as_it_went_down() {
    let mut c = Controls::default();
    let mut d = KeyDesk::default();
    let w = KeyWants::of(&c, false);
    assert_eq!(d.key(&w, Key::KeyW, true), vec![InputItem::Key(T, true)]);
    // two keys of one control: up with the last
    d.key(&w, Key::ArrowUp, true);
    assert!(d.key(&w, Key::KeyW, false).is_empty());
    // set to something else while held
    c.bind_key(0, DriveKey::Brake, Key::ArrowUp);
    let w = KeyWants::of(&c, true);
    assert_eq!(d.key(&w, Key::ArrowUp, false), vec![InputItem::Key(T, false)]);
    // the page waits for a key: it gets the key, and nothing comes up after
    assert_eq!(d.key(&w, Key::KeyZ, true), vec![InputItem::KeyPressed(Key::KeyZ)]);
    assert!(d.key(&w, Key::KeyZ, false).is_empty());
    assert!(d.key(&w, Key::F5, false).is_empty());
    // player 3's keyboard
    let mut three = Controls::default();
    three.claim(2, DeviceSet::KEYBOARD, ONE).unwrap();
    let k = KeyDesk::default().key(&KeyWants::of(&three, false), Key::KeyW, true);
    assert_eq!(k, vec![InputItem::PlayerKey(2, T, true)]);
    // the arrows and Enter work the menus whatever they drive, and not when the page took the key
    use input::{Dir, MenuAction, Source};
    let up = InputItem::Action(MenuAction::Move(Dir::Up), Source::Keyboard);
    let no = KeyWants::of(&c, false);
    assert_eq!(d.event(&no, "ArrowUp", true, false), vec![InputItem::Key(DriveKey::Brake, true), up.clone()]);
    assert_eq!(d.event(&no, "ArrowUp", true, true), vec![up]);
    assert_eq!(d.event(&no, "Enter", true, true), vec![]);
    assert_eq!(d.event(&w, "ArrowDown", true, false), vec![InputItem::KeyPressed(Key::ArrowDown)]);
    let back = InputItem::Action(MenuAction::Back, Source::Keyboard);
    assert_eq!(d.event(&w, "Escape", true, false), vec![back]);
}

#[test]
fn the_players_lines_read_back_and_a_plain_file_has_none() {
    let mut c = Controls::default();
    assert!(!c.to_text().contains("p2-") && !c.to_text().contains("p1-"));
    c.players[1].devices = DeviceSet::pad(2);
    c.players[2].devices = DeviceSet::KEYBOARD;
    c.bind_key(2, T, Key::ArrowUp);
    c.players[1].pad.bind(T, crate::pad::bind::Input::Rt).unwrap();
    c.players[1].pad.shape.steer.curve = 1.5;
    let back = Controls::from_text(&c.to_text()).unwrap();
    assert_eq!(back, c);
    assert!(format!("{c:?}").contains("p2: ") && !format!("{:?}", Controls::default()).contains("p2"));
    // a bad line changes nothing
    let was = c.clone();
    for (k, v) in [("p2-device", "any"), ("p1-device", "none"), ("p3-keys", "throttle=KeyT,brake=KeyT"), ("p5-device", "pad1"), ("p2-pad", "wheel")] {
        assert!(c.set(k, v).is_err(), "{k}");
        assert_eq!(c, was, "{k}");
    }
}

#[test]
fn a_cfg_with_clashes_is_put_right() {
    let mut c = Controls::default();
    for (k, v) in [("p2-device", "pad1"), ("p3-device", "pad1"), ("p4-device", "keyboard")] {
        c.set(k, v).unwrap();
    }
    assert_eq!(c.tidy().len(), 2);
    assert_eq!(c.players.map(|p| p.devices), [DeviceSet::ANY, DeviceSet::pad(0), DeviceSet::NONE, DeviceSet::NONE]);
    assert!(c.tidy().is_empty());
    // the keyboard is player 2's when player 1 has chosen a controller
    c.set("p1-device", "pad2").unwrap();
    c.set("p2-device", "keyboard").unwrap();
    assert!(c.tidy().is_empty());
}

/// A device set prints as the one device it was before the sets, so the state dumps (and their hashes) keep their text;
/// its `game.cfg` word reads back.
#[test]
fn device_sets_keep_their_old_text() {
    let sets = [DeviceSet::NONE, DeviceSet::ANY, DeviceSet::KEYBOARD, DeviceSet::pad(0), DeviceSet::pad(3)];
    let text = sets.map(|d| format!("{d:?}"));
    assert_eq!(text, ["None", "Any", "Keyboard", "Pad(0)", "Pad(3)"]);
    for (p, d) in [(1, DeviceSet::NONE), (0, DeviceSet::ANY), (0, DeviceSet::KEYBOARD), (2, DeviceSet::pad(2))] {
        assert_eq!(DeviceSet::parse(&d.word(), p), Ok(d));
    }
    assert!(DeviceSet::parse("any", 1).is_err() && DeviceSet::parse("none", 0).is_err());
    // a controller with the keyboard beside it: both named, and its own word
    let both = DeviceSet { keyboard: true, ..DeviceSet::pad(1) };
    assert_eq!((format!("{both:?}"), both.word()), ("Pad(1)+Keyboard".to_string(), "pad2+keyboard".to_string()));
    assert_eq!(both.named().collect::<Vec<_>>(), [DeviceId::Pad(1), DeviceId::Keyboard]);
    // "any" names no controller: which one it takes depends on who has which
    assert!(DeviceSet::ANY.has(DeviceId::Keyboard) && !DeviceSet::ANY.has(DeviceId::Pad(0)));
    assert_eq!(DeviceId::Pad(0).kind(), engine_controller::Kind::Gamepad);
}
