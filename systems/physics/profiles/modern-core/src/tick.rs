//! The core's part of one tick.
//!
//! [`tick`] reads each car's controls from the shared components, runs the tick's steps (`rate / tick rate` of
//! them, each `1 / rate` s) with the car and wall collisions, writes the cars back (`project`)
//! and keeps GT2's contact bookkeeping and the pit and penalty events. A car another system moved since the last
//! tick is taken over first.

use core::f64::consts::TAU;

use crate::car::{CarInputs, StepContext};
use crate::collide;
use crate::project::{project, q12, snapshot, take_over};
use crate::settings::CarModel;
use crate::setup::init;
use crate::state::{Pose, StepPose, Written, modern_of, modern_of_mut};

use classic_core::units::{Classic, Q12, SpeedQ12};
use profile_classic::ai::systems::driven_by_ai;
use profile_classic::components::car::ControlSource;
use profile_classic::components::race::AiLine;
use profile_classic::physics::classic::motion;
use profile_classic::world::World;
use race::components::{Penalty, RaceState};
use race::events::Event;
use race::ids::CarIndex;

/// The proximity wall result applies to cars slower than this (m/s; 10 km/h): the pinned cases crawl, and a
/// car at speed has GT2's crossing answer.
const AI_PROXIMITY_SPEED: f64 = 10.0 / 3.6;

/// The controls a fraction `f` of the way from last tick's to this tick's (wheel angles, pedals, handbrake, steering
/// share); the discrete requests (clutch, gear, hold) are this tick's.
fn blend_inputs(a: &CarInputs, b: &CarInputs, f: f64) -> CarInputs {
    let l = |x: f64, y: f64| x + (y - x) * f;
    let mut o = *b;
    o.wheel_yaw = core::array::from_fn(|w| l(a.wheel_yaw[w], b.wheel_yaw[w]));
    o.throttle = l(a.throttle, b.throttle);
    o.brake = core::array::from_fn(|w| l(a.brake[w], b.brake[w]));
    o.handbrake = l(a.handbrake, b.handbrake);
    o.lock_fraction = l(a.lock_fraction, b.lock_fraction);
    o
}

/// Whether a person's input drives the car: a player, a replay or a ghost, and not the autopilot.
pub(crate) fn player_control(e: &profile_classic::components::car::Entrant) -> bool {
    matches!(
        e.source,
        ControlSource::Player(_) | ControlSource::Replay(_) | ControlSource::Ghost
    ) && !e.autopilot
}

/// T6's kinematic part (the wheel angles and the damage class: shared with classic) and the controls the step reads.
fn inputs(w: &mut World<Classic>) -> Vec<CarInputs> {
    let World { cars: c, race, .. } = w;
    let n = c.entrant.len();
    let held = race.hold.holding();
    // AI cars on their own car's assists (as the player's) instead of the AI table's
    let own_assists = modern_of(&race.modern).is_some_and(|m| m.globals.ai_own_assists);
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let dc = motion::car_damage_class(
            !player_control(&c.entrant.rows[i]),
            c.race_state.rows[i].state,
            race.constants.race_damage_class,
        );
        c.contacts.rows[i].damage_class = dc;
        profile_classic::physics::classic::tires::wheel_angles(
            &c.spec.rows[i],
            c.control.rows[i].steer,
            dc,
            &c.wheel_damage.rows[i].misalignment,
            &mut c.wheel_steer.rows[i],
        );
        let ctl = &c.control.rows[i];
        let rs = &c.race_state.rows[i];
        let ai = !player_control(&c.entrant.rows[i]) || driven_by_ai(c, i);
        out.push(CarInputs {
            wheel_yaw: core::array::from_fn(|k| c.wheel_steer.rows[i].yaw.0[k].0 as f64 * TAU / 4096.0),
            throttle: (ctl.engine_throttle_request.0 as f64 / 4096.0).clamp(0.0, 1.0),
            brake: core::array::from_fn(|k| (ctl.brake_demand_request.0[k].0 as f64 / 4096.0).clamp(0.0, 1.0)),
            handbrake: (ctl.handbrake.0 as f64 / 4096.0).clamp(0.0, 1.0),
            clutch_request: ctl.clutch_request.0 != 0,
            gear_request: ctl.gear_request,
            manual: c.powertrain.rows[i].manual && rs.state == RaceState::Racing,
            held: held || rs.state == RaceState::Parked || rs.pit_timer != 0,
            pit_timer: rs.pit_timer != 0,
            ai_assists: ai && !own_assists,
            lock_fraction: c.steering.rows[i].lock_fraction.0 as f64 / 4096.0,
            time_scale: c.time_scale.rows[i].0.0 as f64 / 4096.0,
            // (the AI's bump is one world tick per call: 1/30 s in classic, 1/120 s at 120 Hz)
            shift_hold: ctl.shift_hold_ticks as f64 / race.sim_rate().0.max(1) as f64,
            draft: (c.surroundings.rows[i].draft_factor.0 as f64 / 4096.0).clamp(0.0, 1.0),
            wear_on: race.constants.tire_wear.is_some() && !c.ground.rows[i].in_pit_lane,
            bump: core::array::from_fn(|k| c.wheel_ground.rows[i].bump_height.0[k] as f64 / 4096.0),
        });
    }
    out
}

/// The core's part of one classic tick (in the T8 slot): the controls in, N steps with the collisions,
/// the shared components out, the contact bookkeeping and the pit / penalty events.
pub fn tick(w: &mut World<Classic>) {
    let n = w.car_count();
    if n == 0 {
        return;
    }
    let first = modern_of(&w.race.modern).is_some_and(|m| m.cars.len() != n);
    if first {
        init(w);
    } else {
        // another system moved a car: take it over
        for i in 0..n {
            let snap = snapshot(w, i);
            // the pit service fitted tires (GT2's `800329C8` writes the shared wear counters): the car takes them
            // (the stop moves nothing the pose snapshot holds at the tick the tires are changed)
            if snap.wear != modern_of(&w.race.modern).expect("modern").written[i].wear {
                let m = modern_of_mut(&mut w.race.modern).expect("modern");
                m.cars[i].wear = snap.wear.map(f64::from);
                m.cars[i].heat = None;
                m.written[i].wear = snap.wear;
            }
            let m = modern_of(&w.race.modern).expect("modern");
            if snap != m.written[i] {
                let p = m.params[i].clone();
                let mut car = m.cars[i].clone();
                take_over(&mut car, &p, w, i);
                let m = modern_of_mut(&mut w.race.modern).expect("modern");
                m.cars[i] = car;
                m.takeovers += 1;
                if let Some(r) = m.react.get_mut(i) {
                    *r = (0.0, false);
                }
                if let Some(f) = m.ai_fix.get_mut(i) {
                    *f = Default::default();
                }
            }
        }
    }
    let inp = inputs(w);
    let World {
        cars: c, race, events, ..
    } = w;
    let course = race.course.clone();
    let tick_rate = race.tick_rate.0;
    let sub = race.sub;
    let wear_rules = race.constants.tire_wear.clone();
    let m = modern_of_mut(&mut race.modern).expect("modern");
    // (the steps of this world tick: 4 in a 30 Hz world, 1 at the 120 Hz world)
    let steps = m.steps_per_tick(race.tick_rate.0 * sub.count.max(1) as u16);
    let dt = 1.0 / m.rate as f64;
    let no_contacts: Vec<bool> = (0..n)
        .map(|i| c.entrant.rows[i].ghost || c.ai.rows[i].line == AiLine::PitLane)
        .collect();
    let pit_lane: Vec<bool> = (0..n).map(|i| c.ground.rows[i].in_pit_lane).collect();
    // (the contacts gather over GT2's tick, its world ticks included: the once-a-tick bookkeeping below,
    // the emitter and GT2's timers see the whole tick's contacts)
    if sub.first() {
        for car in m.cars.iter_mut() {
            car.contacts = Default::default();
        }
    }
    let mut scratch = Vec::new();
    // the step poses gather over GT2's tick, its world ticks included (the tick's start, then every step)
    m.step_poses.resize_with(n, Vec::new);
    for (sp, car) in m.step_poses.iter_mut().zip(&m.cars) {
        if sub.first() || sp.is_empty() {
            sp.clear();
            sp.push(StepPose::of(car));
        }
    }
    for s in 0..steps {
        if m.globals.launch_hold_rise_from > 0 && m.steps as u64 >= m.globals.launch_hold_rise_from {
            m.globals.launch_hold_rise = true;
        }
        let cx = StepContext {
            course: course.as_deref(),
            rolling: &m.rolling,
            wear: wear_rules.as_ref(),
            dt,
        };
        let mut before = Vec::with_capacity(n);
        for i in 0..n {
            let car = &mut m.cars[i];
            before.push(([car.pos[0], car.pos[1]], car.heading));
            let mut ci = inp[i];
            if s != 0 {
                ci.shift_hold = 0.0;
            }
            if m.globals.control_blend && m.prev_inputs.len() == n && !ci.held && !m.prev_inputs[i].held {
                // the 30 Hz controls ramped across the tick's steps: no step in the wheel angles
                // or the pedals at the tick's first step
                ci = blend_inputs(
                    &m.prev_inputs[i],
                    &ci,
                    ((s + 1) as f64 / (steps as f64 * m.globals.control_ramp.clamp(1e-6, 1.0))).min(1.0),
                );
            }
            car.step(&m.params[i], &m.globals, &ci, &cx);
        }
        if s + 1 == steps {
            m.prev_inputs = inp.clone();
        }
        if course.is_some() && !race.hold.holding() {
            // cars first, then the walls: each car's corners swept from the step's start to where the step and any
            // push-out left it, so no push can carry a car through a wall
            // (each part's yaw rate change summed in the car's ledger, read only)
            let yaw0: Vec<f64> = m.cars.iter().map(|c| c.yaw_rate).collect();
            for a in 0..n {
                for b in a + 1..n {
                    if no_contacts[a] || no_contacts[b] || pit_lane[a] != pit_lane[b] {
                        continue;
                    }
                    let (x, y) = m.cars.split_at_mut(b);
                    if m.globals.car_model == CarModel::Round {
                        collide::pair_round(
                            &mut x[a],
                            &m.params[a],
                            &mut y[0],
                            &m.params[b],
                            [before[a], before[b]],
                            &m.globals,
                        );
                    } else if m.globals.car_model == CarModel::Rigid {
                        collide::pair_rigid(
                            &mut x[a],
                            &m.params[a],
                            &mut y[0],
                            &m.params[b],
                            [before[a], before[b]],
                            &m.globals,
                        );
                    } else {
                        collide::pair(
                            &mut x[a],
                            &m.params[a],
                            &mut y[0],
                            &m.params[b],
                            [inp[a].time_scale, inp[b].time_scale],
                            &m.globals,
                        );
                    }
                }
            }
            let yaw1: Vec<f64> = m.cars.iter().map(|c| c.yaw_rate).collect();
            for (c, (r0, r1)) in m.cars.iter_mut().zip(yaw0.iter().zip(&yaw1)) {
                c.ledger.yaw.cars += r1 - r0;
            }
            for i in 0..n {
                collide::walls(
                    &mut m.cars[i],
                    &m.params[i],
                    &m.globals,
                    &m.walls,
                    before[i],
                    &mut scratch,
                );
            }
            for (c, r1) in m.cars.iter_mut().zip(&yaw1) {
                c.ledger.yaw.walls += c.yaw_rate - r1;
            }
        }
        // GT2's scrape level decays on steps without a wall hit
        for car in m.cars.iter_mut() {
            if !car.contacts.wall {
                car.scrape_level = (car.scrape_level - m.globals.scrape_decay * dt).max(0.0);
            }
        }
        for ((pose, sp), car) in m.poses.iter_mut().zip(m.step_poses.iter_mut()).zip(&m.cars) {
            pose[0] = pose[1];
            pose[1] = Pose {
                pos: car.pos,
                heading: car.heading,
            };
            sp.push(StepPose::of(car));
        }
        m.steps += 1;
    }
    // the shared components
    let t = race.classic_tables.clone().expect("classic tables");
    let dirt = course.as_ref().is_some_and(|k| k.dirt);
    let kind = race.setup.kind.code();
    // (GT2's once-a-tick contact bookkeeping (the scrape timer's decay, the misalignment, the hard-hit
    // penalty, the hit timer, the low-grip pit request) at the GT2 tick's last world tick, on the tick's contacts)
    let tick_end = sub.last();
    for i in 0..n {
        let car = &m.cars[i];
        let p = &m.params[i];
        let wear = race
            .constants
            .tire_wear
            .map(|r| r.for_car(c.spec.rows[i].tire_wear.cold_start));
        project(c, i, car, p, &t, &inp[i], wear.as_ref(), m.globals.wear_races);
        if m.globals.ai_reaction_time > 0.0 {
            // A hit starts the AI's reaction time (one world tick of it passes per call)
            let tick_dt = 1.0 / m.world_rate().max(1) as f64;
            m.react.resize(n, (0.0, false));
            let hit = (car.contacts.car || car.contacts.wall) && car.contacts.impact > 0.5;
            let (left, was) = m.react[i];
            m.react[i] = (
                if hit && !was {
                    m.globals.ai_reaction_time
                } else {
                    (left - tick_dt).max(0.0)
                },
                hit,
            );
        }
        // the corners touching a wall for the AI's wall result (a crawling car; 0 without ai_recovery)
        let near = if m.globals.ai_recovery
            && course.is_some()
            && (car.vel[0].hypot(car.vel[1])) < AI_PROXIMITY_SPEED
        {
            collide::wall_touch_bits(car, p, &m.globals, &m.walls, &mut scratch)
                | if car.contacts.wall { car.contacts.corners } else { 0 }
        } else {
            0
        };
        // contacts: the hit bookkeeping in GT2's units
        let k = &mut c.contacts.rows[i];
        k.wall = car.contacts.wall;
        k.car = car.contacts.car;
        let gain = if dirt { 27.0 } else { 41.0 };
        let impact = (car.contacts.impact * gain).round().min(4096.0) as i32;
        k.impact = Q12(impact);
        if car.contacts.wall {
            k.wall_corner = car.contacts.corner;
            k.wall_direction = [Q12(q12(car.contacts.wall_dir[0])), Q12(q12(car.contacts.wall_dir[1]))];
            k.wall_result = (1 << car.contacts.corner) | near;
            let wl = race.constants.wall_speed_loss;
            let kmh = if dirt { wl.dirt[0] } else { wl.tarmac[0] };
            let lim = kmh as f64 / 3.6;
            let level = if lim > 0.0 {
                (car.contacts.impact / lim).min(1.0)
            } else {
                1.0
            };
            let lv = q12(level) as i16;
            if k.scrape_timer < lv {
                k.scrape_timer = lv;
            }
        } else {
            k.wall_result = near;
            if tick_end {
                let s = (k.scrape_timer as i32 - 45).max(0);
                k.scrape_timer = s as i16;
            }
        }
        k.side_push = [SpeedQ12(0); 2];
        if tick_end && k.damage_class == 2 && car.contacts.wall && impact >= 341 {
            let corner = car.contacts.corner as usize & 3;
            let mis = &mut c.wheel_damage.rows[i].misalignment.0[corner];
            *mis = ((impact - 341) / 8 + *mis as i32).min(255) as u8;
        }
        if tick_end && impact != 0 {
            if k.damage_class == 1 && c.laps.rows[i].penalty == Penalty::None && impact >= 683 {
                events.push(Event::PenaltyRaised {
                    car: CarIndex(i as u16),
                    cause: Penalty::HardHit,
                });
            }
            let lim = 3 * tick_rate as i32 / 10;
            if (k.hit_timer as i32) < lim {
                k.hit_timer = tick_rate as i16;
            }
        }
        // the retire / pit flags (the low-grip bit and the AI's pit request)
        let tires = &mut c.tires.rows[i];
        if tick_end && kind != 6 && kind != 3 && !(tires.low_grip || c.race_state.rows[i].pit_request) {
            let mut flag = false;
            // (wear 0: a new tire not yet rolled on the road, its grip still the pit box's. GT2 tests >= 0, its new
            // tires begin below 0; here they begin at 0, and with >= a lane that ends late sends the car back every
            // lap)
            if let Some(r) = &race.constants.tire_wear {
                flag = (0..4)
                    .any(|k| tires.wear.0[k] > 0 && (tires.wear_grip.0[k].0 as i16 as i32) < r.low_grip_threshold);
            }
            if !flag
                && c.contacts.rows[i].damage_class == 2
                && c.wheel_damage.rows[i].misalignment.0.iter().any(|&x| x != 0)
            {
                flag = true;
            }
            if flag {
                tires.low_grip = true;
                if !player_control(&c.entrant.rows[i]) {
                    events.push(Event::PitRequested {
                        car: CarIndex(i as u16),
                    });
                }
            }
        }
    }
    for i in 0..n {
        let snap = {
            let b = &c.body.rows[i];
            Written {
                position: [b.position.x.0, b.position.y.0, b.position.z.0],
                heading: b.heading.0,
                velocity: [b.velocity.x.0, b.velocity.y.0, b.velocity.z.0],
                engine: c.powertrain.rows[i].engine_speed.0,
                wear: c.tires.rows[i].wear.0,
            }
        };
        m.written[i] = snap;
    }
}
