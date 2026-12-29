//! The modern car's constants in SI units, derived once per drive from the classic spec (the race spec expansion's
//! integers) through real-unit forms. Every
//! conversion below names the formula it follows. Nothing here runs per tick.

use super::curve::Curve;
use profile_classic::components::spec::{CarSpec, DiffKind, DriveCode};
use profile_classic::resources::AiClassRow;
use classic_core::units::Classic;

const TAU: f64 = core::f64::consts::TAU;
/// Q12 -> 1.0.
const Q12: f64 = 1.0 / 4096.0;
/// Physics length m x 4096 -> m.
const M: f64 = 1.0 / 4096.0;
/// 1/4 N (or 1/4 N.m) -> N (N.m).
const N: f64 = 0.25;
/// Angle units (4096 a turn) -> rad.
const ANG: f64 = TAU / 4096.0;
/// Gravity (GT2: 40141 / 4096 = 9.8 m/s^2).
pub const G: f64 = 9.8;

/// GT3's yaw inertia per kg of race mass (kg.m^2): the median of 235 cars' chassis rows (100 x the inertia byte over
/// the weight + 120 kg); 80 % of them lie within 5.37 to 5.65.
pub const GT3_YAW_PER_KG: f64 = 5.53;
/// GT3's transfer height over the ride height (m): its chassis rows' 59 mm, the same on nearly every car.
pub const GT3_TRANSFER_M: f64 = 0.059;

/// One axle's tire: the tire curve tables, the lateral (slip-angle) curve, the longitudinal (slip-ratio)
/// curves and the lateral cap, the load and camber curves.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TireParams {
    /// Slip angle (rad, 0..pi/2) -> lateral coefficient.
    pub lateral: Curve,
    /// Slip ratio (-1 drive .. +1 brake) -> longitudinal coefficient A.
    pub long_a: Curve,
    /// Slip ratio -> the lateral cap B (combined slip).
    pub long_b: Curve,
    /// The slip ratios of the largest A on the drive side (negative) and the brake side (positive).
    pub peak_slip_drive: f64,
    pub peak_slip_brake: f64,
    /// Load (N) -> the friction force available at that load (N; mu(load) x load with the axle grip).
    pub load: Curve,
    /// |camber| (rad) -> grip factor.
    pub camber: Curve,
    /// Static camber (rad, signed as GT2 keeps it).
    pub static_camber: f64,
    pub radius: f64,
    /// One wheel's spin inertia (kg.m^2;wheel inertia spec+0x64 / 4, 5x a real wheel: kept).
    pub wheel_inertia: f64,
    /// The axle's drive-line inertia beyond its two wheels (kg.m^2; the drive inertia x final).
    pub drive_inertia: f64,
    pub brake_torque: f64,
    /// The wheel's brake torque at full pedal under `BrakeSize::Real` (N.m; [`ModernParams::brake_sizing`],
    /// set when the modern cars are built; 0 = not sized: GT2's `brake_torque`).
    pub brake_capacity: f64,
    /// The ABS slip gain (car+0x450, 12.0 in every test car).
    pub abs_gain: f64,
    /// Wear terms: per |slip ratio| and per |lateral coefficient| (raw Q12
    /// factors, the integer form's car+0x478 / car+0x474) and the axle's sprung weight (N).
    pub wear_slip: f64,
    pub wear_lateral: f64,
    /// The fitted tires' cold start scale (Q12; `TireWearSetup::cold_start`): the car's value on
    /// both axles.
    pub cold_start: i32,
    pub sprung_weight: f64,
    pub diff: DiffKind,
    /// LSD: the initial torque (N.m) and the power / overrun factors; viscous: speed-difference cap (m/s) and the
    /// torque per (m/s)^2.
    pub lsd_initial: f64,
    pub lsd_accel: f64,
    pub lsd_decel: f64,
    pub half_track: f64,
    /// CG to the axle (m, positive).
    pub axle_distance: f64,
    pub ride_height: f64,
    /// Spring rate per wheel (N/m;axle+0x0C / 4).
    pub spring_rate: f64,
    /// The stabilizer (anti-roll) couple's rate (N/m^2;the couple is
    /// quadratic, `F = k_ar d |d|` with d the left-right stroke difference in m; axle+0x28 / 4). Read by the body
    /// attitude (modern's linear bar `k_bar = stab_scale x anti_roll` N/m)
    /// and, with `stab_load_split`, the lateral load split.
    pub anti_roll: f64,
    /// The suspension's stroke points (m, GT2's sign: extension positive):
    /// the static deflection (axle+0x0A, negative), the bump rubber's start (axle+0x00), the stroke
    /// minimum (axle+0x02) and full droop (axle+0x04); the bump rubber's rate (N/m^2, quadratic: axle+0x2C / 4) and
    /// the unsprung weight per wheel (N, axle+0x32 / 4).
    pub static_stroke: f64,
    pub bump_start: f64,
    pub stroke_min: f64,
    pub droop: f64,
    pub bump_rubber: f64,
    pub unsprung_weight: f64,
    /// The dampers: bound (compressing) and rebound (extending).
    pub bound: DamperCurve,
    pub rebound: DamperCurve,
    /// The bound and rebound settings' signed positions from the row's default as a share of the
    /// row's span (-1..1; 0 = the default or unknown), for `ModernGlobals::damper_range` = `Wide`.
    pub damper_position: [f64; 2],
}

/// One direction of GT2's degressive damper in real units: `F(v) = base + gain sqrt(v - offset)` for a stroke speed
/// v >= 0 (m/s), `F(0) = 0` (the fit's base and gain in 1/4 N, the offset in m/s Q12;
/// a rejected fit is all zeros: no force).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DamperCurve {
    pub offset: f64,
    pub base: f64,
    pub gain: f64,
}

impl DamperCurve {
    fn from_fit(f: &profile_classic::components::spec::DamperFit) -> DamperCurve {
        DamperCurve {
            offset: f.offset as f64 * Q12,
            base: f.base as f64 * N,
            gain: f.gain as f64 * N,
        }
    }

    /// The force at stroke speed `v` (m/s, >= 0), N.
    pub fn at(&self, v: f64) -> f64 {
        if self.gain == 0.0 && self.base == 0.0 {
            return 0.0;
        }
        self.base + self.gain * (v - self.offset).max(0.0).sqrt()
    }
}

/// The sizing of one car's brakes ([`ModernParams::brake_sizing`]); per axle front, rear.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BrakeSizing {
    /// The sizing state's wheel load (N) and peak brake force (N), and the car's deceleration there (m/s^2).
    pub load: [f64; 2],
    pub force: [f64; 2],
    pub decel: f64,
    /// The wheel's brake torque at the limit there (`F r + J a_x / r`, N.m), GT2's torque (with the balance knob), the common scale and
    /// the capacity (N.m per wheel).
    pub need: [f64; 2],
    /// The rotating inertia each wheel's brake slows (kg.m^2, per wheel).
    pub inertia: [f64; 2],
    pub gt2: [f64; 2],
    pub scale: f64,
    pub capacity: [f64; 2],
}

/// The engine.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EngineParams {
    /// Engine speed (rad/s) -> full-throttle torque (N.m), the full-boost curve for a turbo engine.
    pub torque: Curve,
    /// Friction torque per rad/s (N.m s): F = c omega.
    pub friction: f64,
    pub rev_limit_rpm: f64,
    pub idle_rpm: f64,
    /// Engine inertia (kg.m^2; spec+0x2B / 100).
    pub inertia: f64,
    pub turbo: Option<TurboParams>,
    /// The peak of the torque curve (N.m).
    pub peak_torque: f64,
}

/// The turbo's stages (real form): a boost multiplier `1 + b(rpm)` per stage, a
/// parabola peaking at `peak` bar at `rpm`, capped at `1 + max`, and each stage's lag rate (1/s).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TurboParams {
    pub max_bar: f64,
    pub stages: Vec<TurboStage>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TurboStage {
    pub peak_bar: f64,
    pub rpm: f64,
    pub kind: u8,
    /// d state / dt = (target - state) x rate.
    pub rate: f64,
}

impl TurboParams {
    /// `F84(x0, x1)`: the multiplier with each stage's own input rpm, capped.
    pub fn multiplier(&self, x: [f64; 2]) -> f64 {
        let mut m = 1.0;
        for (i, s) in self.stages.iter().enumerate() {
            if s.peak_bar == 0.0 || s.rpm <= 0.0 {
                continue;
            }
            let x = x[i.min(1)];
            let c = s.peak_bar / (s.rpm * s.rpm);
            let d = x - s.rpm;
            m += if x < s.rpm {
                match s.kind {
                    0 => s.peak_bar - c * d * d,
                    1 => c * x * x,
                    2 => s.peak_bar * x / s.rpm,
                    _ => 0.0,
                }
            } else if x < 3.0 * s.rpm {
                s.peak_bar - c / 4.0 * d * d
            } else {
                0.0
            };
        }
        m.min(1.0 + self.max_bar)
    }
}

/// The transmission kind by GT2's gear count.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum TransmissionKind {
    /// Three or more fixed gears through the clutch (every car but two).
    #[default]
    Geared,
    /// GT2's 1-speed hybrid box (`8004522C`, the Prius): a free-running engine whose speed is scheduled by the road
    /// speed, an electric motor's constant torque and the engine's power through the speed ratio ([`HYBRID`]).
    Hybrid,
    /// GT2's 2-speed box (`80045058`, the Logo): forward and reverse, with a continuously variable coupling ratio
    /// `s` in `[floor, 1]` on gear 1's overall ratio (engine speed = s x the wheel side), slewing toward the ratio that
    /// holds the engine at `target_rpm`. `floor` is car+0x3D8 (the word where gear 2's ratio would be).
    Cvt { floor: f64, target_rpm: f64 },
}

/// The 1-speed box's constants in SI (real-unit form).
pub struct HybridConsts {
    /// The motor's torque at the box input at full throttle (N.m; `1176 x throttle` in 1/4 N.m).
    pub motor_torque: f64,
    /// The box loss per rad/s of the wheel-side engine speed (N.m s; `s4 x 784 / 341333` in 1/4 N.m with s4 in rev/s
    /// Q12: `4096 x 784 / 341333 / 4 / 2 pi`).
    pub loss: f64,
    /// The engine speed schedule by road speed (m/s): off below `off_speed`, `base_rpm` up to `low_speed`, rising
    /// linearly over `band` to the shift rpm.
    pub off_speed: f64,
    pub low_speed: f64,
    pub high_speed: f64,
    pub band: f64,
    pub base_rpm: f64,
    /// A target at or under this is off (rpm; `0x10A66` rev/s Q12).
    pub min_rpm: f64,
    /// The engine's throttle per rpm the engine lags its target (`245 / 4096` per rev/s: full at 1,003 rpm).
    pub throttle_per_rpm: f64,
    /// The engine adds its power above this engine speed, with the wheel side above `load_wheel_rpm` (rpm).
    pub load_engine_rpm: f64,
    pub load_wheel_rpm: f64,
    /// An idle engine below this speed with no target halves each GT2 tick (rpm; `34132` rev/s Q12).
    pub stop_rpm: f64,
}

pub const HYBRID: HybridConsts = HybridConsts {
    motor_torque: 1176.0 / 4.0,
    loss: 4096.0 * 784.0 / 341333.0 / 4.0 / TAU,
    off_speed: 3414.0 / 4096.0,
    low_speed: 11380.0 / 4096.0,
    high_speed: 0x241E4 as f64 / 4096.0,
    band: 0x21570 as f64 / 4096.0,
    base_rpm: 0x10AAA as f64 * 60.0 / 4096.0,
    min_rpm: 0x10A66 as f64 * 60.0 / 4096.0,
    throttle_per_rpm: 245.0 / 4096.0 / 60.0,
    load_engine_rpm: 0x10AAA as f64 * 60.0 / 4096.0,
    load_wheel_rpm: 34133.0 * 60.0 / 4096.0,
    stop_rpm: 34132.0 * 60.0 / 4096.0,
};

/// The CVT coupling's slew at full throttle (1/s): GT2 moves it `((dt << 9) >> 16) x throttle >> 12` a tick, `dt x
/// 2^9 / 2^16 / 4096` with dt in 1/65536 s: 0.125 per second.
pub const CVT_SLEW: f64 = 0.125;

/// The gearbox and the drive layout ("Downshift rpm
/// table", "Drive layout", "Center differential and axle speeds").
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GearboxParams {
    pub drive: DriveCode,
    pub gear_count: u8,
    /// The box by the gear count.
    pub kind: TransmissionKind,
    /// Overall ratios (gear x final), reverse then 1st..7th.
    pub ratios: [f64; 8],
    pub clutch_rpm: f64,
    pub shift_rpm: f64,
    pub downshift_rpm: [f64; 6],
    /// The axle whose wheel radius sets the revs per meter (0 front, 1 rear).
    pub ratio_axle: usize,
    /// The shift clutch torque (N.m, spec+0x8B kgf.m) and the launch overrun torque (1.5 x peak engine torque).
    pub clutch_torque: f64,
    pub clutch_peak_torque: f64,
    /// The front share of the drive torque and the center coupling's torque limit (N.m; 0 = none).
    pub center_split: f64,
    pub center_limit: f64,
}

/// The whole car.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModernParams {
    /// Mass (kg, after GT2's floor), sprung mass, yaw inertia (kg.m^2;I_z = 100 x spec+0x57: kept).
    pub mass: f64,
    pub sprung_mass: f64,
    pub yaw_inertia: f64,
    pub wheelbase: f64,
    pub front_weight: f64,
    /// CG height (m;H = c + mean ride height).
    pub cg_height: f64,
    /// The weight-split mean ride height (m; GT2's car+0x4E), the base of the physical heights
    /// ([`ModernParams::physical_heights`]).
    pub mean_ride: f64,
    /// Box: front and rear extent from the CG, half width (m).
    pub box_front: f64,
    pub box_rear: f64,
    pub box_half_width: f64,
    pub body_height: f64,
    /// Drag F = drag x V^2 (N), downforce per axle the same.
    pub drag: f64,
    pub downforce: [f64; 2],
    pub tires: [TireParams; 2],
    /// Grip per surface class (1.0 = 100 %).
    pub surface_grip: [f64; 8],
    pub engine: EngineParams,
    pub gearbox: GearboxParams,
    /// The handbrake torque on each rear wheel (N.m).
    pub handbrake: f64,
    /// The car's own traction control: gate, gain, relief slope, steer term.
    pub tcs: TcsParams,
    /// The AI driver's (its drive class row of the AI table).
    pub ai_tcs: TcsParams,
    /// The lateral grip normalizer (m/s^2).
    pub lateral_grip: f64,
    /// The stability assist: the car's own (gain, threshold) and the AI
    /// table row's (1.0 units).
    pub asc: [f64; 2],
    pub ai_asc: [f64; 2],
    /// The body's pitch and roll response per axle: the lever over the inertia (1/(kg.m): rad/s^2 per N of corner
    /// force; car+0x98 / +0x9C = axle distance x 2^16 / (8 pi I_p),
    /// car+0xA0 / +0xA4 = half track x 2^16 / (8 pi I_r); I_p = 15.9 v, I_r = 400 max(v, 30) / 8 pi kg.m^2).
    pub pitch_gain: [f64; 2],
    pub roll_gain: [f64; 2],
}

/// GT2's pitch / roll term (car+0x98..+0xA4) -> rad/s^2 per N: `rate += dt (F x term >> 12) >> 16` with F in 1/4 N
/// and the rate in 16 x angle units / s (2 pi / 65536 rad/s): `4 term / 4096 x 2 pi / 65536`.
fn attitude_gain(term: i32, lever: f64, fallback_inertia: f64) -> f64 {
    if term != 0 {
        term as f64 * TAU / 67_108_864.0
    } else {
        lever / fallback_inertia
    }
}

/// Traction control in real form: `throttle x= clamp(1 + K (worst slip - r x peak drive slip), 0, 1)`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TcsParams {
    pub on: bool,
    pub gain: f64,
    /// The relief: `r = 1 - max(|g ratio| - knee, 0) x slope`, clamped 0..1.
    pub slope: f64,
    pub knee: f64,
    pub steer_term: f64,
}

/// The traction control every car has at full [`crate::settings::ModernGlobals::aids`]: GT2's part at a high
/// setting, with no relief for cornering or steering.
pub const AID_TCS: f64 = 4.0;

/// The stability control every car has at full `aids`: gain and threshold, as [`ModernParams::asc`].
pub const AID_ASC: [f64; 2] = [0.4, 0.05];

impl TcsParams {
    /// These, or at least `aids` of [`AID_TCS`].
    pub fn at_least(&self, aids: f64) -> TcsParams {
        if aids <= 0.0 || (self.on && self.gain >= aids * AID_TCS) {
            return *self;
        }
        TcsParams { on: true, gain: aids * AID_TCS, slope: 0.0, knee: 1.0, steer_term: 0.0 }
    }
}

fn angle_curve(c: &classic_core::units::Curve<classic_core::units::Ang4096, classic_core::units::Q12>) -> Curve {
    Curve::new(
        c.points
            .iter()
            .map(|(x, y)| (x.0 as f64 * ANG, y.0 as f64 * Q12))
            .collect(),
    )
}

impl ModernParams {
    /// From the classic spec (the drive's [`CarSpec<Classic>`]) and the AI table row of the car's drive class.
    pub fn from_classic(spec: &CarSpec<Classic>, ai_row: &AiClassRow) -> ModernParams {
        let g = &spec.geometry;
        let d = &spec.drivetrain;
        let mass = spec.mass.mass.0 as f64 * 0.25;
        let mut tires: [TireParams; 2] = Default::default();
        for a in 0..2 {
            let t = &spec.tires.0[a];
            let s = &spec.suspension.0[a];
            let tp = &mut tires[a];
            // Lateral (slip-angle) curve build: x 1024 = 90 deg (angle units), y Q12
            tp.lateral = angle_curve(&t.lateral);
            tp.long_a = Curve::new(
                t.slip
                    .iter()
                    .map(|p| (p.slip.0 as f64 * Q12, p.force.0 as f64 * Q12))
                    .collect(),
            );
            tp.long_b = Curve::new(
                t.slip
                    .iter()
                    .map(|p| (p.slip.0 as f64 * Q12, p.lateral_cap.0 as f64 * Q12))
                    .collect(),
            );
            tp.peak_slip_drive = t.peak_slip_drive.0 as f64 * Q12;
            tp.peak_slip_brake = t.peak_slip_brake.0 as f64 * Q12;
            // "Load and camber curves": load points and outputs in 1/4 N
            tp.load = Curve::new(
                t.load
                    .points
                    .iter()
                    .map(|(x, y)| (x.0 as f64 * N, *y as f64 * N))
                    .collect(),
            );
            tp.camber = angle_curve(&t.camber);
            tp.static_camber = spec.alignment.camber.0[a].0 as f64 * ANG;
            tp.radius = d.wheel_radius.0[a].0 as f64 * M;
            // car+0x43C (kg x 4 equivalent mass per wheel) = I_w / r^2 x 4
            let eq_mass = d.wheel_inertia_term.0[a] as f64 * 0.25;
            tp.wheel_inertia = eq_mass * tp.radius * tp.radius;
            // axle inertia kg.m^2 x 64 holds two wheels plus the drive inertia x final
            tp.drive_inertia = (d.axle_inertia.0[a] as f64 / 64.0 - 2.0 * tp.wheel_inertia).max(0.0);
            tp.brake_torque = spec.brakes.max_torque.0[a].0 as f64 * N;
            tp.abs_gain = spec.brakes.abs_gain.0[a].0 as f64 * Q12;
            tp.wear_slip = spec.tire_wear.wear_rate.0[a] as f64;
            tp.wear_lateral = spec.tire_wear.grip_scale.0[a] as f64;
            tp.cold_start = spec.tire_wear.cold_start;
            tp.sprung_weight = spec.mass.sprung_weight.0[a].0 as f64 * N;
            tp.diff = d.diff.0[a];
            match d.diff.0[a] {
                DiffKind::Lsd | DiffKind::LsdB | DiffKind::YawControl => {
                    tp.lsd_initial = d.lsd_initial.0[a] as f64 * N;
                    tp.lsd_accel = d.lsd_accel.0[a] as f64 * Q12;
                    tp.lsd_decel = d.lsd_decel.0[a] as f64 * Q12;
                }
                DiffKind::Viscous => {
                    // initial = cap^2 (Q12 of (m/s)^2), accel in 1/4 N.m per (m/s)^2 (Q12)
                    tp.lsd_initial = (d.lsd_initial.0[a] as f64 * Q12).max(0.0).sqrt();
                    tp.lsd_accel = d.lsd_accel.0[a] as f64 * N;
                }
                // type 7's active-bias torque (car+0x3A8 = (v << 12) / 100 in 1/4 N.m), read only by
                // `ModernGlobals::active_yaw`
                DiffKind::TorqueTransfer => tp.lsd_initial = d.lsd_initial.0[a] as f64 * N,
                _ => {}
            }
            tp.half_track = g.half_track.0[a].0 as f64 * M;
            tp.axle_distance = if a == 0 {
                g.front_axle_distance.0
            } else {
                g.rear_axle_distance.0
            } as f64
                * M;
            tp.ride_height = g.ride_height.0[a].0 as f64 * M;
            tp.spring_rate = s.spring_rate as f64 * 0.25;
            // "Body forces per wheel": t (1/4 N) = ar x (d Q12)^2 >> 24 = ar x d_m^2
            tp.anti_roll = s.anti_roll_rate as f64 * N;
            tp.static_stroke = s.static_deflection.0 as f64 * M;
            tp.bump_start = s.bump_stop_start.0 as f64 * M;
            tp.stroke_min = s.stroke_min.0 as f64 * M;
            tp.droop = s.stroke_max_droop.0 as f64 * M;
            tp.bump_rubber = s.bump_rubber_rate as f64 * N;
            tp.unsprung_weight = s.unsprung_weight.0 as f64 * N;
            tp.bound = DamperCurve::from_fit(&s.bound);
            tp.rebound = DamperCurve::from_fit(&s.rebound);
        }
        let mut surface_grip = [1.0; 8];
        for (k, v) in surface_grip.iter_mut().enumerate() {
            *v = spec.surface_grip.grip[k] as f64 / 256.0;
        }
        // "Engine torque curve": x rev/s Q12 -> rad/s, y 1/4 N.m
        let torque = Curve::new(
            spec.engine
                .torque_curve
                .points
                .iter()
                .map(|(x, y)| (x.0 as f64 * TAU / 4096.0, y.0 as f64 * N))
                .collect(),
        );
        let peak_torque = torque.points.iter().map(|p| p.1).fold(0.0, f64::max);
        let turbo = if spec.engine.turbo.fitted() {
            let t = &spec.engine.turbo;
            let stages = t
                .stages
                .iter()
                .filter(|s| s.boost.0 != 0)
                .map(|s| TurboStage {
                    peak_bar: s.boost.0 as f64 * Q12,
                    rpm: s.rpm.0 as f64,
                    kind: s.kind,
                    rate: s.b.0 as f64 * Q12,
                })
                .collect();
            Some(TurboParams {
                max_bar: t.gauge_max.0 as f64 * Q12,
                stages,
            })
        } else {
            None
        };
        let inertia = if d.clutch_gain > 0 {
            d.clutch_gain as f64 / 64.0
        } else {
            0.3
        };
        // the graded parts' scale (1.0 for GT2's cars)
        let inertia = inertia * (spec.own.engine_inertia as f64 * Q12);
        let engine = EngineParams {
            torque,
            // "Engine torque and friction per tick": F (1/4 N.m) = c x rev/s Q12 >> 12 = c x omega / 2 pi (N.m x 4)
            friction: spec.engine.friction as f64 * N / TAU,
            rev_limit_rpm: (spec.engine.rev_limit.0 & 0xFFFF) as f64,
            idle_rpm: (spec.engine.idle.0 & 0xFFFF) as f64,
            inertia,
            turbo,
            peak_torque,
        };
        let mut ratios = [0.0; 8];
        for (k, r) in ratios.iter_mut().enumerate() {
            *r = d.gear_ratios[k].0 as f64 * Q12;
        }
        let mut downshift_rpm = [0.0; 6];
        for (k, r) in downshift_rpm.iter_mut().enumerate() {
            *r = (d.downshift_rpm[k].0 & 0xFFFF) as f64;
        }
        let kind = match d.gear_count {
            1 => TransmissionKind::Hybrid,
            // the coupling floor is a Q12 fraction of gear 1's ratio, stored in gear 2's word; the target is the
            // downshift table's first word (car+0x3C4)
            2 => TransmissionKind::Cvt {
                floor: ratios[2],
                target_rpm: downshift_rpm[0],
            },
            _ => TransmissionKind::Geared,
        };
        let gearbox = GearboxParams {
            drive: d.drive,
            gear_count: d.gear_count,
            kind,
            ratios,
            clutch_rpm: (d.clutch_rpm.0 & 0xFFFF) as f64,
            shift_rpm: (d.shift_rpm.0 & 0xFFFF) as f64,
            downshift_rpm,
            ratio_axle: d.ratio_axle as usize & 1,
            clutch_torque: d.clutch_torque.0 as f64 * N,
            clutch_peak_torque: d.clutch_peak_torque.0 as f64 * N,
            center_split: d.center_split.0 as f64 * Q12,
            center_limit: d.center_limit.0 as f64 * N,
        };
        // "Ride height and CG height terms": H = c + mean ride height (c from the clamped ride height, mm)
        let hm = g.mean_ride_height.0 as f64;
        let r = hm.min(819.0);
        let c = ((((r - 225.0) * 230.0 / 594.0) + 50.0) - 150.0) / 1000.0;
        let mut cg_height = c.max(0.0) + hm * M;
        if spec.own.cg_drop_um != 0 {
            cg_height = (cg_height - spec.own.cg_drop_um as f64 * 1e-6).max(0.05);
        }
        let tcs = TcsParams {
            on: spec.assists.tcs_gain != 0,
            gain: spec.assists.tcs_target.0 as f64 * Q12,
            slope: spec.assists.tcs_gain as f64 * Q12,
            knee: 0.25,
            steer_term: spec.assists.tcs_speed_term as f64 * Q12,
        };
        let ai_tcs = TcsParams {
            on: ai_row.tcs_gain.0 != 0,
            gain: ai_row.tcs_gain.0 as f64 * Q12,
            slope: ai_row.tcs_slope.0 as f64 * Q12,
            knee: ai_row.tcs_knee.0 as f64 * Q12,
            steer_term: 0.0,
        };
        // a spec without the terms: GT2's pitch inertia of every car seen (1,432 kg.m^2) and 0.5 kg.m^2 per kg in roll
        let pitch_gain =
            core::array::from_fn(|a| attitude_gain(spec.mass.inv_pitch_inertia.0[a], tires[a].axle_distance, 1432.0));
        let roll_gain = core::array::from_fn(|a| {
            attitude_gain(
                spec.mass.inv_roll_inertia.0[a],
                tires[a].half_track,
                (mass * 0.5).max(477.0),
            )
        });
        ModernParams {
            mass,
            sprung_mass: if spec.mass.inv_sprung_mass > 0 {
                // "Sprung mass": car+0x58 = 4096^2 / (kg x 4)
                16_777_216.0 / spec.mass.inv_sprung_mass as f64 / 4.0
            } else {
                mass
            },
            yaw_inertia: if spec.mass.inv_yaw_inertia > 0 {
                // car+0x94 = (652 << 19) / (4 I_z)
                (652.0 * 524288.0) / spec.mass.inv_yaw_inertia as f64 / 4.0
            } else {
                3000.0
            },
            wheelbase: g.wheelbase.0 as f64 * M,
            front_weight: g.front_weight_fraction.0 as f64 * Q12,
            cg_height,
            mean_ride: hm * M,
            box_front: g.box_half_length.0 as f64 * M,
            box_rear: g.box_half_width.0 as f64 * M,
            box_half_width: (g.frontal_width.0 as i16) as f64 * M / 2.0,
            body_height: (g.frontal_height.0 as i16) as f64 * M,
            drag: spec.aero.drag_coef as f64 * Q12,
            downforce: [
                spec.aero.downforce_coef.0[0] as f64 * Q12,
                spec.aero.downforce_coef.0[1] as f64 * Q12,
            ],
            tires,
            surface_grip,
            engine,
            gearbox,
            handbrake: spec.brakes.handbrake_torque.0 as f64 * N,
            tcs,
            ai_tcs,
            lateral_grip: spec.ai.lateral_grip as f64 * Q12,
            asc: [spec.assists.asc[0] as f64 * Q12, spec.assists.asc[1] as f64 * Q12],
            ai_asc: [
                ai_row.asc_gain.0 as i16 as f64 * Q12,
                ai_row.asc_threshold.0 as i16 as f64 * Q12,
            ],
            pitch_gain,
            roll_gain,
        }
    }

    /// The body attitude's two modes linearized at rest, pitch then roll: (natural frequency
    /// Hz, damping ratio from the dampers' slope at zero speed, the damper's per-second rate `C / I` 1/s). The slope
    /// of `base + gain sqrt(v - offset)` at 0 is `gain / (2 sqrt(-offset))` (bound and rebound averaged); GT2's
    /// quadratic stabilizers add nothing at rest, the linear bar adds `2 k_bar` per wheel to the roll mode's rate.
    /// `roll_damper_pitch_terms` and the stabilizer model as [`crate::settings::ModernGlobals`].
    pub fn attitude_modes(&self, g: &crate::settings::ModernGlobals) -> [(f64, f64, f64); 2] {
        let roll_damper_pitch_terms = g.roll_damper_pitch_terms;
        let slope = |c: &DamperCurve| {
            if c.offset < 0.0 {
                c.gain / (2.0 * (-c.offset).sqrt())
            } else {
                0.0
            }
        };
        let c: [f64; 2] = core::array::from_fn(|a| (slope(&self.tires[a].bound) + slope(&self.tires[a].rebound)) / 2.0);
        let l = [self.tires[0].axle_distance, self.tires[1].axle_distance];
        let h = [self.tires[0].half_track, self.tires[1].half_track];
        let k = [self.tires[0].spring_rate, self.tires[1].spring_rate];
        let dg = if roll_damper_pitch_terms {
            self.pitch_gain
        } else {
            self.roll_gain
        };
        let bar = [2.0 * g.bar_rate(&self.tires[0]), 2.0 * g.bar_rate(&self.tires[1])];
        let mode = |lever: [f64; 2], gain: [f64; 2], damper_lever: [f64; 2], damper_gain: [f64; 2], bar: [f64; 2]| {
            let k_i: f64 = (0..2).map(|a| 2.0 * (k[a] + bar[a]) * lever[a] * gain[a]).sum();
            let c_i: f64 = (0..2).map(|a| 2.0 * c[a] * damper_lever[a] * damper_gain[a]).sum();
            let w = k_i.max(0.0).sqrt();
            (w / TAU, if w > 0.0 { c_i / (2.0 * w) } else { 0.0 }, c_i)
        };
        [
            mode(l, self.pitch_gain, l, self.pitch_gain, [0.0; 2]),
            mode(h, self.roll_gain, h, dg, bar),
        ]
    }

    /// The physical heights (m) from GT2's terms: the
    /// sprung CG height `h_s = H_ride + k_body (body - H_ride)` (`body` GT2's frontal height = the car's overall
    /// height, `H_ride` the mean ride height) or `transfer_cg`, and the roll centers `h_rc,a = ratio_a x ride_a`.
    /// Plain arithmetic (deterministic).
    pub fn physical_heights(&self, g: &crate::settings::ModernGlobals) -> (f64, [f64; 2]) {
        let hr = self.mean_ride.max(0.0);
        let hs = if g.transfer_cg > 0.0 {
            g.transfer_cg
        } else if g.transfer_gt3 {
            hr + GT3_TRANSFER_M
        } else {
            hr + g.transfer_cg_body * (self.body_height - hr).max(0.0)
        };
        let rc = [
            g.transfer_rc_front * self.tires[0].ride_height.max(0.0),
            g.transfer_rc_rear * self.tires[1].ride_height.max(0.0),
        ];
        (hs, rc)
    }

    /// Each axle's per-wheel brake
    /// torque at full pedal, sized to the car. The sizing state is a straight-line stop at the car's own limit at
    /// `brake_size_speed`: per wheel `N_a = W_a / 2 + D_a v^2 / 2 +- dN a_x / 2` (static wheel load, the axle's
    /// downforce, the longitudinal transfer of the active model), the peak brake force `F_a = c_a M(N_a) A_pk,a`
    /// (camber factor at the static camber, the active load curve, the peak of the brake-side slip curve), solved
    /// with `a_x = 2 (F_f + F_r) / m`. Each wheel needs `F_a r_a + J_a a_x / r_a` (the tire's torque and the rotating
    /// inertia it slows, see the body); one scale for both axles keeps GT2's front / rear
    /// torque ratio (times the controller balance when `brake_balance_step` is on): `s = min(1, margin max_a (F_a r_a
    /// / T'_a))`, `T_cap,a = s T'_a`, `T'_a = T_a (1 + k (v_a - 120) / 10)`. Never above GT2's torque, never below
    /// `margin` times either axle's need.
    pub fn brake_sizing(&self, g: &crate::settings::ModernGlobals) -> BrakeSizing {
        let wb = (self.tires[0].axle_distance + self.tires[1].axle_distance).max(0.5);
        // the longitudinal transfer per m/s^2 of deceleration (N, the whole axle): the physical total
        // `(m_s h_s + sum m_u r) / L` with the physical transfer's longitudinal half, else GT2's `m_s H / L`
        let per_acc = if g.transfer_physical && g.transfer_long {
            let (hs, _) = self.physical_heights(g);
            let mu_r: f64 = (0..2)
                .map(|a| 2.0 * self.tires[a].unsprung_weight / G * self.tires[a].radius)
                .sum();
            (self.sprung_mass * hs + mu_r) / wb
        } else {
            self.sprung_mass * self.cg_height * g.cg_height_scale / wb
        };
        let v2 = g.brake_size_speed * g.brake_size_speed;
        let mut s = BrakeSizing::default();
        let mut ax = 0.8 * G;
        for _ in 0..40 {
            let mut sum = 0.0;
            for a in 0..2 {
                let t = &self.tires[a];
                let st = t.sprung_weight / 2.0 + t.unsprung_weight;
                let dn = per_acc * ax / 2.0;
                let n = (st + self.downforce[a] * v2 / 2.0 + if a == 0 { dn } else { -dn }).max(0.0);
                let camber = t.camber.at(t.static_camber.abs());
                let f = camber * super::car::tire_load_force(g, t, n, n) * t.long_a.at(t.peak_slip_brake);
                s.load[a] = n;
                s.force[a] = f;
                sum += 2.0 * f;
            }
            let next = sum / self.mass.max(1.0);
            let done = (next - ax).abs() < 1e-6;
            ax = next;
            if done {
                break;
            }
        }
        s.decel = ax;
        // the rotating masses the brakes slow down with the car (`J alpha`, `alpha = a_x / r`): each wheel's spin
        // inertia, and on a driven axle half its drive line and its share of the engine in first gear (as the step
        // couples them: `ie R` or `ie R^2`). Axles joined by a center coupling (4WD) turn together: their whole
        // rotating mass is shared by the axles' brakes in proportion to their grip (a lifted axle's ABS releases
        // its brakes, so the loaded axle slows the lifted one's wheels through the coupling).
        let sh = self.drive_shares();
        let driven: [bool; 2] = core::array::from_fn(|a| {
            sh[a] > 0.0
                || matches!(
                    (self.gearbox.drive, a),
                    (DriveCode::AwdMode0, 1) | (DriveCode::AwdMode3, 0)
                )
        });
        let r1 = self.gearbox.ratios[1].abs();
        let ie = self.engine.inertia.max(0.01);
        let je = if g.engine_inertia_squared {
            ie * r1 * r1
        } else {
            ie * r1
        };
        let j: [f64; 2] = core::array::from_fn(|a| {
            let t = &self.tires[a];
            2.0 * t.wheel_inertia * g.wheel_inertia_scale
                + if driven[a] {
                    t.drive_inertia * g.drive_inertia_scale + je * sh[a]
                } else {
                    0.0
                }
        });
        let coupled = driven[0] && driven[1];
        let fsum = (s.force[0] + s.force[1]).max(1e-9);
        for a in 0..2 {
            let ja = if coupled {
                (j[0] + j[1]) * s.force[a] / fsum
            } else {
                j[a]
            };
            s.inertia[a] = ja / 2.0;
        }
        let mut scale: f64 = 0.0;
        for a in 0..2 {
            let t = &self.tires[a];
            let bal = (1.0 + g.brake_balance_step * (t.abs_gain * 10.0 - 120.0) / 10.0).max(0.05);
            s.gt2[a] = t.brake_torque * bal;
            s.need[a] = s.force[a] * t.radius
                + if t.radius > 0.0 {
                    s.inertia[a] * ax / t.radius
                } else {
                    0.0
                };
            if s.gt2[a] > 0.0 {
                scale = scale.max(g.brake_size_margin * s.need[a] / s.gt2[a]);
            }
        }
        s.scale = scale.min(1.0);
        for a in 0..2 {
            s.capacity[a] = s.gt2[a] * s.scale;
        }
        s
    }

    /// The physical transfer's additions to the four wheel loads (N, FL FR RL RR) beyond GT2's, for
    /// the body-frame acceleration `acc` (m/s^2, forward / left) and the body roll over the ground `roll` (rad, left
    /// side up); `with_elastic` adds the elastic part's lambda - 1 on the roll (the per-wheel suspension: its loads
    /// already hold GT2's elastic transfer).
    pub fn transfer_extra(
        &self,
        g: &crate::settings::ModernGlobals,
        acc: [f64; 2],
        roll: f64,
        with_elastic: bool,
    ) -> [f64; 4] {
        let (hs, rc) = self.physical_heights(g);
        let (tf, tr) = (&self.tires[0], &self.tires[1]);
        let wb = (tf.axle_distance + tr.axle_distance).max(0.5);
        let h_gt2 = self.cg_height * g.cg_height_scale;
        // the roll axis's height under the CG
        let h_ra = rc[0] + (rc[1] - rc[0]) * tf.axle_distance / wb;
        let lam = if h_gt2 > 1e-3 {
            ((hs - h_ra) / h_gt2).max(0.0)
        } else {
            1.0
        };
        let mut ex = [0.0; 4];
        for a in 0..2 {
            let t = &self.tires[a];
            let h = t.half_track.max(0.25);
            let geo = (t.sprung_weight / G * rc[a] + 2.0 * t.unsprung_weight / G * t.radius) * acc[1] / (2.0 * h);
            let el = if with_elastic {
                let kb = if g.chassis_bar_in_loads { g.bar_rate(t) } else { 0.0 };
                (lam - 1.0) * (t.spring_rate + 2.0 * kb) * h * super::math::sin(roll)
            } else {
                0.0
            };
            ex[2 * a] = -geo - el;
            ex[2 * a + 1] = geo + el;
        }
        if g.transfer_long {
            let mu_r: f64 = (0..2)
                .map(|a| 2.0 * self.tires[a].unsprung_weight / G * self.tires[a].radius)
                .sum();
            let d = ((self.sprung_mass * hs + mu_r) - self.sprung_mass * h_gt2) * acc[0] / wb;
            for w in 0..4 {
                ex[w] += if w < 2 { -d / 2.0 } else { d / 2.0 };
            }
        }
        ex
    }

    /// The tire block of wheel `w` (FL, FR, RL, RR).
    /// `I_z = k m a b`, a and b the CG's distances to the
    /// front and rear axles (GT2's car+0x38 / +0x3A, which put the CG where the weight balance does), k the dynamic
    /// index (1.0: the mass's radius of gyration in yaw equal to the geometric mean of a and b). Falls back to GT2's
    /// when the geometry is missing.
    pub fn physical_yaw_inertia(&self, k: f64) -> f64 {
        let (a, b) = (self.tires[0].axle_distance, self.tires[1].axle_distance);
        if a > 0.1 && b > 0.1 && self.mass > 0.0 {
            k * self.mass * a * b
        } else {
            self.yaw_inertia
        }
    }

    pub fn tire(&self, w: usize) -> &TireParams {
        &self.tires[w >> 1]
    }

    /// The driven axles' torque shares (front, rear) of the drive layout and the center coupling's stiffness class.
    pub fn drive_shares(&self) -> [f64; 2] {
        match self.gearbox.drive {
            DriveCode::Rear => [0.0, 1.0],
            DriveCode::Front => [1.0, 0.0],
            // mode 0: front-driven, the viscous coupling feeds the rear
            DriveCode::AwdMode0 => [1.0, 0.0],
            // mode 1: stiff center, even torque
            DriveCode::AwdMode1 => [0.5, 0.5],
            // mode 2: the fixed front share (100 % = locked at an even split)
            DriveCode::AwdMode2 => {
                let s = self.gearbox.center_split;
                if s >= 1.0 { [0.5, 0.5] } else { [s, 1.0 - s] }
            }
            // mode 3 (ATTESA-like): rear-driven, the front taken by the coupling
            DriveCode::AwdMode3 => [0.0, 1.0],
            DriveCode::AwdMode4 => {
                let s = self.gearbox.center_split.clamp(0.0, 1.0);
                [s, 1.0 - s]
            }
        }
    }
}

#[cfg(test)]
mod tests;
