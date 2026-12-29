//! GT2's classic race tick: GT2's own integer
//! state for every car in plain typed structs, the classic tick T0..T16 as data, the race flow a license test and
//! a free drive need, the classic AI and camera. No emulated memory, no reads of GT2's files: the course, the tables,
//! the car rows and the demos come in as OVol `Gt2Classic` records ([`load`]).
//!
//! The Classic physics profile's crate (`profile-classic`). The modern strategy and the game's own computer
//! driver, both in the physics crate, run inside its race through [`hooks`]; rolling starts are [`rolling`].
//! The race flow is the `race` crate's: the schedule calls its stages at GT2's
//! points ([`run`], [`frame`]), on the race flow's state in this world (`race::world::RaceWorld` for [`World`]).
//!
//! The modules keep the earlier port's names and structure (`world`, `components`, `resources`,
//! `physics::classic`, `ai`, `camera`, `course`), so a stage reads side by side with the earlier port's.

// The earlier port's transliteration of GT2's code is kept as written (index loops over parallel arrays, GT2's
// argument lists, its nested conditions), so a line still reads against the earlier port and the tick stays exact.
#![allow(
    clippy::needless_range_loop,
    clippy::too_many_arguments,
    clippy::collapsible_if,
    clippy::nonminimal_bool,
    clippy::manual_range_contains,
    clippy::module_inception,
    clippy::precedence,
    clippy::field_reassign_with_default
)]

/// A branch table: only the names of the branches (`reach` does
/// nothing).
macro_rules! branch_marks {
    (system = $sys:literal; $($name:ident = $cov:ident, $what:literal;)*) => {
        /// A branch of this system (names only; see `branch_marks!`).
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        #[allow(dead_code)]
        pub enum Branch { $($name),* }

        /// A pass through a branch (nothing is counted).
        #[inline(always)]
        pub fn reach(_b: Branch) {}
    };
}
pub(crate) use branch_marks;

pub mod ai;
pub mod camera;
pub mod classic;
pub mod closed_loop;
pub mod commands;
pub mod components;
pub mod course;
pub mod field;
pub mod frame;
pub mod hooks;
pub mod ids;
pub mod input;
pub mod load;
pub mod pad;
pub mod physics;
pub mod quirks;
pub mod range;
pub mod resources;
pub mod rolling;
pub mod run;
pub mod schedule;
pub mod session;
pub mod streams;
pub mod world;

#[cfg(test)]
mod penalty_tests;

pub use classic_core::units::{Classic, UnitSystem};

/// The Classic tick's rate: GT2's race ticks a second, as the engine's clock and pacer take it. A game that runs
/// this profile builds its clock with it.
pub const TICK_RATE: engine_core::Rate = engine_core::Rate::per_second(classic_core::units::TICK_HZ);
pub use world::World;
