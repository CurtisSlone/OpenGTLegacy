//! The core's stages after the steps.
//!
//! [`surroundings_stage`] runs GT2's sensing between cars (proximity, closing alerts, draft) on the core's bodies.
//! [`body_stage`] runs after the road probe: the ground plane, the wheel offsets, the drawn suspension strokes and
//! the emitter (sound, dirt, rumble). Both work on Classic's components in GT2's integer units and change nothing
//! in the core's car state but the written snapshot.

use crate::state::modern_of_mut;
use crate::tick::player_control;

use classic_core::units::{Classic, ForceQ4, PhysLen, SpeedQ12};
use profile_classic::components::race::AiLine;
use profile_classic::physics::classic::{body, collisions, effects};
use profile_classic::world::World;
use race::components::RaceState;

/// The core's part of T11 (after the road probe): the ground plane from the probe's wheel heights, the
/// wheel offsets and basis for the probe and the render pose, the emitter (sound, dirt, rumble), the camera lag
/// spring with each car's own dt (quirk C1 off), and the last car's dt for the readers that still look for it.
pub fn body_stage(w: &mut World<Classic>) {
    use profile_classic::resources::LastCarDt;
    let World { cars: c, race, .. } = w;
    let Some(t) = race.classic_tables.clone() else { return };
    let n = c.entrant.len();
    if n == 0 {
        return;
    }
    let dirt_course = race.course.as_ref().is_some_and(|k| k.dirt);
    let held = race.hold.holding();
    for i in 0..n {
        let (spec, b, susp) = (&c.spec.rows[i], &c.body.rows[i], &mut c.suspension.rows[i]);
        body::wheel_offsets_y(spec, b, susp);
        for (k, xz) in body::wheel_offsets_xz(spec, &b.basis).into_iter().enumerate() {
            susp.offset.0[k].x.0 = xz[0];
            susp.offset.0[k].y.0 = xz[1];
        }
    }
    for i in 0..n {
        // the ground plane keeps the modern body's attitude: the plane from the probe, the body's own pitch / roll
        let (pitch, roll) = (c.body.rows[i].pitch, c.body.rows[i].roll);
        body::ground_plane(
            &c.spec.rows[i],
            &c.wheel_ground.rows[i],
            &t,
            &mut c.body.rows[i],
            &mut c.ground_plane.rows[i],
        );
        c.body.rows[i].pitch = pitch;
        c.body.rows[i].roll = roll;
    }
    if !held {
        // the drawn strokes from this tick's pose (the emitter reads their dampers, the render pose their strokes)
        for i in 0..n {
            drawn_strokes(
                &c.spec.rows[i],
                &c.body.rows[i],
                &c.ground_plane.rows[i],
                &c.wheel_ground.rows[i],
                c.dt.rows[i].inv_dt,
                &mut c.suspension.rows[i],
            );
        }
    }
    for i in 0..n {
        let inp = effects::EmitterInputs {
            spec: &c.spec.rows[i],
            tires: &c.tires.rows[i],
            susp: &c.suspension.rows[i],
            ground: &c.wheel_ground.rows[i],
            steer: &c.wheel_steer.rows[i],
            contacts: &c.contacts.rows[i],
            body: &c.body.rows[i],
            powertrain: &c.powertrain.rows[i],
            held,
            tick_rate: race.tick_rate.0 as i32,
            dt: c.dt.rows[i].dt.0 as i16 as i32,
            params: &race.constants.effects.0,
            dirt_course,
            tables: &t,
        };
        let mut out = effects::EmitterState {
            audio: &mut c.audio_inputs.rows[i],
            dirt: &mut c.dirt.rows[i],
            rumble: &mut c.rumble.rows[i],
        };
        effects::emitter(&inp, &mut out);
    }
    race.last_car_dt = Some(LastCarDt(c.dt.rows[n - 1].dt));
    // the core's step owns the written snapshot: the probe and the plane do not move the car
    if let Some(m) = modern_of_mut(&mut race.modern) {
        for i in 0..n {
            let b = &c.body.rows[i];
            m.written[i].position = [b.position.x.0, b.position.y.0, b.position.z.0];
            m.written[i].heading = b.heading.0;
        }
    }
}

/// The drawn suspension of one car: GT2's stroke input from the projected pose (the body height plus each wheel's
/// vertical offset over the ground and bump under it, along the body's up axis; this tick's offsets and ground
/// basis, so the render pose's wheel points sit on the road), clamped to the axle's stroke range, with full droop
/// past it; the stroke speed (against last tick's stroke, x `inv_dt`) and GT2's damper force on it, which the
/// emitter's rumble reads. The loads and spring forces stay the core's step's (projected at T8); nothing here
/// reaches the core's physics.
fn drawn_strokes(
    spec: &profile_classic::components::spec::CarSpec<Classic>,
    b: &profile_classic::components::car::RigidBody<Classic>,
    plane: &profile_classic::components::car::GroundPlane<Classic>,
    ground: &profile_classic::components::wheel::WheelGround<Classic>,
    inv_dt: i32,
    susp: &mut profile_classic::components::wheel::Suspension<Classic>,
) {
    use classic_core::math::{div32, isqrt, q12_mul};
    if b.basis.up.z.0 == 0 {
        return;
    }
    let tilt = div32(plane.basis.up.z.0 << 12, b.basis.up.z.0);
    let input = body::stroke_inputs(spec, b, susp, ground, tilt);
    for (k, &s) in input.iter().enumerate() {
        let ax = &spec.suspension.0[k >> 1];
        if ax.stroke_max_droop.0 < s {
            // past full droop: the wheel hangs (GT2 leaves the stroke speed as it was)
            susp.stroke.0[k] = PhysLen(ax.stroke_max_droop.0 as i16 as i32);
            susp.damper_force.0[k] = ForceQ4(0);
            continue;
        }
        let st = s.max(ax.stroke_min.0);
        let speed = q12_mul(inv_dt, s.wrapping_sub(susp.stroke.0[k].0));
        let prev = susp.stroke_speed.0[k].0 as i16 as i32;
        susp.stroke_speed.0[k] = SpeedQ12(speed as i16 as i32);
        let v = body::half(speed.wrapping_add(prev));
        let damper = if v >= 0 {
            let r = isqrt(v.min(4096).wrapping_sub(ax.rebound.offset), 6).unwrap_or(0);
            ax.rebound.base.wrapping_neg().wrapping_sub(q12_mul(ax.rebound.gain, r))
        } else {
            let r = isqrt(v.max(-4096).wrapping_neg().wrapping_sub(ax.bound.offset), 6).unwrap_or(0);
            ax.bound.base.wrapping_add(q12_mul(ax.bound.gain, r))
        };
        susp.stroke.0[k] = PhysLen(st as i16 as i32);
        susp.damper_force.0[k] = ForceQ4(damper);
    }
}

/// T9 with the core: the contacts are the core's step's; the pair step's sensing (proximity zones, closing alerts,
/// draft inputs: what the AI and the slipstream read) stays GT2's, on the core's bodies.
pub fn surroundings_stage(w: &mut World<Classic>) {
    let World { cars: c, race, .. } = w;
    if race.hold.holding() {
        return;
    }
    let n = c.entrant.len();
    let frames: Vec<collisions::CarFrame> = (0..n)
        .map(|i| collisions::CarFrame {
            spec: &c.spec.rows[i],
            no_contacts: c.entrant.rows[i].ghost || c.ai.rows[i].line == AiLine::PitLane,
            in_pit_lane: c.ground.rows[i].in_pit_lane,
            alert: !player_control(&c.entrant.rows[i]) || c.race_state.rows[i].state != RaceState::Racing,
            section_hint: c.ground.rows[i].section_hint,
            damage_class: c.contacts.rows[i].damage_class,
            time_scale: c.time_scale.rows[i].0.0,
        })
        .collect();
    collisions::surroundings(&frames, &c.body.rows, &mut c.surroundings.rows);
}
