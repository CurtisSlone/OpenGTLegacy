//! The race-state and pit step (ovl0 `80036C50` with `8003692C` and `800356C0`):
//! inside stage G (T12) per car in the running order, after the car's lap lines. Pit
//! entry when an AI car's tires are worn (the pit request), the stop in the box (5 s), the pit exit; a car in the
//! pit lane is not finished until it leaves it (the race flow's [`race::finish::finish_car`] again). The
//! pit's HUD messages (`800302B4`: kinds 2, 4..12, and 0 to clear) are posted to the car's [`HudMessage`] slot as
//! the step goes and announced as [`Event::PitMessage`]; the stop's start (`80032E18`) and the tire service
//! (`800329C8`) come back in the [`PitOutcome`] (made by [`crate::physics::classic::pit`]).
//! (the messages and both changes typed; the tick bridge no longer runs GT2's tick in the pit flow.)

use race::components::HudMessage;
use race::components::HudMessageCode;
use crate::components::race::{AiLine, Recovery};
use race::components::{FinishState, RaceState};
use race::events::{Event, EventQueue};
use race::ids::CarIndex;
use classic_core::units::{Classic, CourseDistanceQ};

use super::driver::{AiCar, AiContext, CarView, line_reset, switch_line};
use super::lines::first_line;
use super::marks::{Branch, reach};

/// What else the step needs: the lap count, the new-tire wear start, this car's finish flag and laps.
#[derive(Clone, Copy, Debug)]
pub struct PitInputs {
    /// Laps of the race (set-up; 0 = no limit).
    pub laps: u16,
    /// The wear of a new tire (tire wear's `new_tire_start`; 0 without wear).
    pub new_tire_wear: i32,
    pub lap: i16,
    /// The race flow's lap state: moved backward along the course this tick (car+0x7B9 bit 0).
    pub moved_backward: bool,
    /// Crossed the lap line backward (car+0x7B9 bit 1): no last-lap test.
    pub backward_over_line: bool,
    pub finish: FinishState,
    /// A tire is worn below the low-grip threshold (car+0x7B9 bit 2; the tires').
    pub low_grip: bool,
    /// Any tire's wear differs from a new tire's, or a wheel is misaligned (`80036C50`'s "need").
    pub tires_used: bool,
    pub wheel_damaged: bool,
    /// car+0x729 (the steering's `full_throttle`: set for every car by T5, cleared by the player code's display
    /// step): the pit exit's "ready" message instead of "full throttle".
    pub full_throttle: bool,
    /// The last-lap test reads the car's own distance, as GT2's does ([`crate::ai::recovery_fix::OwnAi::pits_two`]).
    /// Without it the test got the distance already raised by a lap, and a stop past the lap line on the lap before
    /// the last was refused.
    pub own_distance: bool,
    /// Another car is on its way into the pits and still before the lane's mouth, where cars go in one at a time
    /// ([`super::lines::CourseHints::in_turn`]): this one comes again next lap. Not GT2's.
    pub way_in_taken: bool,
}

/// `800302B4` from the pit step: a message (`None`: kind 0, clear) with its priority (ticks it is held; 0 = until
/// replaced), posted by the HUD message rule ([`race::laps::post_message`]) and announced.
fn post(
    msg: &mut HudMessage,
    events: &mut EventQueue<Classic>,
    car: CarIndex,
    m: Option<HudMessageCode>,
    priority: u8,
    b: Branch,
) {
    reach(b);
    race::laps::post_message(msg, m.map_or(0, |c| c as u8), priority);
    events.push(Event::PitMessage {
        car,
        message: m,
        priority,
    });
}

/// The priority of the pit's timed messages: two seconds (`801C7FC8 << 1`, 2 x the tick rate; one byte).
fn two_seconds(cx: &AiContext) -> u8 {
    (cx.rate.0 << 1) as u8
}

/// `8003692C`'s line part for a cool-down or finish-stop state set by the race flow's finish (`80036A78` goes
/// through `8003692C`, the only writer of the race state in GT2): the race flow sets the state
/// ([`race::finish::finish_car`]), the AI then puts the car on its line here. `before` is the state the
/// finish replaced.
pub fn finish_lines(v: &CarView, cx: &AiContext, car: &mut AiCar, before: RaceState, new: RaceState) {
    match new {
        RaceState::FinishStop => {
            reach(Branch::FinishLineStop);
            if let Some(line) = first_line(cx.lines, cx.fallback, 6) {
                switch_line(v, cx, car.state, line);
            }
        }
        RaceState::CoolDown => {
            if matches!(before, RaceState::PitEntry | RaceState::PitLane | RaceState::PitExit) {
                reach(Branch::FinishLinePit);
                if let Some(line) = first_line(cx.lines, cx.fallback, 6) {
                    switch_line(v, cx, car.state, line);
                }
            } else if !v.ai_controlled && before == RaceState::Racing {
                reach(Branch::FinishLineReset);
                line_reset(v, cx, car.state);
            }
        }
        _ => {}
    }
}

/// `8003692C`: set the race state (and the line the state drives on). Returns false when the wanted line does not
/// exist (no change).
pub fn set_state(
    v: &CarView,
    cx: &AiContext,
    car: &mut AiCar,
    new: RaceState,
    events: &mut EventQueue<Classic>,
    index: CarIndex,
) -> bool {
    let st = car.race.state;
    match new {
        RaceState::PitEntry | RaceState::PitExit => {
            if new == RaceState::PitEntry {
                car.race.pit_request = true;
            }
            if car.state.line != AiLine::PitLine {
                if !cx.lines.has(AiLine::PitLine) {
                    reach(Branch::NoPitLine);
                    return false;
                }
                switch_line(v, cx, car.state, AiLine::PitLine);
            }
        }
        RaceState::PitLane => {
            if car.state.line == AiLine::PitLane || !cx.lines.has(AiLine::PitLane) {
                reach(Branch::NoPitLane);
                return false;
            }
            switch_line(v, cx, car.state, AiLine::PitLane);
            // the pair history is reset at pit entry: the collision step's, by event
            events.push(Event::PitEntered { car: index });
        }
        RaceState::FinishStop => {
            if let Some(line) = first_line(cx.lines, cx.fallback, 6) {
                switch_line(v, cx, car.state, line);
            }
        }
        RaceState::Stop | RaceState::Parked => {}
        RaceState::Racing | RaceState::CoolDown => {
            if new == RaceState::Racing {
                car.state.recovery = Recovery::Normal;
            }
            if matches!(st, RaceState::PitEntry | RaceState::PitLane | RaceState::PitExit) {
                if let Some(line) = first_line(cx.lines, cx.fallback, 6) {
                    switch_line(v, cx, car.state, line);
                }
            } else if !v.ai_controlled && st == RaceState::Racing {
                reach(Branch::SetStateLineReset);
                line_reset(v, cx, car.state);
            }
        }
    }
    reach(match (st, new) {
        (RaceState::Racing, RaceState::PitEntry) => Branch::PitEnter,
        (RaceState::PitEntry, RaceState::PitLane) => Branch::PitToLane,
        (RaceState::PitLane, RaceState::PitExit) => Branch::PitLaneToExit,
        (RaceState::PitExit, RaceState::Racing) => Branch::PitExitToRacing,
        _ => Branch::StateOtherChange,
    });
    car.race.state = new;
    true
}

/// `800356C0`: on the last lap (no pit stop then). The 2-hour time limit test (`8003D0E4`) is taken as false: no
/// capture reaches it.
fn last_lap(cx: &AiContext, p: &PitInputs, d_now: i32) -> bool {
    if p.laps == 0 || p.backward_over_line {
        return false;
    }
    let mut a = p.laps as i32;
    if (d_now as u32) < ((cx.lines.course_length.0 as u32) >> 1) {
        a += 1;
    }
    p.lap as i32 >= a
}

/// What the step asks of the other systems.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PitOutcome {
    /// New tires were fitted in the box (the tires reset their wear and clear the low-grip flag).
    pub tires_changed: bool,
    /// The car left the pit lane finished: the race flow applies the finish's race state.
    pub finish_from_pit: bool,
    /// The car left its box: the tires' low-grip flag is cleared.
    pub low_grip_cleared: bool,
    /// The car stopped in its box (`80032E18`: [`crate::physics::classic::pit::stop_start`]); the pit timer is set.
    pub stop_started: bool,
}

/// `80036C50`: the race-state and pit step of one car, with this tick's (`d_now`) and last tick's (`d_prev`)
/// course distances.
#[allow(clippy::too_many_arguments)]
pub fn pit_step(
    v: &CarView,
    cx: &AiContext,
    car: &mut AiCar,
    p: &PitInputs,
    d_now: CourseDistanceQ,
    d_prev: CourseDistanceQ,
    msg: &mut HudMessage,
    events: &mut EventQueue<Classic>,
    index: CarIndex,
) -> PitOutcome {
    use HudMessageCode as M;
    let mut out = PitOutcome::default();
    let Some(pl) = cx.lines.get(AiLine::PitLane) else {
        reach(Branch::NoPitLaneStep);
        return out;
    };
    // the stop's timer runs: "pit work" (priority 0, every tick of the stop)
    if car.race.pit_timer != 0 {
        post(msg, events, index, Some(M::PitWork), 0, Branch::MsgPitWork);
    }
    let (nd, n) = (&pl.nodes, pl.count);
    let ln = cx.lines.course_length.0;
    let half = cx.lines.half_length();
    let own = d_now.0;
    let (mut d_now, mut d_prev) = (d_now.0, d_prev.0);
    if d_now < half {
        d_now += ln;
    }
    if d_prev < half {
        d_prev += ln;
    }
    let crossing = |x: i32| d_prev < x && x <= d_now;
    let ctl_ai = v.ai_controlled;
    if p.moved_backward {
        reach(Branch::PitBackward);
        if ctl_ai || car.race.state != RaceState::Racing || !v.ground.in_pit_lane {
            return out;
        }
        if nd[3].distance.0 >= d_now || d_now >= nd[n - 2].distance.0 {
            return out;
        }
        let t13 = nd[n - 3].distance.0;
        if t13 < d_prev && t13 >= d_now {
            set_state(v, cx, car, RaceState::PitExit, events, index);
            post(
                msg,
                events,
                index,
                Some(M::ExitAhead),
                two_seconds(cx),
                Branch::MsgExitAhead,
            );
            return out;
        }
        // backward faster than 5690 (about 1.39 m/s) along or across, touching nothing: the backward warning
        let fast = |x: i32| !(-5690..=5690).contains(&x);
        if (fast(v.body.speed.0) || fast(v.body.lateral_speed.0)) && !v.contacts.wall && !v.contacts.car {
            post(
                msg,
                events,
                index,
                Some(M::WarningWrongWay),
                0,
                Branch::MsgBackwardWarning,
            );
        }
        return out;
    }
    let need = p.tires_used || p.wheel_damaged;
    let ll = last_lap(cx, p, if p.own_distance { own } else { d_now });
    match car.race.state {
        RaceState::PitEntry => {
            if ll || !need {
                reach(Branch::PitEntryAbandoned);
                set_state(v, cx, car, RaceState::PitExit, events, index);
                if ll {
                    post(
                        msg,
                        events,
                        index,
                        Some(M::PitStopSkipped),
                        two_seconds(cx),
                        Branch::MsgPitSkipped,
                    );
                } else {
                    post(
                        msg,
                        events,
                        index,
                        Some(M::NoNeedToPit),
                        two_seconds(cx),
                        Branch::MsgNoNeed,
                    );
                }
                return out;
            }
            let x = nd[car.race.pit_box_node as i8 as usize].distance.0 - 0x19_0000;
            if crossing(x) {
                if v.body.speed.0 <= 0x1BC87 {
                    set_state(v, cx, car, RaceState::PitLane, events, index);
                } else {
                    set_state(v, cx, car, RaceState::PitExit, events, index);
                    post(
                        msg,
                        events,
                        index,
                        Some(M::TooFastToStop),
                        two_seconds(cx),
                        Branch::MsgTooFast,
                    );
                }
                return out;
            }
            // (on an imported course: a car that missed the lane's mouth is on the circuit, its box behind a wall. It
            // races on and comes again next lap)
            let narrow = cx.lines.hints.as_ref().is_some_and(|h| h.narrow_lane);
            if narrow && ctl_ai && !v.ground.in_pit_lane && crossing(nd[2].distance.0) {
                set_state(v, cx, car, RaceState::Racing, events, index);
                return out;
            }
            // (and one that stands with its nose on the wall before the mouth, on GT2's own narrow ones)
            if cx.lines.hints.as_ref().is_some_and(|h| h.wall_ends_it)
                && ctl_ai
                && !v.ground.in_pit_lane
                && v.contacts.wall_result & 3 != 0
                && v.body.speed.0.abs() < super::recovery_fix::KMH5
            {
                set_state(v, cx, car, RaceState::Racing, events, index);
                return out;
            }
            post(msg, events, index, Some(M::SpeedLimited), 0, Branch::MsgSpeedLimit);
            if !ctl_ai && !v.ground.in_pit_lane {
                reach(Branch::PlayerLeftPitEntry);
                set_state(v, cx, car, RaceState::Racing, events, index);
                post(msg, events, index, None, 0, Branch::MsgClear);
            }
        }
        RaceState::PitLane => {
            if car.race.pit_timer != 0 {
                if car.race.pit_timer == cx.rate.0 {
                    reach(Branch::NewTires);
                    out.tires_changed = true;
                    events.push(Event::PitServiced { car: index });
                }
                return out;
            }
            let bx = nd[car.race.pit_box_node as i8 as usize].distance.0;
            if need && crossing(bx) {
                reach(Branch::PitStop);
                out.stop_started = true;
                car.race.pit_timer = 5 * cx.rate.0;
                events.push(Event::PitStopStarted { car: index });
                post(msg, events, index, Some(M::PitWork), 0, Branch::MsgPitWork);
                return out;
            }
            if d_now >= bx + 32768 {
                set_state(v, cx, car, RaceState::PitExit, events, index);
                // GT2 clears the tires' low-grip bit here (car+0x7B9 bit 2): a request to the tires
                out.low_grip_cleared = true;
            }
        }
        RaceState::PitExit => {
            let finished = p.finish != FinishState::Racing;
            if !ctl_ai && !v.ground.in_pit_lane && d_now < ln {
                reach(Branch::PlayerLeftPitExit);
                set_state(v, cx, car, RaceState::Racing, events, index);
                post(msg, events, index, None, 0, Branch::MsgClear);
            }
            // the exit's end and its last part: the line's last node and the one before for an AI car or a finished
            // car, one node earlier for a racing player's car
            let (end, last_part) = if ctl_ai || finished {
                (nd[n - 1].distance.0, nd[n - 2].distance.0)
            } else {
                (nd[n - 2].distance.0, nd[n - 3].distance.0)
            };
            if crossing(end) {
                if finished {
                    reach(Branch::FinishFromPit);
                    out.finish_from_pit = true;
                } else {
                    set_state(v, cx, car, RaceState::Racing, events, index);
                    if !ll {
                        post(msg, events, index, Some(M::Go), two_seconds(cx), Branch::MsgGo);
                    }
                }
                car.race.pit_request = false;
            } else if d_now < last_part {
                if !finished {
                    post(msg, events, index, Some(M::SpeedLimited), 0, Branch::MsgSpeedLimit);
                }
            } else if !ll {
                if p.full_throttle {
                    post(msg, events, index, Some(M::Ready), 0, Branch::MsgReady);
                } else {
                    post(msg, events, index, Some(M::FullThrottle), 0, Branch::MsgFullThrottle);
                }
            }
        }
        _ => {
            if !ctl_ai {
                if v.ground.in_pit_lane && crossing(nd[1].distance.0) {
                    reach(Branch::PlayerEntersPit);
                    set_state(v, cx, car, RaceState::PitEntry, events, index);
                }
                return out;
            }
            if v.ground.in_pit_lane && v.contacts.wall_result != 0 && d_now < ln {
                reach(Branch::PitLaneWallRecovery);
                set_state(v, cx, car, RaceState::PitEntry, events, index);
                car.state.recovery = Recovery::Recover;
                return out;
            }
            if !car.race.pit_request || ll {
                return out;
            }
            if crossing(nd[0].distance.0) && !p.way_in_taken {
                set_state(v, cx, car, RaceState::PitEntry, events, index);
            }
        }
    }
    out
}
