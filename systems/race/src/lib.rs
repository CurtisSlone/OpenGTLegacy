//! The race flow, with GT2's exact rules, moved out of the Classic
//! profile at step 4a as it was: systems on the race flow's typed state, in GT2's classic behavior (integer
//! semantics, GT2's order and timing).
//!
//! * [`clock`] the race clock (T13); [`rank`] the running order (T15);
//! * [`laps`] lap and sector lines and the wrong-way flag, [`boards`] the sector boards and gaps, [`finish`] a car's
//!   finish, [`results`] lap tables and points, [`tick`] the stages on a world (T11's tail, T12, T13, T15);
//! * [`timers`] the race hold, countdown and finish sequence, [`pause`] the frame head and pause menu, [`hud`] the
//!   classic HUD banners and timers, [`drive`] race init and the frame's head and tail with the drive's phases
//!   (State pattern);
//! * [`licence`] license tests; [`kind`] the race kinds' rules; [`marks`] the branch marks (CHARTER 7);
//! * [`grid`] the grid's sizes, slots and first laps, [`rolling`] a rolling start's file and lights, [`field`] the
//!   opponent field (GT2's draws, seeds, Arcade's difficulty level).
//!
//! Its data: [`ids`], [`events`], [`resources`] and [`components`]. A profile lends it through
//! [`world::RaceWorld`], and calls the stages from its own schedule: the Classic profile at GT2's points, so its
//! results stay exact. Events go out through [`events::EventQueue`] (Observer); the HUD folds them at the frame's
//! tail.

// Legacy's transliteration of GT2's code is kept as written (index loops over parallel arrays, GT2's argument
// lists, its nested conditions), as in the Classic profile it came from.
#![allow(
    clippy::needless_range_loop,
    clippy::too_many_arguments,
    clippy::collapsible_if,
    clippy::nonminimal_bool,
    clippy::manual_range_contains,
    clippy::precedence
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

pub mod boards;
pub mod clock;
pub mod components;
pub mod drive;
pub mod events;
pub mod field;
pub mod finish;
pub mod grid;
pub mod hud;
pub mod ids;
pub mod kind;
pub mod laps;
pub mod licence;
pub mod marks;
pub mod pause;
pub mod rank;
pub mod resources;
pub mod results;
pub mod rolling;
pub mod tick;
pub mod timers;
pub mod world;
