//! T8's drivetrain on typed data: GT2's stub at `80046A78` calls, per car in turn, the wheel torque
//! (`800455A8`), the active differential (`800456D0`), engine, clutch and gearbox to the axles with the center
//! differential (`80045A08`, with `8004522C` 1-speed, `80045058` 2-speed, `80035388` engine output and turbo,
//! `800352E8` rev limiter, `80039284` clutch slip gain, `800458C8` center coupling) and the axle differentials
//! (`80046500`). Bit-exact with GT2's drivetrain step, on [`Powertrain`], [`WheelSpin`] and A9's
//! [`WheelWork`].

use classic_core::math::{div32, div64, mul12_floor, mul16_floor, mulsh12, q12_mul, q16_mul};

use super::WheelWork;
use super::marks::drivetrain::{Branch, reach};
use crate::components::car::{ClutchPhase, ControlInput, Powertrain};
use crate::components::spec::{CarSpec, DiffKind, DriveCode, TurboSpec};
use crate::components::wheel::WheelSpin;
use classic_core::units::{AxleSpinQ12, BoostQ12, Classic, EngineSpeedQ12, PedalQ12, SpeedQ12};

/// The center differential's "locked" coupling (`800458C8`, code 4).
pub const LOCK: i32 = 0x7FFF_FFFF;

/// C's `x / 2` (toward zero).
#[inline]
fn half(x: i32) -> i32 {
    x.wrapping_add((x as u32 >> 31) as i32) >> 1
}

/// What the drivetrain reads besides the columns it writes.
#[derive(Clone, Copy, Debug)]
pub struct DriveInputs<'a> {
    pub spec: &'a CarSpec<Classic>,
    pub control: &'a ControlInput<Classic>,
    /// The ground speed after this tick's force sums.
    pub speed: i32,
    /// Last tick's lateral g ratio (car+0x676).
    pub lateral_g: i32,
    /// This tick's understeer share (the assists' measure).
    pub understeer: i32,
    /// The car's dt (s 16.16).
    pub dt: i32,
    /// A license test (race kind 3: the one-shaft branch's override).
    pub licence: bool,
}

/// `80046A78` for one car: the four calls in GT2's order.
pub fn drivetrain_step(
    inp: &DriveInputs<'_>,
    pt: &mut Powertrain<Classic>,
    spin: &mut WheelSpin<Classic>,
    wk: &mut WheelWork,
) {
    wheel_torque(inp, spin, wk);
    active_diff(inp, spin, wk);
    drive_axles(inp, pt, spin, wk);
    axle_diffs(inp, pt, spin, wk);
}

/// `800455A8`: per wheel the net torque = -(radius x tire force) -+ the brake torque against the spin.
pub fn wheel_torque(inp: &DriveInputs<'_>, spin: &WheelSpin<Classic>, wk: &mut WheelWork) {
    for w in 0..4 {
        let f = wk.drive_force[w].wrapping_add(wk.brake_force[w]);
        let t6 = q12_mul(inp.spec.drivetrain.wheel_radius.0[w >> 1].0 as i16 as i32, f);
        let s = spin.spin_speed.0[w].0;
        wk.net_torque[w] = if s > 0 {
            reach(Branch::SpinForward);
            t6.wrapping_neg().wrapping_sub(wk.brake_torque[w])
        } else if s < 0 {
            reach(Branch::SpinBackward);
            t6.wrapping_neg().wrapping_add(wk.brake_torque[w])
        } else {
            reach(Branch::SpinZero);
            t6.wrapping_neg()
        };
    }
}

/// `800456D0`: the active differential's bias on axles of kind 6 / 7, from the understeer share and the steering.
pub fn active_diff(inp: &DriveInputs<'_>, spin: &WheelSpin<Classic>, wk: &mut WheelWork) {
    let d = &inp.spec.drivetrain;
    for ax in 0..2 {
        let ty = d.diff.0[ax].code();
        if !(6..8).contains(&ty) {
            continue;
        }
        if inp.speed < 11380 {
            reach(Branch::ActiveSlow);
            continue;
        }
        let g = (inp.understeer as i16 as i32).wrapping_mul(d.lsd_initial.0[ax]) >> 12;
        if g == 0 {
            reach(Branch::ActiveGainZero);
            continue;
        }
        let l = spin.spin_speed.0[2 * ax].0;
        let r = spin.spin_speed.0[2 * ax + 1].0;
        let steer = inp.control.steer.0 as i32;
        let mut m = l.wrapping_add(r) / 2;
        let m8 = m / 8;
        if steer > 0 {
            m = m.wrapping_add(m8);
        } else if steer < 0 {
            m = m.wrapping_sub(m8);
        }
        let t0 = g.wrapping_mul(7) / 16;
        let t9 = g.wrapping_mul(9) / 16;
        let (wl, wr) = (2 * ax, 2 * ax + 1);
        if r < m {
            reach(Branch::ActiveRightSlower);
            wk.net_torque[wr] = wk.net_torque[wr].wrapping_add(t0);
            wk.net_torque[wl] = wk.net_torque[wl].wrapping_sub(t9);
        } else if m < r {
            reach(Branch::ActiveRightFaster);
            wk.net_torque[wr] = wk.net_torque[wr].wrapping_sub(t9);
            wk.net_torque[wl] = wk.net_torque[wl].wrapping_add(t0);
        } else {
            reach(Branch::ActiveEqual);
        }
    }
}

/// `80039284`: the launch clutch's slip gain `min(((max(|x| - 0x8555, 0) x 30) >> 12) + 0x1000, 0x1200)`.
pub fn clutch_slip_gain(v: i32) -> i32 {
    let mut a = v.wrapping_abs().wrapping_sub(0x8555);
    if a < 0 {
        a = 0;
    } else {
        reach(Branch::SlipGainAbove);
    }
    let a = mul12_floor(a, 30).wrapping_add(0x1000);
    if a >= 0x1200 {
        reach(Branch::SlipGainCapped);
        0x1200
    } else {
        a
    }
}

/// `800352E8`: the engine output torque with the rev limiter (fuel cut at the limit, back 500 rpm below):
/// `cut ? 0 : k x (torque + friction) >> 12`, minus the friction.
pub fn engine_limiter(spec: &CarSpec<Classic>, pt: &mut Powertrain<Classic>, k: i32) -> i32 {
    let rpm = pt.rpm.0 as i16 as i32;
    let lim = spec.engine.rev_limit.0 as u16 as i32;
    if pt.rev_limiter_cut == 0 {
        if rpm >= lim {
            reach(Branch::FuelCutSet);
            pt.rev_limiter_cut = 1;
        }
    } else if rpm < lim - 0x1F4 {
        reach(Branch::FuelCutCleared);
        pt.rev_limiter_cut = 0;
    }
    let mut out = 0;
    if pt.rev_limiter_cut != 0 {
        reach(Branch::FuelCut);
    } else {
        out = mul12_floor(k, pt.engine_torque.0.wrapping_add(pt.engine_friction.0));
    }
    out.wrapping_sub(pt.engine_friction.0)
}

/// Resident `80074E34` / `80074F84`: the boost multiplier of the two turbo stages at the two rpm values (each taken as
/// s16), capped at 1 + the gauge maximum. Wrapping 32-bit arithmetic as the code.
pub fn turbo_cap(t: &TurboSpec<Classic>, rpm_a: i32, rpm_b: i32) -> i32 {
    let mut sum = 0i32;
    for (st, p) in t.stages.iter().zip([rpm_a as i16 as i32, rpm_b as i16 as i32]) {
        let g = st.boost.0 as i16 as i32;
        if g == 0 {
            continue;
        }
        let k = st.rpm.0 as i16 as i32;
        let c = st.curvature;
        let v = if p < k {
            match st.kind {
                0 => {
                    let d = p.wrapping_sub(k);
                    g.wrapping_sub(c.wrapping_mul(d.wrapping_mul(d) >> 12) >> 12)
                }
                1 => c.wrapping_mul(p.wrapping_mul(p) >> 12) >> 12,
                2 => div32(p.wrapping_mul(g), k),
                _ => 0,
            }
        } else if p < k.wrapping_mul(3) {
            let d = p.wrapping_sub(k);
            g.wrapping_sub((if c < 0 { c.wrapping_add(3) } else { c } >> 2).wrapping_mul(d.wrapping_mul(d) >> 12) >> 12)
        } else {
            0
        };
        sum = sum.wrapping_add(v);
    }
    let r = sum.wrapping_add(4096);
    let lim = (t.gauge_max.0 as i16 as i32).wrapping_add(4096);
    r.min(lim)
}

/// `80035388(car, k)`: the turbo step (boost lag per stage, the sound pitch, the blow-off) and the engine output
/// through the rev limiter.
pub fn engine_output(spec: &CarSpec<Classic>, pt: &mut Powertrain<Classic>, p1: i32, dt: i32) -> i32 {
    let t = &spec.engine.turbo;
    let mut k = p1;
    let turbo = t.gauge_max.0 as i16 != 0;
    if !turbo {
        reach(Branch::NoTurbo);
        pt.throttle_effective = PedalQ12(k as i16);
        pt.turbo_sound[2] = 0;
    } else {
        reach(Branch::Turbo);
        let rpm = pt.rpm.0 as i16 as i32;
        let r = turbo_cap(t, rpm, rpm);
        let mut q = (pt.throttle_effective.0 as i32).wrapping_mul(rpm) >> 12;
        q = div64((q as i64) << 12, r as i64) as i32;
        for i in 0..2 {
            if t.stages[i].boost.0 as i16 != 0 {
                let b = pt.boost[i].0 as i16 as i32;
                let d = mul12_floor(q.wrapping_sub(b), t.stages[i].b.0);
                let d = mul16_floor(d, dt);
                let mut v = b.wrapping_add(d) as i16 as i32;
                if v < 0 {
                    v = 0;
                }
                pt.boost[i] = BoostQ12(v);
            }
        }
        let (b0, b1) = (pt.boost[0].0 as i16 as i32, pt.boost[1].0 as i16 as i32);
        let a = k.wrapping_mul(turbo_cap(t, b0, b1)) >> 12;
        let mut b = 2048 - rpm / 4;
        if b < 256 {
            b = 256;
        }
        let h = pt.turbo_pitch as i32;
        pt.turbo_pitch = (h.wrapping_add(a.wrapping_add(4096i32.wrapping_sub(k).wrapping_mul(b) >> 12)) / 2) as i16;
        let f = pt.blow_off as i32;
        if f == 0 {
            if p1 < 3584 {
                reach(Branch::BlowOffArmed);
                let v = ((pt.throttle_effective.0 as i32 - 6144) / 2) as i16 as i32;
                pt.blow_off = if v > 4096 {
                    4096
                } else if v <= 0 {
                    1
                } else {
                    v as i16
                };
            }
        } else if f == -1 {
            if p1 >= 3841 {
                reach(Branch::BlowOffReset);
                pt.blow_off = 0;
            }
        } else {
            reach(Branch::BlowOffSet);
            pt.blow_off = -1;
        }
        pt.throttle_effective = PedalQ12(a as i16);
        if a < r {
            reach(Branch::Delivered);
        }
        k = if a >= r { 4096 } else { div32(a << 12, r) };
        let g0 = pt.boost[0].0 as u16 as i32;
        pt.turbo_gauge = BoostQ12(g0 as i16 as i32);
        if g0 < pt.boost[1].0 as i16 as i32 {
            pt.turbo_gauge = BoostQ12(pt.boost[1].0 as i16 as i32);
        }
    }
    let ret = engine_limiter(spec, pt, k);
    if turbo {
        let c = pt.throttle_effective.0 as i32 - 3072;
        if c <= 0 || ret <= 0 {
            pt.turbo_sound[2] = 0;
        } else {
            let mut b = if ret >= 2352 {
                c
            } else {
                c.wrapping_mul(ret.wrapping_mul(7133) >> 12) >> 12
            };
            b = b.wrapping_mul(b) >> 17;
            if b >= 256 {
                b = 255;
            }
            reach(Branch::TurboSound);
            pt.turbo_sound[2] = b as u8;
        }
    }
    ret
}

/// `8004522C`: the 1-speed box (electric cars: a speed-scheduled target engine speed).
fn box1_torque(inp: &DriveInputs<'_>, pt: &mut Powertrain<Classic>) -> i32 {
    let d = &inp.spec.drivetrain;
    let b0 = pt.axle_spin[d.ratio_axle as usize & 1].0;
    let w0 = d.gear_ratios[pt.gear as usize & 7].0;
    let mut s4 = q12_mul(b0, w0.wrapping_mul(652) >> 12);
    if pt.gear == 0 {
        s4 = s4.wrapping_neg();
    }
    let thr = pt.engine_throttle.0 as i32;
    let mut s7 = mul12_floor(thr, 1176);
    let fp = s4.wrapping_mul(784) / 341333;
    let s6 = if pt.gear == 1 { thr } else { 0 };
    let w = inp.speed;
    let mut s1 = 0;
    if w < 3414 {
        reach(Branch::Box1Slow);
    } else if w < 11380 {
        reach(Branch::Box1Low);
        s1 = 0x10AAA;
    } else if 0x241E4 < w {
        reach(Branch::Box1Fast);
        s1 = ((d.shift_rpm.0 as u16 as i32) << 12) / 60;
    } else {
        reach(Branch::Box1Band);
        let r = ((d.shift_rpm.0 as u16 as i32) - 1000).wrapping_shl(12) / 60;
        let t3 = div64((w.wrapping_sub(11380) as i64).wrapping_mul(r as i64), 0x21570) as i32;
        s1 = t3.wrapping_add(0x10AAA);
    }
    s1 = s6.wrapping_mul(s1) >> 12;
    if 0x10A66 >= s1 {
        s1 = 0;
    }
    let mut s0 = mul12_floor(s1.wrapping_sub(pt.engine_speed.0), 245);
    if s0 >= 4097 {
        s0 = 4096;
    } else if s0 < 0 {
        s0 = 0;
    }
    let t3 = engine_limiter(inp.spec, pt, s0);
    pt.throttle_effective = PedalQ12(s0 as i16);
    let t21 = q12_mul(t3, d.engine_inertia_gain);
    let t23 = q16_mul(inp.dt, t21);
    let v1 = pt.engine_speed.0.wrapping_add(t23);
    pt.engine_speed = EngineSpeedQ12(v1);
    if s1 == 0 && v1 <= 34132 {
        reach(Branch::Box1Halve);
        pt.engine_speed = EngineSpeedQ12(half(v1));
    }
    if 0x10AAA < pt.engine_speed.0 && s4 > 34133 {
        reach(Branch::Box1Load);
        let t27 = mul12_floor(s6, pt.engine_torque.0.wrapping_sub(t3));
        s7 = s7.wrapping_add(div32(t27.wrapping_mul(pt.engine_speed.0), s4));
    }
    let e = pt.engine_speed.0;
    let (mut p1, mut v1) = (0, 0);
    if e >= 6827 {
        v1 = (pt.throttle_effective.0 as i32).wrapping_mul(3).wrapping_add(4096) >> 7;
        p1 = e.wrapping_shl(6) / 273066;
    }
    pt.turbo_sound = [p1 as u8, v1 as u8, 0];
    pt.turbo_gauge = BoostQ12(0);
    if inp.control.clutch_request.0 != 0 && inp.control.brake.0 != 0 {
        reach(Branch::Box1Sound);
        pt.turbo_sound[2] = 64;
        pt.turbo_gauge = BoostQ12(mul12_floor(s4.wrapping_abs(), 60) as i16 as i32);
    }
    s7.wrapping_sub(fp)
}

/// `80045058`: the 2-speed box's coupling ratio (GT2's scratch +0x8C, kept in [`WheelWork::coupling`]) and the
/// engine output.
fn box2_torque(inp: &DriveInputs<'_>, pt: &mut Powertrain<Classic>, wk: &mut WheelWork) -> i32 {
    let d = &inp.spec.drivetrain;
    let floor = d.gear_ratios[2].0;
    let mut s = 4096;
    if pt.gear == 1 && pt.clutch == ClutchPhase::Engaged {
        reach(Branch::Box2Gear1);
        let f80 = wk.clutch_target;
        s = div64((pt.engine_speed.0 as i64) << 12, f80 as i64) as i32;
        if s > 4096 {
            s = 4096;
        } else if s < floor {
            s = floor;
        }
        let v = ((d.downshift_rpm[0].0 as u16 as i32) << 12) / 60;
        let mut p3 = 4096;
        if v < f80 {
            p3 = div64((v as i64) << 12, f80 as i64) as i32;
            if p3 < floor {
                p3 = floor;
            }
        }
        if p3 != s {
            reach(Branch::Box2Slew);
            let step = (inp.dt.wrapping_shl(9) >> 16).wrapping_mul(pt.engine_throttle.0 as i32) >> 12;
            let crossed;
            if s < p3 {
                s = s.wrapping_add(step);
                crossed = p3 < s;
            } else {
                s = s.wrapping_sub(step);
                crossed = s < p3;
            }
            if crossed {
                reach(Branch::Box2SlewClamp);
                s = p3;
            }
        }
    }
    wk.coupling = s;
    wk.coupling_written = true;
    let h = pt.engine_throttle.0 as i32;
    let v = engine_limiter(inp.spec, pt, h);
    pt.throttle_effective = PedalQ12(h as i16);
    q12_mul(s, v)
}

/// `800458C8(car, t, TF, TR)`: the code-5 center coupling from the lateral g ratio and the axle speed difference;
/// [`LOCK`] when it locks.
fn center_coupling(inp: &DriveInputs<'_>, pt: &Powertrain<Classic>, p1: i32, p3: i32) -> i32 {
    let d = &inp.spec.drivetrain;
    let y = (inp.lateral_g as i16 as i32).wrapping_abs();
    let g = if y < 1025 {
        reach(Branch::CouplingYawLow);
        4096
    } else if y < 4096 {
        reach(Branch::CouplingYawMid);
        5120 - y
    } else {
        reach(Branch::CouplingYawHigh);
        1024
    };
    let limit = d.center_limit.0 as i16 as i32;
    if limit != 0 {
        let lock = (pt.gear == 0 && pt.clutch == ClutchPhase::Engaged)
            || pt.clutch == ClutchPhase::Declutched
            || (g == 4096
                && (pt.clutch == ClutchPhase::LaunchSlip
                    || inp.control.brake.0 >= 3073
                    || (p1 > 0 && p1.wrapping_add(p3) > 0)
                    || (p1 < 0 && p1.wrapping_add(p3) < 0)));
        if lock {
            reach(Branch::CouplingLock);
            return LOCK;
        }
    }
    let a1 = pt.axle_spin[1].0.wrapping_sub(pt.axle_spin[0].0).wrapping_abs();
    let t9 = mul12_floor(d.center_split.0 as i16 as i32, a1);
    let mut v = mul12_floor(g, t9);
    if v >= 4096 {
        reach(Branch::CouplingSaturated);
        v = if limit == 0 { 4096 } else { LOCK };
    }
    v
}

/// `80045A08`: engine, clutch and gearbox to the axles, the center differential, the axle speeds.
pub fn drive_axles(
    inp: &DriveInputs<'_>,
    pt: &mut Powertrain<Classic>,
    spin: &mut WheelSpin<Classic>,
    wk: &mut WheelWork,
) {
    let d = &inp.spec.drivetrain;
    let dt = inp.dt;
    let code = d.drive;
    reach(match code {
        DriveCode::Rear => Branch::Code0,
        DriveCode::Front => Branch::Code1,
        DriveCode::AwdMode0 => Branch::Code2,
        DriveCode::AwdMode1 => Branch::Code3,
        DriveCode::AwdMode2 => Branch::Code4,
        DriveCode::AwdMode3 => Branch::Code5,
        DriveCode::AwdMode4 => Branch::Code6,
    });
    let or = |spin: &mut WheelSpin<Classic>, w: usize, m: u8| spin.flags.0[w] |= m;
    if pt.clutch != ClutchPhase::Declutched {
        match code {
            DriveCode::Rear | DriveCode::AwdMode2 | DriveCode::AwdMode3 => {
                or(spin, 2, 8);
                or(spin, 3, 8);
            }
            DriveCode::Front => {
                or(spin, 0, 8);
                or(spin, 1, 8);
            }
            DriveCode::AwdMode0 => {
                or(spin, 0, 8);
                or(spin, 1, 8);
                or(spin, 2, 4);
                or(spin, 3, 4);
            }
            DriveCode::AwdMode1 | DriveCode::AwdMode4 => {
                or(spin, 0, 4);
                or(spin, 1, 4);
                or(spin, 2, 8);
                or(spin, 3, 8);
            }
        }
    }
    // the clutch torque
    let mut t = 0i32;
    let count = d.gear_count;
    reach(match count {
        1 => Branch::Box1,
        2 => Branch::Box2,
        _ => Branch::Engine,
    });
    if pt.clutch == ClutchPhase::Declutched {
        reach(Branch::Declutched);
    }
    if count == 1 {
        t = box1_torque(inp, pt);
        if pt.clutch == ClutchPhase::Declutched {
            t = 0;
        }
    } else if pt.clutch != ClutchPhase::Declutched {
        let e = if count == 2 {
            box2_torque(inp, pt, wk)
        } else {
            engine_output(inp.spec, pt, pt.engine_throttle.0 as i32, dt)
        };
        let phase = pt.clutch;
        reach(match phase {
            ClutchPhase::Engaged => Branch::PhaseEngaged,
            ClutchPhase::ShiftSlip => Branch::PhaseShift,
            _ if e > 0 => Branch::LaunchDrive,
            _ => Branch::LaunchOverrun,
        });
        if phase == ClutchPhase::Engaged {
            t = e;
        } else {
            t = if phase == ClutchPhase::ShiftSlip {
                d.clutch_torque.0 as i16 as i32
            } else if e > 0 {
                let g = clutch_slip_gain(wk.clutch_engine_speed.wrapping_sub(wk.clutch_target));
                mul12_floor(g, e)
            } else {
                d.clutch_peak_torque.0 as i16 as i32
            };
            if wk.clutch_engine_speed < wk.clutch_target {
                t = t.wrapping_neg();
            }
            let t36 = q12_mul(e.wrapping_sub(t), d.engine_inertia_gain);
            let t38 = q16_mul(dt, t36);
            pt.engine_speed = EngineSpeedQ12(pt.engine_speed.0.wrapping_add(t38));
        }
    }
    // through the gearbox
    if pt.gear == 0 {
        reach(Branch::ReverseGear);
        t = t.wrapping_neg();
    }
    t = q12_mul(t, d.gear_ratios[pt.gear as usize & 7].0);
    let bg0 = wk.net_torque[0].wrapping_add(wk.net_torque[1]);
    let bg1 = wk.net_torque[2].wrapping_add(wk.net_torque[3]);
    let mut s0_2 = 0i32;
    // the center mode: 0 axles apart, 1 coupled axles, 2 code 3's mean / difference, 3 one shaft
    let mut m = 0i32;
    match code {
        DriveCode::AwdMode0 => m = 1,
        DriveCode::AwdMode1 => m = 2,
        DriveCode::AwdMode2 | DriveCode::AwdMode3 | DriveCode::AwdMode4 => {
            let split = d.center_split.0 as i16 as i32;
            let mut a0;
            if code == DriveCode::AwdMode4 {
                a0 = q12_mul(split, t);
            } else if code == DriveCode::AwdMode2 {
                a0 = if split == 4096 || t <= 0 || (pt.gear == 0 && pt.clutch == ClutchPhase::Engaged) {
                    LOCK
                } else {
                    mul12_floor(split, t)
                };
                if a0 == LOCK {
                    reach(Branch::Code4Locked);
                }
            } else {
                a0 = center_coupling(inp, pt, t, bg1);
                if a0 == LOCK {
                    reach(Branch::Code5Lock);
                } else {
                    a0 = half(mul12_floor(a0, t));
                }
            }
            let mut apart = pt.center_latch == 0;
            if !apart {
                if a0 == LOCK {
                    m = 3;
                } else {
                    let v = bg0.wrapping_sub(bg1).wrapping_sub(t).wrapping_abs();
                    if d.center_limit.0 as i16 as i32 >= v {
                        m = 3;
                    } else {
                        reach(Branch::LockCleared);
                        pt.center_latch = 0;
                    }
                }
                if m == 3 {
                    reach(Branch::LockHeld);
                }
                apart = pt.center_latch == 0;
            }
            if apart {
                if a0 == LOCK {
                    a0 = d.center_limit.0 as i16 as i32;
                    if pt.axle_spin[1].0.wrapping_sub(pt.axle_spin[0].0) < 0 {
                        a0 = a0.wrapping_neg();
                    }
                }
                s0_2 = a0;
                if s0_2 != 0 {
                    reach(Branch::CouplingSlip);
                    m = 1;
                }
            }
            if m != 0 {
                or(spin, 0, 4);
                or(spin, 1, 4);
            }
        }
        _ => {}
    }
    // the engine's inertia reflected through the gearbox (engaged)
    let mut t0 = 0i32;
    if count != 1 && pt.clutch == ClutchPhase::Engaged {
        let gain = (d.clutch_gain as i32).wrapping_mul(d.gear_ratios[pt.gear as usize & 7].0);
        // the graded parts' share of the inertia (4096 for GT2's cars: the value as it is)
        t0 = match inp.spec.own.engine_inertia {
            4096 => gain >> 12,
            own => (i64::from(gain) * i64::from(own) >> 24) as i32,
        };
        if count == 2 {
            t0 = wk.coupling.wrapping_mul(t0) >> 12;
        }
    }
    let braking = wk.brake_torque.iter().fold(0i32, |a, &b| a.wrapping_add(b)) != 0;
    let inertia = d.axle_inertia.0[0].wrapping_add(d.axle_inertia.0[1]).wrapping_add(t0) as i64;
    let total = ((t.wrapping_add(bg0).wrapping_add(bg1)) as i64) << 16;
    if m == 3 {
        reach(Branch::OneShaft);
        let t82 = div64(total, inertia) as i32;
        let mut s = q16_mul(dt, t82);
        let s2 = pt.axle_spin[0].0;
        if inp.licence && code == DriveCode::AwdMode3 && inp.control.brake.0 >= 3073 {
            reach(Branch::OneShaftLicence);
            pt.axle_spin[0] = AxleSpinQ12(s2.wrapping_add(s));
        } else {
            let t90 = (spin.spin_step.0[1] as i32).wrapping_add(s);
            pt.axle_spin[0] = AxleSpinQ12(pt.axle_spin[0].0.wrapping_add(half(t90)));
        }
        if braking {
            let t97 = mul12_floor(pt.axle_spin[0].0, s2);
            if t97 < 0 || s2 == 0 {
                reach(Branch::OneShaftBrakeStop);
                pt.axle_spin[0] = AxleSpinQ12(0);
                s = 0;
            }
        }
        spin.spin_step.0[3] = s as i16;
        spin.spin_step.0[1] = s as i16;
        pt.axle_spin[1] = pt.axle_spin[0];
        let h = half(t);
        wk.axle_torque = [h, h];
        return;
    }
    if m == 2 {
        reach(Branch::MeanSpeed);
        let mut s2 = half(pt.axle_spin[0].0.wrapping_add(pt.axle_spin[1].0));
        let t107 = div64(total, inertia) as i32;
        let t109 = q16_mul(t107, dt);
        let mut s0_4 = t109;
        let w457 = s2;
        s2 = s2.wrapping_add(half((spin.spin_step.0[1] as i32).wrapping_add(t109)));
        if braking {
            let t115 = mul12_floor(s2, w457);
            if t115 < 0 || w457 == 0 {
                s2 = 0;
                s0_4 = 0;
            }
        }
        let mut t117 = pt.axle_spin[0].0.wrapping_sub(pt.axle_spin[1].0);
        spin.spin_step.0[1] = s0_4 as i16;
        let t120 = q12_mul(d.center_split.0 as i16 as i32, t117);
        let t124 = mulsh12(bg0.wrapping_sub(bg1).wrapping_sub(t120), d.inv_axle_inertia, -4);
        let mut a0 = q16_mul(t124, dt);
        let t127 = spin.spin_step.0[3] as i32;
        t117 = half(t117);
        let w480 = t117;
        t117 = t117.wrapping_add(half(t127.wrapping_add(a0)));
        if w480.wrapping_mul(t117) < 0 {
            reach(Branch::MeanSignClamp);
            t117 = 0;
            a0 = w480.wrapping_neg();
        }
        pt.axle_spin[0] = AxleSpinQ12(s2.wrapping_add(t117));
        pt.axle_spin[1] = AxleSpinQ12(s2.wrapping_sub(t117));
        spin.spin_step.0[3] = a0 as i16;
        let h = half(t);
        wk.axle_torque = [h, h];
        return;
    }
    // m = 0 or 1: the axles one by one
    reach(Branch::AxleIntegration);
    let inv: [i32; 2];
    match code {
        DriveCode::Rear => {
            inv = [0, d.axle_inertia.0[1].wrapping_add(t0)];
            wk.axle_torque = [0, t];
        }
        DriveCode::Front => {
            inv = [d.axle_inertia.0[0].wrapping_add(t0), 0];
            wk.axle_torque = [t, 0];
        }
        DriveCode::AwdMode0 => {
            inv = [d.axle_inertia.0[0].wrapping_add(t0), d.axle_inertia.0[1]];
            let t136 = q12_mul(
                d.center_split.0 as i16 as i32,
                pt.axle_spin[0].0.wrapping_sub(pt.axle_spin[1].0),
            );
            wk.axle_torque = [t.wrapping_sub(t136), t136];
        }
        DriveCode::AwdMode2 | DriveCode::AwdMode3 | DriveCode::AwdMode4 => {
            inv = [d.axle_inertia.0[0], d.axle_inertia.0[1].wrapping_add(t0)];
            wk.axle_torque = [s0_2, t.wrapping_sub(s0_2)];
        }
        DriveCode::AwdMode1 => unreachable!("code 3 takes the mean / difference path"),
    }
    let bg = [bg0, bg1];
    let before = if m == 1 {
        pt.axle_spin[0].0.wrapping_sub(pt.axle_spin[1].0)
    } else {
        0
    };
    for ax in 0..2 {
        if d.diff.0[ax] == DiffKind::None {
            continue;
        }
        let mut s0_6 = 0i32;
        let s7 = pt.axle_spin[ax].0;
        if inv[ax] != 0 {
            let t149 = div64((wk.axle_torque[ax].wrapping_add(bg[ax]) as i64) << 16, inv[ax] as i64) as i32;
            s0_6 = q16_mul(t149, dt);
        }
        let step = spin.spin_step.0[2 * ax + 1] as i32;
        let nv = s7.wrapping_add(half(step.wrapping_add(s0_6)));
        pt.axle_spin[ax] = AxleSpinQ12(nv);
        if wk.brake_torque[2 * ax].wrapping_add(wk.brake_torque[2 * ax + 1]) != 0 {
            let t157 = mul12_floor(nv, s7);
            if t157 < 0 || s7 == 0 {
                reach(Branch::AxleBrakeStop);
                pt.axle_spin[ax] = AxleSpinQ12(0);
                s0_6 = 0;
            }
        }
        spin.spin_step.0[2 * ax + 1] = s0_6 as i16;
    }
    if m == 1 {
        let after = pt.axle_spin[0].0.wrapping_sub(pt.axle_spin[1].0);
        if (before > 0 && after <= 0) || (before < 0 && after >= 0) {
            reach(Branch::AxlesCrossed);
            let p = d.ratio_axle as usize & 1;
            pt.axle_spin[1 - p] = pt.axle_spin[p];
            if matches!(code, DriveCode::AwdMode2 | DriveCode::AwdMode3) {
                reach(Branch::LockSet);
                pt.center_latch = 1;
            }
        }
    }
}

/// Move `lim` from the faster wheel's torque to the slower's (`diff` = left spin - right spin).
fn transfer(wk: &mut WheelWork, diff: i32, l: usize, r: usize, lim: i32) {
    let (d0, d1) = if diff > 0 {
        (lim.wrapping_neg(), lim)
    } else if diff < 0 {
        (lim, lim.wrapping_neg())
    } else {
        return;
    };
    reach(Branch::Transfer);
    wk.net_torque[l] = wk.net_torque[l].wrapping_add(d0);
    wk.net_torque[r] = wk.net_torque[r].wrapping_add(d1);
}

/// `80046500`: the axle differentials (none: the wheels apart; locked; open; LSD with its lock; viscous) and the
/// wheel spins.
pub fn axle_diffs(
    inp: &DriveInputs<'_>,
    pt: &mut Powertrain<Classic>,
    spin: &mut WheelSpin<Classic>,
    wk: &mut WheelWork,
) {
    let d = &inp.spec.drivetrain;
    let dt = inp.dt;
    for j in 0..2 {
        let (l, r) = (2 * j, 2 * j + 1);
        let diff = spin.spin_speed.0[l].0.wrapping_sub(spin.spin_speed.0[r].0);
        let ty = d.diff.0[j];
        reach(match ty.code() {
            0 => Branch::DiffNone,
            1 => Branch::DiffLocked,
            2 => Branch::DiffOpen,
            3 => Branch::DiffLsd,
            4 => Branch::DiffLsdB,
            5 => Branch::DiffViscous,
            6 => Branch::DiffYaw,
            _ => Branch::DiffTorqueTransfer,
        });
        let mut locked = false;
        match ty.code() {
            1 => locked = true,
            3 | 4 => 'c: {
                let v = wk.axle_torque[j];
                let mut lim = if v >= 0 {
                    mul12_floor(d.lsd_accel.0[j], v)
                } else {
                    mul12_floor(d.lsd_decel.0[j], v.wrapping_neg())
                };
                if lim < d.lsd_initial.0[j] {
                    lim = d.lsd_initial.0[j];
                }
                if pt.lsd_latch[j] != 0 {
                    let dd = wk.net_torque[l].wrapping_sub(wk.net_torque[r]);
                    if lim.wrapping_mul(2) < dd || dd < lim.wrapping_mul(2).wrapping_neg() {
                        reach(Branch::LsdLockReleased);
                        pt.lsd_latch[j] = 0;
                    } else {
                        reach(Branch::LsdLockHeld);
                        locked = true;
                        break 'c;
                    }
                }
                transfer(wk, diff, l, r, lim);
            }
            5 => {
                let mut mn = mul12_floor(diff, diff);
                if d.lsd_initial.0[j] < mn {
                    mn = d.lsd_initial.0[j];
                }
                let l2 = mul12_floor(d.lsd_accel.0[j], mn);
                transfer(wk, diff, l, r, l2);
            }
            _ => {}
        }
        let sel = if locked { 1 } else { ty.code() };
        let radius = d.wheel_radius.0[j].0 as i16 as i32;
        match sel {
            0 => {
                for w in [l, r] {
                    let inner = mulsh12(wk.net_torque[w], d.axle_spin_term.0[j], -4);
                    let mut a = q16_mul(dt, inner);
                    let old = spin.spin_speed.0[w].0;
                    let mut nv = old.wrapping_add(a.wrapping_add(spin.spin_step.0[w] as i32) / 2);
                    if wk.brake_torque[w] != 0 && ((old > 0 && nv < 0) || (old < 0 && nv > 0) || old == 0) {
                        reach(Branch::WheelBrakeStop);
                        nv = 0;
                        a = 0;
                    }
                    spin.spin_step.0[w] = a as i16;
                    spin.spin_speed.0[w] = SpeedQ12(nv);
                }
            }
            1 => {
                reach(Branch::LockedAxle);
                let v = q12_mul(radius, pt.axle_spin[j].0);
                spin.spin_speed.0[r] = SpeedQ12(v);
                spin.spin_speed.0[l] = SpeedQ12(v);
                spin.spin_step.0[l] = 0;
            }
            _ => {
                let dd = wk.net_torque[l].wrapping_sub(wk.net_torque[r]);
                let inner = mulsh12(dd, d.axle_spin_term.0[j], -3);
                let mut ad = q16_mul(inner, dt);
                let mut m = diff / 2;
                m = m.wrapping_add((spin.spin_step.0[l] as i32).wrapping_add(ad) / 2);
                if diff.wrapping_mul(m) < 0 {
                    reach(Branch::OpenSignClamp);
                    m = 0;
                    ad = 0;
                    if (sel.wrapping_sub(3) as u32) < 2 {
                        reach(Branch::LsdLockSet);
                        pt.lsd_latch[j] = 1;
                    }
                }
                spin.spin_step.0[l] = ad as i16;
                let v3 = q12_mul(radius, pt.axle_spin[j].0);
                spin.spin_speed.0[l] = SpeedQ12(v3.wrapping_add(m));
                spin.spin_speed.0[r] = SpeedQ12(v3.wrapping_sub(m));
            }
        }
    }
}

#[cfg(test)]
mod tests;
