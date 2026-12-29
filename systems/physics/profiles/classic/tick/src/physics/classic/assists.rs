//! T7, the assists on typed data: the understeer and slide measures (GT2 `8003E070`'s loop after the slip ratios),
//! traction control (`8003DE14` with `8003DF88`), the ASC single-wheel brake and ABS (`8003DB94`). Ported from GT2's
//! program (`8003E070`, `8003DB94`, `8003DE14`, `8003DF88`); no address-faithful port exists.
//!
//! The player's car uses its own settings (TCS only when its gate car+0x480 is set); AI cars, and a player's car the
//! AI drives (not racing, no pit timer), the AI table's row of their drive class.

use classic_core::math::{div32, div64, len2_approx, mul12_32, mul12_floor, mulsh_floor64};

use super::marks::assists::{Branch, reach};
use crate::classic::ClassicTables;
use crate::components::car::{
    AssistMeasures, ClutchPhase, ControlInput, EffectiveControl, Powertrain, RigidBody, SteeringState,
};
use crate::components::spec::{CarSpec, DriveCode};
use crate::components::wheel::{Suspension, TireState};
use crate::resources::{AiClassRow, PhysicsConstants};
use classic_core::units::{Classic, PedalQ12, Q12};

/// The measures from last tick's motion and this tick's steering command:
/// understeer = 1 - yaw rate / (v sin(steer) / wheelbase) when the car turns less than asked;
/// slide = |atan2(-lateral speed, speed)| x speed >> 14 when the body slip opposes the yaw rate; both 0..4096, 0
/// unless moving forward.
pub fn measures(
    spec: &CarSpec<Classic>,
    body: &RigidBody<Classic>,
    steer: i32,
    t: &ClassicTables,
) -> AssistMeasures<Classic> {
    let mut m = AssistMeasures::default();
    let speed = body.speed.0;
    if speed <= 0 {
        return m;
    }
    reach(Branch::MeasureMoving);
    let (mut st, mut r) = (steer as i16 as i32, body.yaw_rate.0);
    if st.wrapping_mul(r) >= 0 {
        reach(Branch::UndersteerSameSign);
        if st < 0 {
            st = st.wrapping_neg();
            r = r.wrapping_neg();
        }
        let wb = spec.geometry.wheelbase.0 as i16 as i32;
        let kin = mul12_floor(speed, t.sin(st));
        let k = div64((kin as i64) << 12, (wb.wrapping_mul(25736) >> 12) as i64) as i32;
        if k != 0 {
            let lim = k.wrapping_shl(7);
            if r < lim {
                reach(Branch::Understeer);
                m.understeer = Q12((4096i32.wrapping_sub(div64((r as i64) << 12, lim as i64) as i32)) as i16 as i32);
            }
        }
    }
    let lat = body.lateral_speed.0;
    let b = t.atan2s(lat.wrapping_neg(), speed);
    let yaw = body.yaw_rate.0;
    let b = if b > 0 && yaw <= 0 {
        b
    } else if b < 0 && yaw >= 0 {
        b.wrapping_neg()
    } else {
        return m;
    };
    reach(Branch::SlideOpposed);
    // GT2 calls 8003C30C here and drops the result
    let _ = len2_approx(speed, lat);
    let v = mulsh_floor64(b, speed, 2) as i32;
    if v >= 0 {
        m.slide = Q12(if v >= 4097 {
            reach(Branch::SlideCapped);
            4096
        } else {
            v
        });
    }
    m
}

/// `8003DF88(a, b, c)`: the TCS's lateral relief factor `4096 - max(|a| - c, 0) x b >> 12`, clamped to 0..4096.
pub fn tcs_relief(a: i32, b: i32, c: i32) -> i32 {
    let a = a.wrapping_abs().wrapping_sub(c);
    if a < 0 {
        return 0x1000;
    }
    let a = a.wrapping_mul(b) >> 12;
    if a > 0x1000 { 0 } else { 0x1000 - a }
}

/// `8003DE14(car, gain, relief, steer term)`: traction control. In the engaged clutch phase, with engine torque and
/// throttle: the worst driven wheel's slip ratio against the relieved drive-peak slip scales the engine throttle.
/// Driven axles: front for code 1, rear for 0 and 5, both otherwise (layout 4 counts as both here).
#[allow(clippy::too_many_arguments)]
pub fn traction_control(
    spec: &CarSpec<Classic>,
    pt: &Powertrain<Classic>,
    susp: &Suspension<Classic>,
    tires: &TireState<Classic>,
    gain: i32,
    relief: i32,
    steer_term: i32,
    throttle: &mut PedalQ12,
) {
    if pt.clutch != ClutchPhase::Engaged || pt.engine_torque.0 <= 0 || throttle.0 == 0 {
        return;
    }
    reach(Branch::TcsEngaged);
    let (mut lo, mut peak) = (4096i32, 4096i32);
    for axle in 0..2usize {
        let driven = match spec.drivetrain.drive {
            DriveCode::Front => axle == 0,
            DriveCode::Rear | DriveCode::AwdMode3 => axle == 1,
            _ => true,
        };
        if !driven {
            continue;
        }
        reach(if axle == 0 { Branch::TcsFront } else { Branch::TcsRear });
        for w in [2 * axle, 2 * axle + 1] {
            let s = tires.slip_ratio.0[w].0 as i16 as i32;
            if susp.load.0[w].0 != 0 && s < lo {
                lo = s;
                peak = spec.tires.0[axle].peak_slip_drive.0 as i16 as i32;
            }
        }
    }
    let lo_rel = peak.wrapping_mul(relief);
    let t = mul12_32(
        lo.wrapping_sub(lo_rel >> 12),
        gain.wrapping_mul(4096i32.wrapping_sub(steer_term)) >> 12,
    );
    let mut f = t.wrapping_add(4096);
    if f < 0 {
        f = 0;
    } else if f >= 4097 {
        f = 4096;
    }
    if f == 0 {
        reach(Branch::TcsZero);
    } else if f < 4096 {
        reach(Branch::TcsCut);
    }
    *throttle = PedalQ12((f.wrapping_mul(throttle.0 as i32) >> 12) as i16);
}

/// `8003DB94(car, asc gain, asc threshold)`: the ASC single-wheel brake (the outer front wheel by the yaw rate's
/// sign), then ABS for every braked wheel: demand x clamp((grip x radius / brake torque) x (1 - gain x load blend x
/// (slip - target slip)), 0, 1), at least 1. The target is the axle's brake-peak slip, relieved by the understeer
/// share on the inner wheels.
#[allow(clippy::too_many_arguments)]
pub fn abs_asc(
    spec: &CarSpec<Classic>,
    body: &RigidBody<Classic>,
    susp: &Suspension<Classic>,
    tires: &TireState<Classic>,
    m: &AssistMeasures<Classic>,
    constants: &PhysicsConstants,
    asc_gain: i32,
    asc_threshold: i32,
    demand: &mut [PedalQ12; 4],
) {
    let t0 = spec.tires.0[0].peak_slip_brake.0 as i16 as i32;
    let t1 = spec.tires.0[1].peak_slip_brake.0 as i16 as i32;
    let mut tgt = [t0, t0, t1, t1];
    let pct = constants.abs_understeer_percent as i32;
    let us = m.understeer.0 as i16 as i32;
    if pct != 0 && us != 0 {
        reach(Branch::AbsUndersteerRelief);
        let mut f = 4096i32.wrapping_sub(div32(us.wrapping_mul(pct), 100));
        if f < 0 {
            f = 0;
        }
        if body.yaw_rate.0 > 0 {
            tgt[1] = f.wrapping_mul(t0) >> 12;
            tgt[3] = f.wrapping_mul(t1) >> 12;
        } else {
            tgt[0] = f.wrapping_mul(t0) >> 12;
            tgt[2] = f.wrapping_mul(t1) >> 12;
        }
        for v in &mut tgt {
            if *v >= 4097 {
                *v = 4096;
            }
        }
    }
    if asc_gain != 0 {
        let x = (m.slide.0 as i16 as i32).wrapping_sub(asc_threshold);
        if x > 0 {
            reach(Branch::AscBrake);
            let w = if body.yaw_rate.0 > 0 { 1 } else { 0 };
            let mut a = (demand[w].0 as i32).wrapping_add(asc_gain.wrapping_mul(x) >> 9);
            if a >= 4097 {
                reach(Branch::AscCapped);
                a = 4096;
            }
            demand[w] = PedalQ12(a as i16);
        }
    }
    for w in 0..4 {
        let a = w >> 1;
        let g = (susp.load_speed_factor.0[w].0 as i16 as i32).wrapping_mul(spec.brakes.abs_gain.0[a].0) >> 12;
        let cap = tires.grip.0[w].0.wrapping_mul(spec.brakes.radius_ratio.0[a] as i32) >> 12;
        let d = demand[w].0 as i32;
        if d == 0 {
            continue;
        }
        reach(Branch::AbsScaled);
        let s = tires.slip_ratio.0[w].0 as i16 as i32;
        let mut k = cap.wrapping_mul(4096i32.wrapping_sub(s.wrapping_sub(tgt[w]).wrapping_mul(g) >> 12)) >> 12;
        if k < 0 {
            reach(Branch::AbsReleased);
            k = 0;
        } else if k >= 4097 {
            k = 4096;
        }
        let mut v = k.wrapping_mul(d) >> 12;
        if v == 0 {
            reach(Branch::AbsFloor);
            v = 1;
        }
        demand[w] = PedalQ12(v as i16);
    }
}

/// Which settings a car's assists use this tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AssistSettings<'a> {
    /// The car's own (the player's car while it is racing or held by a pit timer).
    Car,
    /// The AI table's row of the car's drive class.
    Ai(&'a AiClassRow),
    /// None (GT2's control type 1: the player's record is built but no controls are written; no event seen). A
    /// ghost is control type 0 and takes [`AssistSettings::Car`].
    None,
}

/// T7 for one car: from the control requests to the effective controls (TCS on the engine throttle, ASC and ABS on
/// the per-wheel brake demand), with this tick's measures.
#[allow(clippy::too_many_arguments)]
pub fn assists(
    spec: &CarSpec<Classic>,
    settings: AssistSettings<'_>,
    control: &ControlInput<Classic>,
    steering: &SteeringState<Classic>,
    pt: &Powertrain<Classic>,
    body: &RigidBody<Classic>,
    susp: &Suspension<Classic>,
    tires: &TireState<Classic>,
    m: &AssistMeasures<Classic>,
    constants: &PhysicsConstants,
    out: &mut EffectiveControl<Classic>,
) {
    out.engine_throttle = control.engine_throttle_request;
    out.brake_demand = control.brake_demand_request;
    let lat_g = body.lateral_g_ratio.0 as i16 as i32;
    let (asc_gain, asc_threshold) = match settings {
        AssistSettings::None => {
            reach(Branch::NoAssists);
            return;
        }
        AssistSettings::Car => {
            reach(Branch::PlayerPath);
            let a = &spec.assists;
            if a.tcs_gain != 0 {
                reach(Branch::PlayerTcs);
                let relief = tcs_relief(lat_g, a.tcs_gain as i32, 1024);
                let steer_term = if pt.gear != 0 {
                    (steering.lock_fraction.0 as i16 as i32).wrapping_mul(a.tcs_speed_term as i32) >> 12
                } else {
                    0
                };
                traction_control(
                    spec,
                    pt,
                    susp,
                    tires,
                    a.tcs_target.0,
                    relief,
                    steer_term,
                    &mut out.engine_throttle,
                );
            }
            (a.asc[0] as i32, a.asc[1] as i32)
        }
        AssistSettings::Ai(row) => {
            reach(Branch::AiPath);
            let relief = tcs_relief(lat_g, row.tcs_slope.0 as i16 as i32, row.tcs_knee.0 as i16 as i32);
            traction_control(
                spec,
                pt,
                susp,
                tires,
                row.tcs_gain.0,
                relief,
                0,
                &mut out.engine_throttle,
            );
            (row.asc_gain.0 as i16 as i32, row.asc_threshold.0 as i16 as i32)
        }
    };
    abs_asc(
        spec,
        body,
        susp,
        tires,
        m,
        constants,
        asc_gain,
        asc_threshold,
        &mut out.brake_demand.0,
    );
}

#[cfg(test)]
mod tests;
