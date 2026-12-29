//! Car components: identity, controls, time step, drivetrain, body, contacts, ground.

use crate::ids::{CarId, GridSlot, PerWheel};
use race::ids::PlayerId;
use classic_core::units::{Basis, UnitSystem, Vec3};

/// Who drives a car this drive. Writer: `Setup` (race init). GT2: CAR.ID car+0x488 index, +0x489 control type,
/// +0x48A ghost flag, +0x18 / +0x1C stream control type and pointer (two encodings,
/// reconciled here into one enum).
#[derive(Clone, Debug, PartialEq)]
pub struct Entrant {
    pub car: CarId,
    pub grid: GridSlot,
    pub source: ControlSource,
    /// No contacts with other cars (rally ghost).
    pub ghost: bool,
    /// A player's car the AI code drives (GT2's driver car+0x489 = 2 on a player's record source car+0x18 = 2):
    /// the record is still built, the controls, the assists and the damage rules are the AI's. The
    /// game loop's autopilot (GAMELOOP); GT2's own drives never set it.
    pub autopilot: bool,
}

/// Where a car's commands come from (Command pattern: every source gives the car the same controls).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlSource {
    /// A pad, live (GT2 control type 2 "player stream, record" / 3 player 2).
    Player(PlayerId),
    /// A recorded command stream played back (replay drive; GT2 control type 2 with the replay flag).
    Replay(PlayerId),
    /// A ghost stream (rally ghost; GT2 control type 1). At its end the AI brings the car to a stop.
    Ghost,
    /// The AI driver (GT2 control type 0).
    Ai,
}

impl Entrant {
    /// Driven by the AI code (GT2 control type 2): an AI car, or a player's car on autopilot.
    pub fn ai_controlled(&self) -> bool {
        self.source == ControlSource::Ai || self.autopilot
    }

    /// The human player whose lap table and result this car feeds (live or in the replay of the drive).
    pub fn player(&self) -> Option<PlayerId> {
        match self.source {
            ControlSource::Player(p) | ControlSource::Replay(p) => Some(p),
            _ => None,
        }
    }

    /// Who drives the car, as the race flow reads it.
    pub fn seat(&self) -> race::world::Seat {
        race::world::Seat {
            player: self.player(),
            ai_controlled: self.ai_controlled(),
        }
    }
}

/// Whether the AI drives the car this tick even though a player owns it: GT2 drives the player's car with the AI
/// code whenever its race state is not "racing" (cool-down lap, pit lane). Derived each tick from
/// [`race::components::CarRaceState`]; not stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrivenBy {
    Commands,
    Ai,
}

/// The applied controls after the command is shaped. Writer: `Controls` (T5). GT2: CAR.CTRL car+0x636 clutch
/// request, +0x638 steering, +0x63C throttle, +0x63E brake, +0x640 handbrake; plus the requests that GT2 writes
/// straight into the effective fields (H6, resolved: the request is kept here, `Assists` owns the effective values).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ControlInput<U: UnitSystem> {
    pub steer: U::Angle,
    pub throttle: U::Pedal,
    pub brake: U::Pedal,
    pub handbrake: U::Pedal,
    pub clutch_request: U::Pedal,
    /// The engine throttle before traction control (GT2: the player path copies car+0x63C; the AI writes its own
    /// value into car+0x734).
    pub engine_throttle_request: U::Pedal,
    /// The per-wheel brake demand before ABS / ASC (GT2: the player path copies car+0x63E to all four wheel+0x60;
    /// the AI writes them).
    pub brake_demand_request: PerWheel<U::Pedal>,
    /// Gear requests for the gear step (GT2: scratch 0x1F800364 + 4i, written by the AI; H1 resolved).
    pub gear_request: GearRequest,
    /// Ticks added to the automatic gearbox's shift timer by the AI's partial-throttle calls
    /// (GT2 increments car+0x648 directly in A6; `Drivetrain` applies it at the start of A9: proposal).
    pub shift_hold_ticks: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GearRequest {
    #[default]
    None,
    Up,
    Down,
    Reverse,
    /// The pad's reverse button and a shift button together (both request bytes set).
    ReverseUp,
    ReverseDown,
}

/// The player steering path's own state. Writer: `Controls` (T5, player-driven cars only). GT2: car+0x63A steering
/// speed, +0x736 / +0x738 limits, +0x794 steer target.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SteeringState<U: UnitSystem> {
    pub speed: U::Angle,
    pub limit_right: U::Angle,
    pub limit_left: U::Angle,
    pub target: i8,
    /// |steering command| / the current lock, 0..1 (car+0x72C, written by the steering path `8002FAC4`); the
    /// player's TCS reads it.
    pub lock_fraction: U::Factor,
    /// car+0x729: set every tick by the controls loop, cleared by the display step `8003DFCC` unless the throttle
    /// is held full (the player's).
    pub full_throttle: bool,
}

/// Controls after the assists. Writer: `Assists` (T7). GT2: CAR.EFF car+0x734 engine throttle (after TCS),
/// wheel+0x60 brake demand (after ABS and the ASC single-wheel term).
/// (A9's clutch logic then forces car+0x734 to 0 or 1 in the shift phase; that value is
/// [`Powertrain::engine_throttle`], so this stays the assists' output.)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EffectiveControl<U: UnitSystem> {
    pub engine_throttle: U::Pedal,
    pub brake_demand: PerWheel<U::Pedal>,
}

/// The car's time step this tick. Writer: `Dynamics` (T1). GT2: CAR.STEP car+0x72A dt = tick dt x time scale,
/// +0x730 1/dt.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CarDt<U: UnitSystem> {
    pub dt: U::Dt,
    /// Classic keeps GT2's reciprocal (s32) as computed; modern derives it.
    pub inv_dt: i32,
}

/// The rubber band's factor for the **next** tick's dt and the contact weights (H7). Writer: `Ai` (rubber band,
/// T16). GT2: car+0x792, s16 4096 = 1.0; AI cars 3072..4505, the player 4096 (CAR-RECORD row 0x792).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimeScale<U: UnitSystem>(pub U::Factor);

/// Engine, clutch, gearbox, differentials, turbo. Writer: `Drivetrain` (T3 torque lookup, T8, T11 rolling step).
/// GT2: CAR.PT car+0x644..+0x668, +0x6D8, +0x73C / +0x740, +0x76E / +0x770 / +0x772 / +0x785.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Powertrain<U: UnitSystem> {
    /// 1..N; 0 before the launch.
    pub gear: u8,
    pub clutch: ClutchPhase,
    /// Ticks; counts down by one a tick, no automatic shift while non-zero.
    pub shift_timer: u8,
    pub rev_limiter_cut: u8,
    pub throttle_effective: U::Pedal,
    pub boost: [U::Boost; 2],
    pub engine_speed: U::EngineSpeed,
    pub axle_spin: [U::AxleSpin; 2],
    pub center_latch: u8,
    pub lsd_latch: [u8; 2],
    /// Tachometer (sound pitch, HUD).
    pub rpm: classic_core::units::Rpm,
    /// Torque curve at the previous tick's engine speed (A3).
    pub engine_torque: U::Torque,
    pub engine_friction: U::Torque,
    /// Turbo gauge, blow-off and sound bytes.
    pub turbo_gauge: U::Boost,
    pub turbo_sound: [u8; 3],
    /// The engine throttle the drivetrain uses this tick: the assists' value, forced to 0 or 1 in the shift phase
    /// (car+0x734 as A9 leaves it; read by the drivetrain, the gear step and the next tick's AI).
    pub engine_throttle: U::Pedal,
    /// The clutch request as A9 leaves it: A9's first loop cancels a request that cannot launch (phase 0, slow,
    /// rpm at or below the clutch rpm) by clearing car+0x636. (kept here so `Controls`
    /// stays the only writer of [`ControlInput`].)
    pub clutch_request: U::Pedal,
    /// The turbo's sound pitch term (car+0x76E: (old + boost-weighted throttle) / 2, `80035388`).
    pub turbo_pitch: i16,
    /// The blow-off state (car+0x770: 0 armed, -1 after a blow-off, else its strength; `80035388`).
    pub blow_off: i16,
    /// The player's manual gearbox option (car+0x66E; set at race init, read by the gear choice `800448E8`).
    pub manual: bool,
}

/// GT2's clutch phase car+0x645 (runtime-confirmed).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ClutchPhase {
    #[default]
    Declutched = 0,
    Engaged = 1,
    LaunchSlip = 2,
    ShiftSlip = 3,
}

/// Aero forces of this tick. Writer: `Dynamics` (T2). GT2: car+0x746 drag, +0x748 / +0x74C downforce with the
/// slipstream.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AeroForces<U: UnitSystem> {
    pub drag: U::Force,
    pub downforce: [U::Force; 2],
}

/// Position, velocity and attitude. Writer: `Dynamics` (T8 integration, T9 move and contact response, T11 vertical
/// and pose). GT2: CAR.BODY car+0x654..+0x6DD, +0x720..+0x724, +0x745..+0x760.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RigidBody<U: UnitSystem> {
    pub position: Vec3<U::Length>,
    /// Final after T11 (the suspension adds the vertical part).
    pub velocity: Vec3<U::Speed>,
    pub heading: U::Angle,
    pub pitch: U::Angle,
    pub roll: U::Angle,
    pub yaw_rate: U::AngularRate,
    pub pitch_rate: U::RawRate,
    pub roll_rate: U::RawRate,
    pub basis: Basis<U::Factor>,
    pub previous_position_xz: [U::Length; 2],
    /// Signed forward ground speed (car+0x6D0), lateral speed (+0x6D4).
    pub speed: U::Speed,
    pub lateral_speed: U::Speed,
    pub speedometer: classic_core::units::Mph100,
    pub lateral_g_ratio: U::Factor,
    pub airborne: bool,
    pub bottom_out: u8,
    pub force_sums: ForceSums<U>,
}

/// A9's sums (cleared every tick by `80039F74`). (GT2 keeps five; the two it clears and
/// reads but never adds to inside the step are `longitudinal_b` / `lateral_b`.)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ForceSums<U: UnitSystem> {
    /// Forward acceleration (car+0x750; m/s^2 x 4096 by its use: x dt -> speed).
    pub longitudinal_a: U::Force,
    /// Lateral acceleration (car+0x754).
    pub lateral_accel: U::Force,
    /// The longitudinal force sum (car+0x760; the suspension's load transfer reads it).
    pub longitudinal_sum: U::Force,
    /// car+0x758 (summed into the forward force; 0 inside A9).
    pub longitudinal_b: U::Force,
    /// car+0x75C (taken off the lateral sum; 0 inside A9).
    pub lateral_b: U::Force,
}

/// The assists' inputs, measured from last tick's motion at A8 (GT2 `8003E070`'s loop after the slip ratios, into
/// scratch +0x90 / +0x92 per car). Writer: `Assists` (T7). Read by ABS / ASC (T7) and the active differential (T8).
/// (A component because it
/// lives from A8 into A9.)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AssistMeasures<U: UnitSystem> {
    /// The understeer share: 1 - yaw rate / the kinematic yaw rate v sin(steer) / wheelbase (0..1; 0 when the car
    /// turns as much as the steering asks, or more).
    pub understeer: U::Factor,
    /// The oversteer measure: |body slip angle| x speed / (8 pi), only when the slip opposes the yaw rate (0..1).
    pub slide: U::Factor,
}

/// This tick's move, from the integration to the collision step. Writer: `Dynamics` (T8, `800302DC`). GT2: scratch
/// 0x1F800000 + 0xB4 + 16 car (dx, dz, dy, dyaw) (H1 resolved: a component that lives one tick).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MoveVector<U: UnitSystem> {
    pub delta: Vec3<U::Length>,
    pub delta_heading: U::Angle,
}

/// Walls and car contacts. Writer: `Dynamics` (T9). GT2: CAR.CONTACT car+0x669 flags (cleared at tick start),
/// +0x66B corner, +0x66C scrape, +0x680 wall direction, +0x6DF / +0x6E0 box corners (two buffers), +0x76A hit timer,
/// +0x76C impact, +0x7A4 side push, +0x7B1 wall result.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Contacts<U: UnitSystem> {
    pub wall: bool,
    pub car: bool,
    pub wall_corner: u8,
    /// The hit corner's slide along the wall, -64..64 (car+0x66A, `80033CE0`; 0 below 4096 / tick rate).
    pub wall_slide: i8,
    pub scrape_timer: i16,
    pub wall_direction: [U::Factor; 2],
    pub box_corners: [[[U::Length; 2]; 4]; 2],
    pub corner_buffer: u8,
    /// Ticks (= the tick rate after a hit; H18).
    pub hit_timer: i16,
    /// 0..1 (classic 0..4096).
    pub impact: U::Factor,
    pub side_push: [U::Speed; 2],
    pub wall_result: u8,
    /// Damage class this tick (A7 `80041994`; source of the class: gap G12).
    pub damage_class: u8,
}

/// What the pair step sees around a car, read by the **next** tick's AI and aero. Writer: `Dynamics` (T9 pair
/// step). GT2: car+0x796 closing alert / draft state, +0x798..+0x79F proximity zones, +0x7A0 draft input, +0x7A2
/// draft factor.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Surroundings<U: UnitSystem> {
    pub closing_alert: i16,
    /// The eight zones around the car (0 ahead, 1 ahead-left, 2 ahead-right, 3 left, 4 right, 5 behind-left,
    /// 6 behind-right, 7 behind). (typed.)
    pub proximity: [Proximity; 8],
    pub draft_input: U::Factor,
    pub draft_factor: U::Factor,
}

/// A proximity zone's occupancy (car+0x798 + zone: 0 empty, 1 near, 2 occupied).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Proximity {
    #[default]
    Empty = 0,
    Near = 1,
    Occupied = 2,
}

/// The road under the car. Writer: `RoadProbe` (T10). GT2: car+0x62C section hint, car+0x7B9 bit 4 pit lane.
/// (the off-course counter car+0x727 moved to
/// [`race::components::LapProgress`]: the lap line clears it with the penalty, so it is the race flow's.) (the ground
/// height car+0x6B4 and the
/// ground basis car+0x6B8 moved to [`GroundPlane`]: stage F's `8003E798` writes them, not the probe.)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ground<U: UnitSystem> {
    /// The section the probes start from (written by `80043498` from wheel 0's probe; the probe records carry it).
    pub section_hint: i16,
    /// The car is in the pit lane (car+0x7B9 bit 4: the probe's, `80043498`; tire wear and the rubber band skip the
    /// car, the AI reads it).
    pub in_pit_lane: bool,
    #[doc(hidden)]
    pub _unit: core::marker::PhantomData<U>,
}

/// The ground plane the body settles on. Writer: `Dynamics` (T11, F5 `8003E798` "ground plane + copy to
/// previous"). GT2: car+0x720 / +0x722 pitch / roll, car+0x6B4 height, car+0x6B8 basis (rows of four s16: x, z, y
/// as stored, the same slot order as [`RigidBody::basis`]). Split from [`Ground`] so the probe and the body each own
/// theirs (proposal;height and basis moved here, their only writer is `8003E798`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GroundPlane<U: UnitSystem> {
    pub pitch: U::Angle,
    pub roll: U::Angle,
    /// The mean ground height under the wheels (the four filtered wheel heights over the wheelbase and track).
    pub height: U::Length,
    pub basis: Basis<U::Factor>,
}

/// Constructors that are only zero values (the brief allows trivial constructors).
impl<U: UnitSystem> TimeScale<U> {
    pub fn new(f: U::Factor) -> Self {
        TimeScale(f)
    }
}

// what a race saved in the middle keeps (`physics::kept`)
mod kept {
    use super::*;
    use classic_core::units::Classic;
    use engine_storage::{keep, keep_inside, keep_words};

    // (who drives is the race's; only the autopilot comes on in it)
    keep!(Entrant { autopilot; skip car, grid, source, ghost });
    keep!(ControlInput<Classic> as ControlInput {
        steer, throttle, brake, handbrake, clutch_request, engine_throttle_request, brake_demand_request, gear_request, shift_hold_ticks
    });
    keep_words!(GearRequest { None, Up, Down, Reverse, ReverseUp, ReverseDown });
    keep!(SteeringState<Classic> as SteeringState { speed, limit_right, limit_left, target, lock_fraction, full_throttle });
    keep!(EffectiveControl<Classic> as EffectiveControl { engine_throttle, brake_demand });
    keep!(CarDt<Classic> as CarDt { dt, inv_dt });
    keep_inside!(TimeScale<Classic>);
    // (the gearbox is the player's option of the day)
    keep!(Powertrain<Classic> as Powertrain {
        gear, clutch, shift_timer, rev_limiter_cut, throttle_effective, boost, engine_speed, axle_spin, center_latch, lsd_latch, rpm,
        engine_torque, engine_friction, turbo_gauge, turbo_sound, engine_throttle, clutch_request, turbo_pitch, blow_off;
        skip manual
    });
    keep_words!(ClutchPhase { Declutched, Engaged, LaunchSlip, ShiftSlip });
    keep!(AeroForces<Classic> as AeroForces { drag, downforce });
    keep!(RigidBody<Classic> as RigidBody {
        position, velocity, heading, pitch, roll, yaw_rate, pitch_rate, roll_rate, basis, previous_position_xz, speed, lateral_speed,
        speedometer, lateral_g_ratio, airborne, bottom_out, force_sums
    });
    keep!(ForceSums<Classic> as ForceSums { longitudinal_a, lateral_accel, longitudinal_sum, longitudinal_b, lateral_b });
    keep!(AssistMeasures<Classic> as AssistMeasures { understeer, slide });
    keep!(MoveVector<Classic> as MoveVector { delta, delta_heading });
    keep!(Contacts<Classic> as Contacts {
        wall, car, wall_corner, wall_slide, scrape_timer, wall_direction, box_corners, corner_buffer, hit_timer, impact, side_push,
        wall_result, damage_class
    });
    keep!(Surroundings<Classic> as Surroundings { closing_alert, proximity, draft_input, draft_factor });
    keep_words!(Proximity { Empty, Near, Occupied });
    keep!(Ground<Classic> as Ground { section_hint, in_pit_lane; skip _unit });
    keep!(GroundPlane<Classic> as GroundPlane { pitch, roll, height, basis });
}
