//! T11's emitter on typed data: GT2's `8004269C` (stage F2, per car, inside `8003E890` after the suspension step).
//! Per wheel: the squeal volume and pitch bytes, the smoke intensity and its pulse counter. Per car: the dirt
//! accumulator, the rumble levels and the two sound mix bytes. Classic integers throughout (`classic_core::math`).
//!
//! What it reads: this tick's slip ratios and longitudinal forces (T6, T8), the wheel loads and damper forces (T11 F1,
//! just before), the surfaces and bump speed factors (T10), the wheel yaw (T6), **last tick's** contact-patch
//! velocities (F4 recomputes them after the emitter) and slip directions (T4), the hit timer and impact
//! (T9), the speed (T8), the gear, clutch phase and engine throttle (T8), the car's dt (GT2 passes it in scratch +0;
//! the loop leaves the last car's there: quirk K3), the race hold, the tick rate, the course's dirt flag.
//!
//! (Exact against the 05357 slice capture, open loop on the stage-F windows and in the closed
//! loop every tick.)

use classic_core::math::{divdi3, mul12_floor, q12_mul};

use crate::classic::ClassicTables;
use crate::components::car::{Contacts, Powertrain, RigidBody};
use crate::components::presentation::{AudioInputs, Dirt, Rumble};
use crate::components::spec::CarSpec;
use crate::components::wheel::{Suspension, TireState, WheelGround, WheelSteer};
use classic_core::units::Classic;

/// The emitter's inputs for one car.
pub struct EmitterInputs<'a> {
    pub spec: &'a CarSpec<Classic>,
    pub tires: &'a TireState<Classic>,
    pub susp: &'a Suspension<Classic>,
    pub ground: &'a WheelGround<Classic>,
    pub steer: &'a WheelSteer<Classic>,
    pub contacts: &'a Contacts<Classic>,
    pub body: &'a RigidBody<Classic>,
    pub powertrain: &'a Powertrain<Classic>,
    /// The race hold (car+0x744, the hold's copy).
    pub held: bool,
    /// Ticks per second (`801C7FC8`).
    pub tick_rate: i32,
    /// The car's dt (car+0x72A, s16; GT2 scratch +0).
    pub dt: i32,
    /// The seed block's b[140..180].
    pub params: &'a [u8; 40],
    /// The course's `.crsinfo` flag 4 (dirt): halves the dirt accumulator's step.
    pub dirt_course: bool,
    pub tables: &'a ClassicTables,
}

/// The emitter's outputs for one car (each is also read: the pulse counters, the hit hold, the dirt and the mix
/// bytes carry over ticks).
pub struct EmitterState<'a> {
    pub audio: &'a mut AudioInputs,
    pub dirt: &'a mut Dirt,
    pub rumble: &'a mut Rumble,
}

/// `8004269C` for one car.
pub fn emitter(inp: &EmitterInputs, out: &mut EmitterState) {
    let b = |o: usize| inp.params[o - 140] as i32;
    let t = inp.tables;
    let ratio = |k: usize| inp.tires.slip_ratio.0[k].0 as i16 as i32;
    // the rumble's drive term: the front wheels' drive forces x their mean squared slip ratio
    let (t1, t2) = (ratio(0), ratio(1));
    let sq = ((t1 * t1) >> 12).wrapping_add((t2 * t2) >> 12);
    let mean = (sq.wrapping_add(((sq as u32) >> 31) as i32) >> 1).wrapping_add(409);
    let drive = inp.tires.long_force_drive.0[0]
        .0
        .wrapping_add(inp.tires.long_force_drive.0[1].0);
    let mut s0 = mul12_floor(drive, mean).wrapping_abs();
    s0 = (s0 << 1) / 3;
    if s0 >= 1366 {
        s0 = 1365;
    }
    let mut a1 = inp.tires.long_force_brake.0[0]
        .0
        .wrapping_add(inp.tires.long_force_brake.0[1].0)
        / 12;
    a1 = mul12_floor(a1, a1);
    if a1 >= 1366 {
        a1 = 1365;
    }
    let drive_term = s0 + a1;
    // the hit hold: the impact is taken while the hit timer is fresh (or a bigger one comes), dropped when it runs low
    let hit = inp.contacts.hit_timer as i32;
    let rate = inp.tick_rate;
    let impact = inp.contacts.impact.0 as i16 as i32;
    let r = &mut *out.rumble;
    if hit == rate || (r.hit_hold as i32) < impact {
        r.hit_hold = impact as u16;
    } else if hit < (rate * 3) / 5 {
        r.hit_hold = 0;
    }
    let hit_term = if r.hit_hold != 0 {
        ((r.hit_hold as i32) << 3) + 1024
    } else {
        0
    };

    let (mut damper_term, mut kerb_term, mut dirt_step) = (0i32, 0i32, 0i32);
    for k in 0..4 {
        let surface = inp.ground.surface.0[k].0;
        let load = inp.susp.load.0[k].0;
        if !inp.held {
            let d = inp.susp.damper_force.0[k].0;
            if d > 0 {
                damper_term = damper_term.wrapping_add((d / 12).min(4096));
            }
            if k < 2 && surface == 1 {
                let mut sp = inp.body.speed.0;
                if sp < 0 {
                    sp += 63;
                }
                kerb_term = kerb_term.wrapping_add(q12_mul(load / 8, sp >> 6).wrapping_abs().min(1024));
            }
        }
        let sq = &mut out.audio.squeal.0[k];
        let sm = &mut out.audio.smoke.0[k];
        if load == 0 {
            *sq = [0, 0];
            sm[0] = 0;
            sm[1] = 255;
            continue;
        }
        let off_road = (2..6).contains(&surface) as usize;
        // the slip ratio in 1/128 (a negative ratio keeps its magnitude: the lock-up factor b143 is dead)
        let raw = ratio(k);
        let slip: i32 = if raw < 0 { (-raw) >> 5 } else { (raw >> 5).min(127) };
        let slip = slip as i16 as i32;
        let yaw = inp.steer.yaw.0[k].0 as i32;
        let long = inp.susp.patch_velocity_long.0[k].0;
        let lat = inp.susp.patch_velocity_lat.0[k].0;
        let side = q12_mul(t.cos(yaw), lat).wrapping_add(q12_mul(t.sin(yaw), long));
        let bump = inp.ground.bump_speed_factor.0[k] as i32;
        if surface != 1 {
            let mut v = b(140).wrapping_mul(side) >> 12;
            v = v.wrapping_mul(v) >> 12;
            if b(141) < v {
                v = b(141);
            }
            let mut add = 0;
            if slip > 0 {
                if (long.wrapping_add(2276) as u32) >= 4553 {
                    add = if slip == 127 {
                        b(144)
                    } else {
                        (slip * b(142) / 100 + b(145)).min(b(144))
                    };
                }
            } else {
                add = ((-slip) * b(143) / 100 + b(145)).min(b(144));
            }
            v += add;
            if off_road == 1 {
                v += ((bump >> 4) * b(148)) / 100;
            }
            if b(146) < v {
                v = b(146);
            } else if v < b(147) {
                v = 0;
            }
            sq[0] = v as u8;
            sq[1] = if off_road == 1 {
                let p = (bump >> 5) + 64;
                if p < 256 { p as u8 } else { 255 }
            } else {
                0
            };
        } else {
            // a kerb: the volume from the load, the pitch from the rolling speed
            sq[0] = ((load >> 5) - 64).clamp(0, 255) as u8;
            let p = (long.wrapping_abs() >> 10) - 32;
            sq[1] = if p < 0 { 0 } else { p.min(255) as u8 };
        }
        // smoke: the slip direction folded to 0..682 (60 degrees)
        let mut a = inp.tires.slip_direction.0[k].0 as i32;
        if a < -1024 {
            a += 2048;
        } else if a < 0 {
            a = -a;
        } else if a >= 1025 {
            a = 2048 - a;
        }
        if a >= 683 {
            a = 682;
        }
        let q = |o: usize| b(o + off_road);
        let mut s = (q(152) * a) / 16;
        s = s.wrapping_mul(s) >> 12;
        if q(154) < s {
            s = q(154);
        }
        let add = if slip == 127 {
            q(160)
        } else if slip <= 0 {
            ((-slip) * q(158) / 100 + q(162)).min(q(160))
        } else {
            (slip * q(156) / 100 + q(162)).min(q(160))
        };
        s += add;
        if q(164) < s {
            s = q(164);
        }
        if off_road == 1 {
            s += (((bump >> 4) * b(170)) / 100).min(b(171));
            if s >= 256 {
                s = 255;
            }
            dirt_step = if inp.dirt_course { ((s as u32) >> 1) as i32 } else { s };
        }
        if s < q(166) {
            s = 0;
        }
        if s != 0 {
            let p = sm[1] as i32 + (inp.dt.wrapping_mul(bump) >> 16);
            if p >= q(168) {
                sm[1] = 0;
            } else {
                s = 0;
                sm[1] = p as u8;
            }
        } else {
            sm[1] = 255;
        }
        sm[0] = s as u8;
    }
    // the dirt accumulator (unsigned cap)
    let d = out
        .dirt
        .0
        .wrapping_add(((inp.dt.wrapping_mul(dirt_step)) as u32 >> 16) as i32);
    out.dirt.0 = if (d as u32) > 0x75300 { 0x75300 } else { d };
    // the rumble levels
    let big = (damper_term.wrapping_add(kerb_term)).max(drive_term).max(hit_term) >> 4;
    out.rumble.big = big.min(255) as u8;
    out.rumble.small = ((rate * 4) / 5 < hit) as u8;
    // the sound mix bytes (not for the 1-speed box: A9 writes those)
    if inp.spec.drivetrain.gear_count == 1 {
        return;
    }
    let thr = (inp.powertrain.throttle_effective.0 as i32).min(4096);
    let shape = (thr - 1536).abs() + 1536;
    let layer_b = (3 * thr + 4096) >> 7;
    let mut gear_weight = 2048;
    if inp.powertrain.clutch == crate::components::car::ClutchPhase::Engaged {
        let r = &inp.spec.drivetrain.gear_ratios;
        let first = r[1].0 as i64;
        let cur = r[inp.powertrain.gear as usize & 7].0 as i64;
        let w = divdi3(cur << 12, first).unwrap_or(0) as i32;
        let v = ((w << 3).wrapping_sub(w)) / 8 + 512;
        gear_weight = v.min(4096);
    }
    let prod = shape.wrapping_mul(gear_weight);
    let avg = |old: u8, x: i32| {
        let s = old as i32 + x;
        ((s + ((s as u32) >> 31) as i32) >> 1) as u8
    };
    out.audio.mix_throttle = avg(out.audio.mix_throttle, layer_b);
    out.audio.mix_load = avg(out.audio.mix_load, prod >> 17);
}
