//! race-state: the race's shared state.
//!
//! The race has two entity kinds, each a table of columns (struct of arrays, engine-core's [`Column`]): cars and
//! views (one per local player). The course and the clock are one row each. A component is here only when a
//! system other than its writer reads it; everything else stays inside its system.
//!
//! | Module | What |
//! |---|---|
//! | [`components`] | the shared components, plain values in real units |
//! | [`world`] | [`RaceWorld`]: the tables, grouped by the system that writes them |
//! | [`plan`] | [`plan::RACE`]: who writes and who reads each component, at the start and each tick |
//! | [`tape`] | [`tape::Tape`]: the world tick by tick as text, to run a camera again on kept inputs |
//!
//! Every column has one writer system. Columns are grouped by that system inside [`RaceWorld`], so a system takes
//! its own group mutably and the rest shared, with plain Rust borrows. [`RaceWorld::new`] checks the plan and
//! refuses to build a world whose plan does not hold.
//!
//! [`Column`]: engine_core::entity::Column
#![forbid(unsafe_code)]

pub mod components;
pub mod plan;
pub mod tape;
pub mod world;

pub use components::{
    Body, Clock, Contact, Controls, Feel, Look, Motion, Phase, Progress, Shot, ShotKind, Sound, Standing, Tire, Track,
    Turbo, Wheel, WheelEffect, WheelSound,
};
pub use plan::{Datum, System};
pub use world::{Kind, MAX_VIEWS, RaceWorld};

/// A row of the car or view table.
pub type Entity = engine_core::entity::Entity<Kind>;
