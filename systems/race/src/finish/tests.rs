use super::*;

#[test]
fn finish_states() {
    let mut p = LapProgress::default();
    let mut s = CarRaceState::default();
    finish_car(&mut p, &mut s, false, RaceKind::Race);
    assert_eq!((p.finish, s.state), (FinishState::JustFinished, RaceState::CoolDown));
    let mut p = LapProgress::default();
    let mut s = CarRaceState::default();
    finish_car(&mut p, &mut s, false, RaceKind::Rally);
    assert_eq!(s.state, RaceState::FinishStop);
    let mut p = LapProgress::default();
    let mut s = CarRaceState {
        state: RaceState::PitLane,
        ..Default::default()
    };
    finish_car(&mut p, &mut s, false, RaceKind::Race);
    assert_eq!((p.finish, s.state), (FinishState::JustFinished, RaceState::PitLane));
    // the pit step's second call (finish already set) applies the state
    finish_car(&mut p, &mut s, true, RaceKind::Race);
    assert_eq!(s.state, RaceState::FinishStop);
}
