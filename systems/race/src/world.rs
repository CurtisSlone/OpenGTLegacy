//! What the race flow works on: its own state in a profile's world, lent as one [`Flow`], and the few things it
//! reads of a car's physics, given by the profile through [`RaceWorld`].
//!
//! The race flow's data still lives in the profile's world (the Classic profile's cars and race tables, whose
//! dump and saved races keep it where it was); the rules are this crate's. A stage takes the world as a
//! [`RaceWorld`], borrows the race flow's part with [`RaceWorld::flow`] and asks the profile for the rest, so the
//! stages run at the profile's own points of its tick (the Classic profile: GT2's frame head, T11's tail, T12,
//! T13, T15 and the frame's tail).

use crate::components::{CarRaceState, CourseProgress, HudCar, HudMessage, LapProgress, LicenceStatus, RaceState};
use crate::events::EventQueue;
use crate::ids::{CarIndex, PlayerId};
use crate::resources::{
    Countdown, CourseTiming, DriveEnd, DrivePhase, EventRules, FinishSequence, HudFrameCounter, LapRecord, PauseState,
    RaceClock, RaceHold, RaceKind, RaceResult, ReplayMode, RunningOrder, SectorBoards, TickRate,
};
use crate::rolling::Rolling;
use classic_core::units::{Classic, ClockUnits, Fields, Mph100, RaceTimeMs, SpeedQ12};

/// What the race flow reads of the race's set-up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Setup {
    pub kind: RaceKind,
    /// 0 in the file means 100 ([`Setup::lap_limit`]).
    pub laps: u16,
    /// Video fields per race frame (2 in every set-up GT2 builds).
    pub fields_per_frame: Fields,
}

impl Setup {
    /// The laps that finish the race (0 in the set-up means 100).
    pub const fn lap_limit(&self) -> u16 {
        if self.laps == 0 { 100 } else { self.laps }
    }
}

/// The race flow's state in a world, lent for one step: each car's rows and the race's resources it writes, and
/// what it reads of the set-up.
pub struct Flow<'a> {
    /// Cars in the race.
    pub cars: usize,
    pub laps: &'a mut Vec<LapProgress>,
    pub progress: &'a mut Vec<CourseProgress<Classic>>,
    pub licence: &'a mut Vec<LicenceStatus>,
    pub race_state: &'a mut Vec<CarRaceState>,
    pub hud: &'a mut Vec<HudCar>,
    pub hud_message: &'a mut Vec<HudMessage>,
    pub clock: &'a mut RaceClock,
    pub hold: &'a mut RaceHold,
    pub countdown: &'a mut Countdown,
    pub finish: &'a mut FinishSequence,
    pub pause: &'a mut PauseState,
    pub order: &'a mut RunningOrder,
    pub boards: &'a mut SectorBoards,
    pub result: &'a mut RaceResult,
    pub hud_frames: &'a mut HudFrameCounter,
    pub phase: &'a mut DrivePhase,
    pub exit: &'a mut Option<DriveEnd>,
    pub session_best_lap: &'a mut Option<RaceTimeMs>,
    pub session_record: &'a mut Option<LapRecord>,
    pub new_record: &'a mut u8,
    /// The field on its way to a rolling start's line (None: a race from its grid, and every race once all are
    /// over the line).
    pub rolling: Option<&'a mut Rolling>,
    pub events: &'a mut EventQueue<Classic>,
    pub setup: Setup,
    pub rules: &'a EventRules,
    pub timing: &'a CourseTiming<Classic>,
    pub replay: ReplayMode,
    /// The length of a race by the clock that is not GT2's 2 hours (None: GT2's rule).
    pub time_limit: Option<ClockUnits>,
    /// The rate of the world tick that runs now (30 in classic; the line fractions and the clock step use it).
    pub rate: TickRate,
    /// The local players' cars are 0 to `players` - 1.
    pub players: u8,
}

/// Who drives a car, as the race flow reads it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Seat {
    /// The human player whose lap table and result the car feeds (live or in the replay of the drive).
    pub player: Option<PlayerId>,
    /// Driven by the computer (an opponent, or a player's car on autopilot).
    pub ai_controlled: bool,
}

/// What the race flow reads of a car's motion this tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CarMotion {
    /// The speedometer (the lap's top speed, the next lap's start).
    pub speedometer: Mph100,
    /// The forward and sideways speed (the wrong-way flag).
    pub speed: SpeedQ12,
    pub lateral_speed: SpeedQ12,
    /// A wall or car contact this tick.
    pub contact: bool,
}

/// A profile's world as the race flow's stages take it.
pub trait RaceWorld {
    /// The race flow's state, lent.
    fn flow(&mut self) -> Flow<'_>;
    /// Who drives car `i`.
    fn seat(&self, i: usize) -> Seat;
    /// Car `i`'s motion this tick.
    fn motion(&self, i: usize) -> CarMotion;
    /// A license test's stop box: car `i`'s velocity (the norm's units) and its wheels off the paved road.
    fn stop_motion(&self, i: usize) -> ([i32; 3], u8);
    /// A license test ended for `car`: the profile puts it in `state` (the computer driver's race state step).
    fn licence_ended(&mut self, car: CarIndex, state: RaceState);
    /// The autopilot of car `i` set to `on` (a rolling start's car over the line).
    fn set_autopilot(&mut self, i: usize, on: bool);
}
