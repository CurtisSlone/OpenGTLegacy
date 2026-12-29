//! The classic race frame (`8001584C`, `80015B64`; CLASSIC_FRAME): the race flow's frame head
//! (pause, the race hold), the smoke's frame step, one tick, the race flow's frame tail (the HUD and timers, the
//! countdown, the finish sequence, the exit check). Draw, camera and sound are outside it. The race flow's steps are
//! the race crate's (`race::drive`); their order around the tick is GT2's.

use crate::run::{TickHooks, WriteCheck, run_classic_tick};
use crate::world::World;
use classic_core::units::Classic;
use race::drive::{FrameInput, FrameOutcome, frame_head, frame_tail};
use race::pause::FrameHead;
use race::world::RaceWorld;

/// One classic race frame.
pub fn race_frame<H: TickHooks>(
    w: &mut World<Classic>,
    input: &FrameInput,
    hooks: &mut H,
    check: Option<&mut WriteCheck>,
) -> FrameOutcome {
    let mut out = FrameOutcome::default();
    let runs = frame_head(&mut w.flow(), input, &mut out);
    if out.head == Some(FrameHead::Paused) {
        // the motors stop while the pause menu runs (the keep-alive word stays): GT2's pad words read 0 in every
        // paused frame of the red05357 reference, the confirm frame included
        for p in &mut w.race.pad_rumble {
            p.jog = 0;
            p.big = 0;
            p.small = 0;
        }
    }
    if !runs {
        return out;
    }
    // F5: the smoke puffs age (80016904, after the hold step, before the tick)
    crate::physics::classic::smoke_frame_step(w);
    // F6: the tick
    let first_event = w.events.events.len();
    run_classic_tick(w, hooks, check);
    frame_tail(&mut w.flow(), input, first_event, &mut out);
    out
}
