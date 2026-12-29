//! Resources: world-wide state with one writer each. The race context, clock, set-up,
//! rules, tables and the random streams of GT2's globals, as owned values (no fixed addresses).

use classic_core::rng::ClassicRng;

use crate::ids::{CarId, CourseKey, EventId, GridSlot};
use classic_core::units::{Fields, UnitSystem};
use race::ids::CarIndex;
use race::resources::{RaceKind, TickRate};

// ---------------------------------------------------------------------------------------------------------
// Set-up (written before the drive; the race kind, the event's rules and the race flow's resources are the race
// crate's: `race::resources`)

/// WORLD-120: which world tick of GT2's tick runs now. A classic
/// world runs one world tick per GT2 tick (`count` 1, so every gate below is open and nothing changes); a modern
/// world at 120 Hz runs `count` = 4 world ticks per 30 Hz GT2 tick: the pad, the controls, the AI, the physics,
/// the race flow, the running order and the rubber band once per world tick, GT2's per-tick counters (the hit
/// timer, the pit timer, the HUD message priority, the scrape timer), the shared road probe and the once-a-tick presentation (T11's body
/// pose and emitter, T14) once per GT2 tick. Every value kept in tick units stays in GT2's 30 Hz ticks, so the port's
/// RAM, GT2's card formats and the shared readers see the units they always did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SubTick {
    pub index: u8,
    pub count: u8,
}

impl Default for SubTick {
    fn default() -> Self {
        SubTick { index: 0, count: 1 }
    }
}

impl SubTick {
    /// The GT2 tick's first world tick (GT2's once-a-tick counters run here).
    pub const fn first(self) -> bool {
        self.index == 0
    }
    /// The GT2 tick's last world tick (the once-a-tick presentation runs here).
    pub const fn last(self) -> bool {
        self.index + 1 >= self.count
    }
}

/// One entrant of the set-up (set-up +0x5C + 0xD0 i: +0x8C active, +0x8D grid slot, +0x8E driver kind).
/// A Vec of these replaces the six fixed entries (six-car assumption).
#[derive(Clone, Debug, PartialEq)]
pub struct EntrySetup {
    pub car: CarId,
    pub color: u8,
    pub grid: GridSlot,
    pub driver: DriverKind,
    /// The garage tune / opponent set-up the spec is built from (the car database crate's `Tune`; by value later).
    /// The event builders (`gt2-events`) hand it over as an index into their list of entry tunes.
    pub tune: TuneRef,
    /// Set-up entry +0x8F: 0 automatic, 1 manual (the player's choice; 0 for the AI).
    pub transmission: u8,
}

/// Set-up entry +0x8E: 1 AI, 2 ghost, 3 player 1, 4 player 2. Players 3 and 4 are the game's own (split screen; GT2 has
/// two).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriverKind {
    Ai,
    Ghost,
    Player1,
    Player2,
    Player3,
    Player4,
}

impl DriverKind {
    /// Local player `p` (from 0; past the fourth: the fourth).
    pub fn player(p: usize) -> DriverKind {
        [DriverKind::Player1, DriverKind::Player2, DriverKind::Player3, DriverKind::Player4][p.min(3)]
    }
}

/// A handle to the tune in the car database crate (not in this crate: CAR-DATABASE-INVENTORY 6 `Tune`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TuneRef(pub u32);

/// The race set-up. Writer: `Setup` (the event build, then Start Race). GT2: RACE.SETUP set-up block
/// (0x58C B), only its meaning.
#[derive(Clone, Debug, PartialEq)]
pub struct RaceSetup {
    pub kind: RaceKind,
    pub course: CourseKey,
    /// 0 in the file means 100.
    pub laps: u16,
    pub standing_start: bool,
    pub tick_rate: TickRate,
    /// Video fields per race frame (set-up +8: 2 in every set-up GT2 builds, 1 on the 60 Hz path). The race hold,
    /// the jingle timer and the countdown step by it each frame.
    pub fields_per_frame: Fields,
    pub entries: Vec<EntrySetup>,
    pub event: Option<EventId>,
    /// The trackside boards' seed (set-up +0x54; the only random state a race record stores).
    pub board_seed: u32,
    /// Two-player handicap (set-up +6).
    pub handicap: u8,
    /// The two-player race's catch-up and tire wear options (set-up +7, +3; read by the race start's table build
    /// for kind 0 only).
    pub two_player: TwoPlayerOptions,
    /// Where the set-up came from and what the session, results and payout read of it besides the drive.
    /// (written by the event, license and Arcade builders of `gt2-events`.)
    pub origin: SetupOrigin,
}

/// The session a set-up runs in (set-up +9: ovl0 `80011F64`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Session {
    /// 0: the Arcade session (race, replay, Arcade result pages).
    Arcade,
    /// 1: the GT Mode session (pre-race pages, results, payout).
    #[default]
    GtMode,
    /// 2: the other session (the event build's first value, overwritten by every builder).
    Other,
}

impl Session {
    pub const fn code(self) -> u8 {
        match self {
            Session::Arcade => 0,
            Session::GtMode => 1,
            Session::Other => 2,
        }
    }
    pub const fn from_code(c: u8) -> Session {
        match c {
            0 => Session::Arcade,
            1 => Session::GtMode,
            _ => Session::Other,
        }
    }
}

/// The set-up's fields outside the drive itself (set-up +0..+7, +9, +0xB, +0xC, +0x10, +0x20, +0x44, +0x53C,
/// +0x57C..+0x588). Typed values, no layout.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SetupOrigin {
    pub session: Session,
    /// The race options copied from the career's settings (set-up +0..+7 = save +1..+8: raw, arcade damage,
    /// arcade laps, tire damage, battle damage, battle laps, handicap, slow car boost); every builder copies them
    /// (`80010A30`, `80010078`, `80010C84`).
    pub options: [u8; 8],
    /// The event's id (set-up +0x10; `LJB01`, `GJL0002`, `A1A`, `ATT`, `A2P`).
    pub event_name: String,
    /// The course's file stem (the key of [`RaceSetup::course`] is its hash) and display name (`.crsinfo`).
    pub course_stem: String,
    pub course_name: String,
    /// The trackside board set (set-up +0x44).
    pub board_set: String,
    /// The license and test (set-up +0xB, record order S 0 .. B 5; +0xC the test number). Events and Arcade
    /// races write 5, 0.
    pub licence_class: u8,
    pub licence_test: u8,
    /// The Arcade course flag index (set-up +0x57E; -1 or 0 when none) and the level's flag bit (+0x57F: 1, 2,
    /// 4).
    pub arcade_course_flag: i8,
    pub arcade_level_flag: u8,
    /// The GT World Cup (set-up +0x580: the special start jingle and the title's second page).
    pub world_cup: bool,
    /// The garage the player's car came from (set-up +0x582: 0 own, 1 guest; -1 none) and its slot (+0x584).
    pub garage: i16,
    pub garage_slot: i16,
    /// The event's power limit in PS (set-up +0x586; 0 none).
    pub power_limit_ps: i16,
    /// Set-up +0x588 bit 0: not a rally; bits 1-2: the car-kind rule (1 NA only, 2 turbocharged only).
    pub not_rally: bool,
    pub car_kind_rule: u8,
    /// The time trial's course-record car name (set-up +0x53C; empty when there is no record).
    pub record_car_name: String,
    /// The set-up's event index as GT2 stores it (+0x57C: -1 for licenses and Arcade road races, 0 for the time
    /// trial and battle, the event's index for GT Mode). [`RaceSetup::event`] holds it when >= 0.
    pub event_index: i16,
}

/// The two-player race's options that change the race start's tables (ovl0 `8003C0D8`, kind 0 only): `boost` 1 / 2
/// turns the rubber band's speed-up on (`8003B6E8`), `tire_wear` 1 / 2 the tire wear (`8003B648`). 0 = off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TwoPlayerOptions {
    pub boost: u8,
    pub tire_wear: u8,
}

impl RaceSetup {
    /// The laps that finish the race (0 in the set-up means 100).
    pub const fn lap_limit(&self) -> u16 {
        if self.laps == 0 { 100 } else { self.laps }
    }
}


// ---------------------------------------------------------------------------------------------------------
// The pads' motors

/// A player's pad rumble words (the pad object's +0x5A..+0x61: jogcon level, big motor, small motor, keep-alive; the
/// resident actuator `8008362C` sends them each VBlank). Writer: `Input` (T14, `800133F0`, for each player car in a
/// live drive: the car's [`crate::components::presentation::Rumble`] levels x 16, zero when the player's vibration
/// is off or the car has finished; the keep-alive set to 2). Not written in replays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PadRumble {
    pub jog: u16,
    pub big: u16,
    pub small: u16,
    pub keep_alive: u16,
}


// ---------------------------------------------------------------------------------------------------------
// Physics and AI tables (written at race init)

/// The race overlay's 200-byte seed block (GT2 `80046D40`: data in the race overlay, not code), typed. Read at load
/// from the player's own files (never shipped, like the sine table); the race start expands it into
/// [`SurfaceTables`], [`PhysicsConstants`] and the [`AiTable`] rows ([`crate::physics::race_tables`]).
/// Units of the raw bytes in the comments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeedBlock {
    /// b[0]: the air factor in tenths (8 = 0.8).
    pub air_factor_tenths: u8,
    /// b[1]: the slipstream's drag floor, in the same tenths (the floor is b[1] / b[0]).
    pub slipstream_floor_tenths: u8,
    /// b[2..6]: the wall scrape's speed loss bytes, tarmac then dirt courses ([`WallSpeedLoss`]; read by the
    /// collision step's wall scrape, `80034050`, directly).
    pub wall_speed_loss: WallSpeedLoss,
    /// b[6..11]: not read by any function found (kept for a lossless block).
    pub unread_6: [u8; 5],
    /// b[11]: points of the rolling-resistance speed curve (8).
    pub rolling_curve_points: u8,
    /// b[12..20]: the curve's speeds, 2 km/h steps.
    pub rolling_curve_speed: [u8; 8],
    /// b[20..28]: the curve's factors, permille.
    pub rolling_curve_factor: [u8; 8],
    /// b[28..36]: bump amplitude per surface, mm.
    pub bump_amplitude: [u8; 8],
    /// b[36..44]: rolling resistance per surface, tenths.
    pub rolling_resistance: [u8; 8],
    /// b[44..52]: bump frequency per surface, tenths.
    pub bump_frequency: [u8; 8],
    /// b[52..60]: off-road flag per surface.
    pub off_road: [u8; 8],
    /// b[60..140]: the AI table's five rows (drive classes 0..3, then dirt).
    pub ai_rows: [AiSeedRow; 5],
    /// b[140..180]: the smoke / sound step's per-wheel parameters (read directly by stage F2, `8004269C`; physics
    /// VS-13 names them).
    pub effects: [u8; 40],
    /// b[180..186]: the player's pedal ramp times, 1/100 s: throttle up, down, brake up, down, handbrake up, down.
    pub pedal_ramp_centis: [u8; 6],
    /// b[186..197]: not read by any function found.
    pub unread_186: [u8; 11],
    /// b[197..200]: the digital steering's spring (1/s^2), damping (tenths of 1/s) and centering (1/s^2).
    pub steering: [u8; 3],
}

impl Default for SeedBlock {
    fn default() -> Self {
        SeedBlock {
            air_factor_tenths: 0,
            slipstream_floor_tenths: 0,
            wall_speed_loss: WallSpeedLoss::default(),
            unread_6: [0; 5],
            rolling_curve_points: 0,
            rolling_curve_speed: [0; 8],
            rolling_curve_factor: [0; 8],
            bump_amplitude: [0; 8],
            rolling_resistance: [0; 8],
            bump_frequency: [0; 8],
            off_road: [0; 8],
            ai_rows: [AiSeedRow::default(); 5],
            effects: [0; 40],
            pedal_ramp_centis: [0; 6],
            unread_186: [0; 11],
            steering: [0; 3],
        }
    }
}

/// One AI table row of the seed block (16 bytes). Units as stored.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AiSeedRow {
    /// b0: brake margin divisor (100 = no margin).
    pub brake_margin: u8,
    /// b1: corner-speed gain, %.
    pub corner_gain_pct: u8,
    /// b2: corner-speed offset, km/h + 100.
    pub corner_offset_kmh: u8,
    /// b3: steering gain, %.
    pub steering_gain_pct: u8,
    /// b4, b5: throttle cut / brake add per unit of steering over the limit, %.
    pub over_limit_throttle_cut_pct: u8,
    pub over_limit_brake_add_pct: u8,
    /// b6: the speed where the lookahead reaches its maximum, km/h.
    pub lookahead_full_speed_kmh: u8,
    /// b7, b8: lookahead minimum / maximum, m.
    pub lookahead_min_m: u8,
    pub lookahead_max_m: u8,
    /// b9, b10: the AI's ASC gain / threshold, %.
    pub asc_gain_pct: u8,
    pub asc_threshold_pct: u8,
    /// b11: the AI's TCS relief slope, tenths; b12: its knee, %; b13: its gain, tenths.
    pub tcs_slope_tenths: u8,
    pub tcs_knee_pct: u8,
    pub tcs_gain_tenths: u8,
    /// b14: grip mix weight (front share), %.
    pub grip_mix_pct: u8,
    /// b15: not read.
    pub unread: u8,
}

/// The wall scrape's speed loss bytes (seed b[2..6]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WallSpeedLoss {
    pub tarmac: [u8; 2],
    pub dirt: [u8; 2],
}

/// Per-surface tables rebuilt at race start from the [`SeedBlock`] (ovl0 `8003B764`).
/// Writer: `Setup`. GT2: `80046D20`, `80046E18` / `E38` / `E58` (the curve `801C8190`), `80046EA8`,
/// `EB8`, `EC8`. (typed from the rebuild; was three `Vec<i32>`s.)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SurfaceTables {
    /// Rolling resistance per surface (Q12).
    pub rolling_resistance: [classic_core::units::Q12; 8],
    /// The rolling resistance's speed curve (speed -> Q12 factor), read with the resident curve lookup.
    pub rolling_speed_curve: classic_core::units::Curve<classic_core::units::SpeedQ12, classic_core::units::Q12>,
    /// Bump amplitude per surface (m Q12, s16).
    pub bump_amplitude: [i16; 8],
    /// Bump frequency per surface (Q8, s16).
    pub bump_frequency: [i16; 8],
    pub off_road: [u8; 8],
}

/// Physics constants of the race (the seed rebuild `8003B764`, the pedal ramps and tire wear of `8003BA10`).
/// Writer: `Setup`. (typed; `seed_block` moved to [`SeedBlock`], `tire_wear_on` became
/// [`PhysicsConstants::tire_wear`].)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PhysicsConstants {
    /// The air factor (Q12; 3276 = 0.8: the drag and the frontal-area terms). GT2 `80046E10`.
    pub air_factor: classic_core::units::Q12,
    /// The slipstream's drag floor (Q12; 1024). GT2 `80046E14`.
    pub slipstream_floor: classic_core::units::Q12,
    /// The digital steering's spring, damping, centering (Q12 per s^2, per s, per s^2). GT2 `80046E5C..E64`.
    pub steering: SteeringConstants,
    pub wall_speed_loss: WallSpeedLoss,
    /// The pad path's tables, read at load from the race overlay: the analog pedal steps (`8002F480`, 16 x Q12)
    /// and the analog steering curve (`80046CC4`; held with the curve button).
    pub pedal_steps: [i16; 16],
    pub analog_curve: Vec<(i16, i16)>,
    /// The player's pedal ramps per player (two pad columns). GT2 `80046CD0..CE7`.
    pub pedal_ramps: [PedalRamps; 2],
    /// Tire wear, when the event turns it on (never on a dirt course). GT2 `80046E68..E80` (`E68` = 0: off).
    pub tire_wear: Option<TireWearRules>,
    /// The ABS target's understeer relief in percent (GT2 `80046E08`, a constant of the overlay image: 100;
    /// 0 turns the term off).
    pub abs_understeer_percent: u8,
    /// The race's damage class (GT2 `80041894`, constant over a race: 0 none, 1 license, 2 wall hits misalign the
    /// wheels; from the race kind, the set-up's mode bytes and the event record's flag: [`damage_class`]).
    /// (the source is SKELETON open point O11.)
    pub race_damage_class: u8,
    /// The emitter's per-wheel parameters (the seed block's b[140..180], read directly by `8004269C`; indices
    /// `b - 140`: the squeal gains and caps b140..148, the smoke gains, caps and thresholds by surface class
    /// b152..171 as pairs (tarmac, off-road)).
    pub effects: EffectParams,
    /// The smoke puffs' fade cycle (16 x Q12, `8002F4A4`, read at load from the race overlay with the pad tables).
    pub smoke_fade: [i16; 16],
    /// The players' vibration options (the controller set-up block's byte +44 per player, save+0x0A + 82 p + 44:
    /// 0 = on); the rumble words stay 0 when off.
    pub vibration: [bool; 2],
}

/// The emitter's 40 parameter bytes (seed block b[140..180]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EffectParams(pub [u8; 40]);

impl Default for EffectParams {
    fn default() -> Self {
        EffectParams([0; 40])
    }
}

/// GT2's `80041894`: the race's damage class from the race kind (set-up +0xA), the set-up's mode bytes +1, +4, +9
/// and the current event record's flag 4 ("no damage"). (That record is the course's
/// `.crsinfo` entry (`80060DA4(ctx+0x5D30)` = `0x801E1340 + 24 k + 8`), so the flag is the course's flag 4, the
/// dirt flag: no wall damage on a dirt course. Checked: the reference set's `dmg_smokey_t0` row, SKELETON O11.) 0 none;
/// 1 in licenses (the class only gates the wall-hit
/// misalignment, so licenses take none either); 2: wall hits misalign the wheels.
pub fn damage_class(kind: u8, mode1: u8, mode4: u8, mode9: u8, event_no_damage: bool) -> u8 {
    match kind {
        3 => 1,
        0 if !event_no_damage && mode4 == 1 => 2,
        2 | 4 | 12 if !event_no_damage && mode9 != 1 && mode1 == 1 => 2,
        _ => 0,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SteeringConstants {
    pub spring: i32,
    pub damping: i32,
    pub centering: i32,
}

/// Per tick steps of a digital pedal (Q12 per tick, at most 4096: instant), up and down.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PedalRamps {
    pub throttle: [i16; 2],
    pub brake: [i16; 2],
    pub handbrake: [i16; 2],
}

impl PedalRamps {
    /// WORLD-120: the steps per world tick when `count` world ticks make one GT2 tick: each step divided by `count`,
    /// rounded up (a pedal GT2 ramps over N ticks ramps over the same N / 30 s; an instant one takes one GT2 tick, as
    /// GT2's). `count` 1 returns the table unchanged.
    pub fn per_world_tick(self, count: u8) -> PedalRamps {
        if count <= 1 {
            return self;
        }
        let n = count as i32;
        let f = |v: [i16; 2]| v.map(|x| if x > 0 { ((x as i32 + n - 1) / n) as i16 } else { x });
        PedalRamps {
            throttle: f(self.throttle),
            brake: f(self.brake),
            handbrake: f(self.handbrake),
        }
    }
}

/// Tire wear set-up: wear runs from `new_tire_start` (cold) through 0 to
/// the knee and the maximum. Wear units are GT2's (x 10000 per event byte); losses and thresholds Q12.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TireWearRules {
    pub max_wear: i32,
    pub loss_at_max: i32,
    pub low_grip_threshold: i32,
    pub new_tire_start: i32,
    pub cold_loss: i32,
    pub knee: i32,
    pub loss_at_knee: i32,
}

impl TireWearRules {
    /// The rules as one car's tires read them: the new-tire start scaled by the car's cold start scale (Q12;
    /// `TireWearSetup::cold_start`). 4096 gives the event's rules as they are.
    pub fn for_car(&self, cold_start: i32) -> TireWearRules {
        if cold_start == 4096 {
            return *self;
        }
        TireWearRules {
            new_tire_start: (i64::from(self.new_tire_start) * i64::from(cold_start.max(0)) >> 12) as i32,
            ..*self
        }
    }
}

/// A race's tire wear switch: wear and cold tires together, as GT2 ties them. GT2's rule is
/// [`TireWear::Event`]: on where the event's bytes say so, off elsewhere. The other two are the player's choice
/// (a Single Race option); a dirt course has no wear whatever the switch says, as GT2.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TireWear {
    #[default]
    Event,
    Off,
    /// On with these event bytes e[29..35] ("Tire wear set-up") when the event's own do not turn wear on.
    On([u8; 7]),
}

impl TireWear {
    /// The bytes of GT2's endurance events (a recorded endurance race).
    pub const ENDURANCE: [u8; 7] = [80, 24, 9, 2, 10, 70, 12];
    /// GT2's two-player tire wear options 1 and 2 (`8003B648`): rules made for short races.
    pub const BATTLE_1: [u8; 7] = [20, 25, 13, 2, 10, 16, 15];
    pub const BATTLE_2: [u8; 7] = [10, 25, 13, 1, 10, 8, 15];
}

/// The AI table, one entry per drive class, built at
/// race start from the [`SeedBlock`]'s rows and the event's bytes. Writer: `Setup`. (the
/// fields named and typed after the formula page.)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AiTable {
    pub classes: [AiClassRow; 4],
    /// The order lines are tried in when a line is missing (the race overlay's data `80046CF4`; row 6 = 6, 0, 1,
    /// 2, 3).
    pub line_fallback: crate::ai::lines::LineFallback,
}

/// One drive class's AI constants (GT2's 40-byte entry; the comments give its offsets' meaning, not a layout).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AiClassRow {
    /// Brake-margin factor f = 1 + margin (Q12, >= 4096; only above 4096 does the AI lift before a brake point).
    pub brake_margin: classic_core::units::Q12,
    /// Corner-speed gain k (Q12; v = k sqrt(R a) + offset).
    pub corner_gain: classic_core::units::Q12,
    pub corner_offset: classic_core::units::SpeedQ12,
    /// Steering gain K (Q12 seconds: steering per yaw-rate error).
    pub steering_gain: classic_core::units::Q12,
    /// Throttle cut and brake added per unit of steering over the limit (Q12).
    pub over_limit_throttle_cut: classic_core::units::Q12,
    pub over_limit_brake_add: classic_core::units::Q12,
    /// 1 / (the speed where the lookahead is at its maximum) (Q12 per speed unit).
    pub lookahead_speed_scale: i32,
    pub lookahead_min: classic_core::units::CourseDistanceQ,
    pub lookahead_max: classic_core::units::CourseDistanceQ,
    /// The AI's ASC gain / threshold (Q12; the player's come from the car's assists).
    pub asc_gain: classic_core::units::Q12,
    pub asc_threshold: classic_core::units::Q12,
    /// The AI's TCS relief slope, knee and gain (Q12).
    pub tcs_slope: classic_core::units::Q12,
    pub tcs_knee: classic_core::units::Q12,
    pub tcs_gain: classic_core::units::Q12,
    /// Grip mix weight (front share of the car's lateral grip, Q12; the spec expansion reads it for every car).
    pub grip_mix: classic_core::units::Q12,
    /// Throttle cap (the event's per-class %, Q12).
    pub throttle_cap: classic_core::units::Q12,
}

/// Rubber band constants (ovl0 `80041DF8` from the event bytes). Writer:
/// `Setup`. Distances are course distance; strengths Q12. `enabled == false` keeps every field 0 but `scale`.
/// (named fields; was `values: [i32; 7], mode`.)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RubberBandParams {
    pub enabled: bool,
    /// Slow-down of an AI car ahead of its reference: strength (Q12), start and full distance.
    pub slow_strength: classic_core::units::Q12,
    pub slow_start: classic_core::units::CourseDistanceQ,
    pub slow_full: classic_core::units::CourseDistanceQ,
    /// Speed-up of an AI car behind its reference.
    pub speed_strength: classic_core::units::Q12,
    pub speed_start: classic_core::units::CourseDistanceQ,
    pub speed_full: classic_core::units::CourseDistanceQ,
    /// The global AI scale (Q12; 4096 when disabled).
    pub scale: classic_core::units::Q12,
    /// Who is each AI car's reference: the player (event byte 22 == 0) or the neighbor in the running order.
    pub reference: BandReference,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BandReference {
    #[default]
    Player,
    Neighbor,
}

/// Contact history per car pair (n(n-1)/2; reset on pit entry). Writer: `Dynamics` (T9; the reset is triggered by
/// the race-state step through an event). GT2: CONTACT.PAIRS [6][5].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ContactHistory {
    pub pairs: Vec<PairContact>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PairContact {
    pub a: CarIndex,
    pub b: CarIndex,
    pub state: [i16; 4],
}

// ---------------------------------------------------------------------------------------------------------
// Random numbers

/// The session's random streams: one [`ClassicRng`] per purpose, seeded at the draw moment from the
/// seed source (classic: the VBlank total, plus the boot seed for the music stream), except the
/// boards, whose seed is the set-up's. **Nothing draws inside the tick**. Writer: the step that
/// draws (race init, course load, event build, result page).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RngStreams {
    pub music: Option<ClassicRng>,
    pub boards: Option<ClassicRng>,
    pub opponents: Option<ClassicRng>,
    pub course_pick: Option<ClassicRng>,
    pub prize_colors: Option<ClassicRng>,
    pub free_field: Option<ClassicRng>,
    pub result_page: Option<ClassicRng>,
    pub prize: Option<ClassicRng>,
}

/// The streams by name (for the schedule data).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RngStream {
    Music,
    Boards,
    Opponents,
    CoursePick,
    PrizeColors,
    FreeField,
    ResultPage,
    Prize,
}

// ---------------------------------------------------------------------------------------------------------
// Frame-side resources

/// Cars by camera distance, shared by the renderer and the sound (GT2: the distance list, written in the draw pass;
/// sound reads it a frame late: H9). Writer: `ViewSetup`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DrawOrder {
    pub cars: Vec<CarIndex>,
    /// Per car (by index): distance volume and camera offset (GT2 car+0x808 / +0x80C).
    pub distance_volume: Vec<i32>,
}

/// The classic dt that leaks from the last car of a tick stage into later stages (H2; quirk K3). Writer:
/// `Dynamics` (T11: stage F's first loop leaves the last car's dt of this tick in GT2's scratch word +0). Read by
/// `Drivetrain` (T11 rolling step). Modern has no such resource: each car uses its own dt.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LastCarDt<U: UnitSystem>(pub U::Dt);

// what a race saved in the middle keeps (`physics::kept`)
mod kept {
    use super::*;
    use classic_core::units::Classic;
    use engine_storage::{keep, keep_inside};

    keep!(PadRumble { jog, big, small, keep_alive });
    keep!(ContactHistory { pairs });
    keep!(PairContact { a, b, state });
    keep!(RngStreams { music, boards, opponents, course_pick, prize_colors, free_field, result_page, prize });
    keep!(DrawOrder { cars, distance_volume });
    keep_inside!(LastCarDt<Classic>);
}

#[cfg(test)]
mod physics_constant_tests;

#[cfg(test)]
mod tire_wear_tests;
