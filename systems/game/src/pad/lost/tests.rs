use super::*;
use engine_controller::PadSnapshot;

const ONE: [bool; 4] = [true, false, false, false];
const NO: [bool; 4] = [false; 4];

#[test]
fn a_controller_gone_pauses_and_says_whose() {
    let mut c = Controls::default();
    c.players[0].devices = DeviceSet::pad(0);
    let mut w = Watch::default();
    w.look(&c, 1, ONE, ONE);
    assert_eq!((w.text(), w.pauses(RaceStep::Racing, 2)), (None, false));
    w.look(&c, 1, ONE, NO);
    assert!(w.text().unwrap()[0].starts_with("Player 1's controller is not"));
    assert!(!w.pauses(RaceStep::Racing, 3) && w.pauses(RaceStep::Racing, 4));
    assert!(!w.pauses(RaceStep::Paused, 6));
    w.look(&c, 1, NO, ONE);
    assert!(w.gone().is_none() && w.text().unwrap()[0].ends_with("is back."));
    w.resumed();
    assert_eq!(w.text(), None);
    // a race that starts without it
    let mut w = Watch::default();
    w.look(&c, 1, NO, NO);
    assert!(w.pauses(RaceStep::Holding, 2));
    assert!(!w.pauses(RaceStep::Finishing, 4), "over: no pause");
}

#[test]
fn on_any_only_a_controller_that_drove_counts_and_others_do_not() {
    let mut c = Controls::default();
    c.players[1].devices = DeviceSet::pad(2);
    let mut w = Watch::default();
    w.look(&c, 1, ONE, NO);
    assert_eq!(w.gone(), None, "it was not used");
    let pad = Some(PadSnapshot { a: true, ..Default::default() });
    w.driven(&[Raw { pad, ..Default::default() }, Raw::default(), Raw::default(), Raw::default()]);
    // player 2's goes: no race reads it yet
    w.look(&c, 1, [true, false, true, false], ONE);
    assert_eq!(w.gone(), None);
    w.look(&c, 1, ONE, NO);
    assert_eq!(w.gone(), Some(0));
    // two in the race: the second's counts
    let mut w = Watch::default();
    w.look(&c, 2, NO, NO);
    assert_eq!(w.gone(), Some(1));
}
