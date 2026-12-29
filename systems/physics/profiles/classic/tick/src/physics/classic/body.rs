//! T11 on typed data: GT2's stage F (`8003E890`) without the emitter and the camera lag: the suspension and body
//! step `80043A00` (with `80043810` per wheel, the pit-jack hold `80035774` / `800439C4`, the bottoming correction
//! `800430C0`), the wheel offsets (`8004327C`: `800430C0` + `8004315C`), the body basis (`80044DC4`), the ground
//! plane (`8003E798`) and the rolling step (`8003066C` with the ground speed `80030488`). Bit-exact with
//! GT2's body step, which stays the shadow reference.
//!
//! Slot order: GT2 stores the physics vectors x, z, y (world x, world -z, up). [`Vec3`] keeps the stored order, so
//! `.y` is the horizontal second axis and `.z` the vertical one (the same convention as the adapters).
//!
//! GT2 runs each of `80043A00`'s five parts as a loop over all cars; no part reads another car (the shared
//! scratch word +0 is the car's own dt each time), so one car runs all parts, then the next: the same numbers.

use classic_core::math::{
    div32, isqrt, mul12_32 as m12, mul12_floor, mul16_32 as m16, mul16_floor, mulsh_floor64, mulsh12, mulsh16, q12_mul,
};

use super::marks::body::{Branch, reach};
use crate::classic::ClassicTables;
use crate::components::car::{AeroForces, ForceSums, GroundPlane, RigidBody};
use race::components::{CarRaceState, RaceState};
use crate::components::spec::{CarSpec, DiffKind};
use crate::components::wheel::{Suspension, WheelGround, WheelSpin, WheelSteer};
use classic_core::units::{Ang4096, Basis, Classic, Mph100, PhysLen, Q12, SpeedQ12, Unproven, Vec3};

/// C's `(x + (x < 0)) >> 1` (signed halving toward zero).
#[inline]
pub fn half(x: i32) -> i32 {
    x.wrapping_add((x as u32 >> 31) as i32) >> 1
}

#[inline]
fn s16(v: i32) -> i32 {
    v as i16 as i32
}

/// `(40141 * dt) >> 16` as the C spells it (gravity 9.8 m/s^2 in speed units per tick; all wrapping).
#[inline]
fn gravity(t: i32) -> i32 {
    let a = (t << 3).wrapping_sub(t);
    let b = (a << 5).wrapping_sub(t);
    let c = (b << 2).wrapping_sub(b);
    let d = (c << 4).wrapping_sub(c);
    ((d << 2).wrapping_add(t)) >> 16
}

/// `80044DC4`: the basis rows (s16 4.12, stored x, z, y) from pitch, roll and heading.
pub fn euler_to_basis(t: &ClassicTables, pitch: i32, roll: i32, heading: i32) -> Basis<Q12> {
    let (sr, ch, sp, cp, cr, sh) = (
        t.sin(roll),
        t.cos(heading),
        t.sin(pitch),
        t.cos(pitch),
        t.cos(roll),
        t.sin(heading),
    );
    let t9 = m12(ch, sr);
    let t10 = m12(sh, sr);
    let rnd = |v: i32| {
        if v < 0 {
            reach(Branch::BasisNegativeSum);
        }
        s16((if v < 0 { v.wrapping_add(4095) } else { v }) >> 12)
    };
    let q = |v: i32| Q12(s16(v));
    Basis {
        forward: Vec3 {
            x: Q12(rnd(t9
                .wrapping_mul(sp)
                .wrapping_add(sh.wrapping_neg().wrapping_mul(cp)))),
            y: Q12(rnd(t10.wrapping_mul(sp).wrapping_add(ch.wrapping_mul(cp)))),
            z: q(m12(cr, sp)),
        },
        lateral: Vec3 {
            x: q(m12(ch, cr)),
            y: q(m12(sh, cr)),
            z: q(sr.wrapping_neg()),
        },
        up: Vec3 {
            x: Q12(rnd(t9.wrapping_mul(cp).wrapping_add(sh.wrapping_mul(sp)))),
            y: Q12(rnd(t10
                .wrapping_mul(cp)
                .wrapping_add(ch.wrapping_neg().wrapping_mul(sp)))),
            z: q(m12(cr, cp)),
        },
    }
}

/// What `80043A00` reads for one car besides the columns it writes.
#[derive(Clone, Copy, Debug)]
pub struct SuspensionInputs<'a> {
    pub spec: &'a CarSpec<Classic>,
    pub race_state: &'a CarRaceState,
    pub ground: &'a WheelGround<Classic>,
    /// Last tick's ground plane (its basis: the tilt ratio and the velocity floor).
    pub plane: &'a GroundPlane<Classic>,
    pub aero: &'a AeroForces<Classic>,
    pub force_sums: ForceSums<Classic>,
    pub dt: i32,
    pub inv_dt: i32,
    pub tick_rate: i32,
    /// The heading of the car's pit box (the pit lane's node `pit_box_node`, read only while the jack holds the
    /// car in mode 2).
    pub pit_box_heading: Option<i32>,
    /// The dt the jack's turn steps with: GT2 reads scratch +0, which the body step of each car rewrites with that
    /// car's dt, so it is the dt of the last car before this one (in car order) that took the body step this tick,
    /// else the last car's dt as A9 left it (a K3-like quirk;found by the reference-set shadow: the
    /// address-faithful port and GT2 read it so). Equal to `dt` whenever those cars' time scales are equal.
    pub jack_turn_dt: i32,
    pub tables: &'a ClassicTables,
}

/// The per-car scratch block of `80043A00` (S = 0x1F800000 + 52 i; stage-local).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SuspensionWork {
    /// S+4: ground up.y / body up.y.
    pub tilt: i32,
    /// S+8: each wheel's stroke input.
    pub stroke_in: [i32; 4],
    /// S+0x18: the body force per corner.
    pub corner: [i32; 4],
    /// S+0x28: the dampers.
    pub damper: [i32; 4],
}

/// `axle+0x08 - radius` per wheel (the C's local `lbuf`: front, front, rear, rear).
fn stroke_offsets(spec: &CarSpec<Classic>) -> [i32; 4] {
    let f = spec.suspension.0[0]
        .stroke_ref
        .0
        .wrapping_sub(spec.drivetrain.wheel_radius.0[0].0);
    let r = spec.suspension.0[1]
        .stroke_ref
        .0
        .wrapping_sub(spec.drivetrain.wheel_radius.0[1].0);
    [f, f, r, r]
}

pub fn stroke_inputs(
    spec: &CarSpec<Classic>,
    body: &RigidBody<Classic>,
    susp: &Suspension<Classic>,
    g: &WheelGround<Classic>,
    tilt: i32,
) -> [i32; 4] {
    let lb = stroke_offsets(spec);
    let pos_y = body.position.z.0;
    core::array::from_fn(|w| {
        let v = pos_y
            .wrapping_add(susp.offset.0[w].z.0)
            .wrapping_sub(g.ground_height.0[w].0)
            .wrapping_sub(g.bump_height.0[w] as i32);
        m12(v, tilt).wrapping_add(lb[w])
    })
}

/// `80043810`: one wheel's stroke clamp, spring with bump rubber, stroke speed, damper and load; returns spring +
/// damper.
pub fn wheel_suspension(
    spec: &CarSpec<Classic>,
    susp: &mut Suspension<Classic>,
    w: usize,
    stroke_in: i32,
    inv_dt: i32,
) -> i32 {
    let ax = &spec.suspension.0[w >> 1];
    let unsprung = ax.unsprung_weight.0;
    if ax.stroke_max_droop.0 < stroke_in {
        reach(Branch::FullDroop);
        susp.stroke.0[w] = PhysLen(s16(ax.stroke_max_droop.0));
        susp.load.0[w].0 = 0;
        susp.damper_force.0[w].0 = 0;
        susp.spring_force.0[w].0 = unsprung.wrapping_neg();
        return unsprung.wrapping_neg();
    }
    let s2 = if stroke_in < ax.stroke_min.0 {
        reach(Branch::StrokeMinClamp);
        ax.stroke_min.0
    } else {
        stroke_in
    };
    let mut spring = m12(s2, ax.spring_rate).wrapping_neg();
    if s2 < ax.bump_stop_start.0 {
        reach(Branch::BumpRubber);
        let d = s16(ax.bump_stop_start.0.wrapping_sub(s2));
        spring = spring.wrapping_add(mul12_floor(d.wrapping_mul(d) >> 12, ax.bump_rubber_rate));
    }
    let old = susp.stroke.0[w].0;
    let speed = q12_mul(inv_dt, stroke_in.wrapping_sub(old));
    let prev_speed = s16(susp.stroke_speed.0[w].0);
    susp.stroke_speed.0[w] = SpeedQ12(s16(speed));
    let mut v = half(speed.wrapping_add(prev_speed));
    let damper = if v >= 0 {
        reach(Branch::Rebound);
        if v >= 4097 {
            reach(Branch::ReboundClamp);
            v = 4096;
        }
        let r = isqrt(v.wrapping_sub(ax.rebound.offset), 6).expect("isqrt frac 6");
        ax.rebound.base.wrapping_neg().wrapping_sub(q12_mul(ax.rebound.gain, r))
    } else {
        reach(Branch::Bound);
        if v < -4096 {
            reach(Branch::BoundClamp);
            v = -4096;
        }
        let r = isqrt(v.wrapping_neg().wrapping_sub(ax.bound.offset), 6).expect("isqrt frac 6");
        ax.bound.base.wrapping_add(q12_mul(ax.bound.gain, r))
    };
    susp.spring_force.0[w].0 = spring;
    susp.stroke.0[w] = PhysLen(s16(s2));
    susp.damper_force.0[w].0 = damper;
    let v1 = spring.wrapping_add(damper);
    let load = v1.wrapping_add(unsprung);
    susp.load.0[w].0 = if load < 0 {
        reach(Branch::LoadNegative);
        0
    } else {
        load
    };
    v1
}

/// `800430C0`: the wheels' vertical offsets (wheel+0x28) from the body's pitch and roll terms.
pub fn wheel_offsets_y(spec: &CarSpec<Classic>, body: &RigidBody<Classic>, susp: &mut Suspension<Classic>) {
    let g = &spec.geometry;
    let (fz, lz) = (body.basis.forward.z.0, body.basis.lateral.z.0);
    let t2 = m12(fz, g.front_axle_distance.0);
    let t3 = m12(fz, g.rear_axle_distance.0);
    let t0 = m12(lz, g.half_track.0[0].0);
    let v = m12(lz, g.half_track.0[1].0);
    let o = &mut susp.offset.0;
    o[0].z = PhysLen(s16(t2.wrapping_sub(t0)));
    o[1].z = PhysLen(s16(t0.wrapping_add(t2)));
    o[2].z = PhysLen(s16(v.wrapping_neg().wrapping_sub(t3)));
    o[3].z = PhysLen(s16(v.wrapping_sub(t3)));
}

/// `8004315C`: the wheels' horizontal offsets (wheel+0x24 / +0x26) from the body basis' forward and lateral rows.
pub fn wheel_offsets_xz(spec: &CarSpec<Classic>, basis: &Basis<Q12>) -> [[i32; 2]; 4] {
    let g = &spec.geometry;
    let (fx, fy, lx, ly) = (
        basis.forward.x.0,
        basis.forward.y.0,
        basis.lateral.x.0,
        basis.lateral.y.0,
    );
    let t3 = m12(fx, g.front_axle_distance.0);
    let t6 = m12(fy, g.front_axle_distance.0);
    let t9 = m12(fx, g.rear_axle_distance.0);
    let t12 = m12(fy, g.rear_axle_distance.0);
    let t15 = m12(lx, g.half_track.0[0].0);
    let t18 = m12(ly, g.half_track.0[0].0);
    let t21 = m12(lx, g.half_track.0[1].0);
    let t24 = m12(ly, g.half_track.0[1].0);
    [
        [s16(t3.wrapping_sub(t15)), s16(t6.wrapping_sub(t18))],
        [s16(t15.wrapping_add(t3)), s16(t18.wrapping_add(t6))],
        [
            s16(t21.wrapping_neg().wrapping_sub(t9)),
            s16(t24.wrapping_neg().wrapping_sub(t12)),
        ],
        [s16(t21.wrapping_sub(t9)), s16(t24.wrapping_sub(t12))],
    ]
}

/// `800439C4`: hold the car at ground + h: if `ground height + h >= height`, the height becomes that and the
/// vertical velocity, pitch, roll and both rates are zeroed (true), else false.
fn hold_above_ground(body: &mut RigidBody<Classic>, ground_height: i32, h: i32) -> bool {
    let t = ground_height.wrapping_add(h);
    if t < body.position.z.0 {
        reach(Branch::HoldAbove);
        return false;
    }
    reach(Branch::HoldTaken);
    body.position.z = PhysLen(t);
    body.roll_rate = Unproven(0);
    body.pitch_rate = Unproven(0);
    body.roll = Ang4096(0);
    body.pitch = Ang4096(0);
    body.velocity.z = SpeedQ12(0);
    true
}

/// `80035774`: the pit jack's height over the ground for timer `t` and its mode (0 down, 1 rising, 2 held).
pub fn pit_jack_height(t: i32, tick_rate: i32) -> (i32, i32) {
    let h1 = half(tick_rate);
    if t < tick_rate.wrapping_mul(5).wrapping_sub(h1) {
        if t < h1 {
            reach(Branch::JackDown);
            return (0, 0);
        }
        reach(Branch::JackHeld);
        return (1228, 2);
    }
    reach(Branch::JackRising);
    let u = tick_rate.wrapping_mul(5).wrapping_sub(t);
    let a = (u << 2).wrapping_add(u);
    let b = (a << 2).wrapping_sub(u);
    let c = (b << 2).wrapping_add(u);
    let d = (c << 2).wrapping_sub(u);
    (div32(d << 2, h1), 1)
}

/// A pitch or roll rate after its damper term `dv`: never reversed by the damper, clamped to -16384..16383.
fn rate_step(rate: &mut Unproven, dv: i32, marks: [Branch; 3]) {
    let a0 = s16(rate.0);
    let mut v = a0.wrapping_add(dv);
    if (a0 > 0 && v < 0) || (a0 < 0 && v > 0) {
        reach(marks[0]);
        rate.0 = 0;
        return;
    }
    if v >= 16384 {
        reach(marks[1]);
        v = 16383;
    } else if v < -16384 {
        reach(marks[2]);
        v = -16384;
    }
    rate.0 = s16(v);
}

/// An angle plus `d`, clamped to +-512 (the rate zeroed at a clamp).
fn angle_step(angle: &mut Ang4096, rate: &mut Unproven, d: i32, marks: [Branch; 2]) {
    let v = s16((angle.0 as u16 as i32).wrapping_add(d));
    angle.0 = v as i16;
    let c = if v < -512 {
        reach(marks[0]);
        -512
    } else if v >= 513 {
        reach(marks[1]);
        512
    } else {
        return;
    };
    angle.0 = c;
    rate.0 = 0;
}

fn vel(b: &mut RigidBody<Classic>, k: usize) -> &mut i32 {
    match k {
        0 => &mut b.velocity.x.0,
        1 => &mut b.velocity.y.0,
        _ => &mut b.velocity.z.0,
    }
}

fn body_basis(t: &ClassicTables, body: &mut RigidBody<Classic>) {
    body.basis = euler_to_basis(t, body.pitch.0 as i32, body.roll.0 as i32, body.heading.0 as i32);
}

/// `80043A00` for one car: the suspension and body step. Writes the
/// body (pitch / roll and their rates, the vertical velocity, the height, the basis, the airborne and bottom-out
/// flags) and the suspension (stroke, stroke speed, spring, damper, load; the vertical wheel offsets in a
/// correction pass).
/// Returns whether the body step ran (it rewrites GT2's scratch +0 with the car's dt: [`SuspensionInputs::
/// jack_turn_dt`] of the next car).
pub fn suspension_and_body(
    inp: &SuspensionInputs,
    body: &mut RigidBody<Classic>,
    susp: &mut Suspension<Classic>,
) -> bool {
    suspension_and_body_work(inp, body, susp, &mut None)
}

/// [`suspension_and_body`], leaving its scratch block in `work` (`None` when the step did not run: a parked car).
/// GT2 leaves the block in its scratchpad (`0x1F800000 + 52 i`), where C after the tick may read it.
pub fn suspension_and_body_work(
    inp: &SuspensionInputs,
    body: &mut RigidBody<Classic>,
    susp: &mut Suspension<Classic>,
    work: &mut Option<SuspensionWork>,
) -> bool {
    let spec = inp.spec;
    if inp.race_state.state == RaceState::Parked {
        reach(Branch::Parked);
        return false;
    }
    let s = work.insert(SuspensionWork::default());
    // part 1: tilt ratio, stroke input, bottom-out flags
    s.tilt = div32(inp.plane.basis.up.z.0 << 12, body.basis.up.z.0);
    s.stroke_in = stroke_inputs(spec, body, susp, inp.ground, s.tilt);
    let mut flags = 0u8;
    for w in 0..4 {
        if s.stroke_in[w] < spec.suspension.0[w >> 1].stroke_min.0 {
            flags |= 1 << w;
        }
    }
    if flags != 0 {
        reach(Branch::Bottomed);
    }
    body.bottom_out = flags;
    // part 2: the wheel springs, dampers and loads
    for w in 0..4 {
        wheel_suspension(spec, susp, w, s.stroke_in[w], inp.inv_dt);
    }
    // part 3: the body force per corner (anti-roll, downforce, load transfer) and the dampers
    let st = &susp.stroke.0;
    let d = st[0].0.wrapping_sub(st[1].0);
    let t = mul12_floor(spec.suspension.0[0].anti_roll_rate, d.wrapping_mul(d) >> 12);
    let ar_f = if d >= 0 { t } else { t.wrapping_neg() };
    let d2 = st[2].0.wrapping_sub(st[3].0);
    let t = mul12_floor(spec.suspension.0[1].anti_roll_rate, d2.wrapping_mul(d2) >> 12);
    let ar_r = if d2 >= 0 { t } else { t.wrapping_neg() };
    if d < 0 {
        reach(Branch::AntiRollFrontNegative);
    }
    if d2 < 0 {
        reach(Branch::AntiRollRearNegative);
    }
    let g = &spec.geometry;
    let fs = &inp.force_sums;
    let lat = m12(g.roll_moment_arm.0, fs.lateral_accel.0.wrapping_neg());
    let lon = m12(
        g.pitch_moment_arm.0,
        fs.longitudinal_sum.0.wrapping_sub(fs.longitudinal_b.0),
    );
    let (df, dr) = (half(inp.aero.downforce[0].0), half(inp.aero.downforce[1].0));
    let sp = &susp.spring_force.0;
    s.corner = [
        sp[0]
            .0
            .wrapping_sub(ar_f)
            .wrapping_sub(df)
            .wrapping_add(lon)
            .wrapping_add(lat),
        sp[1]
            .0
            .wrapping_add(ar_f)
            .wrapping_sub(df)
            .wrapping_add(lon)
            .wrapping_sub(lat),
        sp[2]
            .0
            .wrapping_sub(ar_r)
            .wrapping_sub(dr)
            .wrapping_sub(lon)
            .wrapping_add(lat),
        sp[3]
            .0
            .wrapping_add(ar_r)
            .wrapping_sub(dr)
            .wrapping_sub(lon)
            .wrapping_sub(lat),
    ];
    s.damper = core::array::from_fn(|w| susp.damper_force.0[w].0);
    // part 4: the body step, or the pit-jack hold
    let m = &spec.mass;
    let held = 'jack: {
        if inp.race_state.pit_timer < 2 {
            break 'jack false;
        }
        reach(Branch::JackTimer);
        let (h, mode) = pit_jack_height(inp.race_state.pit_timer as i32, inp.tick_rate);
        if !hold_above_ground(body, inp.plane.height.0, h) {
            reach(Branch::HoldNotTaken);
            break 'jack false;
        }
        if mode == 2 {
            reach(Branch::HoldTurn);
            // a course with no pit lane (only a save edit gets a pit timer there): GT2 reads the box node's heading
            // through a null line pointer, i.e. a word of the kernel's RAM (address 40 + 40 x node); the typed
            // classic behavior is no turn (the bridge runs GT2's tick for such a tick, so the C stays
            // exact)
            let Some(dir) = inp.pit_box_heading else {
                reach(Branch::HoldTurnNoPitLane);
                body_basis(inp.tables, body);
                break 'jack true;
            };
            let diff = classic_core::math::angle_diff(dir, body.heading.0 as i32);
            if diff != 0 {
                if inp.jack_turn_dt != inp.dt {
                    reach(Branch::JackTurnOtherDt);
                }
                let step = inp.jack_turn_dt.wrapping_mul(341) >> 16;
                if step < diff {
                    reach(Branch::HoldTurnStep);
                    body.heading.0 = (body.heading.0 as u16 as i32).wrapping_add(step) as i16;
                } else if diff >= step.wrapping_neg() {
                    reach(Branch::HoldTurnSnap);
                    body.heading.0 = dir as i16;
                } else {
                    reach(Branch::HoldTurnStepBack);
                    body.heading.0 = (body.heading.0 as u16 as i32).wrapping_sub(step) as i16;
                }
            } else {
                reach(Branch::HoldTurnAligned);
            }
        }
        body_basis(inp.tables, body);
        true
    };
    if !held {
        let dt = inp.dt;
        let c = &s.corner;
        let dm = &s.damper;
        let (pf, pr) = (m.inv_pitch_inertia.0[0], m.inv_pitch_inertia.0[1]);
        let (rf, rr) = (m.inv_roll_inertia.0[0], m.inv_roll_inertia.0[1]);
        let a = m12(c[0].wrapping_add(c[1]), pf);
        let b = m12(c[2].wrapping_add(c[3]), pr);
        body.pitch_rate.0 = s16((body.pitch_rate.0 as u16 as i32).wrapping_add(m16(a.wrapping_sub(b), dt)));
        let a = m12(dm[0].wrapping_add(dm[1]), pf);
        let b = m12(dm[2].wrapping_add(dm[3]), pr);
        rate_step(
            &mut body.pitch_rate,
            m16(a.wrapping_sub(b), dt),
            [
                Branch::PitchRateReversal,
                Branch::PitchRateClampPlus,
                Branch::PitchRateClampMinus,
            ],
        );
        let t105 = mulsh16(dt, s16(body.pitch_rate.0), 4);
        angle_step(
            &mut body.pitch,
            &mut body.pitch_rate,
            t105,
            [Branch::PitchClampMinus, Branch::PitchClampPlus],
        );
        let a = m12(c[0].wrapping_sub(c[1]), rf);
        let b = m12(c[2].wrapping_sub(c[3]), rr);
        body.roll_rate.0 = s16((body.roll_rate.0 as u16 as i32).wrapping_add(m16(a.wrapping_add(b), dt)));
        // quirk: the roll damper uses the pitch inertia terms
        let a = m12(dm[0].wrapping_sub(dm[1]), pf);
        let b = m12(dm[2].wrapping_sub(dm[3]), pr);
        rate_step(
            &mut body.roll_rate,
            m16(a.wrapping_add(b), dt),
            [
                Branch::RollRateReversal,
                Branch::RollRateClampPlus,
                Branch::RollRateClampMinus,
            ],
        );
        let t131 = mulsh16(dt, s16(body.roll_rate.0), 4);
        angle_step(
            &mut body.roll,
            &mut body.roll_rate,
            t131,
            [Branch::RollClampMinus, Branch::RollClampPlus],
        );
        // the airborne flag
        let loads = &susp.load.0;
        let sum = loads[0]
            .0
            .wrapping_add(loads[1].0)
            .wrapping_add(loads[2].0)
            .wrapping_add(loads[3].0);
        if !body.airborne {
            if sum == 0 {
                reach(Branch::AirborneSet);
                body.airborne = true;
            } else {
                reach(Branch::Grounded);
            }
        } else if sum != 0 {
            reach(Branch::AirborneCleared);
            body.airborne = false;
        } else {
            reach(Branch::AirborneHeld);
        }
        body_basis(inp.tables, body);
        // heave and gravity
        let up = [body.basis.up.x.0, body.basis.up.y.0, body.basis.up.z.0];
        let fsum = c[0].wrapping_add(c[1]).wrapping_add(c[2]).wrapping_add(c[3]);
        let dv = m16(q12_mul(fsum, m.inv_sprung_mass), dt);
        for (k, u) in up.iter().enumerate() {
            let t = m12(*u, dv);
            let v = vel(body, k);
            *v = v.wrapping_add(t);
        }
        let r = body.velocity.z.0.wrapping_sub(gravity(dt));
        body.velocity.z.0 = r;
        let dsum = dm[0].wrapping_add(dm[1]).wrapping_add(dm[2]).wrapping_add(dm[3]);
        let dv = m16(q12_mul(dsum, m.inv_sprung_mass), dt);
        for (k, u) in up.iter().enumerate() {
            let t = m12(*u, dv);
            let v = vel(body, k);
            *v = v.wrapping_add(t);
        }
        if (body.velocity.z.0 ^ r) < 0 {
            reach(Branch::VerticalReversal);
            body.velocity.z.0 = 0;
        }
    }
    // part 5: the bottoming correction and the velocity floor
    if body.bottom_out == 0 {
        return !held;
    }
    reach(Branch::CorrectionPass);
    wheel_offsets_y(spec, body, susp);
    s.stroke_in = stroke_inputs(spec, body, susp, inp.ground, s.tilt);
    let mut flags = body.bottom_out << 4;
    for w in 0..4 {
        if s.stroke_in[w] < spec.suspension.0[w >> 1].stroke_min.0 {
            flags |= 1 << w;
        }
    }
    body.bottom_out = flags;
    if flags & 15 != 0 {
        reach(Branch::SecondPassBottomed);
        let pen: [i32; 4] = core::array::from_fn(|w| {
            let d = (spec.suspension.0[w >> 1].stroke_min.0 as u16 as i32).wrapping_sub(s.stroke_in[w] as u16 as i32);
            if (d << 16) < 0 { 0 } else { s16(d) }
        });
        let front = s16(half(pen[0].wrapping_add(pen[1])));
        let rear = s16(half(pen[2].wrapping_add(pen[3])));
        let wf = g.rear_weight_fraction.0;
        let l = s16((pen[0] as u16 as i32).wrapping_add(m12(pen[2].wrapping_sub(pen[0]), wf)));
        let r = s16((pen[1] as u16 as i32).wrapping_add(m12(pen[3].wrapping_sub(pen[1]), wf)));
        let t = inp.tables;
        let mut h: i32 = 0;
        if l != 0 || r != 0 {
            if r < l {
                reach(Branch::RollRightLower);
                let a = t.atan2s(l.wrapping_sub(r), g.track.0);
                body.roll.0 = (body.roll.0 as u16 as i32).wrapping_add(a) as i16;
                h = half(r);
            } else if l < r {
                reach(Branch::RollLeftLower);
                let a = t.atan2s(l.wrapping_sub(r), g.track.0);
                body.roll.0 = (body.roll.0 as u16 as i32).wrapping_add(a) as i16;
                h = half(l);
            } else {
                reach(Branch::RollEven);
                h = half(l);
            }
        } else {
            reach(Branch::RollNone);
        }
        if front != 0 || rear != 0 {
            let hv = if rear < front {
                reach(Branch::PitchRearLower);
                let a = t.atan2s(front.wrapping_sub(rear), g.wheelbase.0);
                body.pitch.0 = (body.pitch.0 as u16 as i32).wrapping_add(a) as i16;
                half(rear)
            } else if front < rear {
                reach(Branch::PitchFrontLower);
                let a = t.atan2s(front.wrapping_sub(rear), g.wheelbase.0);
                body.pitch.0 = (body.pitch.0 as u16 as i32).wrapping_add(a) as i16;
                half(front)
            } else {
                reach(Branch::PitchEven);
                half(front)
            };
            h = h.wrapping_add(hv);
        } else {
            reach(Branch::PitchNone);
        }
        body.position.z.0 = body.position.z.0.wrapping_add(s16(h));
    } else {
        reach(Branch::SecondPassClear);
    }
    // the ground-contact velocity floor
    let gb = &inp.plane.basis;
    let fwd = [gb.forward.x.0, gb.forward.y.0, gb.forward.z.0];
    let lat = [gb.lateral.x.0, gb.lateral.y.0, gb.lateral.z.0];
    let vel = [body.velocity.x.0, body.velocity.y.0, body.velocity.z.0];
    let (mut ta, mut tb) = (0i32, 0i32);
    for k in 0..3 {
        ta = ta.wrapping_add(mul12_floor(fwd[k], vel[k]));
        tb = tb.wrapping_add(lat[k].wrapping_mul(vel[k]) >> 12);
    }
    let mut f = m12(ta, fwd[2]).wrapping_add(m12(tb, lat[2]));
    if f > 0 {
        reach(Branch::FloorPositive);
        f = 0;
    }
    if body.velocity.z.0 < f {
        reach(Branch::FloorRaised);
        body.velocity.z.0 = f;
    } else {
        reach(Branch::FloorKept);
    }
    !held
}

/// `8003E798`: the ground plane under the car (height, pitch, roll, basis) and the previous-position copy.
pub fn ground_plane(
    spec: &CarSpec<Classic>,
    g: &WheelGround<Classic>,
    t: &ClassicTables,
    body: &mut RigidBody<Classic>,
    plane: &mut GroundPlane<Classic>,
) {
    let geo = &spec.geometry;
    let gh = |w: usize| g.ground_height.0[w].0;
    let l = gh(0).wrapping_add(m12(gh(2).wrapping_sub(gh(0)), geo.rear_weight_fraction.0));
    let r = gh(1).wrapping_add(m12(gh(3).wrapping_sub(gh(1)), geo.rear_weight_fraction.0));
    body.previous_position_xz = [body.position.x, body.position.y];
    plane.height = PhysLen(half(l.wrapping_add(r)));
    let fr = gh(0).wrapping_add(gh(1)).wrapping_sub(gh(2).wrapping_add(gh(3)));
    plane.pitch = Ang4096(t.atan2s(half(fr), geo.wheelbase.0) as i16);
    let roll = t.atan2s(l.wrapping_sub(r), geo.track.0);
    plane.roll = Ang4096(roll as i16);
    plane.basis = euler_to_basis(t, plane.pitch.0 as i32, s16(roll), body.heading.0 as i32);
}

/// `80030488`: forward and lateral speed along the ground basis, the speedometer, the contact-patch velocities and
/// their blend. The lap's top speed (car+0x724, the same
/// function) is the race flow's T11 sub-step.
pub fn ground_speed(
    spec: &CarSpec<Classic>,
    plane: &GroundPlane<Classic>,
    body: &mut RigidBody<Classic>,
    susp: &mut Suspension<Classic>,
) {
    let v = [body.velocity.x.0, body.velocity.y.0, body.velocity.z.0];
    let f = [
        plane.basis.forward.x.0,
        plane.basis.forward.y.0,
        plane.basis.forward.z.0,
    ];
    let l = [
        plane.basis.lateral.x.0,
        plane.basis.lateral.y.0,
        plane.basis.lateral.z.0,
    ];
    let (mut sum, mut lat) = (0i32, 0i32);
    for k in 0..3 {
        sum = sum.wrapping_add(mul12_floor(f[k], v[k]));
        lat = lat.wrapping_add(l[k].wrapping_mul(v[k]) >> 12);
    }
    body.speed = SpeedQ12(sum);
    body.lateral_speed = SpeedQ12(lat);
    let mut m = sum;
    if m < 0 {
        reach(Branch::SpeedReverse);
        m = m.wrapping_neg();
    }
    body.speedometer = Mph100(mulsh_floor64(m, 0xDFBDD, 0xC) as i32 as u16);
    let g = &spec.geometry;
    let t = mulsh12(body.yaw_rate.0, 0x6488, 7);
    let a01 = m12(g.front_axle_distance.0, t).wrapping_neg();
    let a23 = m12(g.rear_axle_distance.0, t);
    let u = m12(g.half_track.0[0].0, t);
    let z = m12(g.half_track.0[1].0, t);
    let a = [a01, a01, a23, a23];
    let b = [u.wrapping_neg(), u, z.wrapping_neg(), z];
    for j in 0..4 {
        susp.patch_velocity_long.0[j] = SpeedQ12(sum.wrapping_add(b[j]));
        susp.patch_velocity_lat.0[j] = SpeedQ12(lat.wrapping_add(a[j]));
        let mut xv = susp.patch_velocity_long.0[j].0;
        if xv < 0 {
            xv = xv.wrapping_neg();
        }
        susp.load_speed_factor.0[j] = Q12(s16(if 0x1BC87 < xv {
            reach(Branch::PatchFast);
            0x1000
        } else {
            reach(Branch::PatchBlend);
            (q12_mul(xv, 0x93) << 11 >> 12).wrapping_add(0x800)
        }));
    }
}

/// `8003066C` for one car: the ground speed, the wheels' rolling speed from the patch velocity (wheels with load),
/// the axle speeds and the spin angles. `last_car_dt`: GT2 reads the scratch word +0, which the emitter loop
/// leaves at the last car's dt (quirk K3, `WheelSpinUsesLastCarDt`).
pub fn rolling_step(
    spec: &CarSpec<Classic>,
    plane: &GroundPlane<Classic>,
    steer: &WheelSteer<Classic>,
    t: &ClassicTables,
    last_car_dt: i32,
    body: &mut RigidBody<Classic>,
    susp: &mut Suspension<Classic>,
    spin: &mut WheelSpin<Classic>,
    axle_spin: &mut [classic_core::units::AxleSpinQ12; 2],
) {
    ground_speed(spec, plane, body, susp);
    let mut on = [false; 2];
    for w in 0..4 {
        if spin.flags.0[w] != 0 {
            reach(Branch::SpinSkipped);
            continue;
        }
        reach(Branch::SpinFromPatch);
        let yaw = steer.yaw.0[w].0 as i32;
        let a = q12_mul(t.cos(yaw), susp.patch_velocity_long.0[w].0);
        let b = q12_mul(t.sin(yaw), susp.patch_velocity_lat.0[w].0);
        spin.spin_speed.0[w] = SpeedQ12(a.wrapping_sub(b));
        on[w >> 1] = true;
    }
    for a in 0..2 {
        if on[a] {
            reach(Branch::AxleFromWheels);
        } else if spec.drivetrain.diff.0[a] == DiffKind::None {
            reach(Branch::AxleUndriven);
        } else {
            reach(Branch::AxleSkipped);
            continue;
        }
        let s = half(spin.spin_speed.0[2 * a].0.wrapping_add(spin.spin_speed.0[2 * a + 1].0));
        axle_spin[a].0 = q12_mul(spec.drivetrain.inv_wheel_radius.0[a] as i32, s);
    }
    for w in 0..4 {
        let t23 = mul16_floor(last_car_dt, spin.spin_speed.0[w].0);
        let r = spec.drivetrain.inv_wheel_radius.0[w >> 1] as i32;
        let t25 = m12(t23.wrapping_mul(r) >> 12, 652);
        let y = s16((spin.spin_angle.0[w].0 as u16 as i32).wrapping_add(t25));
        if y >= 4096 {
            reach(Branch::AngleWrapDown);
        } else if y < 0 {
            reach(Branch::AngleWrapUp);
        }
        spin.spin_angle.0[w] = Ang4096(y.rem_euclid(4096) as i16);
    }
}

#[cfg(test)]
mod tests;
