//! T1 the time step, T2 aero, T3's engine torque lookup (GT2 `800422D8`, `8003DA54`, `8003E070`'s third loop).

use classic_core::math::{div32, mul12_floor};

use super::curves::curve32;
use super::marks::step::{Branch, reach};
use crate::components::car::{AeroForces, CarDt, Powertrain, RigidBody, Surroundings, TimeScale};
use crate::components::spec::CarSpec;
use crate::resources::PhysicsConstants;
use race::resources::TickRate;
use classic_core::units::{Classic, Dt1616, ForceQ4, Q12, TorqueQ4};

/// T1 (`800422D8`): the car's dt = the tick's dt x the time scale the rubber band set last tick, and 1 / dt.
/// Exact integer form: scale 4096: `dt = tick dt`, `1/dt = rate << 12`; else `dt = (tick dt x scale) >> 12` (s16),
/// `1/dt = (rate << 24) / scale` (C division; a zero scale gives the MIPS quotient).
pub fn time_step(scale: &TimeScale<Classic>, rate: TickRate, dt: &mut CarDt<Classic>) {
    let tick_dt = rate.classic_dt();
    let rate = rate.0 as i32;
    let s = scale.0.0 as i16 as i32;
    if s == 4096 {
        reach(Branch::TimeScaleOne);
        dt.dt = Dt1616(tick_dt as i16 as i32);
        dt.inv_dt = rate << 12;
    } else {
        if s == 0 {
            reach(Branch::TimeScaleZero);
        } else {
            reach(Branch::TimeScaled);
        }
        dt.dt = Dt1616((tick_dt.wrapping_mul(s) >> 12) as i16 as i32);
        // (WORLD-120: a modern world tick above 127 Hz would overflow GT2's `rate << 24`; GT2's rates never do)
        dt.inv_dt = if rate < 128 {
            div32(rate << 24, s)
        } else if s == 0 {
            -1
        } else {
            (((rate as i64) << 24) / s as i64) as i32
        };
    }
}

/// T2 (`8003DA54`): the slipstream's draft factor (built by the pair step's draft input, decaying without it), then
/// drag and downforce from the speed squared. `dt` is this car's dt (GT2 copies it to scratch +0 first).
/// Exact integer form:
/// `q = ((|v| >> 5)^2) >> 12`; draft: `f += (input x dt) >> 16`, at most 4096; or `f -= dt / 64`, at least 0;
/// `k = ((floor + ((4096 - floor)(4096 - f) >> 12)) q) >> 12`; drag = -sign(v) (coef x k) >> 12 (s16);
/// downforce[a] = (coef[a] x k) >> 12.
pub fn aero(
    spec: &CarSpec<Classic>,
    body: &RigidBody<Classic>,
    dt: Dt1616,
    constants: &PhysicsConstants,
    surroundings: &mut Surroundings<Classic>,
    out: &mut AeroForces<Classic>,
) {
    let v = body.speed.0.wrapping_abs();
    let q = (v >> 5).wrapping_mul(v >> 5) >> 12;
    let input = surroundings.draft_input.0 as i16 as i32;
    let dt = dt.0 as i16 as i32;
    let f = surroundings.draft_factor.0 as i16 as i32;
    let f = if input != 0 {
        reach(Branch::DraftBuild);
        let t = f.wrapping_add(input.wrapping_mul(dt) >> 16) as i16 as i32;
        if t >= 4097 {
            reach(Branch::DraftCapped);
            4096
        } else {
            t
        }
    } else {
        reach(Branch::DraftDecay);
        let r = if dt < 0 { dt + 63 } else { dt };
        let t = f.wrapping_sub(r >> 6) as i16 as i32;
        if t < 0 {
            reach(Branch::DraftFloor);
            0
        } else {
            t
        }
    };
    surroundings.draft_factor = Q12(f);
    let floor = constants.slipstream_floor.0;
    let k = floor
        .wrapping_add((4096i32.wrapping_sub(floor)).wrapping_mul(4096 - f) >> 12)
        .wrapping_mul(q)
        >> 12;
    let drag = spec.aero.drag_coef.wrapping_mul(k) >> 12;
    out.drag = ForceQ4(if body.speed.0 >= 0 {
        reach(Branch::DragForward);
        drag.wrapping_neg() as i16 as i32
    } else {
        reach(Branch::DragReverse);
        drag as i16 as i32
    });
    for a in 0..2 {
        out.downforce[a] = ForceQ4(spec.aero.downforce_coef.0[a].wrapping_mul(k) >> 12);
    }
}

/// T3, the drivetrain's part (`8003E070`'s third loop): the engine torque from the torque curve at last tick's
/// engine speed (resident `80075C3C`), and the engine friction `friction x engine speed` (`80075B04`, floor).
pub fn torque_lookup(spec: &CarSpec<Classic>, pt: &mut Powertrain<Classic>) {
    let w = pt.engine_speed.0;
    pt.engine_torque = TorqueQ4(curve32(&spec.engine.torque_curve, w));
    pt.engine_friction = TorqueQ4(mul12_floor(spec.engine.friction, w));
}

#[cfg(test)]
mod tests;
