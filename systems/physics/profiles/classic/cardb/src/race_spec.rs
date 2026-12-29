//! [`RaceSpec`]: one car's race spec, typed (field sources and units).
//!
//! **Lossless and in the database's own units.** Every value is the integer the builder makes (GT2's 0x1C0-byte
//! race spec, `80077124`), held in a newtype that names its unit: millimeters, kilograms, percent, rpm in
//! steps of 10 or 100, ratios x 1000, the tire curves' byte scales. The physics' spec expansion
//! (`gt2_world::physics::spec_expand`) turns them into the world's units. Nothing here knows where GT2 keeps the
//! bytes: the byte codec of the classic spec is `gt2_world::classic::spec` (and `gt2-fixtures`' `spec_layout` for
//! captures). Every byte the builder writes has a field (the two the expansion does not read:
//! [`Body::chassis_unknown_19`], [`Gearbox::clutch_kind`]). Moved here from `gt2_world::cardb`;
//! `gt2-world` re-exports it.

/// Millimeters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Mm(pub i32);
/// Kilograms.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Kg(pub i32);
/// Percent (100 = 1.0; also Cd / Cl x 100).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Percent(pub i32);
/// Engine speed in steps of 10 rpm.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Rpm10(pub i32);
/// Engine speed in steps of 100 rpm.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Rpm100(pub i32);
/// A gear or final-drive ratio x 1000 (the stored u16; 0xFFFF = an unused gear slot).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Ratio1000(pub i32);
/// Whole degrees.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Degrees(pub i32);
/// Tenths of a degree.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Deg10(pub i32);

impl Mm {
    pub fn meters(self) -> f64 {
        self.0 as f64 / 1000.0
    }
}
impl Rpm10 {
    pub const fn rpm(self) -> i32 {
        self.0 * 10
    }
}
impl Rpm100 {
    pub const fn rpm(self) -> i32 {
        self.0 * 100
    }
}

/// One car's race spec: what the physics' spec expansion reads.
#[derive(Clone, Default, PartialEq)]
pub struct RaceSpec {
    /// Dimensions, mass, inertias, grip and aero.
    pub body: Body,
    /// Torque curve, limits, turbo.
    pub engine: Engine,
    /// Gearbox and clutch.
    pub gearbox: Gearbox,
    /// Drive layout and inertias.
    pub drivetrain: Drivetrain,
    /// Differentials.
    pub lsd: Lsd,
    /// Brakes.
    pub brakes: Brakes,
    /// Steering.
    pub steering: Steering,
    /// Front, rear.
    pub suspension: [AxleSuspension; 2],
    /// Front, rear.
    pub tires: [Tire; 2],
    /// Grip per surface class, % (the tire's surface table: tarmac, guide, green, sand, gravel, dirt, wet, 8th).
    pub surface_grip: [Percent; 8],
    /// Traction and stability control.
    pub assists: Assists,
    /// The fitted tires' own scales (neutral for every GT2 tire).
    pub tire_scales: TireScales,
    /// The fitted graded parts' modifiers (neutral for every GT2 car).
    pub part_scales: super::part_scales::PartScales,
}

/// The derived text, with the tire and part scales only when they are not neutral: a GT2 car's text stays the one legacy
/// prints (the spec comparisons in `tests/spec_rows.rs` and `tests/builder.rs` read it).
impl std::fmt::Debug for RaceSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("RaceSpec");
        d.field("body", &self.body)
            .field("engine", &self.engine)
            .field("gearbox", &self.gearbox)
            .field("drivetrain", &self.drivetrain)
            .field("lsd", &self.lsd)
            .field("brakes", &self.brakes)
            .field("steering", &self.steering)
            .field("suspension", &self.suspension)
            .field("tires", &self.tires)
            .field("surface_grip", &self.surface_grip)
            .field("assists", &self.assists);
        if !self.tire_scales.is_neutral() {
            d.field("tire_scales", &self.tire_scales);
        }
        if !self.part_scales.is_neutral() {
            d.field("part_scales", &self.part_scales);
        }
        d.finish()
    }
}

/// A fitted tire set's three scales over its compound, Q12: 4096 = 1.0 =
/// GT2's tire, which leaves every result as it was. Not GT2's: the rolled tire parts set them; both physics models
/// read them through the spec expansion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TireScales {
    /// Scales the compound's grip (the axle grip the load curves are built from; with it the AI's grip constants).
    pub grip: i32,
    /// Scales the car's wear rate (GT2's two per-axle wear terms).
    pub wear: i32,
    /// Scales how far below zero a new tire's wear counter starts: the length of the cold phase (GT2's per-event
    /// new-tire start, per car). 0: a new tire is warm at once.
    pub cold: i32,
}

impl TireScales {
    pub const ONE: i32 = 4096;
    pub const NEUTRAL: TireScales = TireScales {
        grip: TireScales::ONE,
        wear: TireScales::ONE,
        cold: TireScales::ONE,
    };

    /// From real factors (1.0 = neutral), rounded to Q12.
    pub fn from_factors(grip: f64, wear: f64, cold: f64) -> TireScales {
        let q = |v: f64| (v * f64::from(TireScales::ONE)).round().clamp(0.0, 16.0 * 4096.0) as i32;
        TireScales {
            grip: q(grip),
            wear: q(wear),
            cold: q(cold),
        }
    }

    pub fn is_neutral(&self) -> bool {
        *self == TireScales::NEUTRAL
    }
}

impl Default for TireScales {
    fn default() -> Self {
        TireScales::NEUTRAL
    }
}

/// Body dimensions, mass, inertias, grip and aero.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Body {
    /// From the car model's box (race init overrides the builder's value).
    pub box_length: Mm,
    /// From the car model's box (as box_length).
    pub box_width: Mm,
    /// Body width (frontal area: 95 % of it is used).
    pub width: Mm,
    /// Body height.
    pub height: Mm,
    /// Wheelbase.
    pub wheelbase: Mm,
    /// Front weight share.
    pub front_weight: Percent,
    /// Front, rear (race init replaces them from the model).
    pub track: [Mm; 2],
    /// Mass.
    pub weight: Kg,
    /// Inertias in the database's step of 400 (0 = keep the record's value).
    pub yaw_inertia_x400: u8,
    /// Pitch inertia in the database's step of 400 (0 = keep the record's value).
    pub pitch_inertia_x400: u8,
    /// Roll inertia in the database's step of 400 (0 = keep the record's value).
    pub roll_inertia_x400: u8,
    /// Front, rear.
    pub ride_height: [Mm; 2],
    /// The chassis' grip scale per axle (0 = 100 %).
    pub chassis_grip: [Percent; 2],
    /// Drag coefficient Cd x 100.
    pub drag: Percent,
    /// Downforce coefficients Cl x 100, front and rear.
    pub downforce: [Percent; 2],
    /// The chassis record's byte +0x13 (spec+0x5C; no reader known).
    pub chassis_unknown_19: u8,
}

/// Engine: the torque curve, limits and the turbo.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Engine {
    /// Idle speed.
    pub idle: Rpm10,
    /// Redline.
    pub redline: Rpm100,
    /// 0 = the last curve point.
    pub rev_limit: Rpm100,
    /// Points used of the 16.
    pub curve_points: u8,
    /// The torque curve's engine speeds.
    pub rpm_points: [Rpm100; 16],
    /// Torque at each point, kgf.m x 100 / the builder's scale (x 160564 >> 12 =
    /// 1/4 N.m per 1/100 kgf.m... the stored u16).
    pub torque_points: [u16; 16],
    /// Engine drag torque, kgf.m (at the top rev point).
    pub drag_kgfm: u8,
    /// The engine power multiplier x 10 (the opponent's power); 0 = 1000.
    pub power_x10: u16,
    /// The upgrades' power product, permille; 0 = 1000.
    pub upgrade_permille: u16,
    /// The turbo kit's power at low rpm, % (0 = 100).
    pub turbo_low_rpm_power: Percent,
    /// The turbo kit's boost.
    pub turbo: Turbo,
}

/// The turbo kit's boost (bar x 10) and its two stages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Turbo {
    /// The boost gauge's maximum, bar x 10.
    pub gauge_max_x10: u8,
    /// The two boost stages.
    pub stages: [BoostStage; 2],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BoostStage {
    /// The stage's engine speed.
    pub rpm: Rpm100,
    /// Boost, bar x 10.
    pub boost_x10: u8,
    /// The stage's second boost term, bar x 10.
    pub b_x10: u8,
    /// The shape kind (0 parabola; 1 and 2 are dead code: K-CARDB-4); values >= 3 are taken as 0.
    pub kind: u8,
}

/// Gearbox and clutch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Gearbox {
    /// Reverse, 1st..7th.
    pub ratios: [Ratio1000; 8],
    /// Final drive ratio.
    pub final_drive: Ratio1000,
    /// Forward gears.
    pub gear_count: u8,
    /// Clutch / flywheel inertia (0 = keep the record's).
    pub clutch_inertia: u8,
    /// Clutch release speed.
    pub clutch_release: Rpm10,
    /// The clutch torque, kgf.m.
    pub clutch_torque_kgfm: u8,
    /// A sports / full-custom box whose ratios are filled at race init from the auto level (unless the set-up holds
    /// its ratios: flag 0x80 clears this).
    pub adjustable: bool,
    /// The auto level, x 10 km/h (255 = the top speed table's own value).
    pub auto_level: u8,
    /// The clutch record's kind byte (spec+0x33).
    pub clutch_kind: u8,
}

/// Drive layout and inertias.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Drivetrain {
    /// 0 FR, 1 FF, 2 4WD, 3 MR, 4 RR (values >= 5 are set to 0).
    pub layout: u8,
    /// 4WD mode 0..4 (254 = none).
    pub awd_mode: u8,
    /// The 4WD front split, % (255 for most cars).
    pub center_split: Percent,
    /// Front, rear: wheel and drive-shaft inertias (raw database units).
    pub wheel_inertia: [u8; 2],
    /// Front, rear drive-shaft inertias (raw database units).
    pub drive_inertia: [u8; 2],
}

/// Differentials (front, rear).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lsd {
    /// The kind letter of each axle (`f r n m h v y t`, mapped by the race overlay's letter table).
    pub kind: [i8; 2],
    /// Initial torque, front and rear (raw).
    pub initial: [u8; 2],
    /// Acceleration locking, front and rear (raw).
    pub accel: [u8; 2],
    /// Deceleration locking, front and rear (raw).
    pub decel: [u8; 2],
}

/// Brakes: torque in steps of 98 N.m.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Brakes {
    /// Brake torque front, rear (steps of 98 N.m).
    pub torque: [u8; 2],
    /// Handbrake torque (steps of 98 N.m).
    pub handbrake: u8,
    /// The brake controller's per-axle value (an ABS gain, K-CARDB-6), x 10.
    pub balance: [u8; 2],
}

/// Steering.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Steering {
    /// Speed bands used.
    pub band_count: u8,
    /// Speed bands (x 128 in the car).
    pub speed_bands: [u8; 6],
    /// Angle bands, 0.1 degrees (the code divides by 1800).
    pub angle_bands: [u8; 6],
    /// The steering's second angle.
    pub angle_b: Degrees,
    /// Maximum steering angle.
    pub max_angle: Degrees,
    /// The analog steering rate's angle, 0.1 degrees.
    pub angle_limit_x10: u8,
}

/// One axle's suspension and alignment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AxleSuspension {
    /// The spring setting: a position 10..255 mapped onto the overlay's spring range (K-CARDB-7).
    pub spring: u8,
    /// Stabilizer (GT2's step; unit not decoded).
    pub stabilizer: u8,
    /// Bump rubber (GT2's step; unit not decoded).
    pub bump_rubber: u8,
    /// Unsprung mass per wheel, kg x 4 (40 = 10 kg).
    pub unsprung_mass_x4: u8,
    /// Bound (compression) damper.
    pub bound: Damper,
    /// Rebound damper.
    pub rebound: Damper,
    /// The damper speed scale (100 for every car).
    pub damper_speed_scale: u8,
    /// Camber.
    pub camber: Deg10,
    /// 128 = no toe.
    pub toe: u8,
    /// Bump travel.
    pub bump_travel: Mm,
    /// Droop travel.
    pub droop_travel: Mm,
}

/// A damper: forces (49 N per unit) at two stroke speeds (the speed points, 30 / 70 = 0.3 / 0.7 m/s at scale 100).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Damper {
    /// The low stroke speed point (30 = 0.3 m/s at scale 100).
    pub low_speed: u8,
    /// Force at the low stroke speed (49 N per unit).
    pub low_force: u8,
    /// The high stroke speed point (70 = 0.7 m/s at scale 100).
    pub high_speed: u8,
    /// Force at the high stroke speed (49 N per unit).
    pub high_force: u8,
}

/// One axle's tire: size, compound grip and the compound's curves (bytes in the database's scales).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tire {
    /// Tire size.
    pub size: TireSize,
    /// The compound's grip (175-centered for wear; the curves use it / 100; 0 = 100).
    pub compound_grip: u8,
    /// Lateral force over slip angle: x 255 = 90 degrees, y 200 = 1.0.
    pub lateral: ByteCurve<8>,
    /// Slip-ratio curves, drive side (negative slip) and brake side: x 255 = 1.0, force and lateral cap 200 = 1.0.
    pub slip: [SlipSide; 2],
    /// Load curve: x in the database's load unit, y 200 = 1.0.
    pub load: ByteCurve<4>,
    /// Camber curve: x 255 = 20 degrees (227 / 4096 turn), y 200 = 1.0.
    pub camber: ByteCurve<4>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TireSize {
    /// Rim diameter, inches.
    pub rim_inches: u8,
    /// Width code (radius term: (code x 40960 + 20480) / 1000).
    pub width_code: u8,
    /// Profile (aspect ratio).
    pub profile: Percent,
}

/// A curve of byte points (the first point is forced to (0, 0) by the expansion, in the spec too).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ByteCurve<const N: usize> {
    pub count: u8,
    pub x: [u8; N],
    pub y: [u8; N],
}

impl<const N: usize> Default for ByteCurve<N> {
    fn default() -> Self {
        ByteCurve {
            count: 0,
            x: [0; N],
            y: [0; N],
        }
    }
}

/// One side of the slip-ratio curves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SlipSide {
    /// Points used.
    pub count: u8,
    /// Slip ratio per point (255 = 1.0).
    pub slip: [u8; 6],
    /// Force per point (200 = 1.0).
    pub force: [u8; 6],
    /// Lateral cap per point (200 = 1.0).
    pub lateral_cap: [u8; 6],
}

/// The car's own traction control and stability control settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Assists {
    /// Traction control level.
    pub tcs_level: u8,
    /// Traction control speed term (raw).
    pub tcs_speed_term: u8,
    /// Traction control target slip (raw).
    pub tcs_target: u8,
    /// Stability control (ASC) term (raw).
    pub asc_term: u8,
    /// Stability control (ASC) level.
    pub asc_level: u8,
}

#[cfg(test)]
mod tire_scales_tests;
