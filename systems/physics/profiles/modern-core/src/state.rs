//! The core's state for one race and how a world holds it.
//!
//! [`ModernPhysics`] has every car's state and parameters, the settings, the step rate (Hz) and what the core
//! last wrote into Classic's components. [`check_rate`] says which rates a race can run. [`select`] puts the state
//! into a world before its first tick; [`modern_of`] and [`modern_of_mut`] read it back. The state is also the
//! hook Classic's race flow calls ([`profile_classic::hooks::Modern`]).

use crate::car::{CarInputs, ModernCar, Rolling};
use crate::collide::Walls;
use crate::params::ModernParams;
use crate::settings::ModernGlobals;
use crate::stages::{body_stage, surroundings_stage};
use crate::tick::tick;

use classic_core::units::Classic;
use profile_classic::world::World;

/// What the core last wrote into a car's shared components, in their classic units (a different value at the next
/// tick means another system moved the car: the grid, the pit service, the jack).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Written {
    pub(crate) position: [i32; 3],
    pub(crate) heading: i16,
    pub(crate) velocity: [i32; 3],
    pub(crate) engine: i32,
    /// The tires' wear counters: a different value means another system fitted tires (the pit
    /// service); the car takes the counters and nothing else.
    pub(crate) wear: [i32; 4],
}

/// A car's pose for drawing (m and radians): the last two steps', so a renderer can interpolate the picture
/// between them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pose {
    pub pos: [f64; 3],
    pub heading: f64,
}

/// A car's pose at one step of the tick, for drawing (presentation only: the
/// render interpolation follows these instead of blending two 30 Hz pictures). The angles are the drawn body's:
/// GT2's pitch and roll over the world (the ground plane's plus the body's own), radians.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StepPose {
    /// m, the physics frame (x, y horizontal, z up).
    pub pos: [f64; 3],
    pub heading: f64,
    pub pitch: f64,
    pub roll: f64,
    /// The ground plane's attitude under the car (the shadow's), radians.
    pub ground_pitch: f64,
    pub ground_roll: f64,
    pub airborne: bool,
    /// The engine's speed after the step (rpm), for a sound output that glides between GT2's per-frame pitch
    /// writes.
    pub engine_rpm: f64,
}

impl StepPose {
    pub fn of(c: &ModernCar) -> StepPose {
        StepPose {
            pos: c.pos,
            heading: c.heading,
            pitch: c.ground_pitch + c.pitch,
            roll: c.ground_roll + c.roll,
            ground_pitch: c.ground_pitch,
            ground_roll: c.ground_roll,
            airborne: c.airborne,
            engine_rpm: c.engine_omega * 60.0 / std::f64::consts::TAU,
        }
    }
}

/// The core's state for one race.
#[derive(Clone, Debug, PartialEq)]
pub struct ModernPhysics {
    /// Steps per second (120 by default; [`rate_ok`]).
    pub rate: u32,
    pub globals: ModernGlobals,
    /// The race's start seed. The core draws no random numbers itself; the seed is carried for the replay record.
    pub seed: u64,
    pub cars: Vec<ModernCar>,
    pub params: Vec<ModernParams>,
    pub poses: Vec<[Pose; 2]>,
    /// Every car's pose at the start of the last GT2 tick and after each of its steps (`steps_per_tick + 1` per car;
    /// started again at the GT2 tick's first world tick, `race.sub.first()`, and gathered over its world ticks).
    /// Presentation only: nothing in the world reads it.
    pub step_poses: Vec<Vec<StepPose>>,
    /// Steps run.
    pub steps: u64,
    /// Cars taken over from the shared components because another system moved them (the grid, the pit service,
    /// the jack, a restored motion image; [`ModernPhysics::reseed`]'s too), counted.
    pub takeovers: u64,
    pub(crate) rolling: Rolling,
    pub(crate) walls: Walls,
    pub(crate) written: Vec<Written>,
    /// Last tick's controls per car (`ModernGlobals::control_blend`).
    pub(crate) prev_inputs: Vec<CarInputs>,
    /// Per car, the reaction time left after a hit (s) and whether it was in contact last world tick
    /// ([`ModernPhysics::reacting`]).
    pub(crate) react: Vec<(f64, bool)>,
    /// With `ModernGlobals::ai_recovery`: per car, the recovery helpers' timers and progress mark (only the AI
    /// layer reads and writes them; nothing in GT2's RAM).
    pub ai_fix: Vec<profile_classic::ai::recovery_fix::FixCar>,
    /// AI cars put back on their line by the stuck reset, counted.
    pub ai_resets: u64,
}

impl ModernPhysics {
    /// With `ModernGlobals::ai_reaction_time`: whether car `i` is inside its reaction time after a hit (its AI
    /// driver then keeps last tick's controls).
    pub fn reacting(&self, i: usize) -> bool {
        self.react.get(i).is_some_and(|r| r.0 > 0.0)
    }

    pub fn new(rate: u32, seed: u64) -> ModernPhysics {
        ModernPhysics::with_globals(rate, seed, ModernGlobals::default())
    }

    /// The state at `rate` Hz ([`rate_ok`]; anything else is taken as 120) with these settings.
    pub fn with_globals(rate: u32, seed: u64, globals: ModernGlobals) -> ModernPhysics {
        let rate = if rate_ok(rate) { rate } else { 120 };
        ModernPhysics {
            rate,
            globals,
            seed,
            cars: Vec::new(),
            params: Vec::new(),
            poses: Vec::new(),
            step_poses: Vec::new(),
            steps: 0,
            takeovers: 0,
            rolling: Rolling::default(),
            walls: Walls::default(),
            written: Vec::new(),
            prev_inputs: Vec::new(),
            react: Vec::new(),
            ai_fix: Vec::new(),
            ai_resets: 0,
        }
    }

    /// Start car `i` again from the shared components at the next tick (a fresh car taken over from them).
    pub fn reseed(&mut self, i: usize) {
        if let (Some(car), Some(w)) = (self.cars.get_mut(i), self.written.get_mut(i)) {
            *car = ModernCar::default();
            // a snapshot no component can equal: the next tick takes the car over
            w.position = [i32::MIN; 3];
        }
    }

    /// Steps per classic tick of `tick_rate` Hz.
    pub fn steps_per_tick(&self, tick_rate: u16) -> u32 {
        (self.rate / tick_rate.max(1) as u32).max(1)
    }

    /// The world's rate (Hz): `ModernGlobals::world_rate`, or the physics rate when 0; a value that is
    /// not a multiple of 30 dividing the physics rate falls back to the physics rate.
    pub fn world_rate(&self) -> u32 {
        let w = self.globals.world_rate.round();
        // (a rate the race clock cannot count, 360: the world at 120)
        let own = if 3000 % self.rate.max(1) == 0 { self.rate } else { 120 };
        let w = if w > 0.0 && w < 100_000.0 { w as u32 } else { own };
        if w >= 30 && w % 30 == 0 && self.rate % w == 0 && 3000 % w == 0 { w } else { own }
    }

    /// World ticks per GT2 tick of `tick_rate` Hz (4 at 120 Hz over GT2's 30; 1 = a 30 Hz world).
    pub fn world_ticks_per_tick(&self, tick_rate: u16) -> u8 {
        (self.world_rate() / tick_rate.max(1) as u32).clamp(1, 20) as u8
    }
}

impl ModernPhysics {
    /// The controls car `i` was given at the last tick's steps (None before the first tick; read only).
    pub fn last_inputs(&self, i: usize) -> Option<&CarInputs> {
        self.prev_inputs.get(i)
    }
}

impl ModernPhysics {
    /// What there is one of for each of `n` cars is that many, or not there yet.
    pub fn has_cars(&self, n: usize) -> bool {
        let each = [self.cars.len(), self.written.len(), self.poses.len()];
        let later = [self.prev_inputs.len(), self.react.len(), self.ai_fix.len()];
        each.iter().all(|k| *k == n) && later.iter().all(|k| *k == 0 || *k == n)
    }
}

/// A physics rate the race can run: a multiple of GT2's 30 that divides the race clock's 3000 units a second, or a
/// multiple of 120, whose steps run inside a 120 Hz world's ticks.
fn rate_ok(rate: u32) -> bool {
    rate >= 30 && rate % 30 == 0 && (3000 % rate == 0 || rate % 120 == 0)
}

/// Checks a physics rate for a race: [`rate_ok`], and at most 20 steps a game tick (more would run the race slow).
pub fn check_rate(rate: u32) -> Result<(), String> {
    if !(30..=600).contains(&rate) || !rate_ok(rate) {
        return Err(format!("modern rate {rate}: 60, 120, 150, 300, 360 or 600"));
    }
    Ok(())
}

/// Put the core into a world before its first tick (the world's classic state is taken over at the first tick);
/// `None` leaves the world on Classic's physics.
pub fn select(w: &mut World<Classic>, modern: Option<ModernPhysics>) {
    w.race.modern = modern.map(|m| Box::new(m) as Box<dyn profile_classic::hooks::Modern>);
}

/// The core's state in a race's `modern` field, when the race runs it. It takes the field alone, so
/// the rest of the race stays free to borrow.
pub fn modern_of(m: &Option<Box<dyn profile_classic::hooks::Modern>>) -> Option<&ModernPhysics> {
    m.as_deref()?.as_any().downcast_ref()
}

/// [`modern_of`], to change.
pub fn modern_of_mut(m: &mut Option<Box<dyn profile_classic::hooks::Modern>>) -> Option<&mut ModernPhysics> {
    m.as_deref_mut()?.as_any_mut().downcast_mut()
}

/// Whether the world runs the modern core.
pub fn active(w: &World<Classic>) -> bool {
    w.race.modern.is_some()
}

// What a race saved in the middle keeps. `written` is part of it: without it every car would be taken over from
// GT2's rounded numbers on the first tick.
engine_storage::keep!(Written { position, heading, velocity, engine, wear });
engine_storage::keep!(Pose { pos, heading });
engine_storage::keep!(ModernPhysics {
    cars, poses, steps, takeovers, written, prev_inputs, react, ai_fix, ai_resets;
    skip rate, globals, seed, params, step_poses, rolling, walls
});

/// The core as Classic's race flow calls it.
impl profile_classic::hooks::Modern for ModernPhysics {
    fn stages(&self) -> profile_classic::hooks::ModernStages {
        profile_classic::hooks::ModernStages { tick, surroundings: surroundings_stage, body: body_stage }
    }

    fn world_ticks_per_tick(&self, tick_rate: u16) -> u8 {
        ModernPhysics::world_ticks_per_tick(self, tick_rate)
    }

    fn reacting(&self, i: usize) -> bool {
        ModernPhysics::reacting(self, i)
    }

    fn digital_steer_at_tick(&self) -> bool {
        self.globals.digital_steer_at_tick
    }

    fn ai_recovery(&self) -> bool {
        self.globals.ai_recovery
    }

    fn ai_reset(&self) -> (f64, bool) {
        (self.globals.ai_reset_s, self.globals.ai_reset_pit_face)
    }

    fn ai_fix(&self) -> &[profile_classic::ai::recovery_fix::FixCar] {
        &self.ai_fix
    }

    fn ai_fix_mut(&mut self) -> &mut Vec<profile_classic::ai::recovery_fix::FixCar> {
        &mut self.ai_fix
    }

    fn count_ai_reset(&mut self) {
        self.ai_resets += 1;
    }

    fn clone_box(&self) -> Box<dyn profile_classic::hooks::Modern> {
        Box::new(self.clone())
    }

    fn eq_dyn(&self, other: &dyn profile_classic::hooks::Modern) -> bool {
        other.as_any().downcast_ref::<ModernPhysics>() == Some(self)
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}
