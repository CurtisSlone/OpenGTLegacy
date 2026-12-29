//! The race flow's car components: where the car is along the course, its lap state, its finish, its license
//! test, its race state, its HUD state and HUD message. Moved from the Classic profile's components at step 4a, as
//! they were.

use classic_core::units::{Mph100, RaceTimeMs, UnitSystem};

/// Where the car is along the course. Writer: `RaceFlow` (T12, stage G `8003CDE8`). GT2: car+0x630 course
/// distance, +0x62C section hint is the probe's (CAR.RACE).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CourseProgress<U: UnitSystem> {
    pub distance: U::CourseDistance,
}

/// One car's lap state. Writer: `RaceFlow` (T12 lap lines `8003C6B8`; penalties
/// arrive as events from `Dynamics` and `RoadProbe`, H12-style cross writes resolved). GT2: car+0x634 lap, +0x6DC
/// sector, +0x7AC line time, +0x724 lap top speed, +0x726 penalty, +0x728 finish, +0x24 finish time, the
/// backward-over-the-line flag.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LapProgress {
    /// 0 on the grid, 1 after the first crossing (the lap being driven), laps + 1 after the finish line.
    pub lap: i16,
    /// The next sector line (0 after each lap line).
    pub sector: u8,
    /// The time of the last lap line (ms; lap 1 starts at 0 = GO, quirk R3).
    pub line_time: RaceTimeMs,
    /// Moved backward along the course this tick (car+0x7B9 bit 0).
    pub wrong_way: bool,
    /// Crossed the lap line backward; the next forward crossing only clears it (car+0x7B9 bit 1).
    pub backward_over_line: bool,
    pub lap_top_speed: Mph100,
    /// car+0x726: the lap's penalty (one per lap; cleared at the lap line). Set by the fold of the tick's
    /// `PenaltyRaised` events at T12.
    pub penalty: Penalty,
    /// car+0x727: ticks with every wheel off the road this lap (the course cut's counter, race kinds 3 and 6; 255 =
    /// all four wheels out of bounds); the probe's count arrives as `OffCourse` and is folded with the penalties,
    /// the lap line clears it. (moved from `Ground`.)
    pub off_course_ticks: u8,
    pub finish: FinishState,
    pub finish_time: Option<RaceTimeMs>,
}

/// car+0x728: 0 racing, 1 finished this tick, 2 finished and ranked (frozen in the order).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FinishState {
    #[default]
    Racing,
    JustFinished,
    Ranked,
}

/// The current lap's penalty flag (license and time-trial kinds only). GT2 car+0x726: 1 a hard hit,
/// 2 a course cut ("Pit-lane flag and course cut").
/// The lap line resets it (except Machine Test kind 9). (the values are named.)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Penalty {
    #[default]
    None,
    HardHit,
    CourseCut,
}

/// A license test's state for this car (car+0x77D state, +0x782 result, +0x788 time). Writer:
/// `RaceFlow` (T13 license checks, kind 3: [`crate::licence`]). (typed; was
/// a placeholder `u8`.)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LicenceStatus {
    /// 0: the test runs (time 99:59:59.999).
    #[default]
    Running,
    /// 1: passed (result 1) with the run's time.
    Passed { time: classic_core::units::RaceTimeMs },
    /// 2: failed (result 3 overshoot, 4 off course, 5 crash; no time).
    Failed(crate::licence::LicenceFail),
}

/// Race state of a car (car+0x7B2; written only by `8003692C`). Writer: `Ai` (T12 race state and
/// pit step, `80036C50`, which also applies the finish from [`LapProgress`]). Gates physics paths (H12).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RaceState {
    #[default]
    Racing = 0,
    CoolDown = 1,
    PitEntry = 2,
    PitLane = 3,
    PitExit = 4,
    FinishStop = 5,
    Stop = 6,
    Parked = 7,
}

/// Race state plus the pit bookkeeping. Writer: `Ai` (T5: the pit timer's countdown before the drivers and the finish
/// stop's park; T12: the race-state and pit step). GT2: car+0x7B2, +0x7BA pit timer (ticks; GT2 counts it down in
/// stage A's first loop, `8003E070`), +0x6DE pit box node, car+0x7B9 bit 3 (the pit request).
/// (`flags: u8` is split by writer: bit 3 `pit_request` here, bit 2 the tires'
/// `TireState::low_grip`, bit 4 the probe's `Ground::in_pit_lane` (the Classic profile's components),
/// bits 0-1 the race flow's [`LapProgress`].)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CarRaceState {
    pub state: RaceState,
    pub pit_timer: u16,
    /// Pit-lane node of the car's box (classic: 8 - car index, a six-car assumption).
    pub pit_box_node: u8,
    /// The car wants (or is on) a pit stop (car+0x7B9 bit 3): set by the tires' wear step for an AI car with a worn
    /// tire and by the race-state step at pit entry, cleared at the pit exit.
    pub pit_request: bool,
}

/// Per-car HUD state. Writer: `Hud` (frame step F8: it folds the race-flow events of the tick into the banners, then
/// counts the timers down; race-start tacho set-up). GT2: CAR.HUD car+0x880..+0x8AA tacho, +0xA8C..+0xAA0 the
/// banners. The classic values are kept
/// for the HUD fixture only. (The banners are named fields; GT2 writes them from the
/// lap record inside stage G, the typed HUD takes them from the events at F8, which gives the same values at the
/// frame's end and keeps one writer.)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HudCar {
    pub tacho: [i16; 6],
    /// The lap / split time banner (car+0xA8C penalty, +0xA8E timer, +0xA94 time).
    pub lap_banner: LapBanner,
    /// The gap / split-difference banner (car+0xA90 timer, +0xA9C reference, +0xAA0 gap).
    pub gap_banner: GapBanner,
    /// The penalty banner timer (car+0xA92; set to 120 by `800156B8` on a penalty, counts down per frame).
    pub penalty_timer: u16,
    /// The penalty banner's kind (car+0xA8D: 1 hard hit, 2 course cut; `800156B8`).
    pub penalty_kind: u8,
}

/// The lap or split time shown for 4 s (120 frames).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LapBanner {
    /// The time shown had a penalty.
    pub penalty: bool,
    /// Frames left (counts down once a frame while 1..0x7FFF).
    pub timer: u16,
    /// ms (GT2 s32).
    pub time: i32,
}

/// The gap to the line's first car (race kinds 2, 4, 11: car 0; two-player: both), or a time trial's reference.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GapBanner {
    pub timer: u16,
    /// Reference (best) time, ms, or 0 / -1.
    pub reference: i32,
    /// Gap or split difference, ms.
    pub gap: i32,
}

/// The HUD message slot of a car (wrong way, race-state messages, penalty). Writer: `RaceFlow` (T12), with other
/// writers' messages arriving as events; GT2: car+0x790 kind / +0x791 priority (all writers and priorities: gap
/// G11). A message is written when its priority is non-zero or the current priority is 0.
/// (`arg` renamed `priority`, which is what car+0x791 is.)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HudMessage {
    pub kind: u8,
    pub priority: u8,
}

/// The HUD messages (car+0x790 codes 1..12).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HudMessageCode {
    WrongWay = 1,
    WarningWrongWay,
    WarningDontGoBack,
    FullThrottle,
    Ready,
    Go,
    TooFastToStop,
    PitStopSkipped,
    NoNeedToPit,
    SpeedLimited,
    PitWork,
    ExitAhead,
}

impl HudMessageCode {
    pub fn from_code(c: u8) -> Option<HudMessageCode> {
        use HudMessageCode::*;
        Some(match c {
            1 => WrongWay,
            2 => WarningWrongWay,
            3 => WarningDontGoBack,
            4 => FullThrottle,
            5 => Ready,
            6 => Go,
            7 => TooFastToStop,
            8 => PitStopSkipped,
            9 => NoNeedToPit,
            10 => SpeedLimited,
            11 => PitWork,
            12 => ExitAhead,
            _ => return None,
        })
    }
}

// what a race saved in the middle keeps (`physics::kept`; a license's status is none of it: no test is saved)
mod kept {
    use super::*;
    use classic_core::units::Classic;
    use engine_storage::{keep, keep_words};

    keep!(CourseProgress<Classic> as CourseProgress { distance });
    keep!(LapProgress {
        lap, sector, line_time, wrong_way, backward_over_line, lap_top_speed, penalty, off_course_ticks, finish, finish_time
    });
    keep_words!(FinishState { Racing, JustFinished, Ranked });
    keep_words!(Penalty { None, HardHit, CourseCut });
    keep_words!(RaceState { Racing, CoolDown, PitEntry, PitLane, PitExit, FinishStop, Stop, Parked });
    keep!(CarRaceState { state, pit_timer, pit_box_node, pit_request });
    keep!(HudCar { tacho, lap_banner, gap_banner, penalty_timer, penalty_kind });
    keep!(LapBanner { penalty, timer, time });
    keep!(GapBanner { timer, reference, gap });
    keep!(HudMessage { kind, priority });
}
