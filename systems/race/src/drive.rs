//! The drive: race init's race-flow part and the classic race frame's race flow (`8001584C`, `80015B64`),
//! with the drive's phases as a state machine (State pattern). The frame is the profile's: it calls
//! [`frame_head`], then (when the head lets the tick run) its own frame step and tick, then [`frame_tail`].
//!
//! ```text
//!   Holding --hold reaches 0--> Racing --player's finish--> Finishing --sequence ends--> Ended(Finished)
//!   any phase --exit (pause menu Exit, replay over, demo Start)--> Ended(..)
//! ```
//! Pause is orthogonal: a paused frame runs the pause menu only.

use crate::components::LapProgress;
use crate::events::Event;
use crate::hud;
use crate::pause::Buttons;
use crate::pause::{FrameHead, MenuOutcome, RacePad};
use crate::resources::{
    Countdown, DriveEnd, DrivePhase, FinishSequence, LapTable, PauseState, RaceClock, ReplayMode, RunningOrder,
    SectorBoards,
};
use crate::timers::{CountdownCue, SequenceStep, SkipPad};
use crate::world::Flow;
use classic_core::units::{ClockUnits, Fields, Mph100};

/// What moves the drive between phases.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriveSignal {
    HoldOver,
    PlayerFinished,
    End(DriveEnd),
}

impl DrivePhase {
    /// The transition table.
    pub fn next(self, s: DriveSignal) -> DrivePhase {
        match (self, s) {
            (DrivePhase::Ended(e), _) => DrivePhase::Ended(e),
            (_, DriveSignal::End(e)) => DrivePhase::Ended(e),
            (DrivePhase::Holding, DriveSignal::HoldOver) => DrivePhase::Racing,
            (DrivePhase::Holding | DrivePhase::Racing, DriveSignal::PlayerFinished) => DrivePhase::Finishing,
            (p, _) => p,
        }
    }
}

/// Race init, the race flow's part (`8001523C` timing `8003C3A0`, order `8003C1AC`, HUD `8002E33C`): the hold is
/// the caller's (180 / 120 / 0 fields, raised to the start jingle's length by the music step: borrowed until the
/// sound-bank reader gives the jingle's length). Cars, course and progress must be in place.
pub fn race_init(w: &mut Flow<'_>, hold: Fields) {
    let n = w.cars;
    let setup = w.setup;
    *w.clock = RaceClock {
        units: ClockUnits(0),
        time_limit_armed: setup.kind.has_time_limit() && setup.laps == 99,
        first_crossing_timed: false,
    };
    w.hold.fields_left = hold;
    w.hold.jingle_timer = Fields(0);
    *w.countdown = Countdown::start(hold);
    *w.finish = FinishSequence::default();
    *w.boards = SectorBoards::default();
    // the lap and the next sector line come from the cars' placement (80033330), and so does a rolling start's lap
    // top speed (800330C8 writes car+0x724 in the car loop; GT2's first tick starts with it: LICENCE-FIX, the
    // dirt demos' captures); the rest of the lap state clears
    let placed: Vec<(i16, u8, Mph100)> = (0..n)
        .map(|i| {
            w.laps
                .get(i)
                .map_or((0, 0, Mph100(0)), |l| (l.lap, l.sector, l.lap_top_speed))
        })
        .collect();
    *w.laps = placed
        .into_iter()
        .map(|(lap, sector, lap_top_speed)| LapProgress {
            lap,
            sector,
            lap_top_speed,
            ..LapProgress::default()
        })
        .collect();
    *w.order = RunningOrder::start(n);
    w.order.sort(w.laps, w.progress);
    *w.pause = PauseState {
        hud_hidden: w.pause.hud_hidden,
        ..Default::default()
    };
    *w.exit = None;
    *w.phase = if hold.0 > 0 {
        DrivePhase::Holding
    } else {
        DrivePhase::Racing
    };
    // lap tables and the result: cleared, except in the replay of the drive (it shows the drive's)
    if w.replay == ReplayMode::Live {
        let r = &mut *w.result;
        r.place = None;
        r.total = None;
        for t in r.lap_tables.iter_mut() {
            *t = LapTable::cleared();
        }
        // the license result kind reads -1 when cleared
        r.licence_result = u8::MAX;
    }
}

/// One frame's input.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameInput {
    pub pad: RacePad,
    /// An exit asked for before the frame by something outside the race frame (the replay stream's end; the
    /// port's Track Select, a debug feature that writes the exit code from its view step).
    pub exit_request: Option<DriveEnd>,
}

/// What one frame did (for observers and the fixture).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameOutcome {
    pub head: Option<FrameHead>,
    pub ticked: bool,
    pub cue: Option<CountdownCue>,
    pub pause_left: bool,
    pub ended: Option<DriveEnd>,
}

/// The classic race frame's head (CLASSIC_FRAME's race-flow steps before the tick): an exit asked for, the frame
/// head and pause, the race hold and jingle timer (F4). True: the frame goes on to the profile's frame step and its
/// tick, then [`frame_tail`]; false: the frame is over (`out` says how). The motors stop while the pause menu runs:
/// the profile's, on [`FrameHead::Paused`].
pub fn frame_head(w: &mut Flow<'_>, input: &FrameInput, out: &mut FrameOutcome) -> bool {
    if let Some(e) = input.exit_request {
        *w.exit = Some(e);
    }
    let pad = input.pad;
    let head = w.pause.frame_head(&pad, w.replay, w.finish);
    out.head = Some(head);
    match head {
        FrameHead::DemoEnd => {
            end(w, DriveEnd::DemoStart, out);
            return false;
        }
        FrameHead::Paused => {
            match w.pause.menu(&pad) {
                MenuOutcome::Continue => {
                    out.pause_left = true;
                    w.events.push(Event::PauseLeft);
                }
                MenuOutcome::Exit => *w.exit = Some(DriveEnd::Quit),
                MenuOutcome::Stay => {}
            }
            if let Some(e) = *w.exit {
                end(w, e, out);
            }
            return false;
        }
        FrameHead::PauseEntered => w.events.push(Event::PauseEntered),
        FrameHead::Run => {}
    }
    // F4: race hold and jingle timer
    let fpf = w.setup.fields_per_frame;
    let was_holding = w.hold.holding();
    w.hold.frame(fpf);
    if was_holding && !w.hold.holding() {
        *w.phase = w.phase.next(DriveSignal::HoldOver);
    }
    true
}

/// The classic race frame's tail, after the tick (F8, F9): the HUD (the tick's events from `first_event` on into
/// the banners, then the timers), the countdown, the finish sequence, the exit check.
pub fn frame_tail(w: &mut Flow<'_>, input: &FrameInput, first_event: usize, out: &mut FrameOutcome) {
    let pad = input.pad;
    out.ticked = true;
    // F8: HUD (the tick's events into the banners, then the timers), countdown, finish sequence
    let kind = w.setup.kind;
    for e in &w.events.events[first_event..] {
        hud::fold(w.hud, kind, e);
        // the player's finish, or a license test's end that started the finish sequence (800156EC)
        if matches!(e, Event::PlayerFinished { .. })
            || (matches!(e, Event::LicenceCheck { .. }) && w.finish.frames.is_some())
        {
            *w.phase = w.phase.next(DriveSignal::PlayerFinished);
        }
    }
    hud::frame(w.hud, w.hud_frames, w.clock.units);
    out.cue = w.countdown.frame(w.setup.fields_per_frame);
    match out.cue {
        Some(CountdownCue::Beep) => w.events.push(Event::CountdownBeep),
        Some(CountdownCue::Go) => w.events.push(Event::Go),
        None => {}
    }
    let skip = SkipPad {
        held: pad.held.any(Buttons::FINISH_SKIP),
        pressed: pad.pressed.any(Buttons::FINISH_SKIP),
    };
    if w.finish.frame(kind, skip, w.result.licence_result) == SequenceStep::End {
        end(w, DriveEnd::Finished, out);
        return;
    }
    // F9: exit check
    if let Some(e) = *w.exit {
        crate::marks::reach(crate::marks::Branch::ExitCodeEnds);
        end(w, e, out);
    }
}

fn end(w: &mut Flow<'_>, e: DriveEnd, out: &mut FrameOutcome) {
    *w.phase = w.phase.next(DriveSignal::End(e));
    w.events.push(Event::DriveEnded(e));
    out.ended = Some(e);
}

#[cfg(test)]
mod tests;
