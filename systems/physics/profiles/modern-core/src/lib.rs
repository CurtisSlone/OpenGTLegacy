//! The modern physics core.
//!
//! f64, SI units, continuous-time integration at a chosen rate (default 120 Hz: 4 steps per classic tick, 25 units
//! of the race clock's 1/3000 s; 150, 300 and 600 Hz are the other rates that divide 3000 and are a multiple of
//! 30). The car model is GT2's own, written in real-unit forms: the engine curve, turbo lag, clutch phases, gearbox
//! and shift rules, the differentials, GT2's tire curves (grip from load, slip ratio and slip angle curves with the
//! lateral cap), ABS, TCS and ASC, aero with the slipstream, rolling resistance, wear. What differs from GT2 is how
//! it is integrated (each wheel implicit in its tire force, the body semi-implicit, collisions as impulses) and
//! the improvements that are settings ([`settings::ModernGlobals`]).
//!
//! * [`car`]: one car's state and step. [`chassis`]: the per-wheel suspension and the body's attitude.
//!   [`collide`]: walls and car-to-car contacts. [`params`]: a car's values from its spec. [`curve`], [`math`]:
//!   piecewise curves and portable math.
//! * [`settings`]: the values that are not a car's or a course's, their numbered defaults and their text form.
//! * [`state`]: the core's state for one race ([`state::ModernPhysics`]), the rates it can run and how it is put
//!   into a world. [`setup`]: the first tick's set-up and the level's tires. [`tick`]: one tick's controls, steps,
//!   collisions and contact bookkeeping. `project` (private): a car read from Classic's components and written back to
//!   them. [`stages`]: the body and surroundings stages after the steps.
//!
//! **How it runs in a race.** The shared systems (race flow, AI driver, rubber band, the pad path, road probe
//! rules, HUD, sound triggers, cameras, render pose) are Classic's and run on the world's typed components. The
//! core owns its car state ([`state::ModernPhysics`], in [`profile_classic::world::Race::modern`]) and runs its
//! steps inside each tick in place of Classic's physics stages (T1..T4 and T6..T11's physics), then writes the
//! shared components in their classic units (`project`) so every reader sees a coherent car. A writer
//! outside the physics (the race start's grid, the pit service, the pit jack) is seen by comparing the components
//! with what the core last wrote, and the car is taken over from them.
//!
//! [`state::select`] puts a [`state::ModernPhysics`] into the world before the first tick; without one the world
//! runs Classic's physics.


// Kept as in the earlier port (index loops over per-wheel arrays, its casts and nested conditions), so a line
// reads against the earlier port and the run stays bit-equal to it.
#![allow(
    clippy::needless_range_loop,
    clippy::collapsible_if,
    clippy::manual_is_multiple_of,
    clippy::clone_on_copy,
    clippy::unnecessary_cast,
    clippy::field_reassign_with_default,
    clippy::too_many_arguments
)]

pub mod car;
pub mod chassis;
pub mod collide;
pub mod curve;
pub mod math;
pub mod params;
mod project;
pub mod settings;
pub mod setup;
pub mod stages;
pub mod state;
pub mod tick;

#[cfg(test)]
mod tests;
