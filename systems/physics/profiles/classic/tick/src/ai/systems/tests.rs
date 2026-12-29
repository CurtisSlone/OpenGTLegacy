use super::*;

#[test]
fn a_car_goes_into_a_narrow_mouth_alone() {
    let mut c = Cars::<Classic>::default();
    c.progress.rows = vec![Default::default(); 2];
    c.race_state.rows = vec![Default::default(); 2];
    c.ground.rows = vec![Default::default(); 2];
    let entrant = crate::components::car::Entrant {
        car: Default::default(),
        grid: Default::default(),
        source: ControlSource::Ai,
        ghost: false,
        autopilot: false,
    };
    c.entrant.rows = vec![entrant; 2];
    let m = |d: i32| d << 16;
    let mut at = |d: i32, source: ControlSource, state: RaceState, in_lane: bool, ghost: bool| {
        c.progress.rows[0].distance.0 = m(10);
        c.progress.rows[1].distance.0 = m(d);
        c.entrant.rows[1].source = source;
        c.entrant.rows[1].ghost = ghost;
        c.race_state.rows[1].state = state;
        c.ground.rows[1].in_pit_lane = in_lane;
        way_in_taken(&c, 0, m(1000))
    };
    let (ai, player) = (ControlSource::Ai, ControlSource::Player(Default::default()));
    // close behind (over the lap line too) or beside: it waits; clear of it, in front of it or a player: it does not
    assert!(at(980, ai, RaceState::Racing, false, false) && at(15, ai, RaceState::Racing, false, false));
    assert!(!at(900, ai, RaceState::Racing, false, false) && !at(30, ai, RaceState::Racing, false, false));
    assert!(!at(980, player, RaceState::Racing, false, false) && !at(980, ai, RaceState::Racing, false, true));
    // one on its way in, until it is in the lane
    assert!(at(100, ai, RaceState::PitEntry, false, false) && !at(100, ai, RaceState::PitEntry, true, false));
}
