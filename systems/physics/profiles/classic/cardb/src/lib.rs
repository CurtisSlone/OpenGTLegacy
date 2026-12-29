//! GT2's race spec as the classic physics reads it (`engine`, `gearbox`, `ids`): the
//! spec expansion's input, the engine block and the gearbox fill. Built from OVol's `Gt2Classic` rows only inside
//! this crate: a stored spec ([`from_rows`]) or a car's tune through GT2's builder
//! ([`build`], [`tune`]; G2b). The parts shop's items and the fitting of a part are [`shop`] and [`fit`], the
//! car settings [`settings`], and another title's car with parts [`own`].
//!
//! It was physics' `classic::cardb` module; it is its own crate so the game's garage reads it without the physics.

// Legacy's transliteration of GT2's code is kept as written (index loops over parallel arrays, GT2's argument
// lists, its nested conditions), as in physics' `classic` module.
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

pub mod build;
pub mod engine;
pub mod fit;
pub mod from_rows;
pub mod gearbox;
pub mod ids;
pub mod own;
pub mod part_scales;
pub mod race_spec;
pub mod settings;
pub mod setup;
pub mod shop;
pub mod tune;
pub mod wheels;

pub use ids::CarId;
pub use part_scales::PartScales;
pub use race_spec::*;
