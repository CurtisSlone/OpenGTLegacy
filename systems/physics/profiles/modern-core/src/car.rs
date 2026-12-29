//! One modern car's state and its integration step (f64, SI, continuous time).
//!
//! Frame: the world is GT2's physics frame (x, y horizontal, z up; meters). The body frame is x forward, y left;
//! heading psi as GT2's (forward = (-sin psi, cos psi)), yaw rate positive to the left. Wheels in GT2's order FL, FR,
//! RL, RR.
//!
//! Integration: semi-implicit (symplectic) Euler for the body (velocity first, then position
//! with the new velocity), each wheel's spin implicit in its own tire force (the force linearized in the spin: no
//! stiffness limit at low speed), the brakes as a clamped friction torque (a wheel never reverses under its brake),
//! loads as a first-order lag toward the quasi-static load transfer. One step = one tick at the modern rate.

use crate::settings::ModernGlobals;
use super::curve::Curve;
use super::math::{atan2, cos, pow, sin};
use super::params::{AID_ASC, CVT_SLEW, HYBRID, ModernParams, TcsParams, TransmissionKind};
use profile_classic::components::car::{ClutchPhase, GearRequest};
use profile_classic::components::spec::{DiffKind, DriveCode};
use profile_classic::course::{Course, CoursePoint};

/// How long a shift button is up before it counts as let go, s: one of GT2's ticks ([`ModernGlobals::shift_press`]).
const SHIFT_RELEASE: f64 = 1.0 / 30.0;

/// What a car's controls ask this tick (the shared control systems write them at 30 Hz; the modern step reads them
/// every substep of the frame).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CarInputs {
    /// Each wheel's yaw (rad, positive left): steer, Ackermann, toe and the wall misalignment (classic T6's
    /// kinematics, shared).
    pub wheel_yaw: [f64; 4],
    /// Engine throttle request before traction control, 0..1.
    pub throttle: f64,
    /// Brake demand per wheel before ABS, 0..1.
    pub brake: [f64; 4],
    pub handbrake: f64,
    pub clutch_request: bool,
    pub gear_request: GearRequest,
    pub manual: bool,
    /// The race hold, a parked car or a pit timer: the car stands.
    pub held: bool,
    /// The pit timer runs (the automatic box goes to 1st).
    pub pit_timer: bool,
    /// Which traction control runs: the AI table's row (AI-driven) or the car's own.
    pub ai_assists: bool,
    /// |steering| / lock, 0..1 (the player's TCS steer term).
    pub lock_fraction: f64,
    /// The rubber band's time scale (1.0 = none; the AI's dt is scaled).
    pub time_scale: f64,
    /// Seconds added to the shift timer this frame (the AI's partial-throttle holds).
    pub shift_hold: f64,
    /// Slipstream: the draft factor 0..1 (classic T9's pair step writes it, shared).
    pub draft: f64,
    /// Tire wear on (the event; never in the pit lane).
    pub wear_on: bool,
    /// The surface bump under each wheel (m; the shared road probe's, GT2's surface bump height, sampled once a
    /// tick): the per-wheel suspension adds it to the ground.
    pub bump: [f64; 4],
}

/// Where the drive's energy goes (J, summed over the steps). A diagnostic: it
/// reads the step's terms and moves nothing, and it is left out of the car's equality and Debug form (so the replay
/// digests do not see it).
#[derive(Clone, Copy, Default)]
pub struct Ledger {
    /// The engine's output work at the flywheel, `T_out omega_e` (signed).
    pub engine: f64,
    /// The engine's friction beyond the curve, `(1 - k) F omega_e` (part throttle; all of `F omega_e` in a fuel cut).
    pub engine_friction: f64,
    pub drag: f64,
    pub rolling: f64,
    /// Longitudinal tire slip `F (omega r - v)` and lateral scrub `-F_y v_lat`.
    pub slip: f64,
    pub scrub: f64,
    /// The slipping clutch `T_c (omega_e - omega_ws)`, the center coupling `t dw`, the axle differentials.
    pub clutch: f64,
    pub center: f64,
    pub diffs: f64,
    /// Brake friction `T_b |omega|`.
    pub brakes: f64,
    /// Energy into (positive flows) spin: the wheels with their drive line and the engine's reflected inertia, and the
    /// engine while slipping or free.
    pub spin: f64,
    /// The same two stores' net change (end - start).
    pub spin_net: f64,
    pub m3_net: f64,
    /// Into M3's equivalent wheel mass `(m_long - m) u^2 / 2` and the body `m |v|^2 / 2` (positive flows), and out of
    /// the body (negative flows).
    pub m3: f64,
    pub body: f64,
    pub body_out: f64,
    /// Gravity's work against the car (positive climbing).
    pub climb: f64,
    pub time: f64,
    /// Where the yaw rate's changes came from (rad/s, signed, summed over the steps): the tires' moment, the
    /// yaw rate limit's cut, the stop and hold (zeroed), the car contacts and the walls. A reader takes the
    /// difference between two reads.
    pub yaw: YawSums,
}

/// The yaw rate's changes by source ([`Ledger::yaw`]).
#[derive(Clone, Copy, Debug, Default)]
pub struct YawSums {
    pub tires: f64,
    pub limit: f64,
    pub stopped: f64,
    pub cars: f64,
    pub walls: f64,
}

impl core::fmt::Debug for Ledger {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("Ledger")
    }
}

impl PartialEq for Ledger {
    fn eq(&self, _: &Ledger) -> bool {
        true
    }
}

/// What one step reports for the frame's contact bookkeeping.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StepContacts {
    pub wall: bool,
    pub car: bool,
    /// The largest velocity change of a hit this frame (m/s).
    pub impact: f64,
    /// The wall's direction (unit vector along the wall) of the last hit, and the corner.
    pub wall_dir: [f64; 2],
    pub corner: u8,
    /// Every box corner that hit a wall since the GT2 tick began (bit k = corner k: FL, FR, RL, RR); read by the
    /// computer cars' wall result (`ModernGlobals::ai_recovery`).
    pub corners: u8,
}

/// One car's dynamic state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModernCar {
    pub pos: [f64; 3],
    pub vel: [f64; 3],
    pub heading: f64,
    pub yaw_rate: f64,
    /// Body pitch and roll over the ground plane (rad; positive nose up, left side up) and their rates (rad/s), set by
    /// [`ModernCar::chassis_step`].
    pub pitch: f64,
    pub roll: f64,
    pub pitch_rate: f64,
    pub roll_rate: f64,
    /// The damper force per wheel of the last step (N, GT2's sign: positive pushes the body up).
    pub damper: [f64; 4],
    /// Not used by the step: always zero. The three fields stay because a saved race and the state dump name them.
    pub stroke_ring: [[f64; 4]; 16],
    pub stroke_head: u8,
    pub stroke_count: u8,
    /// The ground plane's pitch and roll under the car (rad).
    pub ground_pitch: f64,
    pub ground_roll: f64,
    /// Not used by the step: always zero. The two fields stay because a saved race and the state dump name them.
    pub ground_rate: [f64; 2],
    pub grounded_steps: u32,
    /// Body height over the ground plane at the CG (taken from the classic body at the start).
    pub ride: f64,
    pub airborne: bool,
    pub ground_height: f64,
    pub ground_vz: f64,
    /// Per wheel: spin (rad/s), the probe's section hint, ground height (m), surface class.
    pub omega: [f64; 4],
    pub hint: [u16; 4],
    pub wheel_ground: [f64; 4],
    pub surface: [u8; 4],
    pub load: [f64; 4],
    /// Last step's body-frame acceleration from tire, aero and rolling forces (m/s^2; the load transfer reads it).
    pub accel: [f64; 2],
    // drivetrain
    pub engine_omega: f64,
    pub gear: u8,
    pub clutch: ClutchPhase,
    pub shift_timer: f64,
    /// With `ModernGlobals::shift_press`: a press of a shift button has changed gear already, and the time (s) the button must
    /// still be up to count as let go (None: the next press changes gear).
    pub shift_press: Option<f64>,
    pub limiter: bool,
    /// GT2's center lock flag car+0x668 (`ModernGlobals::center_lock`): the axles met while the lock rule held.
    pub center_locked: bool,
    /// The time left of the current fuel cut's minimum (s; `ModernGlobals::limiter_min_cut`).
    pub limiter_time: f64,
    pub boost: [f64; 2],
    /// The boosted throttle (throttle x multiplier(state)) of the last step.
    pub boosted: f64,
    /// The engine throttle after TCS and the shift phase's forcing, and the engine output torque (N.m).
    pub throttle_eff: f64,
    pub engine_out: f64,
    pub clutch_request: bool,
    /// The 2-speed box's coupling ratio of the last step (1.0 = gear 1's ratio).
    pub cvt_ratio: f64,
    // tires (last step's, for the shared readers)
    pub slip: [f64; 4],
    pub lat_coef: [f64; 4],
    pub cap: [f64; 4],
    pub grip: [f64; 4],
    pub fade: [f64; 4],
    pub blend: [f64; 4],
    pub f_long: [f64; 4],
    pub f_lat: [f64; 4],
    pub patch: [[f64; 2]; 4],
    pub brake_demand: [f64; 4],
    pub brake_torque: [f64; 4],
    pub wear: [f64; 4],
    pub wear_rate: [f64; 4],
    /// The tires' temperatures (C), with `ModernGlobals::tire_heat` (None: off, or new tires at the next step).
    pub heat: Option<[f64; 4]>,
    pub spin_angle: [f64; 4],
    pub drag: f64,
    pub downforce: [f64; 2],
    pub contacts: StepContacts,
    /// The assists' held outputs (ABS factor per wheel, the TCS throttle factor) and the time to their next sample.
    pub abs_hold: [f64; 4],
    pub tcs_hold: f64,
    pub asc_hold: f64,
    pub assist_timer: f64,
    /// Optional checks, off by default (`ModernGlobals::lateral_hold_rate`, `basis_hold_rate`, `relaxation_length`):
    /// the held lateral forces and their timer, the held heading and its timer, the relaxed lateral slip speeds.
    pub lat_hold: [f64; 4],
    pub lat_timer: f64,
    pub basis_psi: f64,
    pub basis_timer: f64,
    pub relax_vlat: [f64; 4],
    /// The per-wheel suspension and the body's world attitude.
    pub chassis: super::chassis::ChassisState,
    /// GT2's wall scrape level (0..1), decaying per second.
    pub scrape_level: f64,
    /// The energy ledger (diagnostic).
    pub ledger: Ledger,
}

/// The rolling resistance in SI (the race's surface tables: per surface, and the speed curve).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rolling {
    pub per_surface: [f64; 8],
    pub speed: Curve,
}

/// The wheel's body-frame position (forward, left) for wheel `w`.
pub fn wheel_offset(p: &ModernParams, w: usize) -> (f64, f64) {
    let t = p.tire(w);
    let a = if w < 2 { t.axle_distance } else { -t.axle_distance };
    let b = if w & 1 == 0 { t.half_track } else { -t.half_track };
    (a, b)
}

#[inline]
pub fn forward(psi: f64) -> [f64; 2] {
    [-sin(psi), cos(psi)]
}

#[inline]
pub fn left(psi: f64) -> [f64; 2] {
    [-cos(psi), -sin(psi)]
}

/// The course frame point of a physics-frame position in meters (course units 65,536 a meter; course z = -y).
pub fn course_point(x: f64, y: f64, z: f64) -> CoursePoint {
    let s = 65536.0;
    CoursePoint {
        x: (x * s) as i32,
        y: (z * s) as i32,
        z: (-y * s) as i32,
    }
}

/// GT2's slip ratio in real form: positive braking, negative wheelspin, over the
/// faster of wheel and ground, clipped to +-1, scaled by the load-speed blend `k` and faded below `fade_speed` of
/// the reference speed.
pub fn slip_ratio(spin: f64, ground: f64, k: f64, fade_speed: f64) -> f64 {
    const STOP: f64 = 70.0 / 4096.0;
    let (x, r) = if spin.abs() < STOP {
        (if (spin - ground).abs() > 1e-9 { 1.0 } else { 0.0 }, ground)
    } else if (spin > 0.0 && spin >= ground) || (spin <= 0.0 && ground >= spin) {
        (k * (ground - spin) / spin, spin)
    } else if ground.abs() < STOP {
        (0.0, ground)
    } else {
        (k * (ground - spin) / ground, ground)
    };
    let x = x.clamp(-1.0, 1.0);
    let m = r.abs();
    if m < fade_speed { x * m / fade_speed } else { x }
}

/// GT2's load curve at the (wear-scaled) load `nload`, with the measurement-only
/// load sensitivity when it is set: `M(N) (N / N_0)^-n`,
/// `N` the wheel's load, `N_0` the reference (the wheel's static load by default); with `tire_load_flat` GT2's curve
/// is replaced by its grip per newton at `N_0` (with `grip_envelope`: the largest at `N_0` or any heavier
/// load, [`flat_mu`]). Times `grip_scale`. All off (the defaults before generation 3): `M(nload)`, bit for bit.
pub(crate) fn tire_load_force(g: &ModernGlobals, t: &super::params::TireParams, load: f64, nload: f64) -> f64 {
    if g.tire_load_sens == 0.0 && !g.tire_load_flat {
        return t.load.at(nload) * g.grip_scale;
    }
    let n0 = if g.tire_load_ref > 0.0 {
        g.tire_load_ref
    } else {
        t.sprung_weight / 2.0 + t.unsprung_weight
    };
    let base = if g.tire_load_flat && n0 > 0.0 {
        nload * flat_mu(g, t, n0)
    } else {
        t.load.at(nload)
    };
    if g.tire_load_sens == 0.0 || load <= 0.0 || n0 <= 0.0 {
        return base * g.grip_scale;
    }
    base * pow(load / n0, -g.tire_load_sens) * g.grip_scale
}

/// The flat tire's grip per newton at the reference load `n0` (`tire_load_flat`): GT2's `M(n0) / n0`, or with
/// `grip_envelope` the largest of that and `y_i / x_i` at every knot of GT2's load curve heavier than
/// `n0` (M is piecewise linear, so `M(n) / n` is monotone on each segment and its largest value at or above `n0` is
/// at `n0` or at a knot): a wheel never has less grip per newton than at a heavier load.
pub(crate) fn flat_mu(g: &ModernGlobals, t: &super::params::TireParams, n0: f64) -> f64 {
    let mu = t.load.at(n0) / n0;
    if !g.grip_envelope {
        return mu;
    }
    t.load
        .points
        .iter()
        .filter(|p| p.0 > n0 && p.0 > 0.0)
        .map(|p| p.1 / p.0)
        .fold(mu, f64::max)
}

/// The longitudinal force of a wheel (N, positive forward along the wheel): `sign(spin - ground) x grip x A(slip)`
/// (real form): the force on the body. The wheel's spin feels `k x` it in
/// GT2 (T+4 against wheel+0x58), unless M1 is on ([`ModernGlobals::momentum_consistent`]).
fn long_force(p: &ModernParams, g: &ModernGlobals, w: usize, spin: f64, ground: f64, grip: f64, k: f64) -> (f64, f64) {
    let t = p.tire(w);
    let s = slip_ratio(spin, ground, k, g.slip_fade_speed);
    let dir = if spin > ground {
        1.0
    } else if spin < ground {
        -1.0
    } else {
        0.0
    };
    (dir * grip * t.long_a.at(s), s)
}

/// A braked wheel's share of its line torque at full pedal from the pedal `p` (0..1) and the ABS
/// ceiling `k` (the ABS torque over the line torque, 0..1): GT2's `p k` (the pedal scales the ABS-capped torque, so
/// a partial pedal brakes each wheel at a share of its own grip), or real-size brakes' `min(p, k)` (the pedal is
/// the line pressure, equal on every wheel of an axle; the ABS only releases a wheel below it). GT2's floor of
/// 1/4096 keeps a pressed brake on.
pub(crate) fn pedal_demand(real: bool, p: f64, k: f64) -> f64 {
    (if real { p.min(k) } else { p * k }).max(1.0 / 4096.0)
}

/// The wear grip factor (real form) and the HUD gauge.
pub fn wear_grip(r: &profile_classic::resources::TireWearRules, v: f64) -> (f64, i8) {
    let q12 = |x: i32| x as f64 / 4096.0;
    let (max, knee, new) = (r.max_wear as f64, r.knee as f64, r.new_tire_start as f64);
    if v >= max {
        (1.0 - q12(r.loss_at_max), 127)
    } else if v >= knee {
        let q = (v - knee) / (max - knee);
        (
            1.0 - q * (q12(r.loss_at_max) - q12(r.loss_at_knee)) - q12(r.loss_at_knee),
            if q >= 1.0 { 127 } else { (q * 64.0) as i8 + 64 },
        )
    } else if v >= 0.0 {
        let q = v / knee;
        (
            1.0 - q12(r.loss_at_knee) * q,
            if q >= 1.0 { 63 } else { (q * 64.0) as i8 },
        )
    } else if v >= new {
        let q = v / new;
        (
            1.0 - q12(r.cold_loss) * q,
            if q >= 1.0 { -63 } else { -((q * 64.0) as i8) },
        )
    } else {
        (1.0, -128)
    }
}

/// `ModernGlobals::tire_heat`: the temperatures (C) of the air, of a tire at the start (warmed in the
/// pit), and the window of full grip; what the loss is at [`HEAT_AIR`] and at [`HEAT_OVER`].
pub const HEAT_AIR: f64 = 25.0;
pub const HEAT_START: f64 = 50.0;
pub const HEAT_BEST: [f64; 2] = [70.0, 100.0];
pub const HEAT_OVER: f64 = 160.0;
pub const HEAT_LOSS: [f64; 2] = [0.10, 0.15];
/// Degrees per joule of sliding and of flexing (load x distance) on a newton of the wheel's standing load, and the share
/// of the difference to the air lost per second: standing, and more per m/s.
const HEAT_SLIDE: f64 = 0.20;
const HEAT_FLEX: f64 = 0.009;
const HEAT_COOL: [f64; 2] = [0.003, 0.00028];

/// A tire's grip factor at temperature `t` (C), and its gauge on the tire panel as [`wear_grip`]'s: below 0 cold (blue),
/// 0 warm (green), up to 127 too hot (red).
pub fn heat_grip(t: f64) -> (f64, i8) {
    if t < HEAT_BEST[0] {
        let q = ((HEAT_BEST[0] - t) / (HEAT_BEST[0] - HEAT_AIR)).min(1.0);
        (1.0 - HEAT_LOSS[0] * q, -((q * 63.0) as i8))
    } else if t > HEAT_BEST[1] {
        let q = ((t - HEAT_BEST[1]) / (HEAT_OVER - HEAT_BEST[1])).min(1.0);
        (1.0 - HEAT_LOSS[1] * q, (q * 127.0) as i8)
    } else {
        (1.0, 0)
    }
}

/// The step's per-race context.
pub struct StepContext<'a> {
    pub course: Option<&'a Course>,
    pub rolling: &'a Rolling,
    pub wear: Option<&'a profile_classic::resources::TireWearRules>,
    pub dt: f64,
}

impl ModernCar {
    /// The drive trace's state half: gear, clutch phase, rpm, engine and
    /// wheel-side speeds, the throttle the engine saw, its torque, the shift timer, the limiter, the forward speed.
    pub fn drive_state(&self, p: &ModernParams) -> String {
        let f = forward(self.heading);
        let u = self.vel[0] * f[0] + self.vel[1] * f[1];
        format!(
            "{} {} {:.0} {:.2} {:.2} {:.3} {:.1} {:.3} {} {:.2} {}",
            self.gear,
            self.clutch as u8,
            self.rpm(),
            self.engine_omega,
            self.wheel_side_omega(p),
            self.throttle_eff,
            self.engine_out,
            self.shift_timer,
            self.limiter as u8,
            u * 3.6,
            self.clutch_request as u8
        )
    }

    pub fn rpm(&self) -> f64 {
        self.engine_omega * 60.0 / core::f64::consts::TAU
    }

    /// The engine speed seen from the wheels (rad/s), never negative.
    pub fn wheel_side_omega(&self, p: &ModernParams) -> f64 {
        let ax = |a: usize| (self.omega[2 * a] + self.omega[2 * a + 1]) / 2.0;
        let w = match p.gearbox.drive {
            DriveCode::Rear | DriveCode::AwdMode2 | DriveCode::AwdMode3 => ax(1),
            DriveCode::Front | DriveCode::AwdMode0 => ax(0),
            DriveCode::AwdMode1 => (ax(0) + ax(1)) / 2.0,
            DriveCode::AwdMode4 => ax(1) + p.gearbox.center_split * (ax(0) - ax(1)),
        };
        let w = if self.gear == 0 { -w } else { w };
        (w * p.gearbox.ratios[self.gear as usize & 7]).max(0.0)
    }

    /// The engine output at the flywheel
    /// (real forms): the curve at the engine speed, the turbo's delivered throttle, the fuel cut at the rev limit
    /// until 500 rpm below it, `T_out = k (T + F) - F`.
    fn engine_torque(&mut self, p: &ModernParams, g: &ModernGlobals, k: f64, dt: f64) -> f64 {
        let e = &p.engine;
        let rpm = self.rpm();
        let mut k = k;
        if let Some(t) = &e.turbo {
            let r = t.multiplier([rpm, rpm]);
            let q = self.boosted * rpm / r;
            for (i, s) in t.stages.iter().enumerate().take(2) {
                self.boost[i] = (self.boost[i] + (q - self.boost[i]) * (s.rate * dt).min(1.0)).max(0.0);
            }
            let a = k * t.multiplier(self.boost);
            self.boosted = a;
            k = if a >= r { 1.0 } else { a / r };
        } else {
            self.boosted = k;
        }
        if !self.limiter {
            if rpm >= e.rev_limit_rpm {
                self.limiter = true;
                // GT2 decides once a 30 Hz tick, so a cut lasts at least a tick (`ModernGlobals::limiter_min_cut`)
                self.limiter_time = g.limiter_min_cut;
            }
        } else {
            self.limiter_time -= dt;
            if rpm < e.rev_limit_rpm - 500.0 && self.limiter_time <= 0.0 {
                self.limiter = false;
            }
        }
        let torque = e.torque.at(self.engine_omega.max(0.0));
        let fric = e.friction * self.engine_omega.max(0.0);
        let out = if self.limiter { 0.0 } else { k * (torque + fric) };
        let lost = if self.limiter { fric } else { (1.0 - k) * fric };
        self.ledger.engine_friction += lost * self.engine_omega.max(0.0) * dt;
        out - fric
    }

    /// Traction control (real form): the worst driven wheel's slip against the
    /// relieved drive-peak slip scales the throttle; engaged clutch, engine torque and throttle only.
    fn tcs(&self, p: &ModernParams, tcs: &TcsParams, lock_fraction: f64, k: f64) -> f64 {
        if !tcs.on
            || self.clutch != ClutchPhase::Engaged
            || k == 0.0
            || p.engine.torque.at(self.engine_omega.max(0.0)) <= 0.0
        {
            return k;
        }
        let axles: &[usize] = match p.gearbox.drive {
            DriveCode::Front => &[0],
            DriveCode::Rear | DriveCode::AwdMode3 => &[1],
            _ => &[0, 1],
        };
        let (mut lo, mut peak) = (1.0, 1.0);
        for &a in axles {
            for w in [2 * a, 2 * a + 1] {
                if self.load[w] > 0.0 && self.slip[w] < lo {
                    lo = self.slip[w];
                    peak = p.tires[a].peak_slip_drive;
                }
            }
        }
        let gratio = if p.lateral_grip > 0.0 {
            self.accel[1].abs() / p.lateral_grip
        } else {
            0.0
        };
        let relief = (1.0 - (gratio - tcs.knee).max(0.0) * tcs.slope).clamp(0.0, 1.0);
        let steer = if self.gear != 0 {
            lock_fraction * tcs.steer_term
        } else {
            0.0
        };
        let t = (lo - peak * relief) * tcs.gain * (1.0 - steer);
        (1.0 + t).clamp(0.0, 1.0) * k
    }

    /// The automatic gearbox (real form) and the manual requests. Returns
    /// the new gear, if any. `count_check`: gear 1 never shifts up past the gear count.
    /// `press`: one press of a shift button, one gear (`ModernGlobals::shift_press`).
    fn gear_choice(&mut self, p: &ModernParams, inp: &CarInputs, speed: f64, dt: f64, count_check: bool, press: bool) -> Option<u8> {
        if let Some(left) = self.shift_press {
            let held = !matches!(inp.gear_request, GearRequest::None | GearRequest::Reverse);
            let left = if held { SHIFT_RELEASE } else { left - dt };
            self.shift_press = (left > 1e-9).then_some(left);
        }
        let gb = &p.gearbox;
        let count = gb.gear_count.max(1);
        if inp.pit_timer {
            return (self.gear != 1).then_some(1);
        }
        if self.shift_timer > 0.0 {
            self.shift_timer = (self.shift_timer - dt).max(0.0);
            return None;
        }
        let reverse = matches!(
            inp.gear_request,
            GearRequest::Reverse | GearRequest::ReverseUp | GearRequest::ReverseDown
        );
        if reverse {
            return (self.gear != 0).then_some(0);
        }
        const CREEP: f64 = 1138.0 / 4096.0;
        if inp.manual {
            if self.gear == 0 && inp.throttle != 0.0 {
                return Some(1);
            }
            if self.shift_press.is_some() {
                return None;
            }
            let pressed = press.then_some(SHIFT_RELEASE);
            return match inp.gear_request {
                GearRequest::Up if self.gear < count => {
                    self.shift_timer = 1.0 / 30.0;
                    self.shift_press = pressed;
                    Some(self.gear + 1)
                }
                GearRequest::Down if self.gear >= 2 => {
                    self.shift_timer = 1.0 / 30.0;
                    self.shift_press = pressed;
                    Some(self.gear - 1)
                }
                _ => None,
            };
        }
        if speed >= CREEP && self.gear == 0 {
            return Some(1);
        }
        if inp.throttle != 0.0 && speed < CREEP {
            return (self.gear != 1).then_some(1);
        }
        if inp.throttle == 0.0 && speed < -CREEP {
            return (self.gear != 0).then_some(0);
        }
        let r = p.tires[gb.ratio_axle].radius;
        let g = self.gear as usize;
        if self.gear > 0 && self.gear < count && r > 0.0 {
            let limit = (p.engine.rev_limit_rpm + 500.0) / 60.0 * core::f64::consts::TAU;
            if speed > limit / gb.ratios[g] * r {
                return Some(self.gear + 1);
            }
        }
        if self.clutch != ClutchPhase::Engaged || self.gear == 0 {
            return None;
        }
        let rpm = self.rpm();
        let (up, mut down) = if self.gear == 1 {
            // never up past the gear count (a 1-speed has no gear 2)
            (
                if count_check && self.gear >= count {
                    f64::MAX
                } else {
                    gb.shift_rpm
                },
                f64::MIN,
            )
        } else {
            (
                if self.gear >= count { f64::MAX } else { gb.shift_rpm },
                gb.downshift_rpm[(g - 2).min(5)],
            )
        };
        if self.gear >= 2 && inp.throttle >= 0.75 {
            down = (down - 500.0).max(gb.clutch_rpm + 500.0);
        }
        let wheels: &[usize] = match gb.drive {
            DriveCode::Rear | DriveCode::AwdMode2 | DriveCode::AwdMode3 => &[2, 3],
            DriveCode::Front | DriveCode::AwdMode0 => &[0, 1],
            _ => &[0, 1, 2, 3],
        };
        if rpm < down {
            if wheels
                .iter()
                .any(|&w| self.load[w] == 0.0 || self.slip[w] > p.tire(w).peak_slip_brake)
            {
                return None;
            }
            return Some(self.gear - 1);
        }
        if rpm > up {
            if wheels
                .iter()
                .any(|&w| self.load[w] == 0.0 || self.slip[w] < self.blend[w] * p.tire(w).peak_slip_drive)
            {
                return None;
            }
            return Some(self.gear + 1);
        }
        None
    }

    /// GT2's forward / reverse box of the 1-speed and 2-speed transmissions (`80039970`, real form): forward from
    /// reverse once rolling forward (1 km/h) or on the throttle without the reverse request, reverse on the request
    /// or rolling backward. Returns the new gear, if any.
    fn gear_fwd_rev(&self, inp: &CarInputs, speed: f64) -> Option<u8> {
        let reverse = matches!(
            inp.gear_request,
            GearRequest::Reverse | GearRequest::ReverseUp | GearRequest::ReverseDown
        );
        if !reverse && (speed >= 0x473 as f64 / 4096.0 || inp.throttle != 0.0) {
            (self.gear == 0).then_some(1)
        } else if (reverse || speed < -(0x472 as f64) / 4096.0) && self.gear != 0 {
            Some(0)
        } else {
            None
        }
    }

    /// GT2's 1-speed hybrid box (`8004522C`, real form), one step:
    /// the engine runs free toward a target speed scheduled by the road speed `speed` (off below 3 km/h, 1,000 rpm to
    /// 10 km/h, rising linearly to the shift rpm at 131 km/h; times the throttle, gear 1 only), its throttle
    /// `(target - rpm) x 245 / 4096` per rev/s, and it integrates its own output `I_e d omega = T_out`. The box's
    /// input torque: the motor's `294 N.m x k`, plus (engine above 1,000 rpm, wheel side above 500 rpm) the engine's
    /// spare torque `k (T(omega_e) - T_out)` through the speed ratio `omega_e / omega_ws` (its power at the wheel
    /// side), minus the loss `0.374 N.m s x omega_ws`. Returns (input torque N.m, engine output N.m).
    fn hybrid_box(&mut self, p: &ModernParams, g: &ModernGlobals, k: f64, speed: f64, dt: f64) -> (f64, f64) {
        let h = &HYBRID;
        let gb = &p.gearbox;
        let tau = core::f64::consts::TAU;
        let a = gb.ratio_axle;
        let mut ws = (self.omega[2 * a] + self.omega[2 * a + 1]) / 2.0 * gb.ratios[self.gear as usize & 7];
        if self.gear == 0 {
            ws = -ws;
        }
        let k1 = if self.gear == 1 { k } else { 0.0 };
        let shift = gb.shift_rpm;
        let sched = if speed < h.off_speed {
            0.0
        } else if speed < h.low_speed {
            h.base_rpm
        } else if speed > h.high_speed {
            shift
        } else {
            h.base_rpm + (speed - h.low_speed) * (shift - 1000.0) / h.band
        };
        let mut target = k1 * sched;
        if target <= h.min_rpm {
            target = 0.0;
        }
        let x = ((target - self.rpm()) * h.throttle_per_rpm).clamp(0.0, 1.0);
        let curve = p.engine.torque.at(self.engine_omega.max(0.0));
        let out = self.engine_torque(p, g, x, dt);
        self.throttle_eff = x;
        self.engine_omega += out / p.engine.inertia.max(0.01) * dt;
        if target == 0.0 && self.rpm() <= h.stop_rpm {
            // GT2 halves a stopping engine each tick
            self.engine_omega *= super::math::powf(0.5, dt / (2184.0 / 65536.0));
        }
        self.engine_omega = self.engine_omega.max(0.0);
        let mut t = h.motor_torque * k;
        if self.rpm() > h.load_engine_rpm && ws > h.load_wheel_rpm / 60.0 * tau {
            t += k1 * (curve - out) * self.engine_omega / ws;
        }
        (t - h.loss * ws, out)
    }

    /// GT2's 2-speed box's coupling ratio (`80045058`, real form): in gear 1 engaged, `s = clamp(omega_e /
    /// omega_ws, floor, 1)` moved toward the ratio that puts the engine at `target_rpm` (1 while the wheel side is
    /// below it), at `CVT_SLEW x throttle` per second; 1 otherwise.
    fn cvt_coupling(&self, floor: f64, target_rpm: f64, k: f64, ws: f64, dt: f64) -> f64 {
        if self.gear != 1 || self.clutch != ClutchPhase::Engaged || ws <= 0.0 {
            return 1.0;
        }
        let mut s = (self.engine_omega / ws).clamp(floor, 1.0);
        let wt = target_rpm / 60.0 * core::f64::consts::TAU;
        let goal = if wt < ws { (wt / ws).max(floor) } else { 1.0 };
        let step = CVT_SLEW * k * dt;
        if s < goal {
            s = (s + step).min(goal);
        } else if s > goal {
            s = (s - step).max(goal);
        }
        s
    }

    /// One step of `cx.dt` seconds times the car's time scale.
    pub fn step(&mut self, p: &ModernParams, g: &ModernGlobals, inp: &CarInputs, cx: &StepContext<'_>) {
        let dt = cx.dt * inp.time_scale;
        let tau = core::f64::consts::TAU;
        let psi = self.heading;
        let ke_v0 = self.vel[0] * self.vel[0] + self.vel[1] * self.vel[1];
        let ke_e0 = self.engine_omega;
        let (f, l) = (forward(psi), left(psi));
        let u = self.vel[0] * f[0] + self.vel[1] * f[1];
        let wv = self.vel[0] * l[0] + self.vel[1] * l[1];
        let r = self.yaw_rate;
        let offs: [(f64, f64); 4] = core::array::from_fn(|w| wheel_offset(p, w));

        // ---- the ground under each wheel (the course's probe), the ground plane, the vertical motion
        // The wheels sit where the body's basis puts them (GT2's wheel offsets for the probe: the forward and
        // lateral rows' horizontal parts, shortened by cos(pitch) and cos(roll)), so the strokes over a bank or a
        // slope measure the body against the ground under each wheel.
        let (pf, pl, pc) = if self.chassis.init {
            let (sp, cp) = (sin(self.chassis.pitch_w), cos(self.chassis.pitch_w));
            let (sr, cr) = (sin(self.chassis.roll_w), cos(self.chassis.roll_w));
            (cp, -sr * sp, cr)
        } else {
            (1.0, 0.0, 1.0)
        };
        if let Some(course) = cx.course {
            for w in 0..4 {
                let (a, b) = offs[w];
                let (fa, lb) = (a * pf, a * pl + b * pc);
                let x = self.pos[0] + fa * f[0] + lb * l[0];
                let y = self.pos[1] + fa * f[1] + lb * l[1];
                let hit = course.probe(self.hint[w], course_point(x, y, self.pos[2] + 1.0));
                self.hint[w] = hit.section;
                if hit.height != 0x7FFF_FFFF {
                    self.wheel_ground[w] = hit.height as f64 / 65536.0;
                    self.surface[w] = hit.surface.min(7);
                } else {
                    self.surface[w] = 7;
                }
            }
        }
        let h = &self.wheel_ground;
        let (lf, lr) = (p.tires[0].axle_distance, p.tires[1].axle_distance);
        let wb = (lf + lr).max(0.5);
        let track = (p.tires[0].half_track + p.tires[1].half_track).max(0.5);
        let front_h = (h[0] + h[1]) / 2.0;
        let rear_h = (h[2] + h[3]) / 2.0;
        self.ground_pitch = atan2(front_h - rear_h, wb);
        self.ground_roll = atan2((h[0] + h[2]) / 2.0 - (h[1] + h[3]) / 2.0, track);
        let ground = front_h * lr / wb + rear_h * lf / wb;
        let vg = if dt > 0.0 {
            (ground - self.ground_height) / dt
        } else {
            0.0
        };
        self.ground_height = ground;
        self.ground_vz = vg;

        // ---- aero (real forms)
        let draft_factor = g.slipstream_floor + (1.0 - g.slipstream_floor) * (1.0 - inp.draft);
        let q = u * u * draft_factor;
        self.drag = p.drag * q;
        self.downforce = [p.downforce[0] * q, p.downforce[1] * q];

        // ---- the per-wheel suspension and body: strokes, springs, dampers, loads, pitch, roll and heave in the
        // world, bottoming
        let m = p.mass;
        let raw = self.wheel_ground;
        let support = self.chassis_step(p, g, dt, inp.held, &raw, &inp.bump).support;

        // ---- tires: grip, slip, forces
        let driven_axle: [bool; 2] = {
            let sh = p.drive_shares();
            core::array::from_fn(|a| {
                sh[a] > 0.0
                    || matches!(
                        (p.gearbox.drive, a),
                        (DriveCode::AwdMode0, 1) | (DriveCode::AwdMode3, 0)
                    )
            })
        };
        let mut fx_b = [0.0; 4];
        let mut fy_b = [0.0; 4];
        let mut wheel_ground_speed = [0.0; 4];
        // optional check: the lateral forces evaluated at `lateral_hold_rate` and held in between (GT2's tick)
        let lat_sample = g.lateral_hold_rate <= 0.0 || self.lat_timer <= 1e-9;
        if g.lateral_hold_rate > 0.0 {
            if lat_sample {
                self.lat_timer += 1.0 / g.lateral_hold_rate;
            }
            self.lat_timer -= dt;
        }
        for w in 0..4 {
            let t = p.tire(w);
            let (a, b) = offs[w];
            let ui = u - r * b;
            let wi = wv + r * a;
            self.patch[w] = [ui, wi];
            let d = inp.wheel_yaw[w];
            let (sd, cd) = (sin(d), cos(d));
            let v_long = ui * cd + wi * sd;
            let v_lat = -ui * sd + wi * cd;
            wheel_ground_speed[w] = v_long;
            let k = (g.blend_floor + ui.abs() * (1.0 - g.blend_floor) / g.blend_speed).min(1.0);
            self.blend[w] = k;
            let lean = if w & 1 == 0 { -self.roll } else { self.roll };
            let camber = t.camber.at((lean + t.static_camber).abs());
            let mut nload = self.load[w];
            if let (Some(rules), true) = (cx.wear, inp.wear_on) {
                nload *= wear_grip(&rules.for_car(t.cold_start), self.wear[w]).0;
            }
            let grip =
                p.surface_grip[self.surface[w] as usize & 7] * camber * tire_load_force(g, t, self.load[w], nload);
            let grip = if let (true, Some(h)) = (g.tire_heat, self.heat) { grip * heat_grip(h[w]).0 } else { grip };
            self.grip[w] = grip;
            // GT2's rolling step (stage F6): with the wheels' mass in
            // the body (M3 off), a loaded, unbraked, undriven wheel rolls at the ground speed and passes no force
            if g.wheel_mass_in_body
                && !driven_axle[w >> 1]
                && inp.brake[w] == 0.0
                && (w < 2 || inp.handbrake == 0.0)
                && self.load[w] > 0.0
                && t.radius > 0.0
            {
                self.omega[w] = v_long / t.radius;
            }
            let spin = self.omega[w] * t.radius;
            let (fl, s) = long_force(p, g, w, spin, v_long, grip, k);
            self.slip[w] = s;
            let mut cap = t.long_b.at(s);
            // a measurement knob, off by default: a friction ellipse on the brake side, `cap = min(B(s),
            // sqrt(1 - e (A(s) / A(s_pk))^2))` on the axles of `brake_ellipse_axles` (1 front, 2 rear, 3 both)
            if g.brake_ellipse > 0.0 && s > 0.0 && (g.brake_ellipse_axles >> (w >> 1)) & 1 != 0 {
                let pk = t.long_a.at(t.peak_slip_brake).max(1e-6);
                let u = (t.long_a.at(s) / pk).min(1.0);
                cap = cap.min((1.0 - g.brake_ellipse * u * u).max(0.0).sqrt());
            }
            self.cap[w] = cap;
            let speed = (ui * ui + wi * wi).sqrt();
            let fade = if speed >= g.lateral_fade_full {
                1.0
            } else if speed < g.lateral_fade_zero {
                0.0
            } else {
                (speed - g.lateral_fade_zero) / (g.lateral_fade_full - g.lateral_fade_zero)
            };
            self.fade[w] = fade;
            // optional check: a relaxation length on the lateral slip speed (time constant sigma / |v_long|)
            let v_rel = if g.relaxation_length > 0.0 {
                let tau = g.relaxation_length / v_long.abs().max(1.0);
                self.relax_vlat[w] += (v_lat - self.relax_vlat[w]) * dt / (tau + dt);
                self.relax_vlat[w]
            } else {
                v_lat
            };
            let alpha = atan2(v_rel.abs(), v_long.abs());
            let coef = (fade * t.lateral.at(alpha)).min(cap);
            self.lat_coef[w] = coef;
            let mut fy = if v_rel > 0.0 {
                -grip * coef
            } else if v_rel < 0.0 {
                grip * coef
            } else {
                0.0
            };
            // the low-speed sticking term (below 5 km/h of wheel speed with the car at
            // the wheel's speed)
            if spin.abs() <= g.stick_speed && (u - spin).abs() <= 1137.0 / 4096.0 {
                let s = (v_lat / g.stick_saturation).clamp(-1.0, 1.0);
                fy -= g.stick_force * (g.stick_speed - spin.abs()) / g.stick_speed * s;
            }
            if !lat_sample {
                fy = self.lat_hold[w];
            }
            self.lat_hold[w] = fy;
            self.f_long[w] = fl;
            self.f_lat[w] = fy;
            fx_b[w] = fl * cd - fy * sd;
            fy_b[w] = fl * sd + fy * cd;
            self.ledger.scrub -= fy * v_lat * dt;
        }

        // ---- brakes, ABS and ASC (real forms), sampled at
        // the assists' rate and held in between
        let sample = g.assists_per_step || self.assist_timer <= 1e-9;
        if sample {
            self.assist_timer += 1.0 / g.assist_rate.max(1.0);
        }
        self.assist_timer -= dt;
        let mut demand = inp.brake;
        if g.brake_pedal_limit < 1.0 {
            for d in demand.iter_mut() {
                *d = d.min(g.brake_pedal_limit);
            }
        }
        let [mut asc_gain, mut asc_threshold] = if inp.ai_assists { p.ai_asc } else { p.asc };
        if asc_gain < g.aids * AID_ASC[0] {
            (asc_gain, asc_threshold) = (g.aids * AID_ASC[0], AID_ASC[1]);
        }
        if g.asc && asc_gain != 0.0 {
            if sample {
                let slide = self.slide_measure(u, wv);
                self.asc_hold = (slide - asc_threshold).max(0.0) * asc_gain * 8.0;
            }
            if self.asc_hold > 0.0 {
                let w = if r > 0.0 { 1 } else { 0 };
                demand[w] = (demand[w] + self.asc_hold).min(1.0);
            }
        }
        // the axle's line torque at full pedal: the car's real-size capacity, or GT2's torque
        let real = g.brake_size == crate::settings::BrakeSize::Real;
        let line = |t: &super::params::TireParams| {
            (if real && t.brake_capacity > 0.0 {
                t.brake_capacity
            } else {
                t.brake_torque
            }) * g.brake_torque_scale
        };
        for w in 0..4 {
            let t = p.tire(w);
            let tl = line(t);
            if sample {
                // the ABS ceiling as a share of the line torque: `T_abs / T_line`, `T_abs = G r (1 - g b (s - s_pk))`
                self.abs_hold[w] = if tl > 0.0 {
                    let cap = self.grip[w] * t.radius / tl;
                    let gain = self.blend[w] * if g.abs_gain_controller { t.abs_gain } else { 12.0 };
                    (cap * (1.0 - (self.slip[w] - t.peak_slip_brake * g.abs_target_scale) * gain)).clamp(0.0, 1.0)
                } else {
                    1.0
                };
            }
            if demand[w] > 0.0 && tl > 0.0 && g.brake_fixed[w >> 1] == 0.0 {
                // GT2: the pedal scales the ABS-capped torque (`p min(T, T_abs)`); real: the pedal sets the line
                // torque and the ABS only lowers it (`min(p T, T_abs)`)
                demand[w] = pedal_demand(real && !g.brake_ebd, demand[w], self.abs_hold[w]);
            }
        }
        // a measuring knob (off: GT2's per-wheel demand): both wheels of an axle alike
        if g.brake_axle != 0 {
            for a in 0..2 {
                // 3: select-low on the rear axle only (the usual 3-channel ABS), 4: on the front axle only
                if (g.brake_axle == 3 && a == 0) || (g.brake_axle == 4 && a == 1) {
                    continue;
                }
                let (l, r) = (demand[2 * a], demand[2 * a + 1]);
                let d = if g.brake_axle == 1 { (l + r) / 2.0 } else { l.min(r) };
                demand[2 * a] = d;
                demand[2 * a + 1] = d;
            }
        }
        for w in 0..4 {
            let t = p.tire(w);
            self.brake_demand[w] = demand[w];
            let fixed = g.brake_fixed[w >> 1];
            let mut tb = demand[w] * if fixed != 0.0 { fixed } else { line(t) };
            if w >= 2 {
                tb += inp.handbrake * p.handbrake;
            }
            self.brake_torque[w] = tb;
        }

        // ---- the clutch phase, the engine and the drive torque
        let gb = &p.gearbox;
        let mut throttle = inp.throttle;
        self.clutch_request = inp.clutch_request;
        let ws = self.wheel_side_omega(p);
        if inp.held {
            self.clutch = ClutchPhase::Declutched;
        } else if gb.gear_count <= 1 {
            self.clutch = if inp.clutch_request {
                ClutchPhase::Engaged
            } else {
                ClutchPhase::Declutched
            };
        } else {
            match self.clutch {
                ClutchPhase::Declutched if inp.clutch_request => {
                    let fast = (u >= 11381.0 / 4096.0 && self.gear != 0) || (u < -11380.0 / 4096.0 && self.gear == 0);
                    if fast {
                        if throttle >= 1025.0 / 4096.0 {
                            self.clutch = ClutchPhase::ShiftSlip;
                        }
                    } else if self.rpm() > gb.clutch_rpm {
                        self.clutch = ClutchPhase::LaunchSlip;
                    } else {
                        self.clutch_request = false;
                    }
                }
                ClutchPhase::Engaged if !inp.clutch_request => self.clutch = ClutchPhase::Declutched,
                _ => {}
            }
        }
        if self.clutch == ClutchPhase::ShiftSlip {
            throttle = if ws >= self.engine_omega { 1.0 } else { 0.0 };
        }
        let tcs = &if inp.ai_assists { &p.ai_tcs } else { &p.tcs }.at_least(g.aids);
        if sample {
            self.tcs_hold = if throttle > 0.0 {
                self.tcs(p, tcs, inp.lock_fraction, throttle) / throttle
            } else {
                1.0
            };
        }
        throttle *= self.tcs_hold;
        self.throttle_eff = throttle;
        let kind = if g.transmission_kinds {
            gb.kind
        } else {
            TransmissionKind::Geared
        };
        let hybrid = kind == TransmissionKind::Hybrid;
        let ie = p.engine.inertia.max(0.01);
        let ratio = gb.ratios[self.gear as usize & 7];
        let slip_dir = if self.engine_omega >= ws { 1.0 } else { -1.0 };
        // the 1-speed box drives its own engine and gives the box's input torque; the others take the engine's
        // output, the 2-speed box through its coupling ratio
        let (te, hybrid_t) = if hybrid {
            let (t, out) = self.hybrid_box(p, g, throttle, u, dt);
            self.engine_out = out;
            (0.0, t)
        } else {
            let out = self.engine_torque(p, g, throttle, dt);
            self.engine_out = out;
            (out, 0.0)
        };
        self.cvt_ratio = match kind {
            TransmissionKind::Cvt { floor, target_rpm } => self.cvt_coupling(floor, target_rpm, throttle, ws, dt),
            _ => 1.0,
        };
        let te = te * self.cvt_ratio;
        let clutch_t = match self.clutch {
            _ if hybrid => {
                if self.clutch == ClutchPhase::Engaged {
                    hybrid_t
                } else {
                    0.0
                }
            }
            ClutchPhase::Declutched => 0.0,
            ClutchPhase::Engaged => te,
            ClutchPhase::LaunchSlip => {
                // Engine, clutch and gearbox to the axles: 1 .. 1.125, rising from 500 rpm of slip to 1524
                let slip_revs = (self.engine_omega - ws).abs() / tau;
                let gain = (1.0 + (slip_revs - 500.0 / 60.0).max(0.0) * 30.0 / 4096.0).min(1.125);
                // `launch_hold`: at or below the clutch rpm the clutch passes the engine's torque (the
                // engine holds its launch revs while the clutch slips)
                let gain = if g.launch_hold && self.rpm() <= gb.clutch_rpm {
                    // with `launch_hold_rise`: below the clutch rpm the engine rises to it (g = rpm / clutch
                    // rpm) instead of staying where the launch began
                    if g.launch_hold_rise && gb.clutch_rpm > 0.0 {
                        (self.rpm().max(0.0) / gb.clutch_rpm).min(1.0)
                    } else {
                        1.0
                    }
                } else {
                    gain
                };
                slip_dir * if te > 0.0 { te * gain } else { gb.clutch_peak_torque }
            }
            ClutchPhase::ShiftSlip => slip_dir * gb.clutch_torque,
        };
        let axle_t = if self.gear == 0 {
            -clutch_t * ratio
        } else {
            clutch_t * ratio
        };
        self.ledger.engine += self.engine_out * self.engine_omega * dt;
        if matches!(self.clutch, ClutchPhase::LaunchSlip | ClutchPhase::ShiftSlip) && !hybrid {
            self.ledger.clutch += clutch_t * (self.engine_omega - ws) * dt;
        }
        if !hybrid
            && matches!(
                self.clutch,
                ClutchPhase::LaunchSlip | ClutchPhase::ShiftSlip | ClutchPhase::Declutched
            )
        {
            self.engine_omega += (te - clutch_t) / ie * dt;
        }

        // ---- wheel spin: drive torque split, differentials, implicit tire force, brakes
        let shares = p.drive_shares();
        let engaged = self.clutch == ClutchPhase::Engaged && gb.gear_count > 0 && !hybrid;
        // the engine's inertia reflected through the gearbox (the 2-speed box's through its coupling: s x ratio)
        let r_eff = ratio * self.cvt_ratio;
        let j_engine = if engaged {
            if g.engine_inertia_squared {
                ie * r_eff * r_eff
            } else {
                ie * r_eff.abs()
            }
        } else {
            0.0
        };
        let mut tau_w = [0.0; 4];
        let mut inertia = [0.0; 4];
        for w in 0..4 {
            let a = w >> 1;
            let t = p.tire(w);
            let driven =
                shares[a] > 0.0 || matches!((gb.drive, a), (DriveCode::AwdMode0, 1) | (DriveCode::AwdMode3, 0));
            inertia[w] = (t.wheel_inertia * g.wheel_inertia_scale).max(0.05)
                + if driven {
                    t.drive_inertia * g.drive_inertia_scale / 2.0 + j_engine * shares[a] / 2.0
                } else {
                    0.0
                };
            tau_w[w] = axle_t * shares[a] / 2.0;
        }
        // the center coupling (AWD modes 0 and 3 send torque by the axle speed difference; mode 1 is stiff; mode 2 limits)
        let ax = |o: &[f64; 4], a: usize| (o[2 * a] + o[2 * a + 1]) / 2.0;
        // each axle seen at the ground, `k_a = r_a / r_ref` (the ratio axle's radius): the center
        // compares `k_F omega_F - k_R omega_R` and a transfer t at the reference shaft takes `k_F t` from the front and
        // gives `k_R t` to the rear (power t x the ground-speed difference); its effective inertia is `1 / (k_F^2 / I_F +
        // k_R^2 / I_R)`. Equal radii: k = 1 (bit for bit the rad/s form).
        let kc: [f64; 2] = if g.center_ground_speed && p.tires[gb.ratio_axle].radius > 0.0 {
            let r0 = p.tires[gb.ratio_axle].radius;
            [p.tires[0].radius / r0, p.tires[1].radius / r0]
        } else {
            [1.0, 1.0]
        };
        let center_dw = |o: &[f64; 4]| kc[0] * ax(o, 0) - kc[1] * ax(o, 1);
        let center_pair = |i: &[f64; 4]| {
            (i[0] + i[1]) * (i[2] + i[3])
                / (kc[1] * kc[1] * i[0] + kc[1] * kc[1] * i[1] + kc[0] * kc[0] * i[2] + kc[0] * kc[0] * i[3])
        };
        let c_gain = match gb.drive {
            DriveCode::AwdMode0 | DriveCode::AwdMode3 => 1024.0 * gb.center_split.max(0.05),
            DriveCode::AwdMode1 => 4096.0,
            DriveCode::AwdMode2 => 1024.0,
            _ => 0.0,
        };
        // GT2's center lock for codes 4 and 5 (AWD modes 2 and 3;
        // `800458C8`): the shaft locks while launching, braking hard, in reverse or declutched, or (code 5) when the
        // rear would be overdriven at low lateral g, and slips at the torque limit car+0x3A2 (784 / 1,470 N.m) until the
        // speeds meet again (`ModernGlobals::center_lock`)
        let lock = g.center_lock
            && gb.center_limit > 0.0
            && matches!(gb.drive, DriveCode::AwdMode2 | DriveCode::AwdMode3)
            && {
                let kw = |w: usize| if g.momentum_consistent { 1.0 } else { self.blend[w] };
                let tr: f64 = (2..4).map(|w| -p.tire(w).radius * kw(w) * self.f_long[w]).sum();
                let reverse = self.gear == 0;
                let declutched = self.clutch == ClutchPhase::Declutched;
                let braking = inp.brake.iter().any(|&b| b >= 3073.0 / 4096.0);
                // GT2's hold: a locked shaft stays locked while the torque difference it carries,
                // |T_F - T_R - t| (the axles' tire torques and the drive torque, at the reference shaft), is within the
                // limit car+0x3A2
                let tf: f64 = (0..2).map(|w| -p.tire(w).radius * kw(w) * self.f_long[w]).sum();
                let hold = g.center_lock_hold
                    && self.center_locked
                    && (tf / kc[0] - tr / kc[1] - axle_t).abs() <= gb.center_limit;
                hold || match gb.drive {
                    DriveCode::AwdMode2 => gb.center_split >= 1.0 || axle_t <= 0.0 || reverse,
                    _ => {
                        let gr = if p.lateral_grip > 0.0 {
                            self.accel[1].abs() / p.lateral_grip
                        } else {
                            0.0
                        };
                        let low_yaw = gr < 1025.0 / 4096.0;
                        let gfac = if low_yaw {
                            1.0
                        } else if gr >= 1.0 {
                            0.25
                        } else {
                            1.25 - gr
                        };
                        let share = gfac * gb.center_split * center_dw(&self.omega).abs();
                        reverse
                            || declutched
                            || (low_yaw
                                && (self.clutch == ClutchPhase::LaunchSlip
                                    || braking
                                    || (axle_t > 0.0 && axle_t + tr > 0.0)
                                    || (axle_t < 0.0 && axle_t + tr < 0.0)))
                            || share >= 1.0
                    }
                }
            };
        if lock {
            // a locked shaft: the torque that keeps both axles at one speed through this step (their free accelerations
            // from the drive and the tires included), clamped to the coupling's limit (it slips beyond)
            let kw = |w: usize| if g.momentum_consistent { 1.0 } else { self.blend[w] };
            let alpha = |a: usize| {
                let (l, r) = (2 * a, 2 * a + 1);
                let t: f64 = [l, r]
                    .iter()
                    .map(|&w| tau_w[w] - p.tire(w).radius * kw(w) * self.f_long[w])
                    .sum();
                t / (inertia[l] + inertia[r])
            };
            let dw = center_dw(&self.omega);
            let i_pair = center_pair(&inertia);
            // the transfer t (front loses t / 2 per wheel) that cancels the speed difference: d(dw) = dt (alpha_F - alpha_R) - 2 t dt / i_pair... per axle pair
            // GT2: until the axle speeds have met the coupling slips at its limit car+0x3A2; once they cross the shaft is
            // rigid (m = 3) for as long as the lock rule holds
            let want = (dw / dt + kc[0] * alpha(0) - kc[1] * alpha(1)) * i_pair;
            let t = if self.center_locked {
                want
            } else {
                want.clamp(-gb.center_limit, gb.center_limit)
            };
            if !self.center_locked && (t == want || dw == 0.0) {
                self.center_locked = true;
            }
            for w in 0..2 {
                tau_w[w] -= kc[0] * t / 2.0;
                tau_w[w + 2] += kc[1] * t / 2.0;
            }
            self.ledger.center += t * dw * dt;
        } else if c_gain > 0.0 {
            self.center_locked = false;
            let dw = center_dw(&self.omega);
            let i_pair = center_pair(&inertia);
            let mut t = c_gain * dw;
            let cap = dw.abs() * i_pair / dt / 2.0;
            t = t.clamp(-cap, cap);
            if gb.center_limit > 0.0 {
                t = t.clamp(-gb.center_limit, gb.center_limit);
            }
            for w in 0..2 {
                tau_w[w] -= kc[0] * t / 2.0;
                tau_w[w + 2] += kc[1] * t / 2.0;
            }
            self.ledger.center += t * dw * dt;
        }
        // GT2's active differentials (`800456D0`, types 6 and 7): the understeer share's torque push
        // toward an outer wheel 1/8 above the axle's mean spin (`active_yaw`)
        let active = g.active_yaw && u >= 11380.0 / 4096.0;
        let und = if active {
            let d = (inp.wheel_yaw[0] + inp.wheel_yaw[1]) / 2.0;
            let k = u * sin(d.abs()) / wb;
            let rr = if d < 0.0 { -r } else { r };
            if d != 0.0 && d * r >= 0.0 && k > 0.0 && rr < k {
                1.0 - rr / k
            } else {
                0.0
            }
        } else {
            0.0
        };
        // axle differentials (real form): locked, LSD clutch, viscous
        for a in 0..2 {
            let t = &p.tires[a];
            let (l, rw) = (2 * a, 2 * a + 1);
            let dw = self.omega[l] - self.omega[rw];
            let drive_t = axle_t * shares[a];
            if g.active_yaw && matches!(t.diff, DiffKind::YawControl | DiffKind::TorqueTransfer) {
                let gt = und * t.lsd_initial;
                if active && gt > 0.0 {
                    let d = (inp.wheel_yaw[0] + inp.wheel_yaw[1]) / 2.0;
                    let mut m = (self.omega[l] + self.omega[rw]) / 2.0;
                    m += if d > 0.0 {
                        m / 8.0
                    } else if d < 0.0 {
                        -m / 8.0
                    } else {
                        0.0
                    };
                    let (up, down) = (gt * 7.0 / 16.0, gt * 9.0 / 16.0);
                    if self.omega[rw] < m {
                        tau_w[rw] += up;
                        tau_w[l] -= down;
                    } else if self.omega[rw] > m {
                        tau_w[rw] -= down;
                        tau_w[l] += up;
                    }
                }
                continue;
            }
            let lim = match t.diff {
                DiffKind::Locked => f64::MAX,
                DiffKind::Lsd | DiffKind::LsdB | DiffKind::YawControl if shares[a] > 0.0 => {
                    let ramp = if drive_t >= 0.0 {
                        t.lsd_accel * drive_t
                    } else {
                        t.lsd_decel * -drive_t
                    };
                    // a ramp LSD's preload adds to the ramp's clamp (`lsd_preload_sum`); GT2 takes the larger
                    if g.lsd_preload_sum {
                        t.lsd_initial + ramp
                    } else {
                        ramp.max(t.lsd_initial)
                    }
                }
                DiffKind::Viscous => {
                    let dv = dw * t.radius;
                    if g.viscous_linear > 0.0 {
                        // a coupling linear in the speed difference, GT2's torque at v_ref, GT2's cap
                        (t.lsd_accel * g.viscous_linear * dv.abs()).min(t.lsd_accel * t.lsd_initial * t.lsd_initial)
                    } else {
                        t.lsd_accel * (dv * dv).min(t.lsd_initial * t.lsd_initial)
                    }
                }
                _ => 0.0,
            };
            if lim > 0.0 && dw != 0.0 {
                let i_pair = inertia[l] * inertia[rw] / (inertia[l] + inertia[rw]);
                let cap = dw.abs() * i_pair / dt / 2.0;
                let x = lim.min(cap) * dw.signum();
                self.ledger.diffs += x * dw * dt;
                tau_w[l] -= x;
                tau_w[rw] += x;
            }
        }
        for w in 0..4 {
            let t = p.tire(w);
            let rad = t.radius;
            let v = wheel_ground_speed[w];
            if g.wheel_mass_in_body
                && !driven_axle[w >> 1]
                && self.brake_torque[w] == 0.0
                && self.load[w] > 0.0
                && rad > 0.0
            {
                self.spin_angle[w] = (self.spin_angle[w] + self.omega[w] * dt).rem_euclid(tau);
                continue;
            }
            // the force the wheel's spin feels: the body's, or GT2's `k x` it (M1 off)
            let kw = if g.momentum_consistent { 1.0 } else { self.blend[w] };
            let f0 = self.f_long[w] * kw;
            let eps = 1e-3 * (1.0 + self.omega[w].abs());
            let (f1, _) = long_force(p, g, w, (self.omega[w] + eps) * rad, v, self.grip[w], self.blend[w]);
            let s = ((f1 * kw - f0) / eps).max(0.0);
            let den = inertia[w] + dt * rad * s;
            let mut om = self.omega[w] + dt * (tau_w[w] - rad * f0) / den;
            let dbr = dt * self.brake_torque[w] / den;
            if dbr > 0.0 {
                if om.abs() <= dbr || (self.omega[w] == 0.0 && (tau_w[w] - rad * f0).abs() * dt / den <= dbr) {
                    om = 0.0;
                } else {
                    om -= om.signum() * dbr;
                }
            }
            // the body takes the tire force at the wheel's end-of-step spin, the force the implicit spin
            // step balanced (backward Euler); with the start-of-step
            // force the body lagged the wheel by `s alpha dt` per step (`ModernGlobals::end_of_step_force`)
            if g.end_of_step_force && om != self.omega[w] {
                let (fl, s_end) = long_force(p, g, w, om * rad, v, self.grip[w], self.blend[w]);
                let d = inp.wheel_yaw[w];
                let (sd, cd) = (sin(d), cos(d));
                let fy = self.f_lat[w];
                self.f_long[w] = fl;
                self.slip[w] = s_end;
                fx_b[w] = fl * cd - fy * sd;
                fy_b[w] = fl * sd + fy * cd;
            }
            self.ledger.brakes += self.brake_torque[w] * (self.omega[w].abs() + om.abs()) / 2.0 * dt;
            self.ledger.slip += self.f_long[w] * (om * rad - v) * dt;
            let dk = inertia[w] * (om * om - self.omega[w] * self.omega[w]) / 2.0;
            self.ledger.spin += dk.max(0.0);
            self.ledger.spin_net += dk;
            self.omega[w] = om;
            self.spin_angle[w] = (self.spin_angle[w] + om * dt).rem_euclid(tau);
        }
        // the engine follows the wheels when engaged; a slipping clutch locks when the speeds meet
        let ws1 = self.wheel_side_omega(p);
        match self.clutch {
            // the 1-speed box's engine runs free (its own step above)
            _ if hybrid => {}
            ClutchPhase::Engaged => self.engine_omega = ws1 * self.cvt_ratio,
            ClutchPhase::LaunchSlip | ClutchPhase::ShiftSlip => {
                if (slip_dir > 0.0 && self.engine_omega <= ws1) || (slip_dir < 0.0 && self.engine_omega >= ws1) {
                    self.clutch = ClutchPhase::Engaged;
                    self.engine_omega = ws1;
                    self.shift_timer = g.shift_lock_time;
                } else {
                    // (the brake on a start; a gear change that leaves the wheel side at idle or under it)
                    let let_go = match self.clutch {
                        ClutchPhase::ShiftSlip => g.shift_clutch_idle && ws <= p.engine.idle_rpm / 60.0 * tau,
                        _ => inp.brake.iter().any(|&b| b >= 1.0) && self.rpm() < p.engine.idle_rpm + 500.0,
                    };
                    if let_go {
                        self.clutch = ClutchPhase::Declutched;
                    }
                }
            }
            ClutchPhase::Declutched => {
                let idle = p.engine.idle_rpm / 60.0 * tau;
                if self.engine_omega < idle {
                    self.engine_omega = idle;
                }
            }
        }
        if !hybrid {
            let top = (p.engine.rev_limit_rpm + 10.0) / 60.0 * tau;
            self.engine_omega = self.engine_omega.clamp(0.0, top);
        }
        // the gear step: GT2's forward / reverse box for the 1-speed and 2-speed transmissions (a change puts the
        // 2-speed box's clutch in the launch phase), else the gearbox
        self.shift_timer += inp.shift_hold;
        match kind {
            TransmissionKind::Geared => {
                if let Some(ng) = self.gear_choice(p, inp, u, dt, g.transmission_kinds, g.shift_press) {
                    if self.clutch != ClutchPhase::Declutched {
                        self.clutch = if ng != 0 && self.gear != 0 {
                            ClutchPhase::ShiftSlip
                        } else {
                            ClutchPhase::LaunchSlip
                        };
                    }
                    self.gear = ng;
                }
            }
            _ => {
                if let Some(ng) = self.gear_fwd_rev(inp, u) {
                    if matches!(kind, TransmissionKind::Cvt { .. }) {
                        self.clutch = ClutchPhase::LaunchSlip;
                    }
                    self.gear = ng;
                }
            }
        }

        // ---- the body (semi-implicit Euler)
        let mut fx: f64 = fx_b.iter().sum();
        let fy: f64 = fy_b.iter().sum();
        let mut mz = 0.0;
        for w in 0..4 {
            let (a, b) = offs[w];
            mz += a * fy_b[w] - b * fx_b[w];
        }
        let sgn = if u > 0.0 {
            1.0
        } else if u < 0.0 {
            -1.0
        } else {
            0.0
        };
        let mut rolling = 0.0;
        for w in 0..4 {
            rolling += self.load[w] * cx.rolling.per_surface[self.surface[w] as usize & 7];
        }
        fx -= sgn * (self.drag + rolling * cx.rolling.speed.at(u.abs()));
        self.accel = [fx / m, fy / m];
        if inp.held {
            self.vel = [0.0, 0.0, self.vel[2]];
            self.ledger.yaw.stopped -= self.yaw_rate;
            self.yaw_rate = 0.0;
            for o in self.omega.iter_mut() {
                *o = 0.0;
            }
            self.accel = [0.0, 0.0];
            return;
        }
        // the per-wheel suspension's heave along the body's up: the slope and the body's tilt
        let gx = support[0] * f[0] + support[1] * l[0];
        let gy = support[0] * f[1] + support[1] * l[1];
        // optional check: the body forces along the heading of the last sample (GT2's last-tick basis)
        let (f, l) = if g.basis_hold_rate > 0.0 {
            if self.basis_timer <= 1e-9 {
                self.basis_psi = psi;
                self.basis_timer += 1.0 / g.basis_hold_rate;
            }
            self.basis_timer -= dt;
            (forward(self.basis_psi), left(self.basis_psi))
        } else {
            (f, l)
        };
        // the longitudinal mass (M3: GT2 adds every loaded wheel's equivalent mass)
        // a driven, unbraked wheel's inertia is already in its own spin step (it resists through its
        // tire force), so GT2's M3 counts it twice; `driven_wheel_mass` is the share of it M3 still adds there
        let mut m_long = m;
        if g.wheel_mass_in_body {
            for w in 0..4 {
                let t = p.tire(w);
                if self.load[w] > 0.0 && t.radius > 0.0 {
                    // a braked wheel's spin is its own step too (`braked_wheel_mass`, 1.0 = GT2)
                    let share = if self.brake_torque[w] != 0.0 {
                        g.braked_wheel_mass
                    } else if driven_axle[w >> 1] {
                        g.driven_wheel_mass
                    } else {
                        1.0
                    };
                    m_long += share * t.wheel_inertia / (t.radius * t.radius);
                }
            }
        }
        if !self.airborne {
            self.vel[0] += (fx * f[0] / m_long + fy * l[0] / m) * dt + gx * dt;
            self.vel[1] += (fx * f[1] / m_long + fy * l[1] / m) * dt + gy * dt;
            let r0 = self.yaw_rate;
            let r1 = r0 + mz / p.yaw_inertia * dt;
            self.yaw_rate = r1.clamp(-g.yaw_rate_limit, g.yaw_rate_limit);
            self.ledger.yaw.tires += r1 - r0;
            self.ledger.yaw.limit += self.yaw_rate - r1;
        }
        // rest: slow, no slide, a brake on (GT2's rest clamp, real form)
        let u1 = self.vel[0] * f[0] + self.vel[1] * f[1];
        let w1 = self.vel[0] * l[0] + self.vel[1] * l[1];
        if !self.airborne
            && u1.abs() < g.rest_speed
            && w1.abs() < g.rest_speed
            && self.brake_torque.iter().any(|&b| b > 0.0)
            && self.fade.iter().all(|&x| x == 0.0)
        {
            self.vel[0] = 0.0;
            self.vel[1] = 0.0;
            self.ledger.yaw.stopped -= self.yaw_rate;
            self.yaw_rate = 0.0;
        }
        // GT2's heading step moves by whole 1/4096 turns per tick, truncated toward zero
        // (`m5a64(yaw, dt, 7)`); its real-unit form is a heading rate quantized to that
        // step per tick, toward zero (`ModernGlobals::heading_quantum`)
        let psi_rate = g.heading_rate(self.yaw_rate, inp.time_scale);
        self.heading = (self.heading + psi_rate * dt).rem_euclid(tau);
        self.pos[0] += self.vel[0] * dt;
        self.pos[1] += self.vel[1] * dt;
        {
            let lg = &mut self.ledger;
            let ke_v1 = self.vel[0] * self.vel[0] + self.vel[1] * self.vel[1];
            let d = m * (ke_v1 - ke_v0) / 2.0;
            if d > 0.0 {
                lg.body += d
            } else {
                lg.body_out -= d
            }
            let dm3 = (m_long - m) * (u1 * u1 - u * u) / 2.0;
            lg.m3 += dm3.max(0.0);
            lg.m3_net += dm3;
            lg.drag += self.drag * u.abs() * dt;
            lg.rolling += rolling * cx.rolling.speed.at(u.abs()) * u.abs() * dt;
            lg.climb -= m * (gx * self.vel[0] + gy * self.vel[1]) * dt;
            if self.clutch != ClutchPhase::Engaged {
                let de = p.engine.inertia.max(0.01) * (self.engine_omega * self.engine_omega - ke_e0 * ke_e0) / 2.0;
                lg.spin += de.max(0.0);
                lg.spin_net += de;
            }
            lg.time += dt;
        }

        // ---- tire heat: what the contact patch slides away and the tire's own flexing warm it, the air cools it
        if g.tire_heat {
            let mut heat = self.heat.unwrap_or([HEAT_START; 4]);
            for w in 0..4 {
                let t = p.tire(w);
                let (sd, cd) = (sin(inp.wheel_yaw[w]), cos(inp.wheel_yaw[w]));
                let [ui, wi] = self.patch[w];
                let (v_long, v_lat) = (ui * cd + wi * sd, -ui * sd + wi * cd);
                // per newton of the wheel's standing load, so a light car's tires warm as a heavy one's do
                let n0 = (t.sprung_weight / 2.0 + t.unsprung_weight).max(100.0);
                let slide = (self.f_long[w] * (self.omega[w] * t.radius - v_long)).abs() + (self.f_lat[w] * v_lat).abs();
                let v = v_long.abs();
                let into = (HEAT_SLIDE * slide + HEAT_FLEX * self.load[w].max(0.0) * v) / n0;
                let out = (HEAT_COOL[0] + HEAT_COOL[1] * v) * (heat[w] - HEAT_AIR);
                heat[w] = (heat[w] + (into - out) * dt).clamp(HEAT_AIR, 250.0);
            }
            self.heat = Some(heat);
        }

        // ---- tire wear (real form): tarmac only, loaded wheels
        if let (Some(rules), true) = (cx.wear, inp.wear_on) {
            for w in 0..4 {
                let t = p.tire(w);
                self.wear_rate[w] = 0.0;
                if self.surface[w] != 0 || self.load[w] <= 0.0 {
                    continue;
                }
                let l4 = 4.0 * (self.load[w] + t.sprung_weight) / 3.0;
                let rate = (self.slip[w].abs() * t.wear_slip + self.lat_coef[w].abs() * t.wear_lateral) * l4 / 4096.0;
                // the Master level's slower wear (1.0 elsewhere: GT2's own)
                let rate = if g.wear_scale == 1.0 { rate } else { rate * g.wear_scale };
                // (the counter stops at the maximum, as GT2's grip step clamps it)
                self.wear[w] = (self.wear[w] + rate * dt).min(rules.max_wear as f64);
                self.wear_rate[w] = rate * dt;
            }
        }
    }

    /// The oversteer measure: |body slip angle| x speed / (8 pi)
    /// when the slip opposes the yaw rate, 0..1.
    pub fn slide_measure(&self, u: f64, w: f64) -> f64 {
        if u <= 0.0 {
            return 0.0;
        }
        let beta = atan2(w, u);
        let r = self.yaw_rate;
        let opposed = (beta > 0.0 && r <= 0.0) || (beta < 0.0 && r >= 0.0);
        if !opposed {
            return 0.0;
        }
        (beta.abs() * u / (8.0 * core::f64::consts::PI)).min(1.0)
    }
}

// what a race saved in the middle keeps
engine_storage::keep!(CarInputs {
    wheel_yaw, throttle, brake, handbrake, clutch_request, gear_request, manual, held, pit_timer, ai_assists, lock_fraction, time_scale,
    shift_hold, draft, wear_on, bump
});
engine_storage::keep!(Ledger {
    engine, engine_friction, drag, rolling, slip, scrub, clutch, center, diffs, brakes, spin, spin_net, m3_net, m3, body, body_out, climb,
    time, yaw
});
engine_storage::keep!(YawSums { tires, limit, stopped, cars, walls });
engine_storage::keep!(StepContacts { wall, car, impact, wall_dir, corner, corners });
engine_storage::keep!(ModernCar {
    pos, vel, heading, yaw_rate, pitch, roll, pitch_rate, roll_rate, damper, stroke_ring, stroke_head, stroke_count, ground_pitch,
    ground_roll, ground_rate, grounded_steps, ride, airborne, ground_height, ground_vz, omega, hint, wheel_ground, surface, load, accel,
    engine_omega, gear, clutch, shift_timer, shift_press, limiter, center_locked, limiter_time, boost, boosted, throttle_eff, engine_out,
    clutch_request, cvt_ratio, slip, lat_coef, cap, grip, fade, blend, f_long, f_lat, patch, brake_demand, brake_torque, wear, wear_rate,
    heat, spin_angle, drag, downforce, contacts, abs_hold, tcs_hold, asc_hold, assist_timer, lat_hold, lat_timer, basis_psi, basis_timer,
    relax_vlat, chassis, scrape_level, ledger
});

#[cfg(test)]
mod tests;
