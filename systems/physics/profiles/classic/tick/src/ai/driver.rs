//! GT2's AI driver (ovl0 `800384EC` and everything it calls), on typed data. One
//! call per AI-driven car per tick at stage A6 (T5): it reads last tick's motion and this tick's dt, slip directions
//! and wear ([`CarView`]), updates its own [`AiState`], and produces an [`AiCommand`]: the same controls a pad gives,
//! as a request the controls stage applies (Command pattern). The shift-timer bump of the speed
//! controller travels in the command (`shift_hold_ticks`).
//!
//! Exact against every AI call of the slice capture (gt2-fixtures `ai_classic`); ported from the formula checks'
//! Python model (`tools/physics/formula_checks/ai_model.py`, exact on 153,615 calls).

use crate::classic::ClassicTables;
use crate::commands::AiCommand;
use crate::components::car::{
    ClutchPhase, Contacts, ControlInput, Ground, Powertrain, RigidBody, Surroundings,
};
use crate::components::race::{AiLine, AiState, Recovery, SegmentMode};
use race::components::{CarRaceState, RaceState};
use crate::components::spec::CarSpec;
use crate::components::wheel::TireState;
use crate::ids::PerWheel;
use crate::input::one_speed_clutch;
use crate::resources::{AiClassRow, AiTable};
use race::resources::TickRate;
use classic_core::units::{Ang4096, Classic, ClockUnits, CourseDistanceQ, Dt1616, PedalQ12};

use super::lines::{AiLines, LineFallback, NodeKind, first_line};
use super::marks::{Branch, reach};
use classic_core::math::{
    angle_diff, div_shift, div32, isqrt6_or_zero, len2_approx, len3_approx, mul12_32, mul12_floor, q12_mul,
};

/// Everything of one car the AI reads (built by the runner from the world's columns).
#[derive(Clone, Copy)]
pub struct CarView<'a> {
    pub spec: &'a CarSpec<Classic>,
    pub body: &'a RigidBody<Classic>,
    pub powertrain: &'a Powertrain<Classic>,
    pub tires: &'a TireState<Classic>,
    pub contacts: &'a Contacts<Classic>,
    pub surroundings: &'a Surroundings<Classic>,
    pub ground: &'a Ground<Classic>,
    pub distance: CourseDistanceQ,
    /// This tick's dt (the rubber band's time scale applied).
    pub dt: Dt1616,
    /// Last tick's applied controls (the steering ramps from them).
    pub control: &'a ControlInput<Classic>,
    /// The entrant is an AI car (GT2 control type 2); a player's car is driven by the AI only when not racing.
    pub ai_controlled: bool,
    /// The race hold freezes the car (GT2 car+0x744).
    pub frozen: bool,
}

/// Everything outside the car the AI reads.
#[derive(Clone, Copy)]
pub struct AiContext<'a> {
    pub lines: &'a AiLines,
    pub fallback: &'a LineFallback,
    pub table: &'a AiTable,
    pub tables: &'a ClassicTables,
    pub clock: ClockUnits,
    /// The race hold's fields left (GT2 ctx+0x20, u16).
    pub hold_fields: u16,
    pub rate: TickRate,
    pub tire_wear_on: bool,
    /// A dirt course (no steering clamp at the limit).
    pub dirt_course: bool,
    /// Not GT2's: brake for the node after the next one too ([`super::recovery_fix::OwnAi::brake_two`]).
    pub brake_two: bool,
    /// The 1-speed box has GT2's own clutch rule (`Race::slow_cars`); off: the other boxes'.
    pub one_speed: bool,
}

/// The controls as the driver builds them (GT2 writes the car's fields as it goes and reads some back).
#[derive(Clone, Copy, Debug)]
struct Out {
    steer: i32,
    throttle: i32,
    brake: i32,
    clutch: i32,
    engine: i32,
    brake_demand: i32,
    shift_ticks: u8,
    reverse: bool,
}

#[inline]
fn w16(v: i32) -> i32 {
    v as i16 as i32
}

impl Out {
    fn set_brakes(&mut self, v: i32) {
        self.brake_demand = w16(v);
    }
}

/// One car's AI state and race state (both the `Ai` system's).
pub struct AiCar<'a> {
    pub state: &'a mut AiState<Classic>,
    pub race: &'a mut CarRaceState,
}

fn row<'a>(cx: &AiContext<'a>, v: &CarView) -> &'a AiClassRow {
    &cx.table.classes[v.spec.ai.drive_class as usize]
}

/// Sum of the four tires' wear grip factors (u16, wrapped to s16 by the reads that use it).
fn wear_sum(v: &CarView) -> i32 {
    v.tires.wear_grip.0.iter().map(|g| g.0 as u16 as i32).sum()
}

// ------------------------------------------------------------------------------------------------ line state

/// `800358F4`: the target speed of node `j` of the car's line from its radius, the car's lateral grip on its
/// surface (and its wear), the bank and the AI table; at most the top speed estimate, at least 20 km/h.
pub fn corner_speed(v: &CarView, cx: &AiContext, line: AiLine, j: usize) -> i32 {
    let nd = cx.lines.get(line).expect("line").node(j);
    let t_ = cx.tables;
    let r = nd.radius;
    let mut a = (v.spec.surface_grip.grip[nd.surface as u8 as usize & 7] as i16 as i32)
        .wrapping_mul(v.spec.ai.lateral_grip)
        >> 8;
    if nd.surface < 0 || nd.surface > 7 {
        reach(Branch::SurfaceOutOfRange);
    }
    if cx.tire_wear_on && !v.ground.in_pit_lane {
        reach(Branch::CornerSpeedWorn);
        a = ((w16(wear_sum(v)) >> 2).wrapping_mul(a)) >> 12;
    }
    let t = if r >= 0 {
        let t = mul12_floor(r, a);
        let b = nd.bank;
        if b < 0 {
            reach(Branch::BankedLeft);
            (((t as i64) << 12) / (t_.sin(b) + 4096) as i64) as i32
        } else {
            t
        }
    } else {
        let t = mul12_floor(-r, a);
        let b = nd.bank;
        if b > 0 {
            reach(Branch::BankedRight);
            (((t as i64) << 12) / (4096 - t_.sin(b)) as i64) as i32
        } else {
            t
        }
    };
    let ai = row(cx, v);
    let mut s = mul12_floor(ai.corner_gain.0, isqrt6_or_zero(t)) + ai.corner_offset.0;
    // GT3-SPEC-AI: the node's own speed hint (GT3 Revisited ai.md 4.2: added before the clamp)
    if let Some(h) = &cx.lines.hints {
        s += h.speed_add(line, j);
    }
    let top = v.spec.ai.top_speed_estimate.0;
    if top >= s {
        if s < 22760 {
            reach(Branch::CornerSpeedFloor);
            22760
        } else {
            s
        }
    } else {
        reach(Branch::CornerSpeedTop);
        top
    }
}

/// `80035B14`: at a node, this segment's mode and speed become the next node's; the next node's kind and target
/// speed are read.
fn node_advance(v: &CarView, cx: &AiContext, st: &mut AiState<Classic>) {
    let l = cx.lines.get(st.line).expect("line");
    let n = l.count;
    st.mode = SegmentMode::from_kind(st.next_kind);
    st.speed_here = st.speed_next;
    let i = st.next_node as usize;
    st.next_kind = if i != n { l.node(i).kind } else { l.node(n - 1).kind };
    match st.next_kind.code() {
        0 => st.speed_next = v.spec.ai.top_speed_estimate,
        1 | 2 => {
            let j = if i != n { i } else { i - 1 };
            st.speed_next.0 = corner_speed(v, cx, st.line, j);
        }
        _ => reach(Branch::NodeKindOther),
    }
}

/// `800362EC`: on a (new) line, find the next node by course distance, then as [`node_advance`].
pub fn line_reset(v: &CarView, cx: &AiContext, st: &mut AiState<Classic>) {
    let l = cx.lines.get(st.line).expect("line");
    let n = l.count;
    let d = v.distance.0;
    st.next_node = (0..n).find(|&i| d < l.nodes[i].distance.0).unwrap_or(n) as u8;
    let mut j = st.next_node as usize + n - 1;
    while j >= n {
        j -= n;
    }
    st.next_kind = l.node(j).kind;
    if st.next_kind.code() == 0 {
        st.speed_next = v.spec.ai.top_speed_estimate;
    } else {
        st.speed_next.0 = corner_speed(v, cx, st.line, j);
    }
    node_advance(v, cx, st);
}

/// `80036758`: switch to `line` and reset on it.
pub fn switch_line(v: &CarView, cx: &AiContext, st: &mut AiState<Classic>, line: AiLine) {
    reach(match (st.line, line) {
        (_, AiLine::Main) => Branch::SwitchToMain,
        (_, AiLine::Passing1 | AiLine::Passing2) => Branch::SwitchToPassing,
        (_, AiLine::PitLine | AiLine::PitLane) => Branch::SwitchToPit,
        _ => Branch::SwitchOther,
    });
    st.line = line;
    line_reset(v, cx, st);
}

// ------------------------------------------------------------------------------------------------ the driver

/// `80037610`: the steering toward `target` by the car's steering rate x dt per call.
fn steer_ramp(v: &CarView, o: &mut Out, target: i32) {
    let step = (v.spec.steering.analog_rate.0 as i32).wrapping_mul(v.dt.0) >> 16;
    let s = o.steer;
    if s < target {
        o.steer = w16(s + step);
        if target < o.steer {
            o.steer = target;
        }
    } else if target < s {
        o.steer = w16(s - step);
        if o.steer < target {
            o.steer = target;
        }
    }
}

/// `80037794`: steering back to the middle, no pedals.
fn clear_controls(v: &CarView, o: &mut Out) {
    steer_ramp(v, o, 0);
    o.throttle = 0;
    o.brake = 0;
    o.engine = 0;
    o.set_brakes(0);
}

/// `80037298`: the grid / pit hold: rev the engine with hysteresis, rev-match in the last `rate x 2 / 5` ticks.
fn start_hold(v: &CarView, cx: &AiContext, st: &mut AiState<Classic>, o: &mut Out, left: i32) {
    o.clutch = 0;
    let rpm = v.powertrain.rpm.0 as i16 as i32;
    let red = v.spec.drivetrain.shift_rpm.0 as u16 as i32;
    let lim = v.spec.engine.rev_limit.0 as u16 as i32;
    if div32((cx.rate.0 as i32) << 1, 5) >= left {
        reach(Branch::HoldRevMatch);
        let t = w16(2560 - div32((rpm - red) << 13, lim));
        o.throttle = t.clamp(0, 4096);
    } else {
        if !st.grid_rev {
            if rpm < (red << 1) - lim {
                st.grid_rev = true;
            }
        } else if rpm >= (lim + red) >> 1 {
            st.grid_rev = false;
        }
        o.throttle = if st.grid_rev { 4096 } else { 0 };
    }
    o.brake = 0;
    o.engine = o.throttle;
    o.set_brakes(0);
    o.steer = 0;
}

/// `80035820`: the lookahead (course distance) from the speed.
fn lookahead(ai: &AiClassRow, speed: i32) -> i32 {
    if speed <= 0 {
        return ai.lookahead_min.0;
    }
    let t = mul12_floor(ai.lookahead_speed_scale, speed);
    if t < 0x1000 {
        ai.lookahead_min.0 + mul12_floor(t, ai.lookahead_max.0 - ai.lookahead_min.0)
    } else {
        ai.lookahead_max.0
    }
}

/// `800374E4`: the line point at distance + lookahead, pushed out 1 m at a time (10 tries) until 5 m away.
fn target_point(v: &CarView, cx: &AiContext, st: &AiState<Classic>, la: i32) -> (i32, i32) {
    let (mut s1, mut dx, mut dz) = (la, 0, 0);
    let mut pt: Option<(i32, i32)> = None;
    for k in 0..10 {
        let p = v.distance.0.wrapping_add(s1);
        let q = if st.line == AiLine::PitLane {
            cx.lines.pit_point(p)
        } else {
            cx.lines.point(cx.tables, st.line, st.next_node as usize, p)
        };
        match q {
            Some(q) => pt = Some(q),
            // GT2 keeps the stack's last point (never seen: the slice's fixture never misses)
            None => reach(Branch::TargetPointMiss),
        }
        let (px, pz) = pt.unwrap_or((v.body.position.x.0, v.body.position.y.0));
        dx = px - v.body.position.x.0;
        dz = pz - v.body.position.y.0;
        if len2_approx(dx, dz) >= 20480 {
            break;
        }
        if k < 9 {
            reach(Branch::TargetPointPushed);
            s1 += 0x10000;
        }
    }
    (dx, dz)
}

/// The distance (Q12 m) the car needs to slow to `target` by node `j` of its line (`800363E8`'s middle).
fn braking_distance(v: &CarView, cx: &AiContext, ai: &AiClassRow, line: AiLine, j: usize, target: i32) -> i32 {
    let nd = cx.lines.get(line).expect("line").node(j);
    let (sp, vt) = (v.body.speed.0, target);
    let a = mul12_floor(sp + vt, sp - vt);
    let mut g = if !cx.tire_wear_on || v.ground.in_pit_lane {
        (v.spec.ai.inv_decel as i32) >> 1
    } else {
        (w16(wear_sum(v)).wrapping_mul(v.spec.ai.inv_decel as i32)) >> 15
    };
    g = (g * (v.spec.surface_grip.inverse[nd.surface as u8 as usize & 7] as i16 as i32)) >> 8;
    g = g.max(v.spec.ai.brake_decel_term);
    let mut need = mul12_floor(a, ((4096 - cx.tables.sin(nd.pitch)) * g) >> 12);
    // GT3-SPEC-AI: the node's brake hint, then a driver set's factor below 1 (GT3 Revisited ai.md 4.3: both scale
    // the braking distance before the traffic term)
    if let Some(h) = &cx.lines.hints {
        need = ((need as i64 * h.brake_q12(line, j) as i64) >> 12) as i32;
        if h.brake_factor_below_one && ai.brake_margin.0 < 4096 {
            need = ((need as i64 * ai.brake_margin.0 as i64) >> 12) as i32;
        }
    }
    need
}

/// Not GT2's ([`AiContext::brake_two`]): the target speed of the node after the next one, when it is time to brake for
/// it already (GT2 looks at the next node only, so a tight bend close behind a shallow one comes too late).
fn second_node(v: &CarView, cx: &AiContext, st: &AiState<Classic>) -> Option<i32> {
    if !cx.brake_two || matches!(st.line, AiLine::PitLine | AiLine::PitLane) {
        return None;
    }
    let l = cx.lines.get(st.line)?;
    let n = l.count;
    if n < 3 {
        return None;
    }
    let (i, j) = (usize::from(st.next_node) % n, (usize::from(st.next_node) + 1) % n);
    if !matches!(l.node(j).kind.code(), 1 | 2) {
        return None;
    }
    let target = corner_speed(v, cx, st.line, j);
    if target >= v.body.speed.0 {
        return None;
    }
    let to_next = len2_approx(l.node(i).x.0 - v.body.position.x.0, l.node(i).z.0 - v.body.position.y.0);
    let lap = i64::from(cx.lines.course_length.0).max(1);
    let on = (i64::from(l.node(j).distance.0) - i64::from(l.node(i).distance.0)).rem_euclid(lap) >> 4;
    let need = braking_distance(v, cx, row(cx, v), st.line, j, target);
    (i64::from(need) >= i64::from(to_next) + on).then_some(target)
}

/// `800363E8`: the node bookkeeping, then the throttle factor (Q12) and the braking flag (0 none, 1 near the brake
/// point margin, 2 braking).
fn line_speed(v: &CarView, cx: &AiContext, st: &mut AiState<Classic>) -> (i32, u8) {
    let (mut brk, mut r) = (0u8, 4096);
    if st.line == AiLine::PitLane {
        return (r, brk);
    }
    let l = cx.lines.get(st.line).expect("line");
    let n = l.count;
    let i = st.next_node as usize;
    if i == n && v.distance.0 < cx.lines.half_length() {
        reach(Branch::NodeWrapAtLapLine);
        st.next_node = 0;
        node_advance(v, cx, st);
    } else if i < n && v.distance.0 >= l.nodes[i].distance.0 {
        st.next_node += 1;
        node_advance(v, cx, st);
    }
    let ai = row(cx, v);
    if matches!(st.mode, SegmentMode::Braking | SegmentMode::BrakingInArc) {
        brk = 2;
    } else if st.next_kind.code() != 0 && st.speed_next.0 < v.body.speed.0 {
        let nd = l.node(st.next_node as usize);
        let mut need = braking_distance(v, cx, ai, st.line, st.next_node as usize, st.speed_next.0);
        let alert = v.surroundings.closing_alert as i32;
        if alert != 0 {
            need += ((alert * 5) << 14) >> 12;
        }
        let dist = len2_approx(nd.x.0 - v.body.position.x.0, nd.z.0 - v.body.position.y.0);
        if need >= dist {
            reach(Branch::BrakePoint);
            st.mode = if st.mode != SegmentMode::Straight {
                SegmentMode::BrakingInArc
            } else {
                SegmentMode::Braking
            };
            brk = 2;
        } else if ai.brake_margin.0 >= 4097 {
            reach(Branch::BrakeMargin);
            let m = mul12_floor(need, ai.brake_margin.0 - 4096);
            let gap = dist - need;
            if gap < m + 0x32000 {
                brk = 1;
            }
            if gap < m {
                r = div_shift(gap, m, 0);
            }
        }
    }
    if st.line != AiLine::PitLine {
        r = r.wrapping_mul(ai.throttle_cap.0) >> 12;
    }
    (r, brk)
}

/// `80037440` + `800373CC`: throttle = 0.75 + gain x (speed - target + 2 km/h), clamped; full brakes at 0. A
/// partial throttle holds the automatic gearbox one more tick (the shift timer bump, in the command).
fn speed_control(v: &CarView, o: &mut Out, target: i32, gain: i32) {
    let sp = v.body.speed.0;
    let x = (sp - (target - 0x8E4)).clamp(-0x2C74, 0x2C74);
    let t = (0xC00 + mul12_32(gain, x)).clamp(0, 0x1000);
    o.engine = t;
    if t == 0 && target < sp {
        o.set_brakes(0x1000);
    }
    if t != 0x1000 && t != 0 {
        o.shift_ticks = o.shift_ticks.wrapping_add(1);
    }
}

/// `80037684`: steer toward `s`, brake to a stop, then park (race state 7).
fn finish_stop(v: &CarView, car: &mut AiCar, o: &mut Out, s: i32) {
    steer_ramp(v, o, s);
    o.throttle = 0;
    o.engine = 0;
    let b = v.body;
    let yr = b.yaw_rate.0;
    let (pitch, roll) = (b.roll_rate.0 as i16 as i32, b.pitch_rate.0 as i16 as i32);
    let t9 = len3_approx(b.velocity.x.0, b.velocity.y.0, b.velocity.z.0);
    let t10 = len3_approx(
        (yr + if yr < 0 { 127 } else { 0 }) >> 7,
        (pitch + if pitch < 0 { 15 } else { 0 }) >> 4,
        (roll + if roll < 0 { 15 } else { 0 }) >> 4,
    );
    if t9 < 284 && t10 < 34 {
        reach(Branch::Parked);
        o.brake = 0;
        o.set_brakes(0);
        car.race.state = RaceState::Parked;
    } else {
        o.brake = 4096;
        o.set_brakes(4096);
    }
}

/// `800377E0`: the line follower.
fn follow(
    v: &CarView,
    cx: &AiContext,
    car: &mut AiCar,
    o: &mut Out,
    mut fix: Option<super::recovery_fix::Helpers>,
) {
    let t_ = cx.tables;
    if car.race.state == RaceState::Stop {
        reach(Branch::StopState);
        finish_stop(v, car, o, 0);
        return;
    }
    let (mut s3, mut s6, mut fp, mut s0) = (0i32, 0i32, 0i32, 0i32);
    let ai = row(cx, v);
    let (t6, mut brk) = line_speed(v, cx, car.state);
    let st = &mut *car.state;
    reach(match car.race.state {
        RaceState::Racing => Branch::StateRacing,
        RaceState::CoolDown => Branch::StateCoolDown,
        RaceState::PitEntry | RaceState::PitLane | RaceState::PitExit => Branch::StatePit,
        _ => Branch::StateOther,
    });
    if st.mode == SegmentMode::Straight && cx.clock.0 < 9000 {
        reach(Branch::Launch);
        s3 = 1;
    } else {
        let h = v.body.heading.0 as i32;
        let (fx, fz) = (-t_.sin(h), t_.cos(h));
        let race = car.race.state;
        let la = if race == RaceState::PitLane {
            0x50000
        } else if race == RaceState::PitExit && st.pit_slow {
            0x140000
        } else if st.recovery.code() >= 3 {
            if st.recovery.code() == 3 { 0xA0000 } else { 0x280000 }
        } else {
            let far = lookahead(ai, v.body.speed.0);
            // (an imported course's way into the pits: 10 m and 0.1 m for each km/h, or the car cuts its bends by more
            // than the lane is wide. GT2's own lanes have no hint)
            let near = race == RaceState::PitEntry && cx.lines.hints.as_ref().is_some_and(|h| h.narrow_lane);
            let most = cx.lines.hints.as_ref().map_or(0, |h| i32::from(h.way_in_look_m)) << 16;
            let by_speed = 0xA0000 + v.body.speed.0.max(0) * 6;
            match (near, most) {
                (false, _) => far,
                (true, 0) => far.min(by_speed),
                (true, _) => far.min(by_speed).min(most),
            }
        };
        let (dx, dz) = target_point(v, cx, st, la);
        let tgt = t_.atan2s(-dx, dz);
        let err = angle_diff(tgt, v.body.heading.0 as i32);
        let aerr = err.abs();
        let (wr, sp) = (v.contacts.wall_result, v.body.speed.0);
        match st.recovery.code() {
            3 => {
                if aerr < 113 {
                    st.recovery = if 34140 < sp {
                        Recovery::Normal
                    } else {
                        Recovery::Recover
                    };
                } else if wr & 12 != 0 {
                    st.recovery = Recovery::Recover;
                } else if let Some(h) = fix.as_mut().filter(|h| h.way_ahead) {
                    // not GT2's (recovery_fix.rs): E, done once its way has been ahead for half a second
                    if h.car.way_ahead(h.dt, aerr, wr, sp) {
                        st.recovery = Recovery::Recover;
                    }
                }
            }
            4 => {
                if aerr < 455 && sp > 34140 {
                    st.recovery = Recovery::Normal;
                } else if wr & 3 != 0 && (wr == 3 || aerr >= 683) {
                    st.recovery = Recovery::Reverse;
                }
            }
            _ => {
                if aerr < 911 {
                    if wr == 3 {
                        st.recovery = Recovery::Reverse;
                    }
                } else {
                    st.recovery = Recovery::Recover;
                }
            }
        }
        if let Some(h) = fix.as_mut().filter(|_| st.recovery != Recovery::Reverse) {
            h.car.way_s = 0.0;
        }
        reach(match st.recovery {
            Recovery::Normal => Branch::RecoveryNormal,
            Recovery::Reverse => Branch::RecoveryReverse,
            _ => Branch::RecoveryRecover,
        });
        let s4 = if sp >= 2277 {
            1
        } else if sp < -2276 {
            -1
        } else {
            0
        };
        let mut thr = 682;
        if st.recovery == Recovery::Reverse {
            if sp >= 0 {
                thr = 113;
            } else if sp > -34140 {
                thr = 113 - div32(568 * sp, 34140);
            }
        }
        if aerr < thr {
            if sp < -2275 {
                s6 = 1;
            } else {
                s3 = 1;
            }
        } else if sp >= 2277 {
            s6 = 1;
        } else {
            s3 = -1;
        }
        reach(if s3 == 1 {
            Branch::Drive
        } else if s3 == -1 {
            Branch::Reverse
        } else if s6 != 0 {
            Branch::BrakeToStop
        } else {
            Branch::Coast
        });
        // AI-FIX (modern's `ai_recovery` only; recovery_fix.rs): B, state 4's rear-wall exit (a three-point turn);
        // D, the recovery states steer at a crawl too
        if let Some(super::recovery_fix::Helpers { car: f, dt, .. }) = fix.filter(|h| h.recovery) {
            let forward = if race == RaceState::Racing {
                f.rear_exit(dt, st.recovery.code(), s3, wr, sp)
            } else {
                f.idle();
                false
            };
            if forward {
                s3 = 1;
                s6 = 0;
            }
            if s4 == 0 && (forward || st.recovery.code() != 0) {
                s0 = super::recovery_fix::crawl_steer(err, s3);
            }
        }
        if s4 != 0 {
            if s3 != 1 {
                reach(Branch::SteerNotDriving);
                s0 = if err < -227 {
                    -341
                } else if err >= 228 {
                    341
                } else {
                    mul12_32(err, 6153)
                };
            } else {
                // pure pursuit: the yaw rate that reaches the point, through a one-sided yaw-rate controller
                let lv = (((dx as i64) * dx as i64 + (dz as i64) * dz as i64) >> 12) as i32;
                let (vx, vz) = (v.body.velocity.x.0, v.body.velocity.y.0);
                let vm = isqrt6_or_zero((((vx as i64) * vx as i64 + (vz as i64) * vz as i64) >> 12) as i32);
                let (ra1, ra0) = if vm < 5690 {
                    reach(Branch::PursuitSlowHeading);
                    (fx, fz)
                } else {
                    let a = t_.atan2s(-vx, vz);
                    (-t_.sin(a), t_.cos(a))
                };
                let mut cr = ra0.wrapping_mul(dx).wrapping_add((-ra1).wrapping_mul(dz));
                if cr < 0 {
                    cr = cr.wrapping_add(4095);
                }
                let lat = cr >> 12;
                // MIPS-like i64 division (lv 0, the target point on the car, gives -1 or 1: course sweep, lagunareverse)
                let t49 = classic_core::math::div64(vm as i64 * lat as i64, lv as i64) as i32;
                let t50 = q12_mul(t49, 1304);
                let want = if sp >= 0 { -t50 } else { t50 };
                let yr = v.body.yaw_rate.0;
                let yr = if yr < 0 { -((-yr) >> 7) } else { yr >> 7 };
                let mut s03 = 0;
                let mx = v.spec.steering.limit.0 as i32;
                if want > 0 {
                    if yr < want {
                        s03 = mul12_32(want - yr, ai.steering_gain.0);
                        if mx < s03 {
                            reach(Branch::SteerLimit);
                            fp = div32(s03 << 12, mx);
                            if !cx.dirt_course {
                                s03 = mx;
                            }
                        }
                    }
                } else if want < 0 && want < yr {
                    let a1 = (yr - want).wrapping_mul(ai.steering_gain.0) >> 12;
                    s03 = -a1;
                    if -a1 < -mx {
                        reach(Branch::SteerLimit);
                        fp = div32(a1 << 12, mx);
                        if !cx.dirt_course {
                            s03 = -mx;
                        }
                    }
                }
                let sm = v.tires.slip_direction.0[0].0 as i32 + v.tires.slip_direction.0[1].0 as i32;
                s0 = (s03 + ((sm + (sm < 0) as i32) >> 1)).clamp(-512, 512);
            }
            if s4 == -1 {
                reach(Branch::SteerBackward);
                s0 = -s0;
            }
        }
    }
    let race = car.race.state;
    if race == RaceState::FinishStop {
        reach(Branch::FinishStop);
        finish_stop(v, car, o, s0);
        return;
    }
    let st = &mut *car.state;
    if v.ai_controlled || race != RaceState::Racing {
        steer_ramp(v, o, s0);
    }
    o.engine = 0;
    o.set_brakes(0);
    o.throttle = 0;
    o.brake = 0;
    if s3 == 1 {
        let (mut st2, vt2, vt, mode);
        st.pit_slow = false;
        st2 = false;
        match st.line {
            AiLine::PitLane => {
                reach(Branch::LinePitLane);
                vt2 = 22760;
                vt = 22760;
                mode = SegmentMode::Braking;
                st.pit_slow = true;
            }
            AiLine::PitLine => {
                let len = cx.lines.course_length.0;
                let mut d = v.distance.0;
                if d < cx.lines.half_length() {
                    d += len;
                }
                let pl = cx.lines.get(AiLine::PitLane).expect("pit lane");
                let p = &pl.nodes;
                if d < p[1].distance.0 {
                    reach(Branch::PitLineApproach);
                    vt2 = st.speed_here.0.min(0x1C56C);
                    vt = st.speed_next.0.min(0x1C56C);
                    mode = st.mode;
                } else if d < p[2].distance.0 {
                    reach(Branch::PitLineEntry);
                    vt2 = 0x15F2E;
                    vt = 0x15F2E;
                    mode = SegmentMode::Braking;
                } else if d < p[pl.count - 3].distance.0 {
                    reach(Branch::PitLineSlow);
                    // (an imported course's boxes: 60 km/h for the last 60 m before the car's own, where 79 makes a
                    // strong car spin in the 25 m it has to turn in and stop. GT2's own lanes have no hint)
                    let near = car.race.state == RaceState::PitEntry
                        && cx.lines.hints.as_ref().is_some_and(|h| h.narrow_lane)
                        && p.get(usize::from(car.race.pit_box_node)).is_some_and(|b| b.distance.0 - d < 60 << 16);
                    vt2 = if near { 68267 } else { 0x15F2E };
                    vt = vt2;
                    mode = SegmentMode::Arc1;
                    st.pit_slow = true;
                } else {
                    reach(Branch::PitLineExit);
                    st2 = true;
                    vt2 = st.speed_here.0;
                    vt = st.speed_next.0;
                    mode = st.mode;
                }
            }
            _ => {
                st2 = true;
                vt2 = st.speed_here.0;
                vt = st.speed_next.0;
                mode = st.mode;
            }
        }
        reach(match st.line {
            AiLine::Main => Branch::OnMainLine,
            AiLine::Passing1 | AiLine::Passing2 => Branch::OnPassingLine,
            _ => Branch::OnOtherLine,
        });
        match mode {
            SegmentMode::Straight => {
                reach(Branch::ModeStraight);
                o.engine = 4096;
            }
            SegmentMode::Arc1 | SegmentMode::Arc2 => {
                reach(Branch::ModeArc);
                speed_control(v, o, vt2, -2048);
                if brk == 0 {
                    brk = if o.engine != 4096 {
                        5
                    } else if mode == SegmentMode::Arc1 {
                        4
                    } else {
                        3
                    };
                }
            }
            SegmentMode::Braking => {
                reach(Branch::ModeBraking);
                speed_control(v, o, vt, -8192);
            }
            SegmentMode::BrakingInArc => {
                reach(Branch::ModeBrakingInArc);
                speed_control(v, o, vt, -4096);
            }
            SegmentMode::Other(_) => reach(Branch::ModeOther),
        }
        if let Some(target) = second_node(v, cx, st) {
            let was = *o;
            speed_control(v, o, target, if st.mode == SegmentMode::Straight { -8192 } else { -4096 });
            o.engine = o.engine.min(was.engine);
            o.brake_demand = o.brake_demand.max(was.brake_demand);
            brk = 2;
        }
        o.engine = w16(t6.wrapping_mul(o.engine) >> 12);
        let p: [i32; 8] = v.surroundings.proximity.map(|z| z as i32);
        let d = v.distance.0;
        if st.line != AiLine::PitLine {
            if brk > 0 && (brk < 3 || brk == 5) {
                st2 = false;
            }
            if st2 {
                let alert = v.surroundings.closing_alert as i32;
                let mut done = false;
                if alert != 0 {
                    let k = st.line;
                    let hint = st.next_node as usize;
                    let a = if p[1] == 0 { cx.lines.pass_a(k, hint, d) } else { None };
                    let b = if p[2] == 0 { cx.lines.pass_b(k, hint, d) } else { None };
                    #[derive(PartialEq)]
                    enum Go {
                        A,
                        B,
                        L137,
                        L140,
                    }
                    let mut go = match st.next_kind {
                        NodeKind::Arc1 => Some(if a.is_some() { Go::A } else { Go::L137 }),
                        NodeKind::Arc2 if b.is_some() => Some(Go::B),
                        _ => None,
                    }
                    .unwrap_or(if a.is_none() || brk == 3 { Go::L137 } else { Go::A });
                    if go == Go::L137 {
                        go = if b.is_none() || brk == 4 { Go::L140 } else { Go::B };
                    }
                    let to = match go {
                        Go::A => a,
                        Go::B => b,
                        _ => None,
                    };
                    if let Some(line) = to {
                        reach(Branch::PassingSwitch);
                        switch_line(v, cx, st, line);
                        done = true;
                    }
                    reach(match alert {
                        1024 => Branch::Alert1024,
                        2048 => Branch::Alert2048,
                        4096 => Branch::Alert4096,
                        _ => Branch::AlertOther,
                    });
                }
                if !done {
                    if alert != 0 {
                        reach(Branch::AlertLift);
                    }
                    o.engine = w16((4096 - alert).wrapping_mul(o.engine) >> 12);
                    if p[0] + p[1] + p[2] + p[3] + p[4] == 0 {
                        let r = if st.line == AiLine::Main {
                            None
                        } else {
                            first_line(cx.lines, cx.fallback, 6)
                        };
                        if let Some(line) = r {
                            reach(Branch::BackToMain);
                            switch_line(v, cx, st, line);
                        }
                    } else if (p[3] != 0 || p[4] != 0) && !(p[3] != 0 && p[4] != 0) {
                        let k = st.line;
                        let hint = st.next_node as usize;
                        let mut r = None;
                        if p[3] != 0 && brk != 4 {
                            r = cx.lines.pass_b(k, hint, d);
                        }
                        if r.is_none() && p[4] != 0 && brk != 3 {
                            r = cx.lines.pass_a(k, hint, d);
                        }
                        if let Some(line) = r {
                            reach(Branch::AwayFromSide);
                            switch_line(v, cx, st, line);
                        }
                    }
                }
            }
        } else if (p[3] != 0 && p[1] != 0) || (p[4] != 0 && p[2] != 0) {
            reach(Branch::PitEntryHalve);
            let t = o.engine;
            o.engine = (t + (t < 0) as i32) >> 1;
        }
        o.throttle = o.engine as u16 as i16 as i32;
        o.brake = o.brake_demand;
        if v.ai_controlled || race != RaceState::Racing {
            o.reverse = false;
        }
    } else {
        if s3 == -1 {
            o.reverse = true;
            o.engine = 4096;
        } else {
            o.reverse = false;
            o.engine = 0;
        }
        o.set_brakes(s6 << 12);
        o.throttle = o.engine;
        o.brake = o.brake_demand;
    }
    if fp != 0 && v.powertrain.gear >= 2 {
        reach(Branch::SteerLimitLift);
        let k = fp - 4096;
        let f = (4096 - ((ai.over_limit_throttle_cut.0 * k) >> 12)).max(0);
        let t = o.engine;
        o.engine = w16((f * t) >> 12);
        o.throttle = w16((f * t) >> 12);
        let hh = w16((o.brake_demand as u16 as i32) + ((ai.over_limit_brake_add.0 * k) >> 12)).min(4096);
        o.set_brakes(hh);
        o.brake = hh;
    }
}

/// `800384EC`: one AI call (one car, one tick): the command, and the AI's own state updated.
pub fn drive(v: &CarView, cx: &AiContext, car: &mut AiCar) -> AiCommand<Classic> {
    drive_with(v, cx, car, None)
}

/// [`drive`] with AI-FIX's helpers (modern's `ai_recovery`: the car's [`super::recovery_fix::FixCar`] and this AI
/// step's length in seconds); `None` is GT2's driver as it is.
pub fn drive_with(
    v: &CarView,
    cx: &AiContext,
    car: &mut AiCar,
    fix: Option<super::recovery_fix::Helpers>,
) -> AiCommand<Classic> {
    let c = v.control;
    let mut o = Out {
        steer: c.steer.0 as i32,
        throttle: c.throttle.0 as i32,
        brake: c.brake.0 as i32,
        clutch: c.clutch_request.0 as i32,
        engine: c.engine_throttle_request.0 as i32,
        brake_demand: c.brake_demand_request.0[0].0 as i32,
        shift_ticks: 0,
        reverse: false,
    };
    if v.spec.drivetrain.gear_count == 1 {
        // (no capture drives one with the AI)
        reach(Branch::OneSpeedBox);
    }
    if v.frozen {
        reach(Branch::HoldGrid);
        start_hold(v, cx, car.state, &mut o, cx.hold_fields as i32 - cx.rate.0 as i32);
    } else if car.race.pit_timer != 0 {
        reach(Branch::HoldPitTimer);
        start_hold(v, cx, car.state, &mut o, car.race.pit_timer as i32);
    } else if car.race.state == RaceState::Parked {
        reach(Branch::ParkedControls);
        o.clutch = 0;
        clear_controls(v, &mut o);
    } else {
        let rpm = v.powertrain.rpm.0 as i16 as i32;
        o.clutch = if cx.one_speed && v.spec.drivetrain.gear_count == 1 {
            // 8002F978, on the brake as it was left. (GT2 then skips the line when the request is off; a car that has braked
            // to a stop would keep its brake on and stand for good, so here it goes on following it)
            one_speed_clutch(v.powertrain.clutch, o.brake, v.body.speed.0)
        } else if v.powertrain.clutch == ClutchPhase::Declutched {
            reach(Branch::ClutchBeforeLaunch);
            if div32((v.spec.drivetrain.shift_rpm.0 as u16 as i32) * 3, 4) < rpm {
                4096
            } else {
                0
            }
        } else if rpm < v.spec.engine.idle.0 as u16 as i32 {
            reach(Branch::ClutchStall);
            0
        } else {
            4096
        };
        follow(v, cx, car, &mut o, fix);
    }
    let p = |x: i32| PedalQ12(x as i16);
    AiCommand {
        steer: Ang4096(o.steer as i16),
        throttle: p(o.throttle),
        brake: p(o.brake),
        clutch_request: p(o.clutch),
        engine_throttle: p(o.engine),
        brake_demand: PerWheel([p(o.brake_demand); 4]),
        reverse: o.reverse,
        shift_hold_ticks: o.shift_ticks,
    }
}

#[cfg(test)]
mod tests;
