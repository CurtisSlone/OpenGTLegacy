//! The classic physics stages T1..T4 and T6..T8 on typed data (tasks): GT2's stage A
//! (`8003E070`) without the controls, written on the world's components with real names and units, bit-exact
//! against the slice capture. (T9 stage B, T10 stages C-E, T11 stage F
//! without the emitter; stage A's first loop's countdowns.)
//!
//! * [`step`]: T1 time step, T2 aero, T3's torque lookup.
//! * [`tires`]: T3 grip and wear, T4 slip direction, T6 wheel angles and slip ratio, T8's tire forces.
//! * [`assists`]: T7 measures, TCS, ASC, ABS (ported from GT2's program; no address-faithful port exists).
//! * [`drivetrain`]: T8's drivetrain (`80046A78`'s four calls).
//! * [`motion`]: T8's integration, gear step, wear, retire and the move vector.
//! * [`body`]: T11's suspension and body step, wheel offsets, basis, ground plane and rolling step.
//! * [`probe`]: T10's probe points, road probes and their results on the typed course.
//! * [`collisions`]: T9's walls, car contacts, proximity zones and slipstream inputs.
//! * [`curves`], [`marks`].
//!
//! The stage functions here split the world's columns per stage: each writes only what the schedule declares for
//! it (`schedule::CLASSIC_TICK`). Classic only: the arithmetic is GT2's integers (`classic_core::math`, by dependency).

pub mod assists;
pub mod body;
pub mod collisions;
pub mod curves;
pub mod drivetrain;
pub mod effects;
pub mod marks;
pub mod motion;
pub mod pit;
pub mod probe;
pub mod render;
pub mod start;
pub mod step;
pub mod tires;

use crate::ai::systems::driven_by_ai;
use crate::components::car::ControlSource;
use race::events::Event;
use race::ids::CarIndex;
use crate::world::{Race, World};
use classic_core::units::Classic;

use assists::AssistSettings;
use motion::{MotionInputs, MotionState, car_damage_class};

/// A9's per-car temporaries (GT2's scratchpad words inside `80039F74`;a stage-local struct). Each
/// tick starts from zero, as GT2 clears what it reads first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WheelWork {
    /// Brake torque per wheel (T+0).
    pub brake_torque: [i32; 4],
    /// The longitudinal force scaled by the load-speed blend, drive / brake side (T+4 / T+8).
    pub drive_force: [i32; 4],
    pub brake_force: [i32; 4],
    /// The net wheel torque (T+0xC; the differentials move torque between the wheels of an axle).
    pub net_torque: [i32; 4],
    /// The drive torque per axle (S+0x74 / +0x78).
    pub axle_torque: [i32; 2],
    /// The engine speed and the clutch's target speed in a slip phase (S+0x7C / +0x80; 0 otherwise).
    pub clutch_engine_speed: i32,
    pub clutch_target: i32,
    /// The inverse mass with the free wheels' inertia (S+0x84).
    pub inv_mass: i32,
    /// The rolling resistance force (S+0x88).
    pub rolling: i32,
    /// The 2-speed box's coupling ratio (S+0x8C), and whether this tick wrote it (GT2 writes the word only on the
    /// 2-speed box's path; otherwise the scratch keeps what was there).
    pub coupling: i32,
    pub coupling_written: bool,
    /// T8's longitudinal force factor per wheel (`8003977C`'s result, T+0x16).
    pub long_factor: [i16; 4],
}

/// Whether the world has what the typed classic physics needs (the classic tables; the specs and tables are the
/// race init's).
pub fn physics_ready(race: &Race<Classic>) -> bool {
    race.classic_tables.is_some()
}

/// GT2's control type is the player's (car+0x489 == 0; a car on autopilot has 2). A ghost (rally, time trial) is
/// driven through the player code too: source car+0x18 = 1, control type 0.
fn player_control(e: &crate::components::car::Entrant) -> bool {
    matches!(
        e.source,
        ControlSource::Player(_) | ControlSource::Replay(_) | ControlSource::Ghost
    ) && !e.autopilot
}

/// Stage A's first loop besides the dt (`8003E070`, before `800422D8`): the hit timer and the HUD message priority
/// count down (255 holds). The pit timer's countdown is the AI's (T5); the time-trial ghost's hold (`8003FA98`, race
/// kind 6) is not typed.
pub fn stage_a_countdowns(w: &mut World<Classic>) {
    let c = &mut w.cars;
    for k in c.contacts.rows.iter_mut() {
        if k.hit_timer != 0 {
            k.hit_timer = k.hit_timer.wrapping_sub(1);
        }
    }
    for m in c.hud_message.rows.iter_mut() {
        if m.priority != 0 && m.priority != 255 {
            m.priority -= 1;
        }
    }
}

/// T1: every car's dt from last tick's time scale.
pub fn time_step_stage(w: &mut World<Classic>) {
    // (WORLD-120: the world tick's dt: GT2's 2184 / 65536 s at 30 Hz, 546 at 120 Hz)
    let rate = w.race.sim_rate();
    time_step_stage_at(w, rate);
}

/// [`time_step_stage`] at a given rate (WORLD-120: T11 of a modern world puts GT2's tick dt back for the
/// once-a-tick readers: the drawn strokes, the emitter, the camera lag spring, the port's RAM).
pub fn time_step_stage_at(w: &mut World<Classic>, rate: race::resources::TickRate) {
    let c = &mut w.cars;
    for (dt, scale) in c.dt.rows.iter_mut().zip(&c.time_scale.rows) {
        step::time_step(scale, rate, dt);
    }
}

/// T2: every car's draft factor, drag and downforce.
pub fn aero_stage(w: &mut World<Classic>) {
    let World { cars: c, race, .. } = w;
    for i in 0..c.entrant.len() {
        step::aero(
            &c.spec.rows[i],
            &c.body.rows[i],
            c.dt.rows[i].dt,
            &race.constants,
            &mut c.surroundings.rows[i],
            &mut c.aero.rows[i],
        );
    }
}

/// T3: the torque lookup for every car, then tire grip (and wear) for every car (GT2's two loops).
pub fn torque_and_grip_stage(w: &mut World<Classic>) {
    let World { cars: c, race, .. } = w;
    for i in 0..c.entrant.len() {
        step::torque_lookup(&c.spec.rows[i], &mut c.powertrain.rows[i]);
    }
    for i in 0..c.entrant.len() {
        // (the car's own cold start; GT2's rules as they are for a GT2 tire)
        let wear = race
            .constants
            .tire_wear
            .map(|r| r.for_car(c.spec.rows[i].tire_wear.cold_start));
        let wear = wear.as_ref();
        tires::tire_grip(
            &c.spec.rows[i],
            &c.suspension.rows[i],
            &c.wheel_ground.rows[i],
            &c.body.rows[i],
            &c.ground_plane.rows[i],
            c.ground.rows[i].in_pit_lane,
            wear,
            &mut c.tires.rows[i],
        );
    }
}

/// T4: every car's slip directions and fades.
pub fn slip_direction_stage(w: &mut World<Classic>) {
    let World { cars: c, race, .. } = w;
    let t = race.classic_tables.as_deref().expect("classic tables");
    for i in 0..c.entrant.len() {
        tires::slip_direction(&c.suspension.rows[i], t, &mut c.tires.rows[i]);
    }
}

/// T6: per car the damage class and the wheel angles, then the slip ratios.
pub fn slip_ratio_damage_stage(w: &mut World<Classic>) {
    let World { cars: c, race, .. } = w;
    let t = race.classic_tables.as_deref().expect("classic tables");
    for i in 0..c.entrant.len() {
        let dc = car_damage_class(
            !player_control(&c.entrant.rows[i]),
            c.race_state.rows[i].state,
            race.constants.race_damage_class,
        );
        c.contacts.rows[i].damage_class = dc;
        tires::wheel_angles(
            &c.spec.rows[i],
            c.control.rows[i].steer,
            dc,
            &c.wheel_damage.rows[i].misalignment,
            &mut c.wheel_steer.rows[i],
        );
    }
    for i in 0..c.entrant.len() {
        tires::slip_ratio(
            &c.suspension.rows[i],
            &c.wheel_spin.rows[i],
            &c.wheel_steer.rows[i],
            t,
            &mut c.tires.rows[i],
        );
    }
}

/// T7: per car the assist measures, then per car the assists (the player's own settings or the AI table's).
pub fn assists_stage(w: &mut World<Classic>) {
    let World { cars: c, race, .. } = w;
    let t = race.classic_tables.as_deref().expect("classic tables");
    for i in 0..c.entrant.len() {
        c.assist_measures.rows[i] =
            assists::measures(&c.spec.rows[i], &c.body.rows[i], c.control.rows[i].steer.0 as i32, t);
    }
    for i in 0..c.entrant.len() {
        let spec = &c.spec.rows[i];
        let settings = if player_control(&c.entrant.rows[i]) && !driven_by_ai(c, i) {
            AssistSettings::Car
        } else {
            AssistSettings::Ai(&race.ai_table.classes[spec.ai.drive_class as usize & 3])
        };
        assists::assists(
            spec,
            settings,
            &c.control.rows[i],
            &c.steering.rows[i],
            &c.powertrain.rows[i],
            &c.body.rows[i],
            &c.suspension.rows[i],
            &c.tires.rows[i],
            &c.assist_measures.rows[i],
            &race.constants,
            &mut c.effective.rows[i],
        );
    }
}

/// Stage A's per-car copy of the race hold (`8003E070`: car+0x744 = the race hold != 0; GT2's race kind 6 ghost
/// car also ORs in the ghost's hold `8003FA98`, but the game builds no such car). The controls, A9 and the emitter
/// freeze a car whose copy is not 0.
pub fn car_held(race: &crate::world::Race<Classic>) -> u8 {
    race.hold.holding() as u8
}

/// T8: per car the core step and the move vector; a retire check's pit request goes out as an event (the `Ai`
/// system folds it at T12).
pub fn forces_stage(w: &mut World<Classic>) {
    let World {
        cars: c, race, events, ..
    } = w;
    let t = race.classic_tables.as_deref().expect("classic tables");
    let kind = race.setup.kind.code();
    for i in 0..c.entrant.len() {
        let held = car_held(race) != 0;
        // the AI's partial-throttle bumps of the shift timer (car+0x648, which GT2 adds in A6 and nothing reads before
        // A9): applied at A9's start (the closed loop needs it applied)
        let bump = c.control.rows[i].shift_hold_ticks;
        c.powertrain.rows[i].shift_timer = c.powertrain.rows[i].shift_timer.wrapping_add(bump);
        let inp = MotionInputs {
            spec: &c.spec.rows[i],
            ai_controlled: !player_control(&c.entrant.rows[i]),
            control: &c.control.rows[i],
            effective: &c.effective.rows[i],
            measures: &c.assist_measures.rows[i],
            susp: &c.suspension.rows[i],
            ground: &c.wheel_ground.rows[i],
            steer: &c.wheel_steer.rows[i],
            damage: &c.wheel_damage.rows[i],
            contacts: &c.contacts.rows[i],
            race_state: &c.race_state.rows[i],
            in_pit_lane: c.ground.rows[i].in_pit_lane,
            aero: &c.aero.rows[i],
            dt: c.dt.rows[i].dt.0,
            held,
            tables: t,
            surfaces: &race.surfaces,
            constants: &race.constants,
            tick_rate: race.tick_rate,
            kind,
        };
        if race.wheel_work.len() != c.entrant.len() {
            race.wheel_work.resize(c.entrant.len(), WheelWork::default());
        }
        let mut st = MotionState {
            tires: &mut c.tires.rows[i],
            pt: &mut c.powertrain.rows[i],
            spin: &mut c.wheel_spin.rows[i],
            body: &mut c.body.rows[i],
            work: &mut race.wheel_work[i],
        };
        if motion::forces_and_motion(&inp, &mut st, &mut c.move_vector.rows[i]) {
            events.push(Event::PitRequested {
                car: CarIndex(i as u16),
            });
        }
    }
}

/// T11 (stage F, `8003E890`): the suspension and body step (skipped in the race hold), the emitter `8004269C` of
/// every car, the last car's dt (the emitter loop leaves it in scratch +0: quirks K3 / C1), the camera lag
/// spring, the wheel offsets, the body basis, the ground plane and the rolling step, each a loop over all cars as in
/// GT2.
pub fn body_stage(w: &mut World<Classic>) {
    use crate::components::race::AiLine;
    use crate::resources::LastCarDt;
    let World { cars: c, race, .. } = w;
    let t = race.classic_tables.as_deref().expect("classic tables");
    let n = c.entrant.len();
    if n == 0 {
        return;
    }
    race.suspension_work.clear();
    race.suspension_work.resize(n, None);
    if !race.hold.holding() {
        // GT2's scratch +0 through the loop: A9 left the last car's dt; each body step writes its car's (the jack's turn
        // reads it: SuspensionInputs::jack_turn_dt)
        let mut scratch_dt = c.dt.rows[n - 1].dt.0 as i16 as i32;
        for i in 0..n {
            let rs = &c.race_state.rows[i];
            let pit_box_heading = race
                .ai_lines
                .get(AiLine::PitLane)
                .and_then(|l| l.nodes.get(rs.pit_box_node as i8 as i32 as usize))
                .map(|nd| nd.heading);
            let inp = body::SuspensionInputs {
                spec: &c.spec.rows[i],
                race_state: rs,
                ground: &c.wheel_ground.rows[i],
                plane: &c.ground_plane.rows[i],
                aero: &c.aero.rows[i],
                force_sums: c.body.rows[i].force_sums,
                dt: c.dt.rows[i].dt.0,
                inv_dt: c.dt.rows[i].inv_dt,
                tick_rate: race.tick_rate.0 as i32,
                pit_box_heading,
                jack_turn_dt: scratch_dt,
                tables: t,
            };
            if body::suspension_and_body_work(
                &inp,
                &mut c.body.rows[i],
                &mut c.suspension.rows[i],
                &mut race.suspension_work[i],
            ) {
                scratch_dt = c.dt.rows[i].dt.0 as i16 as i32;
            }
        }
    }
    // F2: the emitter of every car (GT2 passes each car's dt in scratch +0 and leaves the last car's there)
    let dirt_course = race.course.as_ref().is_some_and(|k| k.dirt);
    for i in 0..n {
        let held = car_held(race) != 0;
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
            tables: t,
        };
        let mut out = effects::EmitterState {
            audio: &mut c.audio_inputs.rows[i],
            dirt: &mut c.dirt.rows[i],
            rumble: &mut c.rumble.rows[i],
        };
        effects::emitter(&inp, &mut out);
    }
    let last = c.dt.rows[n - 1].dt;
    race.last_car_dt = Some(LastCarDt(last));
    for i in 0..n {
        let (spec, body, susp) = (&c.spec.rows[i], &c.body.rows[i], &mut c.suspension.rows[i]);
        body::wheel_offsets_y(spec, body, susp);
        for (k, xz) in body::wheel_offsets_xz(spec, &body.basis).into_iter().enumerate() {
            susp.offset.0[k].x.0 = xz[0];
            susp.offset.0[k].y.0 = xz[1];
        }
    }
    for b in c.body.rows.iter_mut() {
        b.basis = body::euler_to_basis(t, b.pitch.0 as i32, b.roll.0 as i32, b.heading.0 as i32);
    }
    for i in 0..n {
        body::ground_plane(
            &c.spec.rows[i],
            &c.wheel_ground.rows[i],
            t,
            &mut c.body.rows[i],
            &mut c.ground_plane.rows[i],
        );
    }
    for i in 0..n {
        body::rolling_step(
            &c.spec.rows[i],
            &c.ground_plane.rows[i],
            &c.wheel_steer.rows[i],
            t,
            last.0,
            &mut c.body.rows[i],
            &mut c.suspension.rows[i],
            &mut c.wheel_spin.rows[i],
            &mut c.powertrain.rows[i].axle_spin,
        );
    }
}

/// T10 (stages C, D, E: `800432A8`, `800433FC`, `80043498`) on the world's course: per car the probe points,
/// the four road probes from the section hint, and their results; a course cut raises its penalty as an event
/// (the race flow folds it at T12). No course loaded: the stage leaves the cars as they are.
pub fn probe_stage(w: &mut World<Classic>) {
    let World {
        cars: c, race, events, ..
    } = w;
    let Some(course) = race.course.clone() else { return };
    let t = race.classic_tables.as_deref().expect("classic tables");
    let kind = race.setup.kind.code();
    let n = c.entrant.len();
    let mut points = Vec::with_capacity(n);
    for i in 0..n {
        points.push(probe::probe_points(
            &c.spec.rows[i],
            &c.body.rows[i],
            &c.suspension.rows[i],
            &mut c.wheel_ground.rows[i],
        ));
    }
    let hits: Vec<_> = (0..n)
        .map(|i| probe::probe_car(&course, c.ground.rows[i].section_hint, &points[i]))
        .collect();
    race.wheel_probes = points.iter().zip(&hits).map(|(p, h)| (*p, *h)).collect();
    // a hard hit T9 raised this tick flags the lap before the probe runs (GT2 writes car+0x726 in the collision step)
    let pending: Vec<bool> = (0..n)
        .map(|i| {
            events
                .this_tick()
                .iter()
                .any(|e| matches!(e, Event::PenaltyRaised { car, .. } if car.0 as usize == i))
        })
        .collect();
    for i in 0..n {
        let laps = &c.laps.rows[i];
        let cut = probe::CutRule {
            applies: probe::cut_applies(
                player_control(&c.entrant.rows[i]),
                &c.race_state.rows[i],
                kind,
                course.dirt,
            ),
            penalized: laps.penalty != race::components::Penalty::None || pending[i],
            off_course_ticks: laps.off_course_ticks,
            licence: kind == 3,
            lines: &race.ai_lines,
            distance: c.progress.rows[i].distance.0,
        };
        if let Some(chk) = probe::probe_results(
            &hits[i],
            &points[i],
            &race.surfaces,
            t,
            probe::pit_lane_kind(kind),
            &cut,
            &mut c.ground.rows[i],
            &mut c.wheel_ground.rows[i],
        ) {
            let car = CarIndex(i as u16);
            events.push(Event::OffCourse {
                car,
                ticks: chk.off_course_ticks,
            });
            if let Some(p) = chk.penalty {
                events.push(Event::PenaltyRaised { car, cause: p });
            }
        }
    }
}

/// T9 (stage B, `8003442C`; skipped in the race hold): the moves with their wall tests and responses, the
/// car-to-car steps, the proximity zones and slipstream inputs, the hits. Needs the course (walls); a license's
/// hard hit raises its penalty as an event.
pub fn collision_stage(w: &mut World<Classic>) {
    use crate::components::race::AiLine;
    use race::components::Penalty;
    let World {
        cars: c, race, events, ..
    } = w;
    if race.hold.holding() {
        return;
    }
    let Some(course) = race.course.clone() else { return };
    let t = race.classic_tables.as_deref().expect("classic tables");
    let n = c.entrant.len();
    if race.pairs.cars != n {
        race.pairs = collisions::PairState::new(n);
    }
    let frames: Vec<collisions::CarFrame> = (0..n)
        .map(|i| collisions::CarFrame {
            spec: &c.spec.rows[i],
            no_contacts: c.entrant.rows[i].ghost || c.ai.rows[i].line == AiLine::PitLane,
            in_pit_lane: c.ground.rows[i].in_pit_lane,
            alert: !player_control(&c.entrant.rows[i])
                || c.race_state.rows[i].state != race::components::RaceState::Racing,
            section_hint: c.ground.rows[i].section_hint,
            damage_class: motion::car_damage_class(
                !player_control(&c.entrant.rows[i]),
                c.race_state.rows[i].state,
                race.constants.race_damage_class,
            ),
            time_scale: c.time_scale.rows[i].0.0,
        })
        .collect();
    let moves: Vec<[i32; 4]> = c
        .move_vector
        .rows
        .iter()
        .map(|m| [m.delta.x.0, m.delta.y.0, m.delta.z.0, m.delta_heading.0 as i32])
        .collect();
    let car_dt: Vec<i32> = c.dt.rows.iter().map(|d| d.dt.0).collect();
    let hard_hit_allowed: Vec<bool> = c.laps.rows.iter().map(|l| l.penalty == Penalty::None).collect();
    let mut mis: Vec<[u8; 4]> = c.wheel_damage.rows.iter().map(|d| d.misalignment.0).collect();
    let wl = race.constants.wall_speed_loss;
    let rules = collisions::CollisionRules {
        course: &course,
        tables: t,
        walls: collisions::WallRules {
            dirt: course.dirt,
            speed_loss: [(wl.tarmac[0], wl.tarmac[1]), (wl.dirt[0], wl.dirt[1])],
            tick_dt: race.tick_rate.classic_dt(),
            tick_rate: race.tick_rate.0 as i32,
        },
    };
    let pen = collisions::collisions(
        &rules,
        &frames,
        &moves,
        &car_dt,
        &mut c.body.rows,
        &mut c.contacts.rows,
        &mut c.surroundings.rows,
        &mut mis,
        &mut race.pairs,
        &hard_hit_allowed,
    );
    for (d, m) in c.wheel_damage.rows.iter_mut().zip(mis) {
        d.misalignment.0 = m;
    }
    for i in pen {
        events.push(Event::PenaltyRaised {
            car: CarIndex(i as u16),
            cause: Penalty::HardHit,
        });
    }
}

/// T14 (stage I, `800133F0`, per car after the clock): the render pose, the smoke puffs and the players' rumble words.
/// Race kind 6 runs it for car 0 only (and car 1 when there are exactly two).
pub fn render_stage(w: &mut World<Classic>) {
    use race::resources::ReplayMode;
    let World {
        cars: c, race, smoke, ..
    } = w;
    let n = c.entrant.len();
    let cars: Vec<usize> = if race.setup.kind.code() == 6 {
        marks::render::reach(marks::render::Branch::T14Kind6);
        if n == 2 { vec![0, 1] } else { (0..n.min(1)).collect() }
    } else {
        (0..n).collect()
    };
    let fpf = race.setup.fields_per_frame.0 as u16;
    for i in cars {
        let inp = render::RenderInputs {
            spec: &c.spec.rows[i],
            body: &c.body.rows[i],
            plane: &c.ground_plane.rows[i],
            susp: &c.suspension.rows[i],
            // car+0x62C as s32: the hint and car+0x62E (no writer found; 0 in every capture)
            section: c.ground.rows[i].section_hint as u16 as i32,
        };
        render::render_pose(&inp, &mut c.render.rows[i]);
        render::spawn_smoke(
            &c.render.rows[i],
            &c.audio_inputs.rows[i],
            fpf,
            &race.constants.smoke_fade,
            smoke,
        );
        render::rumble_words(
            c.entrant.rows[i].source,
            race.replay != ReplayMode::Live,
            &race.constants.vibration,
            &c.laps.rows[i],
            &c.rumble.rows[i],
            &mut race.pad_rumble,
        );
    }
}

/// The frame's smoke step (frame step F5, `80016904` at the top of the race frame, before the tick): every live puff
/// ages.
pub fn smoke_frame_step(w: &mut World<Classic>) {
    if !w.smoke.puffs.is_empty() {
        w.smoke.age();
    }
}
