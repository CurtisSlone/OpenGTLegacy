use super::*;

#[test]
fn connect_read_disconnect() {
    let mut s = Slots::default();
    let mut out = Vec::new();
    assert!(s.due(1, 0.0));
    s.feed(1, None, 0.0, &mut out);
    assert!(out.is_empty());
    assert!(!s.due(1, 0.5), "an empty slot waits a second");
    assert!(s.due(1, 1.0));
    let held_a = PadSnapshot {
        a: true,
        ..Default::default()
    };
    s.feed(1, Some(held_a), 1.0, &mut out);
    assert_eq!(
        out,
        vec![PadEvent::Connected(1)],
        "A held while plugging in does not select"
    );
    assert_eq!(s.connected(), vec![1]);
    out.clear();
    s.feed(1, Some(PadSnapshot::default()), 1.1, &mut out);
    s.feed(1, Some(held_a), 1.2, &mut out);
    assert_eq!(out, vec![PadEvent::Action(1, MenuAction::Select)]);
    out.clear();
    s.feed(1, None, 1.3, &mut out);
    assert_eq!(out, vec![PadEvent::Disconnected(1)]);
    assert!(s.connected().is_empty());
}
