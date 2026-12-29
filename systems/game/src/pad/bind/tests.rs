use super::*;
use crate::pad::HostPad;
use profile_classic::pad::frame_record;

/// The throttle and brake channels and the buttons held, as the race's record has them.
fn record(c: &PadSetup, p: Option<PadSnapshot>, keys: u16) -> String {
    let mut r = HostPad::new(c).report(c, p.as_ref(), 0);
    c.add_keys(&mut r, keys);
    format!("{:?}", frame_record(&r, &c.setup).command)
}

#[test]
fn the_default_rows_read_as_gt2s_buttons() {
    let c = PadSetup::default();
    assert!(!c.own_buttons());
    assert_eq!(c.steer(), Some(Steer::LeftStick));
    use Input::*;
    assert_eq!(DRIVES.map(|d| c.bound(d)), [A, X, Rt, Lt, B, Y, Rb, Lb].map(Some));
}

#[test]
fn setting_a_used_button_swaps_the_two() {
    let mut c = PadSetup::default();
    c.bind(DriveKey::Throttle, Input::Rt).unwrap();
    assert_eq!(c.bound(DriveKey::Throttle), Some(Input::Rt));
    assert_eq!(c.bound(DriveKey::ShiftUp), Some(Input::A));
    assert!(c.triggers[1].is_some());
    c.bind(DriveKey::Brake, Input::Lt).unwrap();
    assert_eq!((c.bound(DriveKey::Brake), c.bound(DriveKey::ShiftDown)), (Some(Input::Lt), Some(Input::X)));
    assert_ne!(c.triggers[0], c.triggers[1]);
    // the triggers keep their pedals whatever steers
    for s in Steer::ALL {
        c.set_steer(s);
        assert_eq!(c.steer(), Some(s));
        assert_eq!((c.bound(DriveKey::Throttle), c.bound(DriveKey::Brake)), (Some(Input::Rt), Some(Input::Lt)));
    }
    // a stick is no shift lever, and a pedal's stick is not handed to one
    assert!(c.bind(DriveKey::ShiftUp, Input::RightUp).is_err());
    c.bind(DriveKey::Throttle, Input::RightUp).unwrap();
    c.bind(DriveKey::Throttle, Input::A).unwrap();
    c.bind(DriveKey::Throttle, Input::RightUp).unwrap();
    c.bind(DriveKey::ShiftUp, Input::Lt).unwrap();
    let all = DRIVES.map(|d| c.bound(d).unwrap());
    assert!((0..all.len()).all(|i| !all[..i].contains(&all[i])), "{all:?}");
    assert!(DRIVES.iter().zip(all).all(|(d, i)| pedal(*d) || i.button().is_some()), "{all:?}");
}

#[test]
fn a_trigger_as_the_throttle_is_analog() {
    let mut c = PadSetup::default();
    c.bind(DriveKey::Throttle, Input::Rt).unwrap();
    let at = |rt: u8| record(&c, Some(PadSnapshot { rt, ..Default::default() }), 0);
    let (none, some, half, full) = (at(0), at(60), at(128), at(255));
    assert!(none != some && some != half && half != full, "{none}\n{some}\n{half}\n{full}");
    // the old button does not work it any more
    assert_ne!(record(&c, Some(PadSnapshot { a: true, ..Default::default() }), 0), full);
}

#[test]
fn the_keyboard_drives_whatever_the_pad_is_set_to() {
    let plain = PadSetup::default();
    let full = record(&plain, None, DriveKey::Throttle.bit());
    let mut c = PadSetup::default();
    c.bind(DriveKey::Throttle, Input::Rt).unwrap();
    assert!(c.own_buttons());
    assert_eq!(record(&c, None, DriveKey::Throttle.bit()), full);
    let still = Some(PadSnapshot::default());
    let held = record(&c, still, DriveKey::Throttle.bit());
    assert_eq!(held, record(&c, Some(PadSnapshot { rt: 255, ..Default::default() }), 0));
}

#[test]
fn a_start_file_keeps_them() {
    use crate::pad::Controls;
    let mut c = Controls::default();
    assert!(!c.to_text().contains("trigger-axes"), "a plain start file keeps its text");
    let p = &mut c.players[0].pad;
    p.bind(DriveKey::Throttle, Input::Rt).unwrap();
    p.bind(DriveKey::Brake, Input::Lt).unwrap();
    p.set_steer(Steer::RightStick);
    assert_eq!(Controls::from_text(&c.to_text()).unwrap(), c);
}

/// The look back's button (GT2's L1, LB) against buttons set before there was one, and without it at all.
#[test]
fn the_look_back_gives_way_to_buttons_set_before_it() {
    use profile_classic::pad::look_back_held;
    let lb = PadSnapshot { lb: true, ..Default::default() };
    let held = |c: &PadSetup| look_back_held(&HostPad::new(c).report(c, Some(&lb), 0), &c.setup);
    let mut c = PadSetup::default();
    assert!(held(&c));
    c.tidy();
    assert_eq!(c, PadSetup::default());
    // an old build's row: LB shifts down (place 7), place 9 still LB
    c.setup.rows[0][7] = 4;
    c.setup.rows[1][7] = 4;
    c.tidy();
    assert!(!held(&c));
    assert_eq!((c.bound(DriveKey::ShiftDown), c.bound(DriveKey::LookBack)), (Some(Input::Lb), None));
    c.bind(DriveKey::LookBack, Input::L3).unwrap();
    assert_eq!(c.bound(DriveKey::LookBack), Some(Input::L3));
    // before it was a control, LB was a free button like any other
    let mut old = PadSetup { look_back: false, ..Default::default() };
    old.bind(DriveKey::Handbrake, Input::Lb).unwrap();
    assert_eq!((old.setup.rows[1][4], old.setup.rows[1][9]), (4, 4));
    assert_eq!(old.bound(DriveKey::LookBack), None);
}
