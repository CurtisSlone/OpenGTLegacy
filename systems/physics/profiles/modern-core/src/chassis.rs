//! GT2's per-wheel suspension and body, one modern step at a time, in real units.
//!
//! In step order: each wheel's stroke input from the body pose over that wheel's ground, the stroke clamp and full
//! droop, the spring with its bump rubber, the stroke speed and the degressive damper, the wheel load `spring +
//! damper + unsprung weight`, the corner forces on the body (stabilizer, half the downforce, the transfer terms),
//! pitch and roll, the heave along the body's own up vector with gravity, the airborne flag, the bottoming
//! correction and the ground-contact velocity floor. The body's pitch and roll are world angles, so a car follows
//! the road only through its wheels, leaves a crest with the rotation it has and lands on its springs.
//!
//! Each choice that differs from GT2 is a [`ModernGlobals`] knob: the roll damper with the roll terms, the linear
//! stabilizer and its force in the wheel loads, the damper scale, the wheel ground low-passed in seconds instead of
//! GT2's two-tick mean, the surface bumps' scale.

use crate::settings::ModernGlobals;
use super::car::ModernCar;
use super::math::{atan2, cos, sin};
use super::params::{G, ModernParams};

/// The per-wheel suspension's state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChassisState {
    /// Set once the state has been taken from the car's pose.
    pub init: bool,
    /// The body's world pitch and roll (rad; positive nose up, left side up: GT2's car+0x670 / +0x672).
    pub pitch_w: f64,
    pub roll_w: f64,
    /// Per wheel: the clamped stroke (m, extension positive: GT2's wheel+0x10), the unclamped stroke input, the
    /// stroke speed (m/s, wheel+0x12), the spring and damper forces (N, wheel+0x48 / +0x4C).
    pub stroke: [f64; 4],
    pub stroke_in: [f64; 4],
    pub speed: [f64; 4],
    pub spring: [f64; 4],
    pub damper: [f64; 4],
    /// The unclamped stroke inputs of the last steps (a ring for the windowed stroke speed, newest at `head`).
    pub ring: [[f64; 4]; 16],
    pub head: u8,
    pub count: u8,
    /// Each wheel's ground height after the low-pass (m).
    pub ground: [f64; 4],
    /// GT2's bottom-out flags of the last step (car+0x745: first pass << 4 | second pass).
    pub bottom: u8,
}

/// What one chassis step hands the body integration.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ChassisOut {
    /// The support's horizontal acceleration along the heading's forward and left axes (m/s^2): GT2's heave along the
    /// body's up vector, its ground-plane part (the slope) plus the body's tilt over the ground (scaled by
    /// `support_tilt`).
    pub support: [f64; 2],
}

impl ModernCar {
    /// The body pose's height at each wheel and GT2's stroke inputs (`S = (z + off - ground - bump) ratio + (s0 -
    /// ride)`), m.
    fn stroke_inputs(&self, p: &ModernParams, g: &ModernGlobals, bump: &[f64; 4], pitch: f64, roll: f64) -> [f64; 4] {
        let cs = &self.chassis;
        let (sp, cp) = (sin(pitch), cos(pitch));
        let (sr, cr) = (sin(roll), cos(roll));
        let ratio = if g.chassis_tilt_ratio {
            let ground_up = cos(self.ground_pitch) * cos(self.ground_roll);
            ground_up / (cp * cr).max(0.2)
        } else {
            1.0
        };
        core::array::from_fn(|w| {
            let t = p.tire(w);
            let a = if w < 2 { t.axle_distance } else { -t.axle_distance };
            let b = if w & 1 == 0 { t.half_track } else { -t.half_track };
            // GT2's wheel vertical offsets: forward row y = cos r sin p, lateral row y = -sin r (the lateral points
            // right)
            let off = a * cr * sp + b * sr;
            (self.pos[2] + off - cs.ground[w] - bump[w] * g.bump_scale) * ratio + (t.static_stroke - t.ride_height)
        })
    }

    /// One step of the per-wheel suspension and body (`dt` s). `ground_raw`: each wheel's probed ground height (m),
    /// `bump`: the surface bump heights (m, the shared probe's: GT2's sampled once a tick), `held`: the race hold, a
    /// parked car or the pit timer.
    pub fn chassis_step(
        &mut self,
        p: &ModernParams,
        g: &ModernGlobals,
        dt: f64,
        held: bool,
        ground_raw: &[f64; 4],
        bump: &[f64; 4],
    ) -> ChassisOut {
        let mut out = ChassisOut::default();
        let (tf, tr) = (&p.tires[0], &p.tires[1]);
        let wb = (tf.axle_distance + tr.axle_distance).max(0.5);
        let track = (tf.half_track + tr.half_track).max(0.5);
        if !self.chassis.init {
            let cs = &mut self.chassis;
            cs.init = true;
            cs.pitch_w = self.ground_pitch + self.pitch;
            cs.roll_w = self.ground_roll + self.roll;
            cs.ground = *ground_raw;
            cs.count = 0;
            cs.speed = [0.0; 4];
            for w in 0..4 {
                cs.stroke[w] = p.tire(w).static_stroke;
            }
            let s = self.stroke_inputs(p, g, bump, self.chassis.pitch_w, self.chassis.roll_w);
            self.chassis.stroke_in = s;
            for w in 0..4 {
                let t = p.tire(w);
                self.chassis.stroke[w] = s[w].clamp(t.stroke_min, t.droop);
            }
        }
        // the wheel ground: GT2 averages this and last tick's probe (a 1/60 s delay); modern low-passes it in seconds
        {
            let cs = &mut self.chassis;
            let k = if g.ground_filter_time > 0.0 && dt > 0.0 {
                dt / (g.ground_filter_time + dt)
            } else {
                1.0
            };
            for w in 0..4 {
                cs.ground[w] += (ground_raw[w] - cs.ground[w]) * k;
            }
        }
        if held {
            // a held car stands on its static strokes over the ground plane (GT2's race hold and jack)
            let cs = &mut self.chassis;
            let rake = atan2(tf.ride_height - tr.ride_height, wb);
            cs.pitch_w = self.ground_pitch + rake;
            cs.roll_w = self.ground_roll;
            self.pitch_rate = 0.0;
            self.roll_rate = 0.0;
            let ride = (tf.ride_height * tr.axle_distance + tr.ride_height * tf.axle_distance) / wb;
            self.pos[2] = self.ground_height + ride;
            self.vel[2] = 0.0;
            for w in 0..4 {
                let t = p.tire(w);
                cs.stroke[w] = t.static_stroke;
                cs.stroke_in[w] = t.static_stroke;
                cs.speed[w] = 0.0;
                cs.spring[w] = -t.spring_rate * t.static_stroke;
                cs.damper[w] = 0.0;
                self.load[w] = (cs.spring[w] + t.unsprung_weight).max(0.0);
            }
            cs.count = 0;
            self.damper = [0.0; 4];
            self.airborne = false;
            self.pitch = cs.pitch_w - self.ground_pitch;
            self.roll = cs.roll_w - self.ground_roll;
            return out;
        }

        // part 1: the stroke inputs and the first bottom-out flags
        let s_in = self.stroke_inputs(p, g, bump, self.chassis.pitch_w, self.chassis.roll_w);
        let mut flags1 = 0u8;
        for w in 0..4 {
            if s_in[w] < p.tire(w).stroke_min {
                flags1 |= 1 << w;
            }
        }
        // the windowed stroke speed (GT2: the mean of this and last tick's one-tick speeds = the change over 2/30 s)
        let win = if g.damper_window > 0.0 && dt > 0.0 {
            ((g.damper_window / dt).round() as usize).clamp(1, 15)
        } else {
            0
        };
        let old_ring = if win > 0 && self.chassis.count as usize >= win {
            Some(self.chassis.ring[(self.chassis.head as usize + 16 - (win - 1)) % 16])
        } else {
            None
        };
        {
            let cs = &mut self.chassis;
            cs.head = ((cs.head as usize + 1) % 16) as u8;
            cs.ring[cs.head as usize] = s_in;
            cs.count = (cs.count + 1).min(16);
        }
        // part 2: each wheel's spring, damper and load (GT2 `80043810`)
        let lim = g.damper_speed_limit;
        let mut loads = [0.0; 4];
        for w in 0..4 {
            let t = p.tire(w);
            let cs = &mut self.chassis;
            if s_in[w] > t.droop {
                // past full droop: the wheel hangs and carries nothing (GT2 keeps the stroke speed)
                cs.stroke[w] = t.droop;
                cs.stroke_in[w] = s_in[w];
                cs.spring[w] = -t.unsprung_weight;
                cs.damper[w] = 0.0;
                loads[w] = 0.0;
                continue;
            }
            let st = s_in[w].max(t.stroke_min);
            let mut f = -t.spring_rate * st;
            if st < t.bump_start {
                let d = t.bump_start - st;
                f += t.bump_rubber * d * d;
            }
            let sp = if dt > 0.0 { (s_in[w] - cs.stroke[w]) / dt } else { 0.0 };
            let v = match old_ring {
                Some(o) => (s_in[w] - o[w]) / (win as f64 * dt),
                None => (sp + cs.speed[w]) / 2.0,
            };
            cs.speed[w] = sp;
            let v = v.clamp(-lim, lim);
            let d = if v < 0.0 {
                g.damper_at(&t.bound, t.damper_position[0], -v) * g.damper_scale
            } else {
                -g.damper_at(&t.rebound, t.damper_position[1], v) * g.damper_scale
            };
            cs.stroke[w] = st;
            cs.stroke_in[w] = s_in[w];
            cs.spring[w] = f;
            cs.damper[w] = d;
            loads[w] = f + d + t.unsprung_weight;
        }
        // part 3: the corner forces on the body (GT2's body forces per wheel)
        let st = self.chassis.stroke;
        let mut bar = [0.0; 4];
        for a in 0..2 {
            let c = g.bar_force(&p.tires[a], st[2 * a] - st[2 * a + 1]);
            bar[2 * a] = -c;
            bar[2 * a + 1] = c;
        }
        let hcg = p.cg_height * g.cg_height_scale;
        let lon = p.sprung_mass * self.accel[0] * hcg / (2.0 * wb);
        let lat = p.sprung_mass * self.accel[1] * hcg / (2.0 * track);
        let transfer = [lon + lat, lon - lat, -lon + lat, -lon - lat];
        let corner: [f64; 4] =
            core::array::from_fn(|w| self.chassis.spring[w] + bar[w] - self.downforce[w >> 1] / 2.0 + transfer[w]);
        // the loads: GT2's spring + damper + unsprung weight; the linear bar's force reaches the wheels too
        // (`chassis_bar_in_loads`: the bar's reaction presses the wheel it lifts the body from)
        for w in 0..4 {
            if loads[w] > 0.0 || self.chassis.stroke[w] < p.tire(w).droop {
                let l = loads[w] + if g.chassis_bar_in_loads { bar[w] } else { 0.0 };
                loads[w] = l.max(0.0);
            }
            if loads[w] < 1.0 {
                loads[w] = 0.0;
            }
        }
        // the physical transfer's geometric, unsprung and elastic additions on the loaded wheels
        if g.transfer_physical {
            let ex = p.transfer_extra(g, self.accel, self.chassis.roll_w - self.ground_roll, true);
            for w in 0..4 {
                if loads[w] > 0.0 {
                    loads[w] = (loads[w] + ex[w]).max(0.0);
                    if loads[w] < 1.0 {
                        loads[w] = 0.0;
                    }
                }
            }
        }
        self.load = loads;
        let dmp = self.chassis.damper;
        self.damper = dmp;
        // part 4: pitch and roll (as GT2: world rates, the damper never reverses a rate)
        let (pg, rg) = (p.pitch_gain, p.roll_gain);
        let dg = if g.roll_damper_pitch_terms { pg } else { rg };
        let rate_lim = g.attitude_rate_limit;
        let damp = |rate: f64, dw: f64| -> f64 {
            let n = rate + dw * dt;
            if (rate > 0.0 && n < 0.0) || (rate < 0.0 && n > 0.0) {
                0.0
            } else {
                n.clamp(-rate_lim, rate_lim)
            }
        };
        let f = corner;
        // in the air only GT2's full-droop terms act: `air_pitch_scale` scales their pitch moment (the nose in flight)
        let ps = g.chassis_pitch_scale
            * if loads.iter().all(|&x| x == 0.0) {
                g.air_pitch_scale
            } else {
                1.0
            };
        self.pitch_rate += ((f[0] + f[1]) * pg[0] - (f[2] + f[3]) * pg[1]) * dt * ps;
        self.pitch_rate = damp(
            self.pitch_rate,
            ((dmp[0] + dmp[1]) * pg[0] - (dmp[2] + dmp[3]) * pg[1]) * g.chassis_pitch_scale,
        );
        self.roll_rate += ((f[0] - f[1]) * rg[0] + (f[2] - f[3]) * rg[1]) * dt;
        self.roll_rate = damp(self.roll_rate, (dmp[0] - dmp[1]) * dg[0] + (dmp[2] - dmp[3]) * dg[1]);
        let ang_lim = g.attitude_angle_limit;
        {
            let cs = &mut self.chassis;
            for (angle, rate) in [
                (&mut cs.pitch_w, &mut self.pitch_rate),
                (&mut cs.roll_w, &mut self.roll_rate),
            ] {
                *angle += *rate * dt;
                if angle.abs() > ang_lim {
                    *angle = angle.clamp(-ang_lim, ang_lim);
                    *rate = 0.0;
                }
            }
        }
        // the airborne flag (GT2: the four loads sum to 0)
        let sum: f64 = loads.iter().sum();
        self.airborne = sum <= 0.0;
        // heave and gravity along the body's own up vector, as GT2
        let (th, ph) = (self.chassis.pitch_w, self.chassis.roll_w);
        let up = [-cos(ph) * sin(th), -sin(ph), cos(ph) * cos(th)];
        let up_g = [-cos(self.ground_roll) * sin(self.ground_pitch), -sin(self.ground_roll)];
        let ms = p.sprung_mass.max(1.0);
        let a_c = f.iter().sum::<f64>() / ms;
        let a_d = dmp.iter().sum::<f64>() / ms;
        let vz0 = self.vel[2];
        self.vel[2] += up[2] * a_c * dt;
        self.vel[2] -= G * dt;
        let r = self.vel[2];
        self.vel[2] += up[2] * a_d * dt;
        if (self.vel[2] > 0.0 && r < 0.0) || (self.vel[2] < 0.0 && r > 0.0) {
            self.vel[2] = 0.0;
        }
        let _ = vz0;
        let a = a_c + a_d;
        let [tp, tr_] = g.support_tilt;
        out.support = [
            a * (up_g[0] + tp * (up[0] - up_g[0])),
            a * (up_g[1] + tr_ * (up[1] - up_g[1])),
        ];
        self.pos[2] += self.vel[2] * dt;
        // part 5: GT2's bottoming correction and ground-contact velocity floor: strokes again at the new pose,
        // wheels past the stroke minimum tilt and lift the body
        let mut flags = flags1 << 4;
        if flags1 != 0 && g.chassis_bottoming {
            let s2 = self.stroke_inputs(p, g, bump, self.chassis.pitch_w, self.chassis.roll_w);
            let pen: [f64; 4] = core::array::from_fn(|w| (p.tire(w).stroke_min - s2[w]).max(0.0));
            for (w, &x) in pen.iter().enumerate() {
                if x > 0.0 {
                    flags |= 1 << w;
                }
            }
            if flags & 15 != 0 {
                let (front, rear) = ((pen[0] + pen[1]) / 2.0, (pen[2] + pen[3]) / 2.0);
                let rw = 1.0 - p.front_weight;
                let (l, r) = (pen[0] + (pen[2] - pen[0]) * rw, pen[1] + (pen[3] - pen[1]) * rw);
                let mut h = 0.0;
                let cs = &mut self.chassis;
                if l != 0.0 || r != 0.0 {
                    cs.roll_w += atan2(l - r, track);
                    h = l.min(r) / 2.0;
                }
                if front != 0.0 || rear != 0.0 {
                    cs.pitch_w += atan2(front - rear, wb);
                    h += front.min(rear) / 2.0;
                }
                self.pos[2] += h;
            }
            // the velocity floor: no motion into the ground plane
            let (psi, (sg, cg), (sgr, cgr)) = (
                self.heading,
                (sin(self.ground_pitch), cos(self.ground_pitch)),
                (sin(self.ground_roll), cos(self.ground_roll)),
            );
            let fh = super::car::forward(psi);
            let lh = super::car::left(psi);
            let gf = [fh[0] * cg, fh[1] * cg, sg];
            let gl = [lh[0] * cgr, lh[1] * cgr, sgr];
            let v = self.vel;
            let ta = v[0] * gf[0] + v[1] * gf[1] + v[2] * gf[2];
            let tb = v[0] * gl[0] + v[1] * gl[1] + v[2] * gl[2];
            let s = (ta * gf[2] + tb * gl[2]).min(0.0);
            if self.vel[2] < s {
                self.vel[2] = s;
            }
        }
        self.chassis.bottom = flags;
        self.pitch = self.chassis.pitch_w - self.ground_pitch;
        self.roll = self.chassis.roll_w - self.ground_roll;
        out
    }
}

engine_storage::keep!(ChassisState {
    init, pitch_w, roll_w, stroke, stroke_in, speed, spring, damper, ring, head, count, ground, bottom
});

#[cfg(test)]
mod tests;
