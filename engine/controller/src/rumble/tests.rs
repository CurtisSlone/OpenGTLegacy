use super::*;

#[test]
fn motors_are_sent_on_a_change_and_again_while_they_run() {
    let (t, ms) = (Instant::now(), Duration::from_millis);
    let on = Motors { strong: 90, weak: 0 };
    let mut s = Shaker::default();
    assert!(!s.due(Motors::OFF, t), "a controller at rest is not told to rest");
    assert!(s.due(on, t));
    s.sent(on, true, t);
    assert!(!s.due(on, t + ms(999)));
    assert!(s.due(on, t + ms(1000)));
    assert!(s.due(Motors::OFF, t + ms(1)));
    s.sent(Motors::OFF, true, t + ms(1));
    assert!(!s.due(Motors::OFF, t + ms(5000)));
}

#[test]
fn a_stop_that_was_not_taken_is_sent_again() {
    let (t, ms) = (Instant::now(), Duration::from_millis);
    let mut s = Shaker::default();
    s.sent(Motors::OFF, false, t);
    assert!(!s.due(Motors::OFF, t + ms(99)));
    assert!(s.due(Motors::OFF, t + ms(100)));
    // pulled out while it ran: the first thing the slot's next one hears is to rest
    s.sent(Motors { strong: 9, weak: 9 }, true, t);
    s.gone();
    assert!(s.due(Motors::OFF, t));
}

#[test]
fn the_levels_survive_the_trip_through_one_number() {
    for m in [Motors::OFF, Motors { strong: 255, weak: 1 }, Motors { strong: 2, weak: 254 }] {
        assert_eq!(Motors::unpack(m.pack()), m);
    }
}
