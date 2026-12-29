//! T8 on typed data: GT2's core step `80039F74` (brake torques and the clutch phase, rolling resistance, the tire
//! forces, the force sums and the forward speed, the drivetrain, the gear step, the yaw rate and lateral
//! acceleration, the world velocity, tire wear and the retire flags) and the move vector `800302DC`. Bit-exact with
//! GT2's forces and motion step and its gear-step helpers.
//!
//! GT2 runs each part as one loop over all cars; no part reads another car's data, so here one car runs all parts
//! in GT2's order, then the next car: the same numbers.

use classic_core::math::{div32, div64, mul12_32, mul12_floor, mul16_32, mulsh16, q12_mul, q16_mul};

use super::WheelWork;
use super::curves::curve32;
use super::drivetrain::{DriveInputs, drivetrain_step, engine_output};
use super::marks::motion::{Branch, reach};
use super::tires::{lateral_forces, long_curves, long_forces, yaw_trig};
use crate::classic::ClassicTables;
use crate::components::car::{
    AeroForces, AssistMeasures, ClutchPhase, Contacts, ControlInput, EffectiveControl, GearRequest, MoveVector,
    Powertrain, RigidBody,
};
use race::components::{CarRaceState, RaceState};
use crate::components::spec::{CarSpec, DriveCode};
use crate::components::wheel::{Suspension, TireState, WheelGround, WheelSpin, WheelSteer};
use crate::resources::{PhysicsConstants, SurfaceTables};
use race::resources::TickRate;
use classic_core::units::{
    Ang4096, Classic, EngineSpeedQ12, ForceQ4, PedalQ12, PhysLen, Q12, Rpm, SpeedQ12, Unproven, Vec3, YawRate128,
};

/// What T8 reads for one car (besides the columns it writes).
#[derive(Clone, Copy, Debug)]
pub struct MotionInputs<'a> {
    pub spec: &'a CarSpec<Classic>,
    /// GT2's control type is the AI's (car+0x489 != 0): no damage class, the retire check's pit request.
    pub ai_controlled: bool,
    pub control: &'a ControlInput<Classic>,
    pub effective: &'a EffectiveControl<Classic>,
    pub measures: &'a AssistMeasures<Classic>,
    pub susp: &'a Suspension<Classic>,
    pub ground: &'a WheelGround<Classic>,
    pub steer: &'a WheelSteer<Classic>,
    pub damage: &'a crate::components::wheel::WheelDamage,
    pub contacts: &'a Contacts<Classic>,
    pub race_state: &'a CarRaceState,
    pub in_pit_lane: bool,
    pub aero: &'a AeroForces<Classic>,
    /// The car's dt (s 16.16).
    pub dt: i32,
    /// The race hold freezes the car (GT2's car+0x744, copied from the hold at the tick's start).
    pub held: bool,
    pub tables: &'a ClassicTables,
    pub surfaces: &'a SurfaceTables,
    pub constants: &'a PhysicsConstants,
    pub tick_rate: TickRate,
    /// The race kind's set-up value (3 license, 6 time trial: no retire check; 3: the one-shaft override).
    pub kind: u8,
}

/// What T8 writes for one car.
pub struct MotionState<'a> {
    pub tires: &'a mut TireState<Classic>,
    pub pt: &'a mut Powertrain<Classic>,
    pub spin: &'a mut WheelSpin<Classic>,
    pub body: &'a mut RigidBody<Classic>,
    /// A9's temporaries as the step leaves them (GT2's scratch words; O18).
    pub work: &'a mut WheelWork,
}

/// GT2's request bytes for the gear step (scratch `0x1F800364 + 4 car`: [0] the reverse / hold request, [1] the
/// manual shift direction).
fn request_bytes(r: GearRequest) -> (i8, i8) {
    match r {
        GearRequest::None => (0, 0),
        GearRequest::Reverse => (1, 0),
        GearRequest::Up => (0, 1),
        GearRequest::Down => (0, -1),
        GearRequest::ReverseUp => (1, 1),
        GearRequest::ReverseDown => (1, -1),
    }
}

/// `x / 60` as gcc 2.8.1 expands it (the magic reciprocal 0x88888889), as the C keeps it.
fn div60(xv: i32) -> i32 {
    let hi = ((xv as i64).wrapping_mul(0x8888_8889u32 as i32 as i64) >> 32) as i32;
    (hi.wrapping_add(xv) >> 5).wrapping_sub(xv >> 31)
}

/// rpm -> engine speed (`(rpm << 12) / 60`, C division).
pub(crate) fn rpm_speed(rpm: i32) -> i32 {
    rpm.wrapping_shl(12).wrapping_div(60)
}

/// `800392D8`: the engine speed the wheels ask for through the gear: the driven axle speed by the drive code
/// (reversed in reverse) x the gear's overall ratio x the final 652 / 4096; 0 when not positive.
pub fn shift_target(spec: &CarSpec<Classic>, pt: &Powertrain<Classic>) -> i32 {
    let d = &spec.drivetrain;
    let (f, r) = (pt.axle_spin[0].0, pt.axle_spin[1].0);
    let mut a = match d.drive {
        DriveCode::Rear | DriveCode::AwdMode2 | DriveCode::AwdMode3 => {
            reach(Branch::TargetRear);
            r
        }
        DriveCode::Front | DriveCode::AwdMode0 => {
            reach(Branch::TargetFront);
            f
        }
        DriveCode::AwdMode1 => {
            reach(Branch::TargetMean);
            let s = f.wrapping_add(r);
            s.wrapping_add((s as u32 >> 31) as i32) >> 1
        }
        DriveCode::AwdMode4 => {
            reach(Branch::TargetSplit);
            r.wrapping_add(q12_mul(d.center_split.0 as i16 as i32, f.wrapping_sub(r)))
        }
    };
    if pt.gear == 0 {
        reach(Branch::TargetReverse);
        a = a.wrapping_neg();
    }
    if a > 0 {
        mul12_floor(652, mul12_floor(d.gear_ratios[pt.gear as usize & 7].0, a))
    } else {
        0
    }
}

/// `80039970`: the forward / reverse box (2-speed) and the 1-speed box's gear from the reverse request and the
/// speed; the clutch phase set to the launch on a change (2-speed only).
fn gear_fwd_rev(spec: &CarSpec<Classic>, inp: &MotionInputs<'_>, pt: &mut Powertrain<Classic>, speed: i32) {
    let (a, _) = request_bytes(inp.control.gear_request);
    let cur = pt.gear;
    let mut dir = -1;
    if a == 0 && (speed >= 0x473 || pt.engine_throttle.0 != 0) {
        if cur == 0 {
            reach(Branch::FwdRevForward);
            dir = 1;
        }
    } else if (a != 0 || speed < -0x472) && cur != 0 {
        reach(Branch::FwdRevReverse);
        dir = 0;
    }
    if dir != -1 {
        pt.gear = dir as u8;
        if spec.drivetrain.gear_count == 2 {
            reach(Branch::FwdRevPhase);
            pt.clutch = ClutchPhase::LaunchSlip;
        }
    }
}

/// `800447E8`: the lowest gear whose speed at the shift rpm + 500 is above `speed` (the manual box from neutral).
pub(crate) fn gear_for_speed(spec: &CarSpec<Classic>, speed: i32) -> i32 {
    let d = &spec.drivetrain;
    if speed < 0 {
        reach(Branch::GearForSpeedNegative);
        return 0;
    }
    let n = d.gear_count as i32;
    if n < 3 {
        return 1;
    }
    let num = (div60((d.shift_rpm.0 as u16 as i32).wrapping_add(500).wrapping_shl(12)) as i64) << 12;
    let mut i = 1;
    loop {
        let q = div64(num, d.revs_per_metre[i as usize & 7] as i64) as i32;
        if speed < q {
            reach(Branch::GearForSpeedFound);
            return i;
        }
        i += 1;
        if i >= n {
            break;
        }
    }
    n
}

/// `800448E8`: the gear choice (-1 keep, else the new gear, 0 reverse): the pit timer, the manual box, the
/// automatic box's speed and rpm bands with the wheel checks.
fn gear_choice(
    spec: &CarSpec<Classic>,
    inp: &MotionInputs<'_>,
    pt: &mut Powertrain<Classic>,
    speed: i32,
    tires: &TireState<Classic>,
) -> i32 {
    let d = &spec.drivetrain;
    if inp.race_state.pit_timer != 0 {
        reach(Branch::GearChoiceTimer);
        return if pt.gear != 1 { 1 } else { -1 };
    }
    let (rev, shift) = request_bytes(inp.control.gear_request);
    let manual = inp.race_state.state == RaceState::Racing && pt.manual;
    if manual {
        let gear = pt.gear as i32;
        if rev != 0 {
            reach(Branch::ManualReverse);
            return if gear == 0 { -1 } else { 0 };
        }
        if gear == 0 && inp.control.throttle.0 != 0 {
            reach(Branch::ManualNeutral);
            let g = gear_for_speed(spec, speed);
            return if g != 0 { g } else { 1 };
        }
        if pt.shift_timer != 0 {
            reach(Branch::ManualTimer);
            pt.shift_timer -= 1;
            if pt.shift_timer != 0 || shift == 0 {
                return -1;
            }
            pt.shift_timer = 1;
            return -1;
        }
        if shift > 0 && gear < d.gear_count as i32 {
            reach(Branch::ManualUp);
            pt.shift_timer = 1;
            return gear + 1;
        }
        if shift >= 0 || gear < 2 {
            return -1;
        }
        reach(Branch::ManualDown);
        pt.shift_timer = 1;
        return gear - 1;
    }
    // the automatic box
    let s0 = pt.gear as i32;
    if pt.shift_timer != 0 {
        reach(Branch::GearChoiceShiftTimer);
        pt.shift_timer -= 1;
        return -1;
    }
    if rev != 0 {
        reach(Branch::GearChoiceReverse);
        return if s0 == 0 { -1 } else { 0 };
    }
    if speed >= 1139 && s0 == 0 {
        reach(Branch::GearChoiceLaunch);
        return 1;
    }
    if pt.engine_throttle.0 != 0 {
        if speed < 1138 {
            reach(Branch::GearChoiceSlowFirst);
            return if s0 != 1 { 1 } else { -1 };
        }
    } else if speed < -1138 {
        if s0 != 0 {
            reach(Branch::GearChoiceBackward);
            return 0;
        }
        return gear_bands(spec, inp, pt, s0, tires);
    }
    if s0 > 0 && s0 < d.gear_count as i32 {
        let num = (div60(
            (spec.engine.rev_limit.0 as u16 as i32)
                .wrapping_add(500)
                .wrapping_shl(12),
        ) as i64)
            << 12;
        let top = div64(num, d.revs_per_metre[s0 as usize & 7] as i64) as i32;
        if top < speed {
            reach(Branch::GearChoiceOverSpeed);
            return s0 + 1;
        }
    }
    gear_bands(spec, inp, pt, s0, tires)
}

/// `800448E8` from its rpm bands: down below the gear's band, up above it, unless a driven wheel is unloaded or
/// slipping past the tire's peak.
fn gear_bands(
    spec: &CarSpec<Classic>,
    inp: &MotionInputs<'_>,
    pt: &Powertrain<Classic>,
    s0: i32,
    tires: &TireState<Classic>,
) -> i32 {
    let d = &spec.drivetrain;
    if pt.clutch != ClutchPhase::Engaged || s0 == 0 {
        return -1;
    }
    let (mut a0, a1);
    if s0 == 1 {
        reach(Branch::GearChoiceFirstBand);
        a0 = -20000;
        a1 = d.shift_rpm.0 as u16 as i32;
    } else {
        a1 = if s0 >= d.gear_count as i32 {
            reach(Branch::GearChoiceTopBand);
            20000
        } else {
            d.shift_rpm.0 as u16 as i32
        };
        a0 = d.downshift_rpm[(s0 - 2) as usize % 6].0 as u16 as i32;
        if pt.engine_throttle.0 >= 3073 {
            reach(Branch::GearChoiceLoadedBand);
            a0 -= 500;
            let lo = (d.clutch_rpm.0 as u16 as i32 + 500) & 0xFFFF;
            if a0 < lo {
                a0 = lo;
            }
        }
    }
    let (front, rear) = match d.drive {
        DriveCode::Front | DriveCode::AwdMode0 => {
            reach(Branch::GearChoiceFront);
            (true, false)
        }
        DriveCode::AwdMode1 | DriveCode::AwdMode4 => {
            reach(Branch::GearChoiceBoth);
            (true, true)
        }
        DriveCode::Rear | DriveCode::AwdMode2 | DriveCode::AwdMode3 => {
            reach(Branch::GearChoiceRear);
            (false, true)
        }
    };
    let rpm = pt.rpm.0 as i16 as i32;
    let check = |up: bool| -> bool {
        for w in 0..4 {
            if !front && w < 2 {
                continue;
            }
            if !rear && w >= 2 {
                return true;
            }
            if inp.susp.load.0[w].0 == 0 {
                reach(if up {
                    Branch::GearChoiceUpUnloaded
                } else {
                    Branch::GearChoiceDownUnloaded
                });
                return false;
            }
            let slip = tires.slip_ratio.0[w].0 as i16 as i32;
            let t = &spec.tires.0[w >> 1];
            if up {
                let peak = t.peak_slip_drive.0 as i16 as i32;
                let lim = ((inp.susp.load_speed_factor.0[w].0 as i16 as i32).wrapping_mul(peak.wrapping_neg()) >> 12)
                    .wrapping_neg() as i16 as i32;
                if slip < lim {
                    reach(Branch::GearChoiceUpSpin);
                    return false;
                }
            } else if (t.peak_slip_brake.0 as i16 as i32) < slip {
                reach(Branch::GearChoiceDownSlip);
                return false;
            }
        }
        true
    };
    if rpm < a0 {
        reach(Branch::GearChoiceDown);
        return if check(false) { pt.gear as i32 - 1 } else { -1 };
    }
    if a1 < rpm {
        reach(Branch::GearChoiceUp);
        return if check(true) { pt.gear as i32 + 1 } else { -1 };
    }
    -1
}

/// The lateral force A9's brake-side sum takes for wheel `w`: wheel 0's, for every wheel
/// ([`crate::quirks::ClassicQuirk::BrakeSumReadsWheel0LateralForce`]).
#[inline]
pub fn brake_sum_lateral_force(tires: &TireState<Classic>, _w: usize) -> i32 {
    tires.lateral_force.0[0].0
}

/// GT2's damage class for one car (`80041994`): none for AI-controlled cars or a car not racing, else the race's.
pub fn car_damage_class(ai_controlled: bool, state: RaceState, race_class: u8) -> u8 {
    if ai_controlled || state != RaceState::Racing {
        0
    } else {
        race_class
    }
}

/// T8 for one car (`80039F74`'s parts in GT2's order, then the move vector `800302DC`). Returns the retire check's
/// pit request (an AI car with a worn-out tire or a damaged wheel).
pub fn forces_and_motion(inp: &MotionInputs<'_>, st: &mut MotionState<'_>, mv: &mut MoveVector<Classic>) -> bool {
    let spec = inp.spec;
    let d = &spec.drivetrain;
    let dt = inp.dt;
    let mut wk = WheelWork::default();
    let MotionState {
        tires,
        pt,
        spin,
        body,
        work,
    } = st;

    // A9's first loop: the clutch phase, the brake torques, the brake flags
    pt.engine_throttle = inp.effective.engine_throttle;
    pt.clutch_request = inp.control.clutch_request;
    if d.gear_count == 1 {
        reach(Branch::OneSpeedClutch);
        pt.clutch = if pt.clutch_request.0 == 0 {
            ClutchPhase::Declutched
        } else {
            ClutchPhase::Engaged
        };
    } else {
        match pt.clutch {
            ClutchPhase::Declutched if pt.clutch_request.0 != 0 => {
                let speed = body.speed.0;
                let fast = if speed >= 11381 && pt.gear != 0 {
                    reach(Branch::ClutchFastForward);
                    true
                } else if speed < -11380 && pt.gear == 0 {
                    reach(Branch::ClutchFastReverse);
                    true
                } else {
                    false
                };
                if fast {
                    if pt.engine_throttle.0 >= 1025 {
                        reach(Branch::ClutchToShift);
                        pt.clutch = ClutchPhase::ShiftSlip;
                    }
                } else if (pt.rpm.0 as i16 as i32) > d.clutch_rpm.0 as u16 as i32 {
                    reach(Branch::ClutchToLaunch);
                    pt.clutch = ClutchPhase::LaunchSlip;
                } else {
                    reach(Branch::ClutchRequestCleared);
                    pt.clutch_request = PedalQ12(0);
                }
            }
            ClutchPhase::Engaged => {
                if pt.clutch_request.0 == 0 {
                    reach(Branch::ClutchReleased);
                    pt.clutch = ClutchPhase::Declutched;
                } else if d.gear_count == 2 {
                    reach(Branch::TwoSpeedTarget);
                    wk.clutch_target = shift_target(spec, pt);
                }
            }
            _ => {}
        }
        if matches!(pt.clutch, ClutchPhase::LaunchSlip | ClutchPhase::ShiftSlip) {
            reach(Branch::SlipTarget);
            wk.clutch_engine_speed = pt.engine_speed.0;
            let t = shift_target(spec, pt);
            wk.clutch_target = t;
            if pt.clutch == ClutchPhase::ShiftSlip {
                if t < wk.clutch_engine_speed {
                    reach(Branch::ShiftThrottleOff);
                    pt.engine_throttle = PedalQ12(0);
                } else {
                    reach(Branch::ShiftThrottleOn);
                    pt.engine_throttle = PedalQ12(4096);
                }
            }
        }
    }
    for w in 0..4 {
        wk.brake_torque[w] =
            (inp.effective.brake_demand.0[w].0 as i32).wrapping_mul(spec.brakes.max_torque.0[w >> 1].0) >> 12;
    }
    let hb = (inp.control.handbrake.0 as i32)
        .wrapping_mul(spec.brakes.handbrake_torque.0)
        .wrapping_shl(4)
        >> 16;
    if hb != 0 {
        reach(Branch::Handbrake);
    }
    for w in 2..4 {
        wk.brake_torque[w] = wk.brake_torque[w].wrapping_add(hb);
    }
    for w in 0..4 {
        let mut f = ((wk.brake_torque[w] != 0) as u8) << 1;
        if inp.susp.load.0[w].0 == 0 {
            f |= 1;
        }
        spin.flags.0[w] = f;
    }

    // the sums cleared; rolling resistance
    let fs = &mut body.force_sums;
    fs.longitudinal_b = ForceQ4(0);
    fs.longitudinal_sum = ForceQ4(0);
    fs.lateral_b = ForceQ4(0);
    fs.longitudinal_a = ForceQ4(0);
    let mut sum = 0i32;
    for w in 0..4 {
        let surf = inp.ground.surface.0[w].0 as usize;
        sum = sum.wrapping_add(mul12_floor(
            inp.susp.load.0[w].0,
            inp.surfaces.rolling_resistance[surf].0,
        ));
    }
    let speed = body.speed.0;
    wk.rolling = if speed > 0 {
        reach(Branch::RollingForward);
        mul12_floor(curve32(&inp.surfaces.rolling_speed_curve, speed), sum).wrapping_neg()
    } else if speed < 0 {
        reach(Branch::RollingReverse);
        mul12_floor(curve32(&inp.surfaces.rolling_speed_curve, speed.wrapping_neg()), sum)
    } else {
        reach(Branch::RollingAtRest);
        0
    };

    // the tire forces
    let coef = long_curves(spec, tires);
    wk.long_factor = coef;
    let (drive, brake) = long_forces(&coef, inp.susp, tires);
    wk.drive_force = drive;
    wk.brake_force = brake;
    lateral_forces(spec, inp.susp, spin, inp.steer, body.speed.0, inp.tables, tires);

    // the force sums, the inertia and the forward speed
    let trig: [(i32, i32); 4] = core::array::from_fn(|w| yaw_trig(inp.tables, inp.steer.yaw.0[w]));
    let mut dsum = 0i32;
    for w in 0..4 {
        dsum = dsum.wrapping_add(mul12_32(trig[w].1, tires.long_force_drive.0[w].0));
    }
    let fs = &mut body.force_sums;
    fs.longitudinal_sum = ForceQ4(fs.longitudinal_sum.0.wrapping_add(dsum).wrapping_add(wk.rolling));
    let mut acc: i16 = 0;
    for w in 0..4 {
        if spin.flags.0[w] & 13 == 0 {
            acc = acc.wrapping_add(d.wheel_inertia_term.0[w >> 1]);
        }
    }
    wk.inv_mass = if acc != 0 {
        reach(Branch::InertiaSum);
        div32(0x100_0000, (acc as i32).wrapping_add(spec.mass.mass.0 as i16 as i32))
    } else {
        reach(Branch::InertiaMassOnly);
        spec.mass.inv_mass as i16 as i32
    };
    let total = fs
        .longitudinal_sum
        .0
        .wrapping_add(fs.longitudinal_b.0)
        .wrapping_add(inp.aero.drag.0 as i16 as i32);
    fs.longitudinal_a = ForceQ4(fs.longitudinal_a.0.wrapping_add(q12_mul(total, wk.inv_mass)));
    let v = body.speed.0.wrapping_add(q16_mul(fs.longitudinal_a.0, dt));
    body.speed = SpeedQ12(v);
    if v == 0 {
        reach(Branch::SpeedZero);
    } else {
        let mut bsum = 0i32;
        for w in 0..4 {
            bsum = bsum.wrapping_add(mul12_32(trig[w].1, tires.long_force_brake.0[w].0));
            bsum = bsum.wrapping_sub(mul12_32(trig[w].0, brake_sum_lateral_force(tires, w)));
        }
        let a2 = mul12_32(wk.inv_mass, bsum);
        let nv = v.wrapping_add(q16_mul(a2, dt));
        let fs = &mut body.force_sums;
        if (v ^ nv) >= 0 {
            reach(Branch::BrakeSameSign);
            fs.longitudinal_sum = ForceQ4(fs.longitudinal_sum.0.wrapping_add(bsum));
            fs.longitudinal_a = ForceQ4(fs.longitudinal_a.0.wrapping_add(a2));
            body.speed = SpeedQ12(nv);
        } else {
            reach(Branch::BrakeStop);
            fs.longitudinal_a = ForceQ4(
                fs.longitudinal_a
                    .0
                    .wrapping_add(q12_mul(dt as i16 as i32, v.wrapping_neg())),
            );
            body.speed = SpeedQ12(0);
        }
    }

    // the drivetrain
    let di = DriveInputs {
        spec,
        control: inp.control,
        speed: body.speed.0,
        lateral_g: body.lateral_g_ratio.0,
        understeer: inp.measures.understeer.0,
        dt,
        licence: inp.kind == 3,
    };
    drivetrain_step(&di, pt, spin, &mut wk);

    // the gear step
    gear_step(inp, pt, &wk, body.speed.0, tires);

    // the yaw torque, the yaw rate, the lateral acceleration
    if body.airborne {
        reach(Branch::YawSkipped);
        body.force_sums.lateral_accel = ForceQ4(0);
        body.lateral_g_ratio = Q12(0);
    } else {
        let g = &spec.geometry;
        let (h0, h1) = (g.half_track.0[0].0 as i16 as i32, g.half_track.0[1].0 as i16 as i32);
        let (l0, l1) = (
            g.front_axle_distance.0 as i16 as i32,
            g.rear_axle_distance.0 as i16 as i32,
        );
        let lat = [h0.wrapping_neg() as i16 as i32, h0, h1.wrapping_neg() as i16 as i32, h1];
        let lon = [l0, l0, l1.wrapping_neg() as i16 as i32, l1.wrapping_neg() as i16 as i32];
        let (mut side, mut yaw) = (0i32, 0i32);
        for w in 0..4 {
            let (sin, cos) = trig[w];
            let fl = tires.long_force_drive.0[w]
                .0
                .wrapping_add(tires.long_force_brake.0[w].0);
            let fy = tires.lateral_force.0[w].0;
            let t223 = q12_mul(cos, fy).wrapping_neg().wrapping_sub(q12_mul(sin, fl));
            side = side.wrapping_add(t223);
            let t228 = q12_mul(lat[w], q12_mul(cos, fl).wrapping_sub(q12_mul(sin, fy)));
            yaw = yaw.wrapping_add(t228.wrapping_sub(q12_mul(lon[w], t223)));
        }
        let r = body
            .yaw_rate
            .0
            .wrapping_add(q16_mul(dt, q12_mul(spec.mass.inv_yaw_inertia, yaw)));
        body.yaw_rate = YawRate128(if r > 0x80000 {
            reach(Branch::YawClampPlus);
            0x80000
        } else if r < -0x80000 {
            reach(Branch::YawClampMinus);
            -0x80000
        } else {
            r
        });
        let la = q12_mul(
            side.wrapping_sub(body.force_sums.lateral_b.0),
            spec.mass.inv_mass as i16 as i32,
        );
        body.force_sums.lateral_accel = ForceQ4(la);
        body.lateral_g_ratio = Q12(q12_mul(la, spec.ai.inv_lateral_grip as i32) as i16 as i32);
    }

    // parked / held cars, the rest clamp, the world velocity, the contact impulse
    let timer = inp.race_state.pit_timer;
    if inp.held || timer != 0 || inp.race_state.state == RaceState::Parked {
        reach(Branch::Parked);
        body.force_sums.longitudinal_sum = ForceQ4(0);
        body.yaw_rate = YawRate128(0);
        body.velocity.x = SpeedQ12(0);
        body.velocity.y = SpeedQ12(0);
        if timer == 0 {
            body.pitch_rate = Unproven(0);
            body.roll_rate = Unproven(0);
            body.velocity.z = SpeedQ12(0);
        }
    } else {
        if body.airborne {
            reach(Branch::Airborne);
        } else {
            let slow = (body.speed.0.wrapping_add(1137) as u32) < 2275;
            let stop =
                slow && tires.slide_fade.0.iter().all(|f| f.0 as i16 == 0) && spin.flags.0.iter().any(|f| f & 2 != 0);
            if stop {
                reach(Branch::RestClamp);
                body.yaw_rate = YawRate128(0);
                body.velocity.x = SpeedQ12(0);
                body.velocity.y = SpeedQ12(0);
                body.force_sums.longitudinal_sum = ForceQ4(0);
                body.force_sums.longitudinal_a = ForceQ4(0);
                body.force_sums.lateral_accel = ForceQ4(0);
                body.lateral_g_ratio = Q12(0);
                body.speed = SpeedQ12(0);
                body.lateral_speed = SpeedQ12(0);
            } else {
                reach(Branch::Integrate);
                let a = q16_mul(body.force_sums.longitudinal_a.0, dt);
                let l = q16_mul(body.force_sums.lateral_accel.0, dt);
                let bf = [body.basis.forward.x.0, body.basis.forward.y.0];
                let bl = [body.basis.lateral.x.0, body.basis.lateral.y.0];
                let vel = [&mut body.velocity.x, &mut body.velocity.y];
                for (k, v) in vel.into_iter().enumerate() {
                    let add = mul12_32(a, bf[k] as i16 as i32).wrapping_add(mul12_32(l, bl[k] as i16 as i32));
                    *v = SpeedQ12(v.0.wrapping_add(add));
                }
            }
        }
        let push = inp.contacts.side_push;
        if push[0].0 != 0 || push[1].0 != 0 {
            reach(Branch::ContactImpulse);
            let vel = [&mut body.velocity.x, &mut body.velocity.y];
            for (k, v) in vel.into_iter().enumerate() {
                let t = q16_mul(q12_mul(push[k].0, spec.mass.inv_mass as i16 as i32), dt);
                *v = SpeedQ12(v.0.wrapping_add(t));
            }
        }
    }

    // tire wear (wear on)
    if let Some(wear) = &inp.constants.tire_wear {
        let _ = wear;
        if inp.in_pit_lane {
            reach(Branch::WearPitLane);
        } else {
            for w in 0..4 {
                let a = w >> 1;
                tires.wear_rate.0[w] = 0;
                if inp.ground.surface.0[w].0 != 0 {
                    reach(Branch::WearOffTarmac);
                    continue;
                }
                let load = inp.susp.load.0[w].0;
                if load == 0 {
                    continue;
                }
                reach(Branch::WearAccumulated);
                let l = div32(load.wrapping_add(spec.mass.sprung_weight.0[a].0), 3);
                let p0 = (tires.load_table_value.0[w] as i32).wrapping_mul(spec.tire_wear.wear_rate.0[a] as i32);
                let p1 = (tires.lateral_slip_force_abs.0[w] as i32).wrapping_mul(spec.tire_wear.grip_scale.0[a] as i32);
                let mut r = (p0 >> 12).wrapping_add(p1 >> 12);
                r = (r.wrapping_mul(l) >> 12).wrapping_mul(dt) >> 16;
                tires.wear.0[w] = tires.wear.0[w].wrapping_add(r);
                if r >= 256 {
                    reach(Branch::WearRateCapped);
                    r = 255;
                }
                tires.wear_rate.0[w] = r as u8;
            }
        }
    }

    // the retire / pit flags
    let mut pit_request = false;
    if inp.kind == 6 || inp.kind == 3 {
        reach(Branch::RetireSkippedKind);
    } else if !(tires.low_grip || inp.race_state.pit_request) {
        let mut flag = false;
        if let Some(wear) = &inp.constants.tire_wear {
            for w in 0..4 {
                if tires.wear.0[w] < 0 {
                    continue;
                }
                if (tires.wear_grip.0[w].0 as i16 as i32) < wear.low_grip_threshold {
                    reach(Branch::RetireLowGrip);
                    flag = true;
                    break;
                }
            }
        }
        if !flag
            && car_damage_class(inp.ai_controlled, inp.race_state.state, inp.constants.race_damage_class) == 2
            && inp.damage.misalignment.0.iter().any(|&m| m != 0)
        {
            reach(Branch::RetireDamaged);
            flag = true;
        }
        if flag {
            reach(Branch::RetireFlag);
            tires.low_grip = true;
            pit_request = inp.ai_controlled;
        }
    }

    // the move vector (800302DC)
    let vel = body.velocity;
    mv.delta = Vec3 {
        x: PhysLen(mul16_32(vel.x.0, dt)),
        y: PhysLen(mul16_32(vel.y.0, dt)),
        z: PhysLen(mul16_32(vel.z.0, dt)),
    };
    mv.delta_heading = Ang4096(mulsh16(body.yaw_rate.0, dt, 7) as i16);
    **work = wk;
    pit_request
}

/// `80039F74`'s gear step for one car: the engine speed by the clutch phase (free, engaged, slipping toward the
/// target), the rpm, then the gear (forward / reverse box, or the gear choice and the clutch phase on a change).
fn gear_step(
    inp: &MotionInputs<'_>,
    pt: &mut Powertrain<Classic>,
    wk: &WheelWork,
    speed: i32,
    tires: &TireState<Classic>,
) {
    let spec = inp.spec;
    let d = &spec.drivetrain;
    let e = &spec.engine;
    let dt = inp.dt;
    let gears = d.gear_count;
    if gears == 1 {
        reach(Branch::GearOneSpeed);
        pt.rpm = Rpm(mul12_floor(pt.engine_speed.0, 60) as i16 as i32);
        gear_fwd_rev(spec, inp, pt, speed);
        return;
    }
    reach(if gears == 2 {
        Branch::GearTwoSpeed
    } else {
        Branch::GearBox
    });
    let idle = e.idle.0 as u16 as i32;
    let limit = e.rev_limit.0 as u16 as i32;
    if pt.clutch == ClutchPhase::Declutched {
        reach(Branch::EngineFree);
        let floor = rpm_speed(idle);
        let out = engine_output(spec, pt, pt.engine_throttle.0 as i32, dt);
        let s = pt
            .engine_speed
            .0
            .wrapping_add(q16_mul(q12_mul(out, d.engine_inertia_gain), dt));
        pt.engine_speed = EngineSpeedQ12(if s < floor {
            reach(Branch::IdleFloor);
            floor
        } else {
            s
        });
    } else {
        let target = shift_target(spec, pt);
        match pt.clutch {
            ClutchPhase::Engaged => {
                reach(Branch::Engaged);
                pt.engine_speed = EngineSpeedQ12(if gears == 2 {
                    reach(Branch::TwoSpeedCoupling);
                    wk.coupling.wrapping_mul(target) >> 12
                } else {
                    target
                });
            }
            _ => {
                let (a0, v1, cur) = (wk.clutch_target, wk.clutch_engine_speed, pt.engine_speed.0);
                let crossed = (a0 >= v1 && cur >= target) || (v1 >= a0 && target >= cur);
                if crossed {
                    reach(Branch::SlipCrossed);
                    pt.clutch = ClutchPhase::Engaged;
                    pt.engine_speed = EngineSpeedQ12(target);
                    pt.shift_timer = div32(inp.tick_rate.0 as i32, 5) as u8;
                }
                if pt.clutch == ClutchPhase::ShiftSlip && rpm_speed(idle) >= wk.clutch_target {
                    reach(Branch::ShiftAboveLimit);
                    pt.clutch = ClutchPhase::Declutched;
                }
                if pt.clutch == ClutchPhase::LaunchSlip
                    && inp.control.brake.0 == 4096
                    && pt.engine_speed.0 < rpm_speed(idle + 500)
                {
                    reach(Branch::LaunchBrakeAbort);
                    pt.clutch = ClutchPhase::Declutched;
                }
            }
        }
        let s = pt.engine_speed.0;
        if s < 0 {
            reach(Branch::EngineSpeedNegative);
            pt.engine_speed = EngineSpeedQ12(0);
        } else {
            let cap = rpm_speed(limit + 10);
            if s >= cap {
                reach(Branch::EngineSpeedCapped);
                pt.engine_speed = EngineSpeedQ12(cap);
            }
        }
    }
    // 800393C8: the rpm, not below idle - 1
    let lim = idle - 1;
    let mut rpm = mul12_floor(pt.engine_speed.0, 0x3C);
    if rpm < lim {
        reach(Branch::RpmIdleFloor);
        rpm = lim;
    }
    pt.rpm = Rpm(rpm as i16 as i32);
    if gears == 2 {
        gear_fwd_rev(spec, inp, pt, speed);
    } else {
        // 800398C8: the gear choice, then the clutch phase on a change (launch from neutral or reverse, else the
        // shift slip)
        let r = gear_choice(spec, inp, pt, speed, tires);
        if r != -1 {
            if pt.clutch != ClutchPhase::Declutched {
                reach(Branch::PhaseOnShift);
                pt.clutch = if r != 0 && pt.gear != 0 {
                    ClutchPhase::ShiftSlip
                } else {
                    ClutchPhase::LaunchSlip
                };
            }
            pt.gear = r as u8;
        }
    }
}

#[cfg(test)]
mod tests;
