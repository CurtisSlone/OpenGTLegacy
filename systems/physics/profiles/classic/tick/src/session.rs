//! A classic race run frame by frame (cut to what one car needs): the pad's
//! record for the frame, the race frame (hold, one tick, HUD timers, exit), the end. The game's Race state drives
//! it; the license demo gate runs a demo's stream through it to the end.

use super::closed_loop::ClosedLoop;
use super::input::PadCommand;
use super::frame::race_frame;
use race::drive::{FrameInput, FrameOutcome};
use race::pause::{Buttons, RacePad};
use race::resources::{DriveEnd, DrivePhase};
use super::world::World;
use classic_core::units::Classic;

/// The most frames a race runs (four hours at 30 frames a second), so a stuck run ends.
pub const MAX_FRAMES: u32 = 30 * 60 * 60 * 4;

/// One frame's input: the steering, pedal and button record the tick reads, and the race pad's held word (Start
/// 0x10000, Select 0x20000, the skip buttons 0x0A00).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameRecord {
    pub command: PadCommand,
    pub race_held: u32,
}

/// What one frame did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameStep {
    pub outcome: FrameOutcome,
    pub done: bool,
}

/// A race being run.
#[derive(Clone, Debug, Default)]
pub struct Runner {
    pub frames: u32,
    pub ticks: u32,
    pub end: Option<DriveEnd>,
    hooks: ClosedLoop,
    prev_held: u32,
    /// The ghost's recorded run, one command a tick from the race's first (a rally's opponent; empty: none).
    pub ghost: std::sync::Arc<[PadCommand]>,
    /// A license demonstration: player 1's recorded input, one command a tick from the race's first, in place of
    /// the pad's (the race pad's Start and skip stay the player's).
    pub demo: Option<std::sync::Arc<[PadCommand]>>,
}

// (a race saved in the middle has no ghost and no demonstration, and the hooks are set each frame)
engine_storage::keep!(Runner { frames, ticks, prev_held; skip end, hooks, ghost, demo });

impl Runner {
    pub fn new() -> Runner {
        Runner::default()
    }

    /// In the finish sequence (the idle pad presses a skip button every other frame so the drive ends).
    pub fn finishing(w: &World<Classic>) -> bool {
        w.race.phase == DrivePhase::Finishing
    }

    /// The record of an idle pad: nothing held, except a skip press every other frame in the finish sequence.
    pub fn idle(&self, w: &World<Classic>) -> FrameRecord {
        let skip = Runner::finishing(w) && self.frames.is_multiple_of(2);
        FrameRecord {
            command: PadCommand::default(),
            race_held: if skip { Buttons::FINISH_SKIP.0 & 0x0800 } else { 0 },
        }
    }

    /// One frame.
    pub fn frame(&mut self, w: &mut World<Classic>, rec: FrameRecord) -> FrameStep {
        self.frame_of(w, rec, &[])
    }

    /// One frame of a race with several players: player 1's record with everyone's race buttons, and the controls of
    /// players 2 to 4.
    pub fn frame_of(&mut self, w: &mut World<Classic>, rec: FrameRecord, others: &[PadCommand]) -> FrameStep {
        self.hooks.tick_count = 0;
        let other = |k: usize| others.get(k).copied().unwrap_or_default();
        self.hooks.command2 = other(0);
        self.hooks.more = [other(1), other(2)];
        self.hooks.command = match &self.demo {
            Some(d) => d.get(self.ticks as usize).copied().unwrap_or_default(),
            None => rec.command,
        };
        // (past its run's end the ghost gets no input)
        self.hooks.ghost = self.ghost.get(self.ticks as usize).copied().unwrap_or_default();
        let pad = RacePad {
            held: Buttons(rec.race_held),
            pressed: Buttons(rec.race_held & !self.prev_held),
            connected: true,
        };
        self.prev_held = rec.race_held;
        let fo = race_frame(
            w,
            &FrameInput {
                pad,
                exit_request: None,
            },
            &mut self.hooks,
            None,
        );
        self.hooks.end_frame();
        self.frames += 1;
        if fo.ticked {
            self.ticks += 1;
        }
        w.events.events.clear();
        let mut done = false;
        if let Some(e) = fo.ended {
            self.end = Some(e);
            done = true;
        }
        if self.frames >= MAX_FRAMES {
            done = true;
        }
        FrameStep { outcome: fo, done }
    }
}

/// A license demo's input stream as frame records: one per tick, then an idle frame.
pub fn demo_stream(records: &[PadCommand]) -> Vec<FrameRecord> {
    let mut v: Vec<FrameRecord> = records
        .iter()
        .map(|&command| FrameRecord { command, race_held: 0 })
        .collect();
    v.push(FrameRecord::default());
    v
}

/// Runs a stream to the race's end (past the stream the pad is idle).
pub fn run(w: &mut World<Classic>, stream: &[FrameRecord]) -> Runner {
    let mut r = Runner::new();
    let mut next = 0usize;
    loop {
        let rec = match stream.get(next) {
            Some(f) => {
                next += 1;
                *f
            }
            None => r.idle(w),
        };
        if r.frame(w, rec).done {
            break;
        }
    }
    r
}
