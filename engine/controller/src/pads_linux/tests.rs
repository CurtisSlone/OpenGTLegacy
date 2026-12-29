use super::*;

#[test]
fn buttons_and_axes_map_to_the_xbox_names() {
    // pressed: A, L1, Start, L3; the left trigger half way, the right one a button; the left stick right and up,
    // a hat held left
    let s = snapshot(
        |b| match b {
            Button::South | Button::LeftTrigger | Button::Start | Button::LeftThumb => (true, Some(1.0)),
            Button::LeftTrigger2 => (true, Some(0.5)),
            Button::RightTrigger2 => (true, None),
            _ => (false, Some(0.0)),
        },
        |a| match a {
            Axis::LeftStickX => 1.0,
            Axis::LeftStickY => 0.25,
            Axis::RightStickY => -1.0,
            Axis::DPadX => -1.0,
            _ => 0.0,
        },
    );
    assert!(s.a && s.lb && s.start && s.l3);
    assert!(!s.b && !s.x && !s.y && !s.rb && !s.back && !s.r3);
    assert_eq!((s.lt, s.rt), (128, 255));
    assert_eq!((s.lx, s.ly, s.rx, s.ry), (32767, 8192, 0, -32767));
    assert!(s.left && !s.right && !s.up && !s.down);
}
