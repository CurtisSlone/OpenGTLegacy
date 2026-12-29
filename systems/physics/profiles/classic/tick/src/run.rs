//! The classic tick, run from its data: [`engine_core::run`] walks `CLASSIC_TICK`, this module
//! evaluates each stage's gates against the world and runs the stage's typed systems. Stages (or parts of stages)
//! with no typed system yet go to [`TickHooks::untyped`]: the slice's captured physics today, the typed physics
//! and AI as tasks VS-9..VS-13 land.
//!
//! [`WriteCheck`] is the runner's debug check of the single-writer rule at run time: after each stage, every datum
//! whose value changed must be one the stage declares in its `writes`.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use crate::ai::rubber_band::rubber_band_stage;
use crate::ai::systems::{PadControls, controls_stage, race_state_stage};
use crate::physics::classic as physics;
use crate::course::{CourseLocator, TypedWheelDistances, WheelDistances};
use race::ids::CarIndex;
use race::tick::{clock_stage, hold_distance_stage, progress_stage, rank_stage};
use race::world::RaceWorld;
use crate::schedule::{Data, Gate, StageSpec, TickStage, classic_tick};
use crate::world::World;
use engine_core::run::{StepRunner, run};
use classic_core::units::Classic;

/// What the classic tick needs from outside its typed systems.
///
/// (The typed
/// [`crate::ai::systems::race_state_stage`] writes the AI's pit-step states; T5 runs the typed AI driver and asks the
/// hooks only for the pad path ([`PadControls`]); T16 runs the typed rubber band.)
pub trait TickHooks: CourseLocator + PadControls {
    /// A stage with no typed system yet, or the untyped part of one (T11: the physics before the race flow's
    /// top-speed sub-step). Must write only the stage's declared data.
    fn untyped(&mut self, stage: TickStage, world: &mut World<Classic>);

    /// Whether T1..T4 and T6..T8 run the typed classic physics (`physics::classic`)
    /// when the world has what it needs. Off by default: the level-1 and AI slices take the physics from
    /// the capture; the closed loop turns it on.
    fn typed_physics(&self) -> bool {
        false
    }

    /// WORLD-120: world tick `index` of GT2's tick is about to run (a modern world runs several per GT2 tick:
    /// [`crate::resources::SubTick`]). A frame driver with a pad sample per world tick hands that tick's record to
    /// the pad path here; the default keeps the GT2 tick's record for every world tick (GT2's 30 Hz record, the
    /// port's and the card streams' rate).
    fn sub_tick(&mut self, _index: u8, _world: &World<Classic>) {}
}

/// A stage changed a datum it does not declare.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WriteViolation {
    pub tick: u32,
    pub stage: TickStage,
    pub data: Data,
}

/// The run-time single-writer check: digests of the data the world holds, compared around each stage.
#[derive(Clone, Debug, Default)]
pub struct WriteCheck {
    pub violations: Vec<WriteViolation>,
    pub stages_checked: u64,
}

fn digest<T: core::fmt::Debug>(v: &T) -> u64 {
    let mut h = DefaultHasher::new();
    format!("{v:?}").hash(&mut h);
    h.finish()
}

/// The data the slice's world holds, with a digest each.
pub fn data_digests(w: &World<Classic>) -> Vec<(Data, u64)> {
    let c = &w.cars;
    let r = &w.race;
    let speeds: Vec<_> = c
        .body
        .rows
        .iter()
        .map(|b| (b.speed, b.lateral_speed, b.speedometer))
        .collect();
    let positions: Vec<_> = c.body.rows.iter().map(|b| b.position).collect();
    vec![
        (Data::CourseProgress, digest(&c.progress)),
        (Data::LapProgress, digest(&c.laps)),
        (Data::HudMessage, digest(&c.hud_message)),
        (Data::CarRaceState, digest(&c.race_state)),
        (Data::AiState, digest(&c.ai)),
        // (the damage class T6 keeps in Contacts is its own datum)
        (
            Data::Contacts,
            digest(
                &c.contacts
                    .rows
                    .iter()
                    .map(|k| crate::components::car::Contacts {
                        damage_class: 0,
                        hit_timer: 0,
                        ..*k
                    })
                    .collect::<Vec<_>>(),
            ),
        ),
        (
            Data::HitTimer,
            digest(&c.contacts.rows.iter().map(|k| k.hit_timer).collect::<Vec<_>>()),
        ),
        (
            Data::DamageClass,
            digest(&c.contacts.rows.iter().map(|k| k.damage_class).collect::<Vec<_>>()),
        ),
        (Data::Speeds, digest(&speeds)),
        (Data::Position, digest(&positions)),
        (Data::HudCar, digest(&c.hud)),
        (Data::SectorBoards, digest(&r.boards)),
        (Data::RaceResult, digest(&r.result)),
        (Data::FinishSequence, digest(&r.finish)),
        (Data::RaceHold, digest(&r.hold)),
        (Data::RaceClock, digest(&r.clock)),
        (Data::RunningOrder, digest(&r.order)),
        (Data::Countdown, digest(&r.countdown)),
        (Data::PauseState, digest(&r.pause)),
        (Data::HudFrameCounter, digest(&r.hud_frames)),
        (Data::ControlInput, digest(&c.control)),
        (Data::TimeScale, digest(&c.time_scale)),
    ]
}

/// T11's tail: the race flow's lap top speed from each car's speedometer.
fn top_speed_stage(w: &mut World<Classic>) {
    let World { cars, .. } = w;
    race::tick::top_speed_stage(&mut cars.laps.rows, cars.body.rows.iter().map(|b| b.speedometer));
}

struct ClassicTick<'a, H: TickHooks> {
    world: &'a mut World<Classic>,
    hooks: &'a mut H,
    check: Option<&'a mut WriteCheck>,
}

impl<H: TickHooks> StepRunner<StageSpec> for ClassicTick<'_, H> {
    fn gates_open(&mut self, s: &StageSpec) -> bool {
        s.gates.iter().all(|g| match g {
            // the frame's gate: a paused frame runs the pause menu and never calls the tick (the frame that enters
            // the pause still ticks, with the pause flag already set)
            Gate::Paused => true,
            Gate::HoldSkips => !self.world.race.hold.holding(),
            Gate::Kinds(k) => k.contains(&self.world.race.setup.kind.code()),
            // freezes and race-state paths are decided inside the stage
            Gate::HoldFreezes | Gate::RaceState => true,
        })
    }

    fn run(&mut self, s: &StageSpec) {
        let before = self.check.as_ref().map(|_| data_digests(self.world));
        let typed = self.hooks.typed_physics() && physics::physics_ready(&self.world.race);
        // (the modern strategy takes the physics stages when the world has one)
        let stages = self.world.race.modern.as_deref().filter(|_| typed).map(|m| m.stages());
        let modern = stages.is_some();
        let w = &mut *self.world;
        match s.stage {
            TickStage::T1TimeStep if modern => {
                // (WORLD-120: GT2's per-tick countdowns once per GT2 tick; the dt is the world tick's)
                if w.race.sub.first() {
                    physics::stage_a_countdowns(w);
                }
                physics::time_step_stage(w);
            }
            // the draft factor's update stays GT2's (the modern step reads the factor; its own aero replaces the forces)
            TickStage::T2Aero if modern => physics::aero_stage(w),
            TickStage::T3TorqueAndGrip
            | TickStage::T4SlipDirection
            | TickStage::T6SlipRatioDamage
            | TickStage::T7Assists
                if modern => {}
            TickStage::T8ForcesDrivetrainIntegration if modern => {
                if let Some(m) = stages {
                    (m.tick)(w);
                }
            }
            TickStage::T9Collisions if modern => {
                if let Some(m) = stages {
                    (m.surroundings)(w);
                }
            }
            // (WORLD-120: the shared road probe once per GT2 tick, after its last step, as in phase 1: GT2's two-tick
            // height filter, the bumps' once-a-tick sampling (MODERN-CHASSIS), the pit-lane flag and the course cut keep
            // GT2's tick; the modern step probes its own wheels every step)
            TickStage::T10RoadProbe if modern && !w.race.sub.last() => {}
            TickStage::T11BodyPose if modern && w.race.course.is_some() => {
                // (WORLD-120: the drawn pose, the emitter and the camera lag once per GT2 tick, at its last world
                // tick, on GT2's tick dt; the lap's top speed every world tick)
                if w.race.sub.last() {
                    if w.race.sub.count > 1 {
                        physics::time_step_stage_at(w, w.race.tick_rate);
                    }
                    if let Some(m) = stages {
                        (m.body)(w);
                    }
                }
                top_speed_stage(w);
            }
            TickStage::T1TimeStep if typed => {
                physics::stage_a_countdowns(w);
                physics::time_step_stage(w);
            }
            TickStage::T2Aero if typed => physics::aero_stage(w),
            TickStage::T3TorqueAndGrip if typed => physics::torque_and_grip_stage(w),
            TickStage::T4SlipDirection if typed => physics::slip_direction_stage(w),
            TickStage::T6SlipRatioDamage if typed => physics::slip_ratio_damage_stage(w),
            TickStage::T7Assists if typed => physics::assists_stage(w),
            TickStage::T8ForcesDrivetrainIntegration if typed => physics::forces_stage(w),
            // (T9, T10 and T11 typed; the course must be loaded)
            TickStage::T9Collisions if typed && w.race.course.is_some() => physics::collision_stage(w),
            TickStage::T10RoadProbe if typed && w.race.course.is_some() => physics::probe_stage(w),
            TickStage::T11BodyPose => {
                if typed && w.race.course.is_some() {
                    physics::body_stage(w);
                    self.hooks.untyped(s.stage, w);
                } else {
                    self.hooks.untyped(s.stage, w);
                }
                top_speed_stage(w);
            }
            TickStage::T5Controls => {
                // the physics' part of A6 that is not the driver or the controls (none) stays with the hooks
                controls_stage(w, self.hooks);
            }
            // the race hold: GT2's 8003CDE8 writes the course distance before its hold test (START-DIST)
            TickStage::T12Progress if w.race.hold.holding() => {
                let hooks = &mut *self.hooks;
                hold_distance_stage(w, &mut |w: &World<Classic>, car: CarIndex| hooks.course_distance(w, car));
            }
            TickStage::T12Progress => {
                let prev: Vec<_> = w.cars.progress.rows.iter().map(|p| p.distance).collect();
                let before: Vec<_> = w.cars.race_state.rows.iter().map(|r| r.state).collect();
                let hooks = &mut *self.hooks;
                progress_stage(w, &mut |w: &World<Classic>, car: CarIndex| hooks.course_distance(w, car));
                race_state_stage(w, &prev, &before);
            }
            // (T14 typed: render pose, smoke spawn, rumble words)
            // (WORLD-120: the render pose, smoke and rumble once per GT2 tick)
            TickStage::T14RenderTransform if modern && !w.race.sub.last() => {}
            TickStage::T14RenderTransform if typed => physics::render_stage(w),
            TickStage::T16RubberBand if w.race.rubber_band.enabled => rubber_band_stage(w),
            TickStage::T13Clock => {
                clock_stage(&mut w.flow());
                // (the license check typed; kind 3 only, the course loaded)
                if w.race.setup.kind == race::resources::RaceKind::Licence && w.race.course.is_some() {
                    let wheels = &mut |w: &World<Classic>, car: CarIndex| TypedWheelDistances.wheel_distances(w, car);
                    race::licence::licence_stage(w, wheels);
                }
            }
            TickStage::T15Rank => rank_stage(&mut w.flow()),
            other => self.hooks.untyped(other, w),
        }
        if let (Some(check), Some(before)) = (self.check.as_deref_mut(), before) {
            check.stages_checked += 1;
            for ((d, a), (_, b)) in before.iter().zip(data_digests(self.world)) {
                if *a != b && !s.writes.iter().any(|(x, _)| x == d) {
                    check.violations.push(WriteViolation {
                        tick: self.world.tick,
                        stage: s.stage,
                        data: *d,
                    });
                }
            }
        }
    }
}

/// One classic tick (the frame calls it once, unpaused). Pause is the frame's gate: a paused frame never calls it.
pub fn run_classic_tick<H: TickHooks>(world: &mut World<Classic>, hooks: &mut H, mut check: Option<&mut WriteCheck>) {
    // WORLD-120: a modern world at its world rate runs the tick's schedule once per
    // world tick (4 at 120 Hz), each world tick a full pass of the stages with one physics step; classic runs one
    let count = world_ticks(world, hooks);
    for index in 0..count {
        world.race.sub = crate::resources::SubTick { index, count };
        world.events.tick_start = world.events.events.len();
        hooks.sub_tick(index, world);
        let mut t = ClassicTick {
            world: &mut *world,
            hooks: &mut *hooks,
            check: check.as_deref_mut(),
        };
        run(&classic_tick(), &mut t);
    }
    world.race.sub = crate::resources::SubTick::default();
    world.tick += 1;
}

/// How many world ticks GT2's tick runs now: the modern strategy's world rate over GT2's tick rate when the typed
/// physics runs it (1 otherwise). The time trial (race kind 6) stays at one: its lap ring, record book and ghost
/// restart are GT2's card format, aligned to GT2's tick.
pub fn world_ticks<H: TickHooks>(w: &World<Classic>, hooks: &H) -> u8 {
    if !hooks.typed_physics() {
        return 1;
    }
    typed_world_ticks(w)
}

/// [`world_ticks`] for hooks that run the typed physics (the port's bridge, the closed loop).
pub fn typed_world_ticks(w: &World<Classic>) -> u8 {
    let Some(m) = w.race.modern.as_deref() else { return 1 };
    if !physics::physics_ready(&w.race) || w.race.setup.kind == race::resources::RaceKind::TimeTrial {
        return 1;
    }
    m.world_ticks_per_tick(w.race.tick_rate.0)
}

#[cfg(test)]
mod hold_tests;
