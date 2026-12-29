//! Quantities with units.
//!
//! **Classic** quantities hold GT2's integers exactly. Their arithmetic is GT2's (truncation, wrap, the helpers
//! of [`crate::math`]) and lives in the classic systems, not here.
//! **Modern** quantities are f64 in SI units. A classic-contract component is generic over [`UnitSystem`]: the same
//! struct is `RigidBody<Classic>` (bit-exact) or `RigidBody<Modern>` (f64). Consumers outside the classic contract
//! (renderer feed, audio, HUD drawing) read everything through [`Quantity::to_si`].

mod keep;

use core::fmt::Debug;

/// A value with a unit.
pub trait Quantity: Copy + Default + PartialEq + Debug + 'static {
    /// The value in SI units (m, s, kg, rad, N, N.m, Pa; fractions as 0..1). `NaN` for a classic field whose unit
    /// no inventory has proved yet ([`Unproven`]).
    fn to_si(self) -> f64;
}

macro_rules! quantity {
    ($(#[$m:meta])* $name:ident($inner:ty) = $scale:expr) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, PartialOrd)]
        pub struct $name(pub $inner);
        impl Quantity for $name {
            #[inline]
            fn to_si(self) -> f64 {
                self.0 as f64 * ($scale)
            }
        }
    };
}

const TAU: f64 = core::f64::consts::TAU;

// ---------------------------------------------------------------------------------------------------------
// Classic (GT2's integers)

quantity!(
    /// Physics length, m x 4096 (20.12), s32: body position car+0x688..
    PhysLen(i32) = 1.0 / 4096.0
);
quantity!(
    /// Course / render length, 1/65536 m, s32: render position car+0x830, course files.
    CourseLen(i32) = 1.0 / 65536.0
);
quantity!(
    /// Distance along the course, 1/65536 m, s32 (segment index in the high half): car+0x630.
    CourseDistanceQ(i32) = 1.0 / 65536.0
);
quantity!(
    /// Speed, m/s x 4096, s32: velocity car+0x654.., speed car+0x6D0, wheel speeds.
    SpeedQ12(i32) = 1.0 / 4096.0
);
quantity!(
    /// Speedometer, mph x 100, u16: car+0x6DA.
    Mph100(u16) = 0.44704 / 100.0
);
quantity!(
    /// Angle, 4096 a turn, s16: heading, pitch, roll, steering, wheel yaw.
    Ang4096(i16) = TAU / 4096.0
);
quantity!(
    /// Yaw rate, angle units/s x 128, s32: car+0x678 (step = rate x dt >> 23;code).
    YawRate128(i32) = TAU / 4096.0 / 128.0
);
quantity!(
    /// Time step, s in 16.16: 2184 = 1/30 s, 1092 = 1/60 s.
    Dt1616(i32) = 1.0 / 65536.0
);
quantity!(
    /// A unit factor, x 4096 (4.12 / Q12): matrix entries, grip and blend factors, time scale.
    Q12(i32) = 1.0 / 4096.0
);
quantity!(
    /// Force, 1/4 N, s32.
    ForceQ4(i32) = 0.25
);
quantity!(
    /// Torque, 1/4 N.m, s32: engine, brakes, axles.
    TorqueQ4(i32) = 0.25
);
quantity!(
    /// Mass, kg x 4: car+0x54.
    MassQ4(i32) = 0.25
);
quantity!(
    /// Engine speed, rev/s x 4096, s32: car+0x650 (rpm = x 60;exact).
    EngineSpeedQ12(i32) = TAU / 4096.0
);
quantity!(
    /// Axle / wheel angular speed, rad/s x 4096, s32: car+0x660 / +0x664 (exact).
    AxleSpinQ12(i32) = 1.0 / 4096.0
);
quantity!(
    /// Turbo boost, bar x 4096: car+0x64C / +0x64E, +0x76E (exact). SI: Pa.
    BoostQ12(i32) = 100_000.0 / 4096.0
);
quantity!(
    /// Pedal or demand, 0..4096 = 0..1, s16: throttle car+0x63C, brake car+0x63E, brake demand wheel+0x60.
    PedalQ12(i16) = 1.0 / 4096.0
);
quantity!(
    /// Engine revolutions per minute (plain integer): tachometer car+0x6D8. SI: rad/s.
    Rpm(i32) = TAU / 60.0
);
quantity!(
    /// A classic field whose unit no inventory has proved yet (pitch and roll rates, some scratch terms). The raw
    /// integer is exact; [`Quantity::to_si`] returns NaN so nothing outside the classic contract misreads it.
    Unproven(i32) = f64::NAN
);

/// GT2's race ticks per second.
pub const TICK_HZ: u64 = 30;
/// Race clock units per second (GT2's race clock adds 100 per tick).
pub const U_PER_SECOND: u64 = 3000;
/// Race clock units per tick.
pub const U_PER_TICK: u64 = U_PER_SECOND / TICK_HZ;

/// Race clock units, 1/3000 s, u32: +100 a tick at 30 Hz. Not generic: both strategies keep the
/// race clock as an integer (proposal: modern tick rates that divide 3000).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ClockUnits(pub u32);
impl Quantity for ClockUnits {
    fn to_si(self) -> f64 {
        self.0 as f64 / U_PER_SECOND as f64
    }
}

/// A shown race time, ms (lap and line times are truncated to the ms).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RaceTimeMs(pub u32);
impl Quantity for RaceTimeMs {
    fn to_si(self) -> f64 {
        self.0 as f64 / 1000.0
    }
}

/// Video fields, 1/60 s: the race hold, countdown and finish sequence count fields.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Fields(pub i32);
impl Quantity for Fields {
    fn to_si(self) -> f64 {
        self.0 as f64 / 60.0
    }
}

// ---------------------------------------------------------------------------------------------------------
// Modern (SI, f64)

quantity!(
    /// Meters.
    Meters(f64) = 1.0
);
quantity!(
    /// Meters per second.
    MetersPerSecond(f64) = 1.0
);
quantity!(
    /// Radians.
    Radians(f64) = 1.0
);
quantity!(
    /// Radians per second.
    RadiansPerSecond(f64) = 1.0
);
quantity!(
    /// Seconds.
    Seconds(f64) = 1.0
);
quantity!(
    /// A dimensionless ratio or factor (1.0 = unity).
    Ratio(f64) = 1.0
);
quantity!(
    /// Newtons.
    Newtons(f64) = 1.0
);
quantity!(
    /// Newton meters.
    NewtonMeters(f64) = 1.0
);
quantity!(
    /// Kilograms.
    Kilograms(f64) = 1.0
);
quantity!(
    /// Pascals (boost is shown in bar: / 1e5).
    Pascals(f64) = 1.0
);

// ---------------------------------------------------------------------------------------------------------
// Unit systems

/// Which physics strategy a world runs (CHARTER section 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PhysicsKind {
    /// GT2-exact: fixed point, 30 Hz, GT2's order, lags and quirks. The game's test oracle.
    Classic,
    /// f64, free tick rate, the one-frame render/sound lags fixed. Makes the replays and ghosts players get.
    Modern,
}

/// The quantity types a world uses. Generic code names `U::Speed` etc.; the classic and modern worlds are two
/// monomorphized copies of the same systems' shapes.
pub trait UnitSystem: Copy + Default + Debug + PartialEq + 'static {
    const KIND: PhysicsKind;
    /// Body position, offsets, ground heights.
    type Length: Quantity;
    /// Render / course frame positions.
    type CourseLength: Quantity;
    /// Distance along the course (progress, lap lines).
    type CourseDistance: Quantity;
    type Speed: Quantity;
    type Angle: Quantity;
    type AngularRate: Quantity;
    type Dt: Quantity;
    /// Dimensionless: matrix entries, grip, blends, time scale.
    type Factor: Quantity;
    type Force: Quantity;
    type Torque: Quantity;
    type Mass: Quantity;
    type EngineSpeed: Quantity;
    type AxleSpin: Quantity;
    type Boost: Quantity;
    type Pedal: Quantity;
    /// Rates no inventory has given a unit yet (classic: [`Unproven`]).
    type RawRate: Quantity;
}

/// GT2's fixed point.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Classic;

impl UnitSystem for Classic {
    const KIND: PhysicsKind = PhysicsKind::Classic;
    type Length = PhysLen;
    type CourseLength = CourseLen;
    type CourseDistance = CourseDistanceQ;
    type Speed = SpeedQ12;
    type Angle = Ang4096;
    type AngularRate = YawRate128;
    type Dt = Dt1616;
    type Factor = Q12;
    type Force = ForceQ4;
    type Torque = TorqueQ4;
    type Mass = MassQ4;
    type EngineSpeed = EngineSpeedQ12;
    type AxleSpin = AxleSpinQ12;
    type Boost = BoostQ12;
    type Pedal = PedalQ12;
    type RawRate = Unproven;
}

/// f64, SI.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Modern;

impl UnitSystem for Modern {
    const KIND: PhysicsKind = PhysicsKind::Modern;
    type Length = Meters;
    type CourseLength = Meters;
    type CourseDistance = Meters;
    type Speed = MetersPerSecond;
    type Angle = Radians;
    type AngularRate = RadiansPerSecond;
    type Dt = Seconds;
    type Factor = Ratio;
    type Force = Newtons;
    type Torque = NewtonMeters;
    type Mass = Kilograms;
    type EngineSpeed = RadiansPerSecond;
    type AxleSpin = RadiansPerSecond;
    type Boost = Pascals;
    type Pedal = Ratio;
    type RawRate = RadiansPerSecond;
}

/// A 3-vector in the physics frame (classic: world x, world -z, up).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3<Q> {
    pub x: Q,
    pub y: Q,
    pub z: Q,
}

/// A 3x3 basis (classic: s16 4.12 rows; car+0x694 forward, lateral, up).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Basis<F> {
    pub forward: Vec3<F>,
    pub lateral: Vec3<F>,
    pub up: Vec3<F>,
}

/// A rigid transform for drawing: rotation and translation (classic render matrix car+0x81C: s16 4.12 + s32).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Transform<F, L> {
    pub rotation: [[F; 3]; 3],
    pub translation: Vec3<L>,
}

/// A piecewise-linear curve (classic: GT2's tables with their own lookup rounding).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Curve<X, Y> {
    pub points: Vec<(X, Y)>,
}

#[cfg(test)]
mod tests;
