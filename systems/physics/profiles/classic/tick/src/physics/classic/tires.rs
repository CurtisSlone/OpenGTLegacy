//! The tires on typed data (GT2 ovl0 `800399F8` grip, `80039D94` slip direction, `8003E070`'s wheel-angle loop,
//! `8003943C` slip ratio, `8003977C` / `80039EF8` and `80039F74`'s force loops).
//! Bit-exact with GT2's tire steps (the address-faithful port),
//! which stays until the typed stages replace it in the native tick.
//!
//! The scratch words GT2 keeps per wheel (`T = 0x1F800004 + 0x90 car + 0x1C w`) are explicit: the slip ratio's
//! side and sign live in [`TireState`] (they cross from T6 to T8), the sin / cos of the wheel yaw are recomputed
//! from [`WheelSteer`] where they are read (a table lookup), and A9's per-wheel temporaries are
//! [`super::WheelWork`].

use classic_core::math::{angle_diff, div64, isqrt, mul12_32, mul12_floor, q12_mul};

use super::curves::{curve16, curve32, slip_pair};
use super::marks::tires::{Branch, reach};
use crate::classic::ClassicTables;
use crate::components::car::{GroundPlane, RigidBody};
use crate::components::spec::{AxleTire, CarSpec};
use crate::components::wheel::{SlipSide, Suspension, TireState, WheelGround, WheelSpin, WheelSteer};
use crate::resources::TireWearRules;
use classic_core::units::{Ang4096, Classic, ForceQ4, Q12};

/// The surface grip entry GT2 reads for a surface byte (`car+0x374 + 2 surface`, s16): the 8 grips, then the 8
/// inverses (bytes 8..15 read past the grips as the code does; no course has them).
fn surface_grip(spec: &CarSpec<Classic>, surface: u8) -> i32 {
    let s = surface as usize;
    let v = if s < 8 {
        spec.surface_grip.grip[s]
    } else if s < 16 {
        spec.surface_grip.inverse[s - 8]
    } else {
        panic!("surface byte {surface} reads past the car's surface grip block");
    };
    v as i16 as i32
}

/// T3, the tires' part (`800399F8`): the tire wear grip factor (wear on, not in the pit lane), then per wheel the
/// max tire force = surface grip x camber curve (body roll - ground roll + camber) x load curve (last tick's load,
/// scaled by the wear factor).
#[allow(clippy::too_many_arguments)]
pub fn tire_grip(
    spec: &CarSpec<Classic>,
    susp: &Suspension<Classic>,
    ground: &WheelGround<Classic>,
    body: &RigidBody<Classic>,
    plane: &GroundPlane<Classic>,
    in_pit_lane: bool,
    wear: Option<&TireWearRules>,
    tires: &mut TireState<Classic>,
) {
    let worn = match wear {
        Some(w) if !in_pit_lane => {
            reach(Branch::WearOn);
            wear_grip(w, tires);
            true
        }
        _ => false,
    };
    let dr = (body.roll.0 as i32).wrapping_sub(plane.roll.0 as i32);
    let lean = [dr.wrapping_neg(), dr, dr.wrapping_neg(), dr];
    for j in 0..4 {
        let mut m = susp.load.0[j].0;
        if worn {
            m = (tires.wear_grip.0[j].0 as i16 as i32).wrapping_mul(m) >> 12;
        }
        let a = j >> 1;
        let t: &AxleTire<Classic> = &spec.tires.0[a];
        let m = curve32(&t.load, m);
        let mut w = lean[j].wrapping_add(spec.alignment.camber.0[a].0 as i32);
        if w < 0 {
            w = w.wrapping_neg();
        }
        let w = curve16(&t.camber, w as i16 as i32) as i16 as i32;
        let surf = ground.surface.0[j].0;
        if surf != 0 {
            reach(Branch::SurfaceOffTarmac);
        }
        let g = surface_grip(spec, surf);
        tires.grip.0[j] = ForceQ4(g.wrapping_mul(w.wrapping_mul(m) >> 12) >> 8);
    }
}

/// `800399F8`'s wear block: the wear grip factor and the gauge per wheel from the wear accumulator;
/// the accumulator is clamped at the maximum.
fn wear_grip(w: &TireWearRules, tires: &mut TireState<Classic>) {
    let d = |a: i32, b: i32| div64((a as i64) << 12, b as i64) as i32;
    for k in 0..4 {
        let v = tires.wear.0[k];
        let (g, gauge) = if v >= w.max_wear {
            reach(Branch::WearAtMax);
            tires.wear.0[k] = w.max_wear;
            (4096i32.wrapping_sub(w.loss_at_max), 127)
        } else if v >= w.knee {
            reach(Branch::WearPastKnee);
            let q = d(v.wrapping_sub(w.knee), w.max_wear.wrapping_sub(w.knee));
            let r = mul12_floor(q, w.loss_at_max.wrapping_sub(w.loss_at_knee));
            let g = 4096i32.wrapping_sub(r).wrapping_sub(w.loss_at_knee);
            (g, if q >= 4096 { 127 } else { ((q >> 6) + 64) as i8 })
        } else if v >= 0 {
            reach(Branch::WearToKnee);
            let q = d(v, w.knee);
            (
                4096i32.wrapping_sub(mul12_floor(w.loss_at_knee, q)),
                if q >= 4096 { 63 } else { (q >> 6) as i8 },
            )
        } else if v >= w.new_tire_start {
            reach(Branch::WearCold);
            let q = d(v.wrapping_neg(), w.new_tire_start.wrapping_neg());
            (
                4096i32.wrapping_sub(mul12_floor(w.cold_loss, q)),
                if q >= 4096 { -63 } else { (q >> 6).wrapping_neg() as i8 },
            )
        } else {
            reach(Branch::WearBelowNew);
            (4096, -128)
        };
        tires.wear_grip.0[k] = Q12(g as i16 as i32);
        tires.wear_gauge.0[k] = gauge;
    }
}

/// T4 (`80039D94`): per wheel the direction of last tick's contact-patch velocity (atan2, `80081A00`) and the
/// low-speed fade: 0 below 1 km/h (direction 0), 1 from 10 km/h, linear between.
pub fn slip_direction(susp: &Suspension<Classic>, t: &ClassicTables, tires: &mut TireState<Classic>) {
    for k in 0..4 {
        let s1 = susp.patch_velocity_long.0[k].0;
        let s0 = susp.patch_velocity_lat.0[k].0;
        let fade = if (s1.wrapping_add(11380) as u32) >= 22761 || s0 >= 11381 || s0 < -11380 {
            reach(Branch::FadeFull);
            4096
        } else {
            let sq =
                ((s0.wrapping_mul(s0) as u32 >> 12) as i32).wrapping_add((s1.wrapping_mul(s1) as u32 >> 12) as i32);
            let r = isqrt(sq, 6).expect("isqrt with 6 fraction pairs");
            if r < 11380 {
                if r < 1139 {
                    reach(Branch::FadeZero);
                    0
                } else {
                    reach(Branch::FadeRamp);
                    (r.wrapping_mul(1638).wrapping_sub(1_864_044) as u32 >> 12) as i32
                }
            } else {
                4096
            }
        };
        let fade = fade as i16 as i32;
        tires.slide_fade.0[k] = Q12(fade);
        tires.slip_direction.0[k] = Ang4096(if fade == 0 {
            0
        } else {
            t.atan2s(s0.wrapping_neg(), s1) as i16
        });
    }
}

/// T6, the wheel angles (`8003E070`'s loop after the controls): the front wheels' yaw from the steering command
/// through the Ackermann factors (steering >= 0 turns left: FL is the inner wheel), the toe per axle, and in damage
/// class 2 the wall-hit misalignment (FL -, FR +, RL +, RR -). All s16.
///
/// (GT2 does this in A7, after the controls; the schedule's `WheelSteer` is written at T6
/// by `Controls` accordingly.)
pub fn wheel_angles(
    spec: &CarSpec<Classic>,
    steer: Ang4096,
    damage_class: u8,
    misalignment: &crate::ids::PerWheel<u8>,
    ws: &mut WheelSteer<Classic>,
) {
    let st = steer.0 as i32;
    let [ai, ao] = spec.steering.ackermann.map(|v| v as i32);
    let mut yaw = [0i32; 4];
    if st >= 0 {
        reach(Branch::SteerLeft);
        yaw[0] = st.wrapping_mul(ai) >> 12;
        yaw[1] = st.wrapping_mul(ao) >> 12;
    } else {
        reach(Branch::SteerRight);
        yaw[0] = (st.wrapping_neg().wrapping_mul(ao) >> 12).wrapping_neg();
        yaw[1] = (st.wrapping_neg().wrapping_mul(ai) >> 12).wrapping_neg();
    }
    for a in 0..2 {
        let toe = spec.alignment.toe.0[a] as u16 as i32;
        yaw[2 * a] = yaw[2 * a].wrapping_sub(toe);
        yaw[2 * a + 1] = yaw[2 * a + 1].wrapping_add(toe);
    }
    if damage_class == 2 {
        reach(Branch::Misaligned);
        let m = misalignment.0.map(|v| v as i32);
        yaw[0] = (yaw[0] as i16 as i32).wrapping_sub(m[0]);
        yaw[1] = (yaw[1] as i16 as i32).wrapping_add(m[1]);
        yaw[2] = (yaw[2] as i16 as i32).wrapping_add(m[2]);
        yaw[3] = (yaw[3] as i16 as i32).wrapping_sub(m[3]);
    }
    for k in 0..4 {
        ws.yaw.0[k] = Ang4096(yaw[k] as i16);
    }
}

/// The sin / cos of a wheel's yaw as GT2 keeps them in scratch (`sin_table[yaw & 4095]`).
#[inline]
pub fn yaw_trig(t: &ClassicTables, yaw: Ang4096) -> (i32, i32) {
    let a = yaw.0 as i32;
    (t.sin(a), t.cos(a))
}

/// T6, the tires' part (`8003943C`): per wheel the slip ratio from last tick's spin speed and the patch velocity
/// along this tick's wheel heading, its side (drive or brake) and sign.
pub fn slip_ratio(
    susp: &Suspension<Classic>,
    spin: &WheelSpin<Classic>,
    ws: &WheelSteer<Classic>,
    t: &ClassicTables,
    tires: &mut TireState<Classic>,
) {
    for k in 0..4 {
        let (sin, cos) = yaw_trig(t, ws.yaw.0[k]);
        let a = q12_mul(cos, susp.patch_velocity_long.0[k].0);
        let dd = a.wrapping_sub(q12_mul(sin, susp.patch_velocity_lat.0[k].0));
        let s = spin.spin_speed.0[k].0;
        let lsf = susp.load_speed_factor.0[k].0 as i16 as i32;
        let over = |den: i32| div64((q12_mul(lsf, dd.wrapping_sub(s)) as i64) << 12, den as i64) as i32 as i16 as i32;
        let still = |d: i32| (d.wrapping_add(70) as u32) < 141;
        let (ratio, sign, side) = if still(s) {
            if s < dd {
                reach(Branch::SlowSpinBelow);
                (4096, -1, SlipSide::Brake)
            } else if dd < s {
                reach(Branch::SlowSpinAbove);
                (4096, 1, SlipSide::Brake)
            } else {
                reach(Branch::SlowSpinEqual);
                (0, 0, SlipSide::Brake)
            }
        } else if s > 0 {
            if s >= dd {
                reach(Branch::ForwardSpinFaster);
                (over(s), 1, SlipSide::Drive)
            } else if still(dd) {
                reach(Branch::GroundStill);
                (0, -1, SlipSide::Brake)
            } else {
                reach(Branch::ForwardGroundFaster);
                (over(dd), -1, SlipSide::Brake)
            }
        } else if dd >= s {
            reach(Branch::BackwardSpinFaster);
            (over(s), -1, SlipSide::Drive)
        } else if still(dd) {
            reach(Branch::GroundStill);
            (0, 1, SlipSide::Brake)
        } else {
            reach(Branch::BackwardGroundFaster);
            (over(dd), 1, SlipSide::Brake)
        };
        let mut r = ratio as i16 as i32;
        if r > 4096 {
            reach(Branch::RatioClamped);
            r = 4096;
        } else if r < -4096 {
            reach(Branch::RatioClamped);
            r = -4096;
        }
        let m = if side == SlipSide::Drive { s } else { dd }.wrapping_abs();
        if m < 22760 {
            reach(Branch::LowSpeedScale);
            r = mul12_32(m.wrapping_mul(0x2E1) >> 12, r) as i16 as i32;
        }
        tires.slip_ratio.0[k] = Q12(r);
        tires.slip_sign.0[k] = sign;
        tires.slip_side.0[k] = side;
    }
}

/// T8, `8003977C`: per wheel the longitudinal force factor (returned: GT2's scratch T+0x16) and the lateral cap
/// wheel+0x46 from the axle's slip table at this tick's slip ratio, and |slip ratio| (wheel+0x3A).
pub fn long_curves(spec: &CarSpec<Classic>, tires: &mut TireState<Classic>) -> [i16; 4] {
    let mut coef = [0i16; 4];
    for k in 0..4 {
        let slip = tires.slip_ratio.0[k].0 as i16 as i32;
        let (f, cap) = slip_pair(&spec.tires.0[k >> 1].slip, slip);
        coef[k] = f;
        tires.lateral_force_cap.0[k] = cap;
        tires.load_table_value.0[k] = slip.wrapping_abs() as i16;
    }
    coef
}

/// T8, `80039F74`'s longitudinal loop: per wheel the force = coefficient x grip, signed by the slip, on the drive
/// or the brake side; returns each wheel's force scaled by the load-speed blend (GT2's T+4 drive / T+8 brake).
pub fn long_forces(
    coef: &[i16; 4],
    susp: &Suspension<Classic>,
    tires: &mut TireState<Classic>,
) -> ([i32; 4], [i32; 4]) {
    let (mut drive, mut brake) = ([0i32; 4], [0i32; 4]);
    for w in 0..4 {
        let mut f = mul12_floor(coef[w] as i32, tires.grip.0[w].0);
        if tires.slip_sign.0[w] < 0 {
            f = f.wrapping_neg();
        }
        let scaled = q12_mul(susp.load_speed_factor.0[w].0 as i16 as i32, f);
        if tires.slip_side.0[w].code() >= 0 {
            reach(Branch::LongDriveSide);
            drive[w] = scaled;
            tires.long_force_drive.0[w] = ForceQ4(f);
            tires.long_force_brake.0[w] = ForceQ4(0);
        } else {
            reach(Branch::LongBrakeSide);
            brake[w] = scaled;
            tires.long_force_drive.0[w] = ForceQ4(0);
            tires.long_force_brake.0[w] = ForceQ4(f);
        }
    }
    (drive, brake)
}

/// `80039EF8`: the slip angle folded into 0..1024 with its sign, through the axle's lateral curve.
pub fn lateral_curve(tire: &AxleTire<Classic>, p: i32) -> i32 {
    let (v, s) = if p < -1024 {
        reach(Branch::LateralFoldBack);
        (p.wrapping_add(2048), -1)
    } else if p < 0 {
        reach(Branch::LateralNegative);
        (p.wrapping_neg(), -1)
    } else if p < 1024 {
        reach(Branch::LateralPositive);
        (p, 1)
    } else {
        reach(Branch::LateralFoldFront);
        (2048i32.wrapping_sub(p), 1)
    };
    let c = curve16(&tire.lateral, v as i16 as i32);
    s * (c as i16 as i32)
}

/// T8, `80039F74`'s lateral loop: per wheel the lateral force = +-grip x clamp(fade x lateral curve(slip angle),
/// +-cap) (a wheel rolling backward uses its heading + 180 deg), then below 5 km/h of spin the low-speed sticking
/// term. `speed` is last tick's ground speed.
pub fn lateral_forces(
    spec: &CarSpec<Classic>,
    susp: &Suspension<Classic>,
    spin: &WheelSpin<Classic>,
    ws: &WheelSteer<Classic>,
    speed: i32,
    t: &ClassicTables,
    tires: &mut TireState<Classic>,
) {
    for w in 0..4 {
        let fade = tires.slide_fade.0[w].0 as i16 as i32;
        let s = spin.spin_speed.0[w].0;
        if fade == 0 {
            reach(Branch::LateralFadeZero);
            tires.lateral_force.0[w] = ForceQ4(0);
            tires.lateral_slip_force_abs.0[w] = 0;
        } else {
            let fwd = s > 0;
            reach(if fwd {
                Branch::LateralRolling
            } else {
                Branch::LateralBackward
            });
            let yaw = ws.yaw.0[w].0 as i32;
            let dir = tires.slip_direction.0[w].0 as i32;
            let p = angle_diff(if fwd { yaw } else { yaw.wrapping_add(2048) }, dir);
            let c = lateral_curve(&spec.tires.0[w >> 1], p);
            let mut v = q12_mul(fade, c);
            let cap = tires.lateral_force_cap.0[w] as i32;
            if cap < v {
                reach(Branch::LateralCapPlus);
                v = cap;
            } else if v < cap.wrapping_neg() {
                reach(Branch::LateralCapMinus);
                v = cap.wrapping_neg();
            }
            tires.lateral_slip_force_abs.0[w] = v.wrapping_abs() as i16;
            let f = mul12_32(tires.grip.0[w].0, v);
            tires.lateral_force.0[w] = ForceQ4(if fwd { f } else { f.wrapping_neg() });
        }
        let rel = speed.wrapping_sub(s);
        if (s.wrapping_add(5689) as u32) < 11379 && rel >= -1137 && rel < 1138 {
            reach(Branch::Sticking);
            let (sin, cos) = yaw_trig(t, ws.yaw.0[w]);
            let u = q12_mul(cos, susp.patch_velocity_lat.0[w].0)
                .wrapping_add(q12_mul(sin, susp.patch_velocity_long.0[w].0));
            let mut add = 0i32;
            if u != 0 {
                let k = if u > 0 {
                    if u < 2276 {
                        mul12_32(14742, u)
                    } else {
                        reach(Branch::StickingSaturated);
                        8192
                    }
                } else if u >= -2275 {
                    mul12_32(14742, u)
                } else {
                    reach(Branch::StickingSaturated);
                    -8192
                };
                add = mul12_32((5690i32.wrapping_sub(s.wrapping_abs())).wrapping_mul(2948) >> 12, k);
            }
            let f = &mut tires.lateral_force.0[w];
            *f = ForceQ4(f.0.wrapping_add(add as i16 as i32));
        }
    }
}

#[cfg(test)]
mod tests;
