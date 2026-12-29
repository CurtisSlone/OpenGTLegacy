//! The pad path's classic rules: the 5-byte [`PadCommand`] (the
//! replay stream's record, `80013C90` from the logical pad), its expansion to the 12-byte [`InputRecord`], and the
//! player controls of the controls stage (T5): the steering display `8003DFCC`, `8002FAC4` (speed-sensitive
//! steering limits, the digital spring or the analog follow, the pedal ramps, the reverse and shift requests) and
//! the clutch request (`8002F8D8`; the 1-speed box's `8002F978` / `8002FA0C`).
//!
//! The record is the boundary: a pad, a replay stream and a ghost stream all give a [`PadCommand`];
//! nothing here knows the source.

use classic_core::math::{mul12_32 as m12, mul16_32 as m16};

use crate::components::car::{ClutchPhase, ControlInput, GearRequest, Powertrain, RigidBody, SteeringState};
use race::components::{CarRaceState, RaceState};
use crate::components::spec::CarSpec;
use crate::components::wheel::TireState;
use crate::ids::PerWheel;
use crate::physics::classic::curves::lookup16;
use crate::resources::{PedalRamps, SteeringConstants};
use classic_core::units::{Ang4096, Classic, PedalQ12, Q12};

pub mod marks {
    crate::branch_marks! {
        system = "input";
        DigitalSteer = Fixture, "record: digital steering";
        AnalogSteer = NoFixture, "record: analog steering (steering byte)";
        AnalogThrottle = NoFixture, "record: analog throttle (16 steps)";
        AnalogBrake = NoFixture, "record: analog brake (16 steps)";
        LimitsCurve = Fixture, "steering limits: below 30 km/h or inside the curve's limit (curve value)";
        LimitsSlipLeft = Fixture, "steering limits: slip direction > 0 (left limit from the front slip)";
        LimitsSlipRight = Fixture, "steering limits: slip direction < 0 (right limit from the front slip)";
        LimitsSlipZero = NoFixture, "steering limits: slip direction 0 (limits kept)";
        LimitMaxAngle = NoFixture, "steering limits: the front slip capped at the maximum angle";
        SpringReached = Fixture, "digital steering: the target reached (speed 0)";
        SpringMoving = Fixture, "digital steering: moving";
        AnalogCurve = NoFixture, "analog steering: the curve button held";
        AnalogFollow = NoFixture, "analog steering: follow";
        LockFraction = Fixture, "lock fraction: computed";
        LockFractionClamped = Fixture, "lock fraction: clamped";
        DigitalThrottle = Fixture, "throttle: digital ramp";
        ReverseRequest = NoFixture, "reverse request";
        ReverseAndShift = NoFixture, "reverse and shift requested together";
        PitTimerHold = NoFixture, "the pit timer cancels the shift request";
        ClutchHeld = Fixture, "clutch request: held / pit timer / parked / handbrake declutch (0)";
        ClutchBeforeLaunch = Fixture, "clutch request: before the launch";
        ClutchStall = NoFixture, "clutch request: rpm below idle (0)";
        ClutchEngaged = Fixture, "clutch request: engaged";
        OneSpeed = NoFixture, "1-speed box: clutch request and creep";
        TwoSpeedCreep = NoFixture, "2-speed box: throttle creep";
    }
}
use marks::{Branch, reach};

/// The 5-byte input record: flags (1 steer, 2 throttle, 4 brake analog; 8 curve), the logical
/// buttons 0..7, the steering byte (128 center), the throttle and brake steps (channel >> 4).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PadCommand {
    pub flags: u8,
    pub buttons: u8,
    pub steer: u8,
    pub throttle_step: u8,
    pub brake_step: u8,
}

impl From<&ovol::models::records::gt2_classic::PadInput> for PadCommand {
    /// A stored demo tick (the record's bytes are the command's).
    fn from(p: &ovol::models::records::gt2_classic::PadInput) -> Self {
        PadCommand {
            flags: p.flags,
            buttons: p.buttons,
            steer: p.steer,
            throttle_step: p.throttle_step,
            brake_step: p.brake_step,
        }
    }
}

/// The logical pad of a frame (after the controller set-up map, `80014BB4`): the held word, the analog flags and
/// the channels of slots 0 (steering), 2 (throttle) and 3 (brake).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LogicalPad {
    pub held: u32,
    pub analog: u16,
    pub channels: [u16; 4],
}

impl PadCommand {
    /// `80013C90` (live, p3 = 0): the record from the logical pad.
    pub fn from_pad(p: &LogicalPad) -> PadCommand {
        let mut c = PadCommand::default();
        if p.analog & 1 != 0 {
            c.steer = p.channels[0] as u8;
            c.flags = 1;
        }
        if p.analog & 4 != 0 {
            c.flags |= 2;
            c.throttle_step = (p.channels[2] >> 4) as u8;
        }
        if p.analog & 8 != 0 {
            c.flags |= 4;
            c.brake_step = (p.channels[3] >> 4) as u8;
        }
        if p.held & 0x400 != 0 {
            c.flags |= 8;
        }
        c.buttons = p.held as u8;
        c
    }

    /// `80013C90`'s tail: the 12-byte input record.
    pub fn record(&self, pedal_steps: &[i16; 16]) -> InputRecord {
        let (f, b) = (self.flags, self.buttons);
        let steer = if f & 1 != 0 {
            reach(Branch::AnalogSteer);
            (128 - self.steer as i32) << 5
        } else {
            reach(Branch::DigitalSteer);
            (((b & 1) as i32) << 1) - if b & 2 != 0 { 2 } else { 0 }
        } as i16;
        let throttle = if f & 2 != 0 {
            reach(Branch::AnalogThrottle);
            pedal_steps[self.throttle_step as usize & 15]
        } else {
            (b & 4 != 0) as i16
        };
        let brake = if f & 4 != 0 {
            reach(Branch::AnalogBrake);
            pedal_steps[self.brake_step as usize & 15]
        } else {
            (b & 8 != 0) as i16
        };
        InputRecord {
            flags: f as u16,
            steer,
            brake,
            throttle,
            shift: (b & 0x40 != 0) as i8 - (b & 0x80 != 0) as i8,
            reverse: b & 0x20 != 0,
            handbrake: b & 0x10 != 0,
        }
    }
}

/// The 12-byte input record (stage A's stack): flags, steer (+-4096 analog, +-2 digital, left positive), brake,
/// throttle (analog 0..4096 in 16 steps, digital 0 / 1), shift (+1 / -1 / 0), reverse, handbrake.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InputRecord {
    pub flags: u16,
    pub steer: i16,
    pub brake: i16,
    pub throttle: i16,
    pub shift: i8,
    pub reverse: bool,
    pub handbrake: bool,
}

/// What the player controls read for one car besides the columns they write.
#[derive(Clone, Copy, Debug)]
pub struct PlayerInputs<'a> {
    pub spec: &'a CarSpec<Classic>,
    pub body: &'a RigidBody<Classic>,
    pub tires: &'a TireState<Classic>,
    pub powertrain: &'a Powertrain<Classic>,
    pub race_state: &'a CarRaceState,
    pub dt: i32,
    pub held: bool,
    pub steering: SteeringConstants,
    /// The ramp column (GT2 indexes the ramp tables by the car index: columns 0 and 1).
    pub ramps: &'a PedalRamps,
    pub analog_curve: &'a [(i16, i16)],
}

/// `8003DFCC`: the steering wheel display (car+0x794) and the full-throttle flag (car+0x729: set at each call,
/// cleared here unless the throttle is held full).
pub fn steer_display(rec: &InputRecord, st: &mut SteeringState<Classic>) {
    st.target = if rec.flags & 1 == 0 {
        if rec.steer == 0 {
            0
        } else if rec.steer > 0 {
            100
        } else {
            -100
        }
    } else {
        ((rec.steer as i32 * 25) >> 10) as i8
    };
    if rec.flags & 2 == 0 {
        if rec.throttle == 0 {
            st.full_throttle = false;
        }
    } else if rec.throttle != 0x1000 {
        st.full_throttle = false;
    }
}

fn pedal_shape(x: i32) -> i32 {
    if x == 0 { 0 } else { ((x * 7) >> 3) + 512 }
}

/// `8002F978`: the 1-speed box's clutch request (0 or 4096) of a car that is not held, not in its pit stop and not parked: let go,
/// on when the brake is off; engaged, on unless it brakes at under 1 km/h. `speed` in 4096ths of a m/s.
pub fn one_speed_clutch(clutch: ClutchPhase, brake: i32, speed: i32) -> i32 {
    let off = if clutch == ClutchPhase::Declutched { brake != 0 } else { brake != 0 && (-0x471..0x472).contains(&speed) };
    if off { 0 } else { 0x1000 }
}

/// `8002FAC4` with the clutch request (`8002F8D8`, or the 1-speed box's): the player's controls from the record.
pub fn player_controls(
    inp: &PlayerInputs,
    rec: &InputRecord,
    st: &mut SteeringState<Classic>,
    c: &mut ControlInput<Classic>,
) {
    let spec = inp.spec;
    let s = &spec.steering;
    let dt = inp.dt;
    // the speed-sensitive limits
    let sd = |w: usize| inp.tires.slip_direction.0[w].0 as i32;
    let front = (sd(0) + sd(1) + ((sd(0) + sd(1)) as u32 >> 31) as i32) >> 1;
    let speed = inp.body.speed.0;
    let a = speed.unsigned_abs() as i32;
    let kmh = ((((((a << 3).wrapping_sub(a) << 2).wrapping_add(a) << 2).wrapping_sub(a) << 2).wrapping_add(a)) >> 12)
        .min(32767);
    let curve = lookup16(
        s.bands.len(),
        |i| s.bands[i].speed as i32,
        |i| s.bands[i].angle.0 as i32,
        kmh as i16 as i32,
    );
    let limit = s.limit.0 as i32;
    let lim = if (curve as i16 as i32) < limit { curve } else { limit };
    let l16 = lim as i16 as i32;
    let slip_limits = 34139 < speed && (-l16 > front || l16 < front);
    if !slip_limits {
        reach(Branch::LimitsCurve);
        st.limit_left = Ang4096(curve as i16);
        st.limit_right = Ang4096(curve.wrapping_neg() as i16);
        st.lock_fraction = Q12(0);
    } else {
        let v = front as i16 as i32;
        let max = s.max_angle.0 as i32;
        if v > 0 {
            reach(Branch::LimitsSlipLeft);
            st.limit_left = Ang4096(front as i16);
            if max < v {
                reach(Branch::LimitMaxAngle);
                st.limit_left = Ang4096(max as i16);
            }
            st.limit_right = Ang4096(curve.wrapping_neg() as i16);
            st.lock_fraction = Q12(st.limit_left.0 as i32);
        } else if v < 0 {
            reach(Branch::LimitsSlipRight);
            st.limit_left = Ang4096(curve as i16);
            st.limit_right = Ang4096(front as i16);
            if v < -max {
                reach(Branch::LimitMaxAngle);
                st.limit_right = Ang4096(max.wrapping_neg() as i16);
            }
            st.lock_fraction = Q12(st.limit_right.0 as i32);
        } else {
            reach(Branch::LimitsSlipZero);
        }
    }
    // the steering
    let steer0 = c.steer.0 as i32;
    let (left, right) = (st.limit_left.0 as i32, st.limit_right.0 as i32);
    let new_steer = if rec.flags & 1 == 0 {
        let target = if rec.steer > 0 {
            left
        } else if rec.steer < 0 {
            right
        } else {
            0
        } as i16 as i32;
        let k = &inp.steering;
        let mut acc = m12(target.wrapping_sub(steer0), k.spring).wrapping_sub(m12(st.speed.0 as i32, k.damping));
        if target == 0 {
            acc = acc.wrapping_sub(m12(steer0, k.centering));
        }
        let sv = ((st.speed.0 as u16 as i32).wrapping_add(m16(acc, dt))) as i16;
        st.speed = Ang4096(sv);
        let rate = s.analog_rate.0 as i32;
        let vv = {
            let mut x = sv as i32;
            if rate < x {
                x = rate;
            } else if x < -rate {
                x = -rate;
            }
            x
        };
        let n = steer0.wrapping_add(m16(vv, dt));
        let reached = (target > 0 && target < n)
            || (target < 0 && n < target)
            || (steer0 < target && !(n < target))
            || (steer0 > target && !(target < n));
        if reached {
            reach(Branch::SpringReached);
            st.speed = Ang4096(0);
            target
        } else {
            reach(Branch::SpringMoving);
            n
        }
    } else {
        let sv = rec.steer as i32;
        let r = if rec.flags & 8 != 0 {
            reach(Branch::AnalogCurve);
            let cv = inp.analog_curve;
            let r = lookup16(
                cv.len(),
                |i| cv[i].0 as i32,
                |i| cv[i].1 as i32,
                sv.wrapping_abs() as i16 as i32,
            ) as i16 as i32;
            if sv < 0 { -r } else { r }
        } else {
            let r = (sv * sv) >> 12;
            if sv < 0 { -r } else { r }
        };
        let tgt = if r >= 0 {
            ((left.wrapping_mul(r)) as u32 >> 12) as i32
        } else {
            (right.wrapping_mul(r) >> 12).wrapping_neg()
        } as i16 as i32;
        reach(Branch::AnalogFollow);
        let step = dt.wrapping_mul(1479) >> 16;
        let mut x = steer0;
        if x < tgt {
            x = x.wrapping_add(step);
            if tgt < x {
                x = tgt;
            }
        } else if tgt < x {
            x = x.wrapping_sub(step);
            if x < tgt {
                x = tgt;
            }
        }
        x
    };
    c.steer = Ang4096(new_steer as i16);
    let lf = st.lock_fraction.0 as i16 as i32;
    if lf != 0 {
        reach(Branch::LockFraction);
        let q = (((c.steer.0 as i32) << 12) / lf) as i16 as i32;
        st.lock_fraction = Q12(if q < 0 {
            reach(Branch::LockFractionClamped);
            0
        } else if q >= 4097 {
            reach(Branch::LockFractionClamped);
            4096
        } else {
            q
        });
    }
    // the pedals and the requests
    let pit = inp.race_state.pit_timer;
    let r = inp.ramps;
    let mut reverse = false;
    let mut throttle = c.throttle.0 as i32;
    if rec.flags & 2 == 0 {
        reach(Branch::DigitalThrottle);
        let (up, down) = (r.throttle[0] as u16 as i32, -(r.throttle[1] as u16 as i32));
        let step = if rec.reverse && pit == 0 {
            reach(Branch::ReverseRequest);
            reverse = true;
            up
        } else if rec.throttle != 0 {
            up
        } else {
            down
        };
        throttle = ((throttle as u16 as i32) + step).clamp(0, 4096);
    } else {
        throttle = if rec.reverse {
            reverse = true;
            4096
        } else {
            rec.throttle as i32
        } as i16 as i32;
        throttle = pedal_shape(throttle);
    }
    let mut brake = c.brake.0 as i32;
    if rec.flags & 4 == 0 {
        if rec.brake != 0 {
            let v = ((brake as u16 as i32) + (r.brake[0] as u16 as i32)) as i16 as i32;
            brake = if v < 4097 { v } else { 4096 };
        } else {
            let v = (brake as u16 as i32) - (r.brake[1] as u16 as i32);
            brake = if (v << 16) < 0 { 0 } else { v as i16 as i32 };
        }
    } else {
        brake = pedal_shape(rec.brake as i32);
    }
    let shift = if pit != 0 {
        if rec.shift != 0 {
            reach(Branch::PitTimerHold);
        }
        0
    } else {
        rec.shift
    };
    let mut hb = c.handbrake.0 as i32;
    if rec.handbrake {
        let v = ((hb as u16 as i32) + (r.handbrake[0] as u16 as i32)) as i16 as i32;
        hb = if v < 4097 { v } else { 4096 };
    } else {
        let v = (hb as u16 as i32) - (r.handbrake[1] as u16 as i32);
        hb = if (v << 16) < 0 { 0 } else { v as i16 as i32 };
    }
    c.throttle = PedalQ12(throttle as i16);
    c.brake = PedalQ12(brake as i16);
    c.handbrake = PedalQ12(hb as i16);
    // the clutch request
    let pt = inp.powertrain;
    let d = &spec.drivetrain;
    let held_or_parked = inp.held || pit != 0 || inp.race_state.state == RaceState::Parked;
    let mut clutch = 0i32;
    if d.gear_count == 1 {
        reach(Branch::OneSpeed);
        if !held_or_parked {
            clutch = one_speed_clutch(pt.clutch, brake, speed);
        }
        // 8002FA0C: the creep
        if clutch != 0 {
            let mut v = speed;
            if pt.gear == 0 {
                v = -v;
            }
            if v >= -0x472 {
                let v2 = 0x3558 - v;
                if v2 > 0 {
                    let t = ((throttle as i16 as i32) + (v2 << 12) / 109248).min(0x1000);
                    c.throttle = PedalQ12(t as i16);
                }
            }
            if rec.throttle == 0 && !rec.reverse && speed < -0x472 {
                reverse = true;
            }
        }
    } else {
        if held_or_parked || (d.ratio_axle == 1 && hb == 0x1000) {
            reach(Branch::ClutchHeld);
            clutch = 0;
        } else if pt.clutch == ClutchPhase::Declutched {
            reach(Branch::ClutchBeforeLaunch);
            clutch = if brake != 0x1000 { 0x1000 } else { 0 };
        } else {
            clutch = 0x1000;
            if (pt.rpm.0 as i16 as i32) < (spec.engine.idle.0 as u16 as i32) {
                reach(Branch::ClutchStall);
                clutch = 0;
            } else {
                reach(Branch::ClutchEngaged);
            }
        }
        if d.gear_count == 2 {
            let mut v = speed;
            if pt.gear == 0 {
                v = -v;
            }
            if v >= -1138 {
                reach(Branch::TwoSpeedCreep);
                let v2 = 11380 - v;
                if v2 > 0 {
                    let t = ((c.throttle.0 as i32) + (v2 << 12) / 22760).min(4096);
                    c.throttle = PedalQ12(t as i16);
                }
                if rec.throttle == 0 && !rec.reverse && pt.gear == 0 {
                    reverse = true;
                }
            }
        }
    }
    c.clutch_request = PedalQ12(clutch as i16);
    c.gear_request = match (reverse, shift) {
        (false, 0) => GearRequest::None,
        (false, s) if s > 0 => GearRequest::Up,
        (false, _) => GearRequest::Down,
        (true, 0) => GearRequest::Reverse,
        (true, s) => {
            reach(Branch::ReverseAndShift);
            if s > 0 {
                GearRequest::ReverseUp
            } else {
                GearRequest::ReverseDown
            }
        }
    };
    // 8003E070 after 8002FAC4: the requests of the engine throttle and the brakes
    c.engine_throttle_request = c.throttle;
    c.brake_demand_request = PerWheel([c.brake; 4]);
    c.shift_hold_ticks = 0;
}

/// The player code's part of T5 for car `i` (GT2 control type 0) from this tick's record: the display step, and
/// the controls unless the AI drives the car (`ai_driven`: race state not racing, no pit timer; GT2 still runs the
/// display then).
pub fn player_stage(w: &mut crate::World<Classic>, i: usize, cmd: &PadCommand, ai_driven: bool) {
    let rec = cmd.record(&w.race.constants.pedal_steps);
    player_stage_record(w, i, &rec, ai_driven);
}

/// [`player_stage`] from the 12-byte record itself (the tick bridge: GT2's `8003C1FC` builds it from the pad or the
/// replay stream).
pub fn player_stage_record(w: &mut crate::World<Classic>, i: usize, rec: &InputRecord, ai_driven: bool) {
    let crate::World { cars: c, race, .. } = w;
    let k = &race.constants;
    let rec = *rec;
    steer_display(&rec, &mut c.steering.rows[i]);
    if ai_driven {
        return;
    }
    // WORLD-120: in a world of several world ticks per GT2 tick the pad law runs every world
    // tick with the world tick's dt (the analog slew `rate x dt` and the pedal ramps keep their time in seconds:
    // GT2's per-tick ramp steps over the world ticks, rounded up). GT2's digital steering spring is a 30 Hz discrete
    // law (it answers a tap further and sooner than its continuous form: run per world tick a short tap steers about
    // 20 % less), so by default (`ModernGlobals::digital_steer_at_tick`) it steps once per GT2 tick with GT2's dt, at
    // the tick's first world tick, and holds for the others, as GT2 does
    let count = race.sub.count;
    let ramps = k.pedal_ramps[i.min(1)].per_world_tick(count);
    let digital_at_tick =
        count > 1 && rec.flags & 1 == 0 && race.modern.as_deref().is_none_or(|m| m.digital_steer_at_tick());
    let dt = if digital_at_tick && race.sub.first() {
        let mut d = c.dt.rows[i];
        crate::physics::classic::step::time_step(&c.time_scale.rows[i], race.tick_rate, &mut d);
        d.dt.0
    } else {
        c.dt.rows[i].dt.0
    };
    let held_steer = (digital_at_tick && !race.sub.first()).then(|| (c.control.rows[i].steer, c.steering.rows[i]));
    let inp = PlayerInputs {
        spec: &c.spec.rows[i],
        body: &c.body.rows[i],
        tires: &c.tires.rows[i],
        powertrain: &c.powertrain.rows[i],
        race_state: &c.race_state.rows[i],
        dt,
        held: crate::physics::classic::car_held(race) != 0,
        steering: k.steering,
        ramps: &ramps,
        analog_curve: &k.analog_curve,
    };
    player_controls(&inp, &rec, &mut c.steering.rows[i], &mut c.control.rows[i]);
    if let Some((steer, st)) = held_steer {
        c.control.rows[i].steer = steer;
        c.steering.rows[i] = st;
    }
}

#[cfg(test)]
mod tests;
