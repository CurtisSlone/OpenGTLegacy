//! A car between the core and Classic's components.
//!
//! [`take_over`] reads a car from the shared components (the start, or another system moved it). [`project`]
//! writes the car back after a tick's steps, for the shared readers. [`snapshot`] is what the next tick compares
//! to see an outside writer. The core's side is f64 in m, m/s, rad, rad/s and N; the components' side is GT2's
//! integers (lengths and speeds x 4096, angles 4096 a turn, forces x 4), rounded to nearest.

use core::f64::consts::TAU;

use crate::car::{self, CarInputs, ModernCar};
use crate::params::{self, ModernParams};
use crate::math;
use crate::state::Written;

use classic_core::units::{
    Ang4096, AxleSpinQ12, BoostQ12, Classic, EngineSpeedQ12, ForceQ4, Mph100, PedalQ12, PhysLen, Q12, Rpm, SpeedQ12,
    TorqueQ4, Unproven, Vec3, YawRate128,
};
use profile_classic::components::car::ClutchPhase;
use profile_classic::components::wheel::SlipSide;
use profile_classic::physics::classic::body;
use profile_classic::world::World;

/// `v` in GT2's 1/4096 units, rounded to nearest.
pub(crate) fn q12(v: f64) -> i32 {
    (v * 4096.0).round() as i32
}

/// Radians in GT2's angle units (4096 a turn), 0 to 4095.
fn ang(rad: f64) -> i16 {
    let a = (rad * 4096.0 / TAU).round() as i32;
    a.rem_euclid(4096) as i16
}

/// Radians in GT2's angle units, held to -2048..=2047.
fn ang_signed(rad: f64) -> i16 {
    (rad * 4096.0 / TAU).round().clamp(-2048.0, 2047.0) as i16
}

/// Take a car over from its shared components (the start, or another system moved it).
pub(crate) fn take_over(car: &mut ModernCar, p: &ModernParams, w: &World<Classic>, i: usize) {
    let c = &w.cars;
    let b = &c.body.rows[i];
    let pt = &c.powertrain.rows[i];
    let plane = &c.ground_plane.rows[i];
    let m = |v: i32| v as f64 / 4096.0;
    car.pos = [m(b.position.x.0), m(b.position.y.0), m(b.position.z.0)];
    car.vel = [m(b.velocity.x.0), m(b.velocity.y.0), m(b.velocity.z.0)];
    car.heading = (b.heading.0 as f64 * TAU / 4096.0).rem_euclid(TAU);
    car.yaw_rate = b.yaw_rate.0 as f64 * TAU / 524_288.0;
    let ride = car.pos[2] - m(plane.height.0);
    let fallback = (p.tires[0].ride_height + p.tires[1].ride_height) / 2.0 + 0.3;
    car.ride = if ride.is_finite() && ride > 0.0 && ride < 3.0 {
        ride
    } else {
        fallback
    };
    car.ground_height = car.pos[2] - car.ride;
    car.wheel_ground = [car.ground_height; 4];
    let hint = c.ground.rows[i].section_hint as u16;
    car.hint = [hint; 4];
    car.engine_omega = pt.engine_speed.0 as f64 * TAU / 4096.0;
    car.gear = pt.gear;
    car.clutch = pt.clutch;
    car.shift_timer = pt.shift_timer as f64 / 30.0;
    // the turbo's lag states are rpm-like; the race start sets them to the rpm
    car.boost = [pt.boost[0].0 as f64, pt.boost[1].0 as f64];
    car.boosted = pt.throttle_effective.0 as f64 / 4096.0;
    for k in 0..4 {
        let r = p.tire(k).radius.max(0.05);
        car.omega[k] = c.wheel_spin.rows[i].spin_speed.0[k].0 as f64 / 4096.0 / r;
        car.surface[k] = c.wheel_ground.rows[i].surface.0[k].0.min(7);
        car.wear[k] = c.tires.rows[i].wear.0[k] as f64;
    }
    // the loads at rest (the first steps settle them)
    let n = p.mass * params::G;
    car.load = [
        n * p.front_weight / 2.0,
        n * p.front_weight / 2.0,
        n * (1.0 - p.front_weight) / 2.0,
        n * (1.0 - p.front_weight) / 2.0,
    ];
    car.airborne = false;
    // the body starts level over the ground plane, at rest
    car.pitch = 0.0;
    car.roll = 0.0;
    car.pitch_rate = 0.0;
    car.roll_rate = 0.0;
    car.stroke_count = 0;
    car.chassis = Default::default();
    // the body's world attitude and rates as classic left them (GT2's rate unit is 2 pi / 65536 rad/s)
    let ang = |a: i16| a as f64 * TAU / 4096.0;
    car.ground_pitch = ang(plane.pitch.0);
    car.ground_roll = ang(plane.roll.0);
    car.pitch = ang(b.pitch.0) - car.ground_pitch;
    car.roll = ang(b.roll.0) - car.ground_roll;
    car.pitch_rate = b.pitch_rate.0 as f64 * TAU / 65536.0;
    car.roll_rate = b.roll_rate.0 as f64 * TAU / 65536.0;
    for k in 0..4 {
        car.wheel_ground[k] = c.wheel_ground.rows[i].ground_height.0[k].0 as f64 / 4096.0;
    }
    car.ground_height = m(plane.height.0);
}

/// What car `i`'s shared components hold of the values the core writes.
pub(crate) fn snapshot(w: &World<Classic>, i: usize) -> Written {
    let b = &w.cars.body.rows[i];
    Written {
        position: [b.position.x.0, b.position.y.0, b.position.z.0],
        heading: b.heading.0,
        velocity: [b.velocity.x.0, b.velocity.y.0, b.velocity.z.0],
        engine: w.cars.powertrain.rows[i].engine_speed.0,
        wear: w.cars.tires.rows[i].wear.0,
    }
}

/// The modern car into the shared components, in their classic units (the readers: the AI driver, the race flow,
/// the road probe's rules, the HUD, sound, the emitter, the cameras, the render pose).
pub(crate) fn project(
    c: &mut profile_classic::world::Cars<Classic>,
    i: usize,
    car: &ModernCar,
    p: &ModernParams,
    t: &profile_classic::classic::ClassicTables,
    inp: &CarInputs,
    wear: Option<&profile_classic::resources::TireWearRules>,
    heat_and_wear: bool,
) {
    let len = |m: f64| PhysLen((m * 4096.0).round() as i32);
    let spd = |v: f64| SpeedQ12((v * 4096.0).round() as i32);
    let (f, l) = (car::forward(car.heading), car::left(car.heading));
    let u = car.vel[0] * f[0] + car.vel[1] * f[1];
    let wv = car.vel[0] * l[0] + car.vel[1] * l[1];
    let b = &mut c.body.rows[i];
    b.position = Vec3 {
        x: len(car.pos[0]),
        y: len(car.pos[1]),
        z: len(car.pos[2]),
    };
    b.velocity = Vec3 {
        x: spd(car.vel[0]),
        y: spd(car.vel[1]),
        z: spd(car.vel[2]),
    };
    b.heading = Ang4096(ang(car.heading));
    b.yaw_rate = YawRate128((car.yaw_rate * 524_288.0 / TAU).round() as i32);
    b.pitch = Ang4096(ang_signed(car.ground_pitch + car.pitch));
    b.roll = Ang4096(ang_signed(car.ground_roll + car.roll));
    // GT2's rate unit: 16 x angle units / s (rad/s = raw x 2 pi / 65536)
    let rate = |r: f64| Unproven((r * 65536.0 / TAU).round().clamp(-16384.0, 16383.0) as i32);
    b.pitch_rate = rate(car.pitch_rate);
    b.roll_rate = rate(car.roll_rate);
    b.basis = body::euler_to_basis(t, b.pitch.0 as i32, b.roll.0 as i32, b.heading.0 as i32);
    b.speed = spd(u);
    // classic lateral is to the right
    b.lateral_speed = spd(-wv);
    b.speedometer = Mph100((u.abs() * 223.693_6).floor().min(65535.0) as u16);
    b.lateral_g_ratio = Q12(if p.lateral_grip > 0.0 {
        q12(-car.accel[1] / p.lateral_grip) as i16 as i32
    } else {
        0
    });
    b.airborne = car.airborne;
    if car.chassis.init {
        // GT2's bottom-out flags (car+0x745) from the per-wheel suspension
        b.bottom_out = car.chassis.bottom;
    }
    b.force_sums.longitudinal_a = classic_core::units::ForceQ4(q12(car.accel[0]));
    b.force_sums.lateral_accel = classic_core::units::ForceQ4(q12(-car.accel[1]));
    b.force_sums.longitudinal_sum = ForceQ4((car.accel[0] * p.mass * 4.0).round() as i32);
    b.force_sums.longitudinal_b = ForceQ4(0);
    b.force_sums.lateral_b = ForceQ4(0);
    let pt = &mut c.powertrain.rows[i];
    pt.gear = car.gear;
    pt.clutch = car.clutch;
    pt.shift_timer = (car.shift_timer * 30.0).ceil().min(255.0) as u8;
    pt.rev_limiter_cut = car.limiter as u8;
    pt.engine_speed = EngineSpeedQ12((car.engine_omega / TAU * 4096.0).round() as i32);
    for a in 0..2 {
        pt.axle_spin[a] = AxleSpinQ12(((car.omega[2 * a] + car.omega[2 * a + 1]) / 2.0 * 4096.0).round() as i32);
    }
    let rpm = car.rpm().round() as i32;
    pt.rpm = Rpm(rpm.max(p.engine.idle_rpm as i32 - 1));
    pt.engine_torque = TorqueQ4((p.engine.torque.at(car.engine_omega) * 4.0).round() as i32);
    pt.engine_friction = TorqueQ4((p.engine.friction * car.engine_omega * 4.0).round() as i32);
    pt.engine_throttle = PedalQ12(q12(car.throttle_eff).clamp(0, 4096) as i16);
    pt.throttle_effective = PedalQ12(q12(car.boosted).clamp(0, 32767) as i16);
    pt.clutch_request = PedalQ12(if car.clutch_request { 4096 } else { 0 });
    if p.engine.turbo.is_some() {
        pt.boost = [
            BoostQ12(car.boost[0].round() as i32),
            BoostQ12(car.boost[1].round() as i32),
        ];
        let gauge = (pt.turbo_pitch as f64 + q12(car.boosted) as f64) / 2.0;
        pt.turbo_pitch = gauge.round() as i16;
        pt.turbo_gauge = BoostQ12(gauge.round() as i32);
        let s = (q12(car.boosted) - 3072).max(0) as f64;
        pt.turbo_sound[2] = if car.engine_out > 0.0 {
            ((s * s) / 131072.0).min(255.0) as u8
        } else {
            0
        };
    }
    let e = &mut c.effective.rows[i];
    e.engine_throttle = pt.engine_throttle;
    for k in 0..4 {
        e.brake_demand.0[k] = PedalQ12(q12(car.brake_demand[k]).clamp(0, 4096) as i16);
    }
    let shares = p.drive_shares();
    let spin = &mut c.wheel_spin.rows[i];
    for k in 0..4 {
        let r = p.tire(k).radius;
        spin.spin_speed.0[k] = spd(car.omega[k] * r);
        spin.spin_angle.0[k] = Ang4096(ang(car.spin_angle[k]));
        let mut fl = ((car.brake_torque[k] > 0.0) as u8) << 1;
        if car.load[k] == 0.0 {
            fl |= 1;
        }
        if car.clutch != ClutchPhase::Declutched && shares[k >> 1] > 0.0 {
            fl |= 8;
        }
        spin.flags.0[k] = fl;
    }
    let tr = &mut c.tires.rows[i];
    let su = &mut c.suspension.rows[i];
    for k in 0..4 {
        tr.grip.0[k] = ForceQ4((car.grip[k] * 4.0).round() as i32);
        tr.slip_ratio.0[k] = Q12(q12(car.slip[k]));
        tr.load_table_value.0[k] = q12(car.slip[k].abs()) as i16;
        tr.lateral_slip_force_abs.0[k] = q12(car.lat_coef[k].abs()) as i16;
        tr.lateral_force_cap.0[k] = q12(car.cap[k]) as i16;
        let [pu, pw] = car.patch[k];
        tr.slip_direction.0[k] = Ang4096(ang_signed(math::atan2(pw, pu)));
        tr.slide_fade.0[k] = Q12(q12(car.fade[k]));
        tr.lateral_force.0[k] = ForceQ4((car.f_lat[k] * 4.0).round() as i32);
        let drive =
            (car.omega[k] * p.tire(k).radius) > (pu * math::cos(inp.wheel_yaw[k]) + pw * math::sin(inp.wheel_yaw[k]));
        if drive {
            tr.long_force_drive.0[k] = ForceQ4((car.f_long[k] * 4.0).round() as i32);
            tr.long_force_brake.0[k] = ForceQ4(0);
            tr.slip_side.0[k] = SlipSide::Drive;
            tr.slip_sign.0[k] = 1;
        } else {
            tr.long_force_drive.0[k] = ForceQ4(0);
            tr.long_force_brake.0[k] = ForceQ4((car.f_long[k] * 4.0).round() as i32);
            tr.slip_side.0[k] = SlipSide::Brake;
            tr.slip_sign.0[k] = -1;
        }
        tr.wear.0[k] = car.wear[k].round().clamp(i32::MIN as f64, i32::MAX as f64) as i32;
        tr.wear_rate.0[k] = car.wear_rate[k].round().clamp(0.0, 255.0) as u8;
        if let (Some(h), None) = (car.heat, wear) {
            tr.wear_gauge.0[k] = car::heat_grip(h[k]).1;
        }
        if let (Some(r), true) = (wear, inp.wear_on) {
            let (gf, gauge) = car::wear_grip(r, car.wear[k]);
            tr.wear_grip.0[k] = Q12(q12(gf));
            // (tires that heat up and wear in one race: the panel shows what costs more grip)
            let heat = car.heat.filter(|_| heat_and_wear).map(|h| car::heat_grip(h[k]));
            tr.wear_gauge.0[k] = heat.filter(|h| h.0 <= gf).map_or(gauge, |h| h.1);
            if car.wear[k] >= r.max_wear as f64 {
                tr.wear.0[k] = r.max_wear;
            }
        }
        su.load.0[k] = ForceQ4((car.load[k] * 4.0).round() as i32);
        if car.chassis.init {
            // the per-wheel suspension's own spring and damper forces (1/4 N)
            su.spring_force.0[k] = ForceQ4((car.chassis.spring[k] * 4.0).round() as i32);
            su.damper_force.0[k] = ForceQ4((car.chassis.damper[k] * 4.0).round() as i32);
        } else {
            su.spring_force.0[k] = su.load.0[k];
            su.damper_force.0[k] = ForceQ4(0);
        }
        su.patch_velocity_long.0[k] = spd(pu);
        su.patch_velocity_lat.0[k] = spd(-pw);
        su.load_speed_factor.0[k] = Q12(q12(car.blend[k]));
    }
    let a = &mut c.aero.rows[i];
    a.drag = ForceQ4(-(car.drag * 4.0 * u.signum()).round().clamp(-32768.0, 32767.0) as i32);
    a.downforce = [
        ForceQ4((car.downforce[0] * 4.0).round() as i32),
        ForceQ4((car.downforce[1] * 4.0).round() as i32),
    ];
    let mv = &mut c.move_vector.rows[i];
    mv.delta = Vec3::default();
    mv.delta_heading = Ang4096(0);
}
