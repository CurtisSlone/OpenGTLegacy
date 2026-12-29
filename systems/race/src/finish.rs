//! A car's finish and its race state (`80036A78`).
//!
//! The race flow marks the car finished ([`FinishState::JustFinished`]); the race state belongs to the `Ai` system
//! (its T12 step), which applies the finish here: a cool-down lap (state 1), or a stop (state 5) on point-to-point
//! courses and in the kinds that stop. A car in the pit lane keeps its pit state the first time; the pit step
//! applies the finish when it leaves the lane (outside this slice).

use crate::components::{CarRaceState, FinishState, LapProgress, RaceState};
use crate::marks::{Branch, reach};
use crate::resources::RaceKind;

/// `80036A78` for a car whose last lap is complete: the finish flag and the race state.
pub fn finish_car(p: &mut LapProgress, state: &mut CarRaceState, point_to_point: bool, kind: RaceKind) {
    if p.finish == FinishState::Racing {
        p.finish = FinishState::JustFinished;
        if matches!(
            state.state,
            RaceState::PitEntry | RaceState::PitLane | RaceState::PitExit
        ) {
            reach(Branch::FinishInPit);
            return;
        }
    }
    if point_to_point || kind.finish_stops() {
        reach(Branch::FinishStop);
        state.state = RaceState::FinishStop;
    } else {
        reach(Branch::FinishCoolDown);
        state.state = RaceState::CoolDown;
    }
}

#[cfg(test)]
mod tests;
