//! The race flow's resources: the race kind and the event's rules (written before the drive), the clock, the hold,
//! the countdown, the finish sequence, the phase and pause, the running order, the boards, the course's timing lines,
//! the result and lap tables, the HUD's frame counter. Moved from the Classic profile's resources at step 4a, as they
//! were.

use crate::ids::{CarIndex, Place};
use classic_core::units::{ClockUnits, Fields, RaceTimeMs, UnitSystem};

/// Race kinds, set-up+0xA.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RaceKind {
    TwoPlayer,
    TestRun,
    Race,
    Licence,
    ArcadeRace,
    TimeTrial,
    MachineTest(MachineTest),
    RallyPreRace,
    Rally,
    Spectate,
    /// Kind 5: no builder on either disc's code paths seen so far; named only by the finish board's kind list.
    /// Kept so every set-up value has a variant.
    Unnamed5,
}

impl RaceKind {
    /// The classic set-up value (set-up +0xA). Not an address: the kind's identity in GT2's data, used by the
    /// Classic profile's schedule (`Gate::Kinds`) and by the fixtures' adapter.
    pub const fn code(self) -> u8 {
        match self {
            RaceKind::TwoPlayer => 0,
            RaceKind::TestRun => 1,
            RaceKind::Race => 2,
            RaceKind::Licence => 3,
            RaceKind::ArcadeRace => 4,
            RaceKind::Unnamed5 => 5,
            RaceKind::TimeTrial => 6,
            RaceKind::MachineTest(MachineTest::M400) => 7,
            RaceKind::MachineTest(MachineTest::M1000) => 8,
            RaceKind::MachineTest(MachineTest::TopSpeed) => 9,
            RaceKind::RallyPreRace => 10,
            RaceKind::Rally => 11,
            RaceKind::Spectate => 12,
        }
    }

    /// The kind for a classic set-up value (`None`: no such kind).
    pub const fn from_code(code: u8) -> Option<RaceKind> {
        Some(match code {
            0 => RaceKind::TwoPlayer,
            1 => RaceKind::TestRun,
            2 => RaceKind::Race,
            3 => RaceKind::Licence,
            4 => RaceKind::ArcadeRace,
            5 => RaceKind::Unnamed5,
            6 => RaceKind::TimeTrial,
            7 => RaceKind::MachineTest(MachineTest::M400),
            8 => RaceKind::MachineTest(MachineTest::M1000),
            9 => RaceKind::MachineTest(MachineTest::TopSpeed),
            10 => RaceKind::RallyPreRace,
            11 => RaceKind::Rally,
            12 => RaceKind::Spectate,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MachineTest {
    M400,
    M1000,
    TopSpeed,
}

impl MachineTest {
    pub const ALL: [MachineTest; 3] = [MachineTest::M400, MachineTest::M1000, MachineTest::TopSpeed];

    /// The test's record in GT2's race database.
    pub const fn event_id(self) -> &'static str {
        match self {
            MachineTest::M400 => "G400",
            MachineTest::M1000 => "G1000",
            MachineTest::TopSpeed => "GMAX",
        }
    }
}

/// The tick rate (classic: 30 Hz in every set-up GT2 builds, the 60 Hz path unseen). Modern: free.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TickRate(pub u16);

impl TickRate {
    /// The classic tick length, s 16.16 (GT2 `801C7FC4`: 65536 / rate: 2184 at 30 Hz, 1092 at 60 Hz).
    pub const fn classic_dt(self) -> i32 {
        65536 / self.0 as i32
    }
    pub const CLASSIC: TickRate = TickRate(30);
    /// The unseen 60 Hz path (set-up +8 == 1).
    pub const CLASSIC_60: TickRate = TickRate(60);
}

/// The event's rule bytes, typed (set-up rules, 64 bytes; +0x44..+0x83).
/// Writer: `Setup`. Every byte of the record's rules has a field (the start, laps,
/// test kind, license, stop box, targets, near-miss limit, rally flag, eligible list and drivetrain rule were
/// added; `gt2_events::rules` reads and writes the 64 bytes losslessly).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EventRules {
    /// rules[0]: the start speed in km/h; 0 = a standing start.
    pub start_speed_kmh: u8,
    /// rules[1]: the laps (set-up +0xF; 255 = no lap count, the license point-to-point tests).
    pub laps: u8,
    /// rules[2]: the license test kind (2 stop box, 3 finish line, 5 laps; 0 in events).
    pub test_kind: u8,
    /// rules[3]: the license an entry needs (0 none, 1 B, 2 A, 3 IC, 4 IB, 5 IA, 6 S).
    pub licence_required: u8,
    /// Per drive class: AI front / rear grip % (AI cars only).
    pub ai_grip: [[u8; 2]; 4],
    pub ai_throttle_cap: [u8; 4],
    pub ai_brake_margin: [u8; 4],
    pub rubber_band: [u8; 9],
    pub tire_wear: [u8; 7],
    /// rules[36], [37]: the license stop box, from [0] x 10 m, [1] m long.
    pub stop_box: [u8; 2],
    /// rules[38], [39]: 0 in every record (the target reader's k = 0 slot).
    pub spare_38: [u8; 2],
    /// rules[40..47]: the license targets gold, silver, bronze, kids: (minutes x 100 + seconds, hundredths).
    pub licence_targets: [[u8; 2]; 4],
    /// rules[48]: the license near-miss limit.
    pub near_miss_limit: u8,
    /// rules[49]: rally (race type 10, dirt tires required); 1 on rallies (set on 8 license tests, not read there).
    pub rally: u8,
    /// rules[50]: the eligible-car list (1-based; 0 none).
    pub eligible_list: u8,
    /// rules[51]: the drivetrain an entry needs (0 none, 1 FF, 2 FR, 3 MR, 4 RR, 5 4WD).
    pub drivetrain: u8,
    /// Points by place (classic 8, 6, 4, 3, 2, 1) and prize money by place in credits (rules[52..63] x 100); Vec,
    /// not [_; 6].
    pub points: Vec<u8>,
    pub prizes: Vec<u32>,
}

/// The race clock, 1/3000 s; +100 a tick at 30 Hz unless the race hold runs (kind 6: also until car 0's first lap
/// line). Writer: `RaceFlow` (T13, after the lap lines: H8). GT2: RACE.CLOCK.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RaceClock {
    pub units: ClockUnits,
    /// The 2-hour limit is armed (99-lap races of kinds 2, 4, 12; set at race init). Past 2 h of clock every car
    /// finishes at its next lap line.
    /// GT2 stores no reached flag: it compares the clock each time.
    pub time_limit_armed: bool,
    /// The first lap-line crossing is timed (GT2 `80046E88`, the time trial's ghost clock; 0 in every capture).
    pub first_crossing_timed: bool,
}

/// The race hold: cars frozen, no collisions, lap lines or clock while > 0 (H11). Writer: `RaceFlow` (frame step
/// F4). GT2: ctx+0x20 (u16, fields) and the jingle timer ctx+0x22 (PI open question 12 settled).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RaceHold {
    pub fields_left: Fields,
    pub jingle_timer: Fields,
}

impl RaceHold {
    pub const fn holding(&self) -> bool {
        self.fields_left.0 > 0
    }
}

/// The countdown shown and beeped (hold + 240 fields; beeps at 420 / 360 / 300). Writer: `RaceFlow` (F8). GT2:
/// ctx+0x5D24.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Countdown {
    pub fields: Fields,
}

/// The finish sequence after the player's finish (~10.5 s; X / Start x3). Writer: `RaceFlow` (F8).
/// GT2: ctx+0x5D26 / +0x5D28.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FinishSequence {
    /// None until the player finishes (GT2: -1).
    pub frames: Option<i16>,
    /// The race-end badges' timer (GT2: ctx+0x5D28, -1 = off): 0 at finish frame 158 (race kinds with the results
    /// rows: 0, 2, 4, 5, 12), then one more per step, stop frames included, held at 256 (`8002A350`, `8002A358`).
    /// The results page (`8002A5DC`) zooms its two prompt badges by it.
    pub badge: Option<i16>,
}

/// The drive's phase (State pattern): hold on the grid, racing, the finish sequence after the
/// player's finish, ended. Pause is orthogonal ([`PauseState`]). Writer: `RaceFlow`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DrivePhase {
    /// The race hold runs: cars frozen, no collisions, lap lines or clock.
    #[default]
    Holding,
    Racing,
    /// After the player's finish (the finish sequence counts; the AI cars still drive).
    Finishing,
    Ended(DriveEnd),
}

/// Pause (Start or a lost pad; not after the finish). While paused nothing ticks and no frame timer runs.
/// Writer: `RaceFlow` (F2 / F3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PauseState {
    pub paused: bool,
    /// 0 Continue, 1 Exit.
    pub cursor: u8,
    /// The cursor's blink phase, 0..30; -1 right after a confirm (GT2 s8).
    pub blink: i8,
    pub hud_hidden: bool,
}

/// How a drive ended (GT2 exit code; RACE-FLOW 11 `DriveEnd`). Writer: `RaceFlow`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DriveEnd {
    #[default]
    Finished,
    Quit,
    ReplayOver,
    DemoStart,
}

/// The session machine (State pattern). Writer: `Session` (outside the drive).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionStep {
    Init,
    PreRace,
    Drive,
    AfterDrive,
    Replay,
    AfterRace,
    End,
}

/// Live drive, replay of it, or attract / Replay Theater (session mode 1). Writer: `Session`. GT2: ctx+0x1C replay
/// flag, the session's mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplayMode {
    Live,
    Replay,
    Attract,
}

/// The running order (insertion sort by (lap, distance) every tick; finished cars frozen once ranked). Writer:
/// `RaceFlow` (T15, stage J). GT2: RACE.RANK s8[6] + car+0x77C. Vec: any number of cars.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RunningOrder {
    pub order: Vec<CarIndex>,
    pub place: Vec<Place>,
    /// By car: not ranked yet (GT2's car+0x77C = 0: the time trial's replay before the order reset `8004262C`
    /// writes its place); `place` then holds 1 as a stand-in until the sort ranks the car, and the place byte is
    /// written back as 0. Empty: every car ranked.
    pub unranked: Vec<bool>,
}

/// The four sector boards (RACE-FLOW 11 `SectorBoards`). Writer: `RaceFlow` (T12).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SectorBoards {
    pub boards: [Board; 4],
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Board {
    /// The lap (0-based) the entries belong to; `None` before the first entry (GT2: -1).
    pub lap: Option<i16>,
    /// Line times, earliest first (unsigned order), with the car. Vec: no six-entry limit.
    pub times: Vec<(RaceTimeMs, CarIndex)>,
    /// How many entries have had their gap announced (GT2 keeps a count, not a flag).
    pub shown: usize,
}

/// The course's timing lines (RACE-FLOW 11 `CourseTiming`). Writer: `Setup` (course load).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CourseTiming<U: UnitSystem> {
    pub length: U::CourseDistance,
    pub sector_lines: Vec<U::CourseDistance>,
    pub point_to_point: bool,
    /// A dirt course (`.crsinfo` flag 4): AI table row 4, no AI steering clamp, no tire wear, the dirt analog
    /// steering rate.
    pub dirt: bool,
}

/// The race result, taken at the **player's** finish (place, total time, every car's points by its place at that
/// moment; R1). Writer: `RaceFlow`. Read by the career (Facade) after the result page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RaceResult {
    pub place: Option<Place>,
    pub total: Option<RaceTimeMs>,
    /// Points by car (index = car), taken at the player's finish (kinds 2 and 11).
    pub points: Vec<u8>,
    /// The players' lap tables (index = player; classic: players 1 and 2). (replaces
    /// `laps: Vec<LapEntry>`; GT2's table keeps the last ten laps with their splits, the best lap and the total.)
    pub lap_tables: Vec<LapTable>,
    /// The license result kind (license checks, round 2; read by the license finish sequence).
    pub licence_result: u8,
    /// The license run's time (save+0xC510; written with the result by `800156EC`, 99:59:59.999 after a fail).
    pub licence_time: Option<RaceTimeMs>,
    /// The championship's point totals by car (handed in by the session, the race's points added at the
    /// player's finish; kind 2 single races write them too).
    pub series_totals: Vec<u8>,
}

/// One player's lap table. Writer: `RaceFlow` (lap and split
/// events of player cars, not in replays).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LapTable {
    /// The place at the player's finish.
    pub place: Option<Place>,
    /// Laps recorded (caps at 999). A lap event whose lap number equals it is ignored.
    pub laps_recorded: u16,
    /// The last ten laps, oldest first.
    pub entries: Vec<LapRecord>,
    /// The lap number of the best lap (as GT2 stores it: the table's lap count when that lap was recorded).
    pub best_lap: i16,
    pub best: LapRecord,
    /// The lap being driven: its splits fill in as the sector lines pass.
    pub current: LapRecord,
    /// The race's total time at the player's finish.
    pub total: Option<RaceTimeMs>,
}

/// One lap of a lap table. `None` = GT2's -1 (no time, or a penalized lap: never a best lap).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LapRecord {
    pub time: Option<RaceTimeMs>,
    pub splits: [Option<RaceTimeMs>; 3],
    pub top_speed: classic_core::units::Mph100,
}

/// The HUD's frame counter (the running-clock dither; not random). Writer: `Hud`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HudFrameCounter(pub u8);

// what a race saved in the middle keeps (`physics::kept`)
mod kept {
    use super::*;
    use engine_storage::{keep, keep_inside, keep_words};

    // (whether the time limit is armed is the race's set-up)
    keep!(RaceClock { units, first_crossing_timed; skip time_limit_armed });
    keep!(RaceHold { fields_left, jingle_timer });
    keep!(Countdown { fields });
    keep!(FinishSequence { frames, badge });
    keep_words!(DrivePhase { Holding, Racing, Finishing, Ended(how: DriveEnd) });
    keep!(PauseState { paused, cursor, blink, hud_hidden });
    keep_words!(DriveEnd { Finished, Quit, ReplayOver, DemoStart });
    keep!(RunningOrder { order, place, unranked });
    keep!(SectorBoards { boards });
    keep!(Board { lap, times, shown });
    keep!(RaceResult { place, total, points, lap_tables, licence_result, licence_time, series_totals });
    keep!(LapTable { place, laps_recorded, entries, best_lap, best, current, total });
    keep!(LapRecord { time, splits, top_speed });
    keep_inside!(HudFrameCounter);
}
