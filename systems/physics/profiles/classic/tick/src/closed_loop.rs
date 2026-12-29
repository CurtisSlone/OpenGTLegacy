//! The closed loop's hooks: everything typed. The course locator is the typed course's
//! ([`crate::course::TypedCourseLocator`]), the pad path is [`crate::input`] fed with the frame's
//! [`PadCommand`] (the input stream: a pad, a replay stream or a ghost stream), the physics stages are the typed
//! classic ones, and no stage is left to the hooks.

use crate::World;
use crate::ai::systems::PadControls;
use crate::components::car::ControlSource;
use crate::course::TypedCourseLocator;
use race::ids::CarIndex;
use crate::input::PadCommand;
use crate::course::CourseLocator;
use crate::run::TickHooks;
use crate::schedule::TickStage;
use classic_core::units::{Classic, CourseDistanceQ};

/// The closed loop's hooks: the players' records of this frame (set by the frame driver before each frame):
/// `command` drives player 1's car (driver kind 2, `PlayerId(0)`), `command2` player 2's (driver kind 3, the
/// two-player battle: GT2's `8003C1FC` reads the second pad object, ctx+0x28+0xB0, for it).
///
/// WORLD-120: a frame driver that samples the pads once per world tick (a modern world at 120 Hz runs 4 world ticks
/// per 30 Hz frame) puts the samples in `tick_commands` (`tick_count` of them, players 1 and 2); world tick `k` of
/// `n` then reads sample `k x tick_count / n`. With `tick_count` 0 every world tick reads `command` / `command2`
/// (GT2's one record a frame: the card streams, the port, the disc's demos).
#[derive(Clone, Copy, Debug, Default)]
pub struct ClosedLoop {
    pub command: PadCommand,
    pub command2: PadCommand,
    /// Players 3 and 4 (split screen).
    pub more: [PadCommand; 2],
    /// The ghost's record of this frame (a rally's opponent: driver kind Ghost, its recorded run's input).
    pub ghost: PadCommand,
    pub tick_commands: [[PadCommand; 2]; MAX_TICK_SAMPLES],
    pub tick_count: u8,
    /// The frame's own records, kept while a world tick's sample is in `command` / `command2`.
    frame_commands: [PadCommand; 2],
}

/// The most pad samples a frame hands the world (one per world tick at 120 Hz).
pub const MAX_TICK_SAMPLES: usize = 4;

impl ClosedLoop {
    /// The record of the player who drives `car`.
    fn command_for(&self, w: &World<Classic>, car: CarIndex) -> PadCommand {
        match w.cars.entrant.rows[car.0 as usize].source {
            ControlSource::Player(p) | ControlSource::Replay(p) if p.0 == 1 => self.command2,
            ControlSource::Player(p) if (2..4).contains(&p.0) => self.more[usize::from(p.0) - 2],
            ControlSource::Ghost => self.ghost,
            _ => self.command,
        }
    }
}

impl CourseLocator for ClosedLoop {
    fn course_distance(&mut self, world: &World<Classic>, car: CarIndex) -> CourseDistanceQ {
        TypedCourseLocator::distance(world, car)
    }
}

fn player_code(w: &World<Classic>, car: CarIndex) -> bool {
    matches!(
        w.cars.entrant.rows[car.0 as usize].source,
        ControlSource::Player(_) | ControlSource::Replay(_) | ControlSource::Ghost
    )
}

impl PadControls for ClosedLoop {
    fn pad_controls(&mut self, car: CarIndex, w: &mut World<Classic>) {
        if player_code(w, car) {
            let cmd = self.command_for(w, car);
            crate::input::player_stage(w, car.0 as usize, &cmd, false);
        }
    }

    fn pad_display(&mut self, car: CarIndex, w: &mut World<Classic>) {
        if player_code(w, car) {
            let cmd = self.command_for(w, car);
            crate::input::player_stage(w, car.0 as usize, &cmd, true);
        }
    }
}

impl TickHooks for ClosedLoop {
    /// Nothing is left untyped in the closed loop (T14's render pose and the emitter feed no simulated datum).
    fn untyped(&mut self, _stage: TickStage, _world: &mut World<Classic>) {}

    fn typed_physics(&self) -> bool {
        true
    }

    fn sub_tick(&mut self, index: u8, world: &World<Classic>) {
        if index == 0 {
            self.frame_commands = [self.command, self.command2];
        }
        let m = self.tick_count.min(MAX_TICK_SAMPLES as u8) as usize;
        if m == 0 {
            [self.command, self.command2] = self.frame_commands;
            return;
        }
        let n = world.race.sub.count.max(1) as usize;
        let k = (index as usize * m / n).min(m - 1);
        [self.command, self.command2] = self.tick_commands[k];
    }
}

impl ClosedLoop {
    /// After the frame's tick: `command` / `command2` back to the frame's records.
    pub fn end_frame(&mut self) {
        if self.tick_count != 0 {
            [self.command, self.command2] = self.frame_commands;
        }
    }
}
