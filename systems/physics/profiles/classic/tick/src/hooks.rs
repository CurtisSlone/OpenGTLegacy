//! The two parts a classic race holds that live outside this crate: the modern physics strategy
//! ([`Race::modern`], the `modern-core` crate) and the game's own computer driver ([`Race::drivers`], the
//! `computer-driver` crate). The race flow calls them through these traits; each crate implements its trait on its
//! own type and reads that type back from the race.
//!
//! [`Race::modern`]: crate::world::Race::modern
//! [`Race::drivers`]: crate::world::Race::drivers

use std::any::Any;
use std::fmt::Debug;

use engine_storage::keep::{In, Out, Why};

use crate::ai::recovery_fix::FixCar;
use crate::commands::AiCommand;
use crate::world::World;
use classic_core::units::Classic;

/// The modern strategy's stages, run in the place of the physics stages they name.
#[derive(Clone, Copy)]
pub struct ModernStages {
    /// T8: forces, drivetrain and integration.
    pub tick: fn(&mut World<Classic>),
    /// T9: the walls and the other cars.
    pub surroundings: fn(&mut World<Classic>),
    /// T11: the drawn pose, the emitter and the camera lag.
    pub body: fn(&mut World<Classic>),
}

/// The modern physics strategy's state for one drive, as the classic race flow uses it.
pub trait Modern: Debug + Send + Sync + 'static {
    /// The stages that run in the physics stages' place.
    fn stages(&self) -> ModernStages;
    /// How many world ticks one of GT2's ticks at `tick_rate` runs.
    fn world_ticks_per_tick(&self, tick_rate: u16) -> u8;
    /// Car `i` is inside its reaction time after a hit.
    fn reacting(&self, i: usize) -> bool;
    /// The digital steering's speed path runs once per GT2 tick.
    fn digital_steer_at_tick(&self) -> bool;
    /// The AI's recovery helpers are on.
    fn ai_recovery(&self) -> bool;
    /// The stuck reset's time (s; 0: never) and whether it skips a racing car on a pit-lane face.
    fn ai_reset(&self) -> (f64, bool);
    /// Per car, the recovery helpers' state.
    fn ai_fix(&self) -> &[FixCar];
    fn ai_fix_mut(&mut self) -> &mut Vec<FixCar>;
    /// One more AI car put back on its line by the stuck reset.
    fn count_ai_reset(&mut self);
    fn clone_box(&self) -> Box<dyn Modern>;
    fn eq_dyn(&self, other: &dyn Modern) -> bool;
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

impl Clone for Box<dyn Modern> {
    fn clone(&self) -> Self {
        self.clone_box()
    }
}

impl PartialEq for dyn Modern {
    fn eq(&self, other: &Self) -> bool {
        self.eq_dyn(other)
    }
}

/// The game's own computer drivers of a race, as the classic race flow uses them.
pub trait OwnDrivers: Debug + Send + Sync + 'static {
    /// Every car's place on the road, once before the drivers of a step.
    fn look(&mut self, w: &World<Classic>);
    /// Whether this driver has car `i` now.
    fn takes(&self, w: &World<Classic>, i: usize) -> bool;
    /// GT2's driver has car `i`.
    fn leaves(&mut self, i: usize);
    /// Car `i`'s command for a step of `dt` s (its own time).
    fn drive(&mut self, w: &World<Classic>, i: usize, dt: f64) -> AiCommand<Classic>;
    /// Writes what a saved race keeps of the drivers as two fields: each car's state from step to step under the
    /// name `cars`, then what the drivers see of each car under the name `seen`.
    fn keep(&self, cars: &'static str, seen: &'static str, o: &mut Out);
    /// Reads one of [`OwnDrivers::keep`]'s fields back into the drivers of the same race built again: the cars'
    /// state, or with `seen` what the drivers see of each car.
    fn take_up(&mut self, seen: bool, i: &mut In<'_>) -> Result<(), Why>;
    /// Whether the state fits the race's road: every place it names is on it.
    fn sound(&self) -> bool;
    fn clone_box(&self) -> Box<dyn OwnDrivers>;
    fn eq_dyn(&self, other: &dyn OwnDrivers) -> bool;
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

impl Clone for Box<dyn OwnDrivers> {
    fn clone(&self) -> Self {
        self.clone_box()
    }
}

impl PartialEq for dyn OwnDrivers {
    fn eq(&self, other: &Self) -> bool {
        self.eq_dyn(other)
    }
}
