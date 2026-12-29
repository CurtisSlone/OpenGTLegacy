//! The car's constants for one drive (GT2's CAR.CONST, car+0x2C..+0x487), built at race start from the car
//! database's [`cardb::RaceSpec`] by the spec expansion ([`crate::physics::spec_expand`]; GT2 `80031954` with
//! `80075238` engine, `80034770` drivetrain, `80030F40` / `800312A8` suspension, `80031488` / `800316A0` /
//! `80031740` tire curves, `80030C08` top speed). Writer: `Setup` (race init). Read by every physics stage, the AI
//! and the camera.
//!
//! Grouped by what reads them. Classic holds GT2's integers exactly; where a field has a world unit it is typed
//! with it (`U::Length` m, `U::Factor` 1.0, `U::Angle`, `U::Mass`, `U::Force`, `U::Torque`, `U::Speed`, ...); the
//! derived terms GT2 keeps as built (reciprocals, fitted coefficients) are plain integers with their meaning.
//!
//! (Reshaped to what the expansion actually builds, field by field; proven by
//! `gt2-fixtures`' `spec_expansion` test, which encodes the expanded spec and compares it with the captured
//! record bytes. Changes: the surface grip is 8 grips + 8 inverses (Q8), not 16; tires carry the slip curves as
//! one table with two outputs; the suspension block gained its stroke fields; new groups for the inertias, the
//! static loads, tire wear and the CG terms; the drivetrain block is complete (radii, inertia terms, clutch); the
//! AI constants gained the lateral grip inverse and the brake deceleration term.)

use crate::ids::PerAxle;
use classic_core::units::{Curve, Rpm, UnitSystem};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CarSpec<U: UnitSystem> {
    pub geometry: Geometry<U>,
    pub mass: MassProps<U>,
    pub steering: Steering<U>,
    pub engine: EngineSpec<U>,
    pub suspension: PerAxle<AxleSuspension<U>>,
    pub tires: PerAxle<AxleTire<U>>,
    pub surface_grip: SurfaceGrip,
    pub alignment: Alignment<U>,
    pub drivetrain: DrivetrainSpec<U>,
    pub brakes: Brakes<U>,
    pub aero: Aero,
    pub tire_wear: TireWearSetup,
    pub assists: Assists<U>,
    pub ai: AiConstants<U>,
    pub own: OwnTerms,
}

/// What the fitted graded parts change that GT2's own constants hold too coarsely. Not
/// GT2's; neutral for every GT2 car.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OwnTerms {
    /// Scales the engine's inertia (Q12). `engine_inertia_gain` holds it already; `clutch_gain` (a small whole number)
    /// does not, so its readers apply it.
    pub engine_inertia: i32,
    /// The center of gravity lowered by this many micrometers. Classic's two moment arms hold it already; modern reads
    /// it here.
    pub cg_drop_um: i32,
}

impl Default for OwnTerms {
    fn default() -> Self {
        OwnTerms {
            engine_inertia: 4096,
            cg_drop_um: 0,
        }
    }
}

/// Box, axles, track, weight split, ride heights and the CG terms ("Ride height
/// and CG height terms").
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Geometry<U: UnitSystem> {
    /// The collision box from the CG (GT2 s32).
    pub box_half_length: U::Length,
    pub box_half_width: U::Length,
    /// Frontal area terms: 95 % of the body width, the height.
    pub frontal_width: U::Length,
    pub frontal_height: U::Length,
    /// CG to the front / rear axle.
    pub front_axle_distance: U::Length,
    pub rear_axle_distance: U::Length,
    pub wheelbase: U::Length,
    /// The weight-split weighted full track.
    pub track: U::Length,
    pub rear_weight_fraction: U::Factor,
    pub front_weight_fraction: U::Factor,
    pub half_track: PerAxle<U::Length>,
    /// CG offset from the wheelbase center.
    pub cg_offset: U::Length,
    pub ride_height: PerAxle<U::Length>,
    /// The weight-split weighted ride height.
    pub mean_ride_height: U::Length,
    /// CG height over the track (roll) and over the wheelbase (pitch), halved and scaled by the sprung mass.
    pub roll_moment_arm: U::Factor,
    pub pitch_moment_arm: U::Factor,
}

/// Mass, inertias and the static loads.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MassProps<U: UnitSystem> {
    pub mass: U::Mass,
    /// Classic keeps GT2's reciprocal terms as built (Q12 / (kg x 4)).
    pub inv_mass: i32,
    pub inv_sprung_mass: i32,
    /// `(652 << 19) / (yaw x 400)`, and the per-axle pitch and roll terms (axle distance or half track over the
    /// inertia). 0 when the spec leaves them out.
    pub inv_yaw_inertia: i32,
    pub inv_pitch_inertia: PerAxle<i32>,
    pub inv_roll_inertia: PerAxle<i32>,
    /// m g.
    pub weight: U::Force,
    /// The sprung weight on each axle.
    pub sprung_weight: PerAxle<U::Force>,
}

/// Steering (car+0x64..+0x93).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Steering<U: UnitSystem> {
    pub angle_b: U::Angle,
    pub max_angle: U::Angle,
    /// Speed (x 128) and angle bands.
    pub bands: Vec<SteerBand<U>>,
    /// The steering limit: the slip angle of the front lateral curve's best cornering force (from `8003B544`, at most
    /// 341 = 30 degrees).
    pub limit: U::Angle,
    /// The analog steering rate (1479 on dirt courses).
    pub analog_rate: U::Angle,
    /// The Ackermann angles at full lock (inner, outer wheel), x 8.
    pub ackermann: [i16; 2],
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SteerBand<U: UnitSystem> {
    pub speed: i16,
    pub angle: U::Angle,
}

/// Engine (GT2's engine block car+0xA8).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EngineSpec<U: UnitSystem> {
    pub torque_curve: Curve<U::EngineSpeed, U::Torque>,
    pub rev_limit: Rpm,
    pub idle: Rpm,
    /// Engine drag torque over the top rev speed (x engine speed = friction torque).
    pub friction: i32,
    pub turbo: TurboSpec<U>,
}

/// The turbo (zero gauge = none).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TurboSpec<U: UnitSystem> {
    pub gauge_max: U::Boost,
    pub stages: [BoostStage<U>; 2],
}

impl<U: UnitSystem> TurboSpec<U> {
    pub fn fitted(&self) -> bool {
        self.gauge_max != U::Boost::default()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BoostStage<U: UnitSystem> {
    pub rpm: Rpm,
    pub boost: U::Boost,
    pub b: U::Boost,
    pub curvature: i32,
    pub kind: u8,
}

/// Per-axle suspension.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AxleSuspension<U: UnitSystem> {
    pub bump_stop_start: U::Length,
    pub stroke_min: U::Length,
    pub stroke_max_droop: U::Length,
    pub stroke_ref: U::Length,
    /// The spring's deflection under the axle's sprung weight (negative).
    pub static_deflection: U::Length,
    pub spring_rate: i32,
    pub bound: DamperFit,
    pub rebound: DamperFit,
    pub anti_roll_rate: i32,
    pub bump_rubber_rate: i32,
    pub unsprung_mass: U::Mass,
    pub unsprung_weight: U::Force,
}

/// A damper row's setting position (SETUP-MODERN; modern's set-up metadata, kept beside GT2's spec in
/// `Race::damper_clicks`, not in it, so the spec stays GT2's): the step (1..=steps) of the low-speed knot, the row's default
/// step and its step count. `steps < 2` or `step == 0` = unknown (neutral).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DamperClick {
    pub step: u8,
    pub default: u8,
    pub steps: u8,
}

impl DamperClick {
    /// The signed position from the default as a share of the row's span (`(step - default) / (steps - 1)`, -1..1);
    /// 0 when unknown.
    pub fn position(&self) -> f64 {
        if self.steps < 2 || self.step == 0 || self.default == 0 {
            return 0.0;
        }
        (self.step as f64 - self.default as f64) / (self.steps as f64 - 1.0)
    }
}

/// GT2's damper fit: three coefficients of the square-root curve through the two
/// speed points. Integers in classic.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DamperFit {
    pub offset: i32,
    pub base: i32,
    pub gain: i32,
}

/// Per-axle tire curves.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AxleTire<U: UnitSystem> {
    /// Lateral force factor over slip angle.
    pub lateral: Curve<U::Angle, U::Factor>,
    /// Slip ratio -> longitudinal force and lateral cap (one x table, two outputs).
    pub slip: Vec<SlipPoint<U>>,
    pub peak_slip_drive: U::Factor,
    pub peak_slip_brake: U::Factor,
    /// Load -> grip term.
    pub load: Curve<U::Force, i32>,
    pub camber: Curve<U::Angle, U::Factor>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SlipPoint<U: UnitSystem> {
    pub slip: U::Factor,
    pub force: U::Factor,
    pub lateral_cap: U::Factor,
}

/// Grip per surface class (Q8: 256 = 100 %) and its inverse (Q8 of 1 / grip).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SurfaceGrip {
    pub grip: [u16; 8],
    pub inverse: [u16; 8],
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Alignment<U: UnitSystem> {
    pub camber: PerAxle<U::Angle>,
    /// Toe in the set-up's steps (0 = none).
    pub toe: PerAxle<i16>,
}

/// GT2's drive codes (drivetrain block +0; built by resident `80075F80` from the layout and the 4WD mode).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DriveCode {
    /// FR, MR, RR.
    #[default]
    Rear = 0,
    Front = 1,
    /// 4WD modes 0..4 (dirt courses force mode 4).
    AwdMode0 = 2,
    AwdMode1 = 3,
    AwdMode2 = 4,
    AwdMode3 = 5,
    AwdMode4 = 6,
}

impl DriveCode {
    pub const fn code(self) -> u8 {
        self as u8
    }
    pub const fn from_code(c: u8) -> Option<DriveCode> {
        Some(match c {
            0 => DriveCode::Rear,
            1 => DriveCode::Front,
            2 => DriveCode::AwdMode0,
            3 => DriveCode::AwdMode1,
            4 => DriveCode::AwdMode2,
            5 => DriveCode::AwdMode3,
            6 => DriveCode::AwdMode4,
            _ => return None,
        })
    }
    /// The AI's drive class (ovl0 `80030CC4`): 0 rear, 1 front / AWD mode 0, 2 AWD 1, 2, 4, 3 AWD 3.
    pub const fn ai_class(self) -> u8 {
        match self {
            DriveCode::Rear => 0,
            DriveCode::Front | DriveCode::AwdMode0 => 1,
            DriveCode::AwdMode1 | DriveCode::AwdMode2 | DriveCode::AwdMode4 => 2,
            DriveCode::AwdMode3 => 3,
        }
    }
}

/// Differential kinds (CAR-DATABASE-INVENTORY 6 `DiffKind`; the LSD letters `f r n m h v y t` in order).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DiffKind {
    #[default]
    None,
    Locked,
    Open,
    Lsd,
    LsdB,
    Viscous,
    YawControl,
    TorqueTransfer,
    /// A letter the table does not hold: GT2 keeps the raw byte (no database part has one).
    Raw(u8),
}

impl DiffKind {
    pub const fn code(self) -> u8 {
        match self {
            DiffKind::None => 0,
            DiffKind::Locked => 1,
            DiffKind::Open => 2,
            DiffKind::Lsd => 3,
            DiffKind::LsdB => 4,
            DiffKind::Viscous => 5,
            DiffKind::YawControl => 6,
            DiffKind::TorqueTransfer => 7,
            DiffKind::Raw(b) => b,
        }
    }
    pub const fn from_code(c: u8) -> DiffKind {
        match c {
            0 => DiffKind::None,
            1 => DiffKind::Locked,
            2 => DiffKind::Open,
            3 => DiffKind::Lsd,
            4 => DiffKind::LsdB,
            5 => DiffKind::Viscous,
            6 => DiffKind::YawControl,
            7 => DiffKind::TorqueTransfer,
            b => DiffKind::Raw(b),
        }
    }
}

/// Drivetrain block (car+0x39C).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DrivetrainSpec<U: UnitSystem> {
    pub drive: DriveCode,
    pub gear_count: u8,
    /// The axle whose wheel radius sets the revs per meter (0 front, 1 rear).
    pub ratio_axle: u8,
    pub center_split: U::Factor,
    pub center_limit: U::Factor,
    pub clutch_gain: i16,
    pub diff: PerAxle<DiffKind>,
    pub lsd_initial: PerAxle<i32>,
    pub lsd_accel: PerAxle<i32>,
    pub lsd_decel: PerAxle<i32>,
    pub clutch_rpm: Rpm,
    pub shift_rpm: Rpm,
    /// Per gear 1..n-1 (GT2 keeps six slots).
    pub downshift_rpm: [Rpm; 6],
    /// Overall ratios (gear x final, Q12), reverse then 1st..7th; a 2-speed box keeps the coupling's floor in slot 2.
    pub gear_ratios: [U::Factor; 8],
    pub revs_per_metre: [i32; 8],
    pub wheel_radius: PerAxle<U::Length>,
    pub inv_wheel_radius: PerAxle<i16>,
    pub tire_width: PerAxle<U::Length>,
    pub tire_sidewall: PerAxle<U::Length>,
    pub clutch_torque: U::Torque,
    /// 1.5 x the curve's peak torque.
    pub clutch_peak_torque: U::Torque,
    pub axle_spin_term: PerAxle<i32>,
    pub axle_inertia: PerAxle<i32>,
    pub inv_axle_inertia: i32,
    pub engine_inertia_gain: i32,
    pub wheel_inertia_term: PerAxle<i16>,
}

/// Brakes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Brakes<U: UnitSystem> {
    pub max_torque: PerAxle<U::Torque>,
    pub handbrake_torque: U::Torque,
    /// The brake controller's ABS gain per axle (K-CARDB-6).
    pub abs_gain: PerAxle<U::Factor>,
    /// Wheel radius over the brake torque (when both axles have brakes).
    pub radius_ratio: PerAxle<i16>,
}

/// Aero: air factor x area x coefficient.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Aero {
    pub drag_coef: i32,
    pub downforce_coef: PerAxle<i32>,
}

/// The compound's tire wear terms per axle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TireWearSetup {
    pub grip_scale: PerAxle<i16>,
    pub wear_rate: PerAxle<i16>,
    /// The fitted tires' cold start scale (Q12, 4096 = GT2's: the event's new-tire start as it is).
    /// Not GT2's; [`crate::resources::TireWearRules::for_car`] applies it.
    pub cold_start: i32,
}

impl Default for TireWearSetup {
    fn default() -> Self {
        TireWearSetup {
            grip_scale: PerAxle::default(),
            wear_rate: PerAxle::default(),
            cold_start: 4096,
        }
    }
}

/// The car's own TCS / ASC (car+0x47C..+0x486); AI cars use the AI table's instead.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Assists<U: UnitSystem> {
    pub tcs_target: U::Factor,
    pub tcs_gain: i16,
    pub tcs_speed_term: i16,
    pub asc: [i16; 2],
}

/// Constants built for the AI that every car carries.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AiConstants<U: UnitSystem> {
    /// Drive class 0..3 (index of the AI table).
    pub drive_class: u8,
    /// g x mean axle grip x lateral cap at zero slip, and its inverse.
    pub lateral_grip: i32,
    pub inv_lateral_grip: i16,
    /// The inverse deceleration: 1 / (g x the grip mix of the two axle grips).
    pub inv_decel: i16,
    pub top_speed_estimate: U::Speed,
    /// Mass over the brake torque at the wheel (the AI's braking distance).
    pub brake_decel_term: i32,
}

// a saved race has its cars' specs, to see that the cars are the ones it was driven with (`physics::kept`)
mod kept {
    use super::*;
    use classic_core::units::Classic;
    use engine_storage::{keep, keep_words};

    keep!(CarSpec<Classic> as CarSpec {
        geometry, mass, steering, engine, suspension, tires, surface_grip, alignment, drivetrain, brakes, aero, tire_wear, assists, ai, own
    });
    keep!(OwnTerms { engine_inertia, cg_drop_um });
    keep!(Geometry<Classic> as Geometry {
        box_half_length, box_half_width, frontal_width, frontal_height, front_axle_distance, rear_axle_distance, wheelbase, track,
        rear_weight_fraction, front_weight_fraction, half_track, cg_offset, ride_height, mean_ride_height, roll_moment_arm, pitch_moment_arm
    });
    keep!(MassProps<Classic> as MassProps {
        mass, inv_mass, inv_sprung_mass, inv_yaw_inertia, inv_pitch_inertia, inv_roll_inertia, weight, sprung_weight
    });
    keep!(Steering<Classic> as Steering { angle_b, max_angle, bands, limit, analog_rate, ackermann });
    keep!(SteerBand<Classic> as SteerBand { speed, angle });
    keep!(EngineSpec<Classic> as EngineSpec { torque_curve, rev_limit, idle, friction, turbo });
    keep!(TurboSpec<Classic> as TurboSpec { gauge_max, stages });
    keep!(BoostStage<Classic> as BoostStage { rpm, boost, b, curvature, kind });
    keep!(AxleSuspension<Classic> as AxleSuspension {
        bump_stop_start, stroke_min, stroke_max_droop, stroke_ref, static_deflection, spring_rate, bound, rebound, anti_roll_rate,
        bump_rubber_rate, unsprung_mass, unsprung_weight
    });
    keep!(DamperFit { offset, base, gain });
    keep!(AxleTire<Classic> as AxleTire { lateral, slip, peak_slip_drive, peak_slip_brake, load, camber });
    keep!(SlipPoint<Classic> as SlipPoint { slip, force, lateral_cap });
    keep!(SurfaceGrip { grip, inverse });
    keep!(Alignment<Classic> as Alignment { camber, toe });
    keep_words!(DriveCode { Rear, Front, AwdMode0, AwdMode1, AwdMode2, AwdMode3, AwdMode4 });
    keep_words!(DiffKind { None, Locked, Open, Lsd, LsdB, Viscous, YawControl, TorqueTransfer, Raw(code: u8) });
    keep!(DrivetrainSpec<Classic> as DrivetrainSpec {
        drive, gear_count, ratio_axle, center_split, center_limit, clutch_gain, diff, lsd_initial, lsd_accel, lsd_decel, clutch_rpm,
        shift_rpm, downshift_rpm, gear_ratios, revs_per_metre, wheel_radius, inv_wheel_radius, tire_width, tire_sidewall, clutch_torque,
        clutch_peak_torque, axle_spin_term, axle_inertia, inv_axle_inertia, engine_inertia_gain, wheel_inertia_term
    });
    keep!(Brakes<Classic> as Brakes { max_torque, handbrake_torque, abs_gain, radius_ratio });
    keep!(Aero { drag_coef, downforce_coef });
    keep!(TireWearSetup { grip_scale, wear_rate, cold_start });
    keep!(Assists<Classic> as Assists { tcs_target, tcs_gain, tcs_speed_term, asc });
    keep!(AiConstants<Classic> as AiConstants {
        drive_class, lateral_grip, inv_lateral_grip, inv_decel, top_speed_estimate, brake_decel_term
    });
}
