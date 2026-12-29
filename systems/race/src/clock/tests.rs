use super::*;
use classic_core::units::Fields;

#[test]
fn steps_and_holds() {
    let mut c = RaceClock::default();
    let run = RaceHold::default();
    let held = RaceHold {
        fields_left: Fields(2),
        jingle_timer: Fields(0),
    };
    c.tick(&held, RaceKind::Race, 0, TickRate::CLASSIC);
    assert_eq!(c.units, ClockUnits(0));
    c.tick(&run, RaceKind::Race, 0, TickRate::CLASSIC);
    assert_eq!(c.units, ClockUnits(100));
    c.tick(&run, RaceKind::Race, 0, TickRate::CLASSIC_60);
    assert_eq!(c.units, ClockUnits(150));
    // time trial: waits for car 0's first lap
    c.tick(&run, RaceKind::TimeTrial, 0, TickRate::CLASSIC);
    assert_eq!(c.units, ClockUnits(150));
    c.tick(&run, RaceKind::TimeTrial, 1, TickRate::CLASSIC);
    assert_eq!(c.units, ClockUnits(250));
}

#[test]
fn line_time_truncates_and_limit() {
    let c = RaceClock {
        units: ClockUnits(634_200),
        ..Default::default()
    };
    // the race's finish: clock 634200 + 87 (fraction) -> 211429 ms
    assert_eq!(c.line_time(87), RaceTimeMs(211_429));
    let mut l = RaceClock {
        units: TIME_LIMIT,
        time_limit_armed: true,
        ..Default::default()
    };
    assert!(!l.past_time_limit(None));
    l.units.0 += 1;
    assert!(l.past_time_limit(None));
    // a race of its own length ends by that, and a day does not wrap the clock
    assert!(!l.past_time_limit(Some(minutes(121))));
    let day = minutes(1440);
    assert_eq!(day, ClockUnits(259_200_000));
    l.units = day;
    assert!(!l.past_time_limit(Some(day)));
    l.tick(&RaceHold::default(), RaceKind::Race, 999, TickRate::CLASSIC);
    assert!(l.past_time_limit(Some(day)));
    assert_eq!(l.line_time(0), RaceTimeMs(86_400_033));
    l.time_limit_armed = false;
    assert!(!l.past_time_limit(None) && !l.past_time_limit(Some(day)));
}
