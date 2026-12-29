//! A tick's neutral outputs: each car's sound inputs,
//! its contact, its wheels' smoke and dust inputs and what its driver feels, written into the race world's physics
//! columns ([`Sound`], [`Contact`], [`WheelEffect`], [`Feel`]). The sound, the wheel smoke and the vibration read
//! those columns and never the physics' own state.
//!
//! Both models are read from the classic world: classic writes it, and modern writes its cars back into it after
//! each step. What modern has none of its own is said here: its turbo's whine by GT2's rule from its engine, and no
//! blow-off valve (the sound runs GT2's rule on the throttle, [`Turbo::blow_off`]). Derived after each tick: not
//! part of any dump.

use race_state::world::PhysicsColumns;
use race_state::{Contact, Feel, Sound, Turbo, WheelEffect, WheelSound};
use classic_core::units::{CourseLen, Quantity, Vec3};
use profile_classic::Classic;
use profile_classic::components::car::{ClutchPhase, ControlSource, Powertrain};
use profile_classic::components::spec::TurboSpec;
use profile_classic::components::wheel::WheelSpin;
use profile_classic::physics::classic::drivetrain::turbo_cap;
use race::resources::ReplayMode;
use profile_classic::world::{Cars, World};

use crate::choice::ModelKind;
use crate::model::Physics;
use crate::race_world::WriteError;

/// Write `model`'s outputs into the race world's physics columns, row k from the model's car k.
pub fn write(model: &Physics, out: &mut PhysicsColumns) -> Result<(), WriteError> {
    let w = model.world();
    let (cars, rows) = (w.car_count(), out.sound.len());
    if cars != rows || out.contact.len() != rows || out.wheel_effects.len() != rows || out.feel.len() != rows {
        return Err(WriteError::CarCount {
            model: cars,
            world: rows,
        });
    }
    let modern = model.kind() == ModelKind::Modern;
    for k in 0..cars {
        out.sound.rows[k] = sound(&w.cars, k, modern);
        out.contact.rows[k] = contact(&w.cars, k);
        out.wheel_effects.rows[k] = wheel_effects(&w.cars, k);
        out.feel.rows[k] = feel(w, k);
    }
    Ok(())
}

/// Course units a meter.
const UNITS: f64 = 65536.0;

fn meters(v: &Vec3<CourseLen>) -> [f64; 3] {
    [v.x, v.y, v.z].map(|c| f64::from(c.0) / UNITS)
}

fn a_second(v: &Vec3<CourseLen>) -> [f64; 3] {
    meters(v).map(|c| profile_classic::TICK_RATE.per_second_of(c))
}

/// Car `k`'s sound inputs (None: the world has no such car).
fn sound(c: &Cars<Classic>, k: usize, modern: bool) -> Option<Sound> {
    let (pt, au) = (c.powertrain.rows.get(k)?, c.audio_inputs.rows.get(k)?);
    let (g, su, st, sp) = (
        c.wheel_ground.rows.get(k)?,
        c.suspension.rows.get(k)?,
        c.wheel_steer.rows.get(k)?,
        c.wheel_spin.rows.get(k)?,
    );
    let spec = c.spec.rows.get(k);
    let fitted = spec.is_some_and(|s| s.engine.turbo.gauge_max.0 as i16 != 0);
    let (whine_level, boost) = match spec {
        Some(s) if modern && fitted => {
            let lag = pt.boost[0].0.max(pt.boost[1].0);
            (
                whine(i32::from(pt.throttle_effective.0), engine_output(&s.engine.turbo, pt)),
                lag,
            )
        }
        _ => (pt.turbo_sound[2], pt.turbo_gauge.0),
    };
    let speed = |v: i32| v as f32 / 4096.0;
    let (place, velocity) = c.render.rows.get(k).map_or(([0.0; 3], [0.0; 3]), |r| {
        (meters(&r.transform.translation), a_second(&r.velocity))
    });
    Some(Sound {
        place,
        velocity,
        ghost: c.entrant.rows.get(k).is_some_and(|e| e.ghost),
        rpm: f64::from(pt.rpm.0),
        mix_load: au.mix_load,
        mix_throttle: au.mix_throttle,
        turbo: Turbo {
            fitted,
            whine: whine_level,
            boost: boost.clamp(0, i32::from(i16::MAX)) as i16,
            blow_off: (!modern).then_some(pt.blow_off),
            asked: asked_throttle(pt, c.control.rows.get(k).map(|r| r.engine_throttle_request.0)),
            delivered: pt.throttle_effective.0 as i32,
        },
        speed: c.body.rows.get(k).map_or(0.0, |b| f32::from(b.speedometer.0) / 223.694),
        draft: c
            .surroundings
            .rows
            .get(k)
            .map_or(0.0, |s| (s.draft_factor.to_si() as f32).clamp(0.0, 1.0)),
        tire_width: spec.map_or([0.0; 2], |s| s.drivetrain.tire_width.0.map(|w| w.to_si() as f32)),
        mass_kg: spec.map_or(0.0, |s| s.mass.mass.to_si()) as f32,
        wheels: core::array::from_fn(|w| WheelSound {
            surface: g.surface.0[w].0,
            squeal: au.squeal.0[w],
            patch_along: speed(su.patch_velocity_long.0[w].0),
            patch_across: speed(su.patch_velocity_lat.0[w].0),
            rim: speed(sp.spin_speed.0[w].0),
            steer: f32::from(st.yaw.0[w].0) * core::f32::consts::TAU / 4096.0,
            load: su.load.0[w].to_si().max(0.0) as f32,
            loaded: sp.flags.0[w] & WheelSpin::<Classic>::NO_LOAD == 0,
        }),
    })
}

/// Car `k`'s contact this tick.
fn contact(c: &Cars<Classic>, k: usize) -> Contact {
    c.contacts.rows.get(k).map_or(Contact::default(), |x| Contact {
        wall: x.wall,
        car: x.car,
        impact: f64::from(x.impact.0) / 4096.0,
    })
}

/// Car `k`'s wheels' smoke and dust inputs.
fn wheel_effects(c: &Cars<Classic>, k: usize) -> [WheelEffect; 4] {
    let (ground, audio, tires) = (
        c.wheel_ground.rows.get(k),
        c.audio_inputs.rows.get(k),
        c.tires.rows.get(k),
    );
    core::array::from_fn(|i| WheelEffect {
        surface: ground.map_or(0, |g| g.surface.0[i].0),
        smoke: audio.map_or(0, |a| a.smoke.0[i][0]),
        slip: tires.map_or(0.0, |t| t.slip_ratio.0[i].to_si() as f32),
    })
}

/// What car `k`'s driver feels: GT2's two levels while player `k` drives it live and the race runs, else none (the
/// race's mute: paused, past its finish, a replay).
fn feel(w: &World<Classic>, k: usize) -> Option<Feel> {
    let driven = matches!(w.cars.entrant.rows.get(k)?.source, ControlSource::Player(q) if usize::from(q.0) == k);
    let finished = w.cars.laps.rows.get(k)?.finish_time.is_some_and(|t| t.0 != 0);
    let r = w.cars.rumble.rows.get(k)?;
    let live = w.race.replay == ReplayMode::Live && !w.race.pause.paused;
    (driven && !finished && live).then_some(Feel {
        big: r.big,
        small: r.small != 0,
    })
}

/// The engine's output after a modern tick, N m x 4, as GT2's rule has it: the torque curve and the friction at the
/// throttle's share of what the turbo can give at this rpm, and the friction alone while the limiter cuts.
fn engine_output(t: &TurboSpec<Classic>, pt: &Powertrain<Classic>) -> i32 {
    let full = f64::from(turbo_cap(t, pt.rpm.0, pt.rpm.0).max(1));
    let share = if pt.rev_limiter_cut != 0 {
        0.0
    } else {
        (f64::from(pt.throttle_effective.0) / full).min(1.0)
    };
    let (torque, friction) = (f64::from(pt.engine_torque.0), f64::from(pt.engine_friction.0));
    (share * (torque + friction) - friction).round() as i32
}

/// GT2's turbo whine byte (`80035388`) from the turbo's delivered throttle (Q12) and the engine's output (N m x 4):
/// the square of what the throttle has over 3/4, itself less in proportion for an engine that gives under 588 N m.
pub fn whine(delivered: i32, output: i32) -> u8 {
    /// 588 N m.
    const FULL: i32 = 2352;
    let over = delivered - 3072;
    if over <= 0 || output <= 0 {
        return 0;
    }
    let over = if output >= FULL {
        over
    } else {
        (over * ((output * 7133) >> 12)) >> 12
    };
    ((over * over) >> 17).min(255) as u8
}

/// The throttle a modern car's blow-off goes by: the driver's own while the clutch holds, so that traction control,
/// which takes the engine's throttle back with the pedal down, does not blow it off; the engine's in a shift (its cut
/// does).
fn asked_throttle(pt: &Powertrain<Classic>, pedal: Option<i16>) -> i16 {
    pedal
        .filter(|_| pt.clutch == ClutchPhase::Engaged)
        .unwrap_or(pt.engine_throttle.0)
}

#[cfg(test)]
mod tests;
