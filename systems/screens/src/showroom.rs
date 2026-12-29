//! The Showroom as a library: [`Showroom`] is an engine-ui `Tool`, made from already-open OVol
//! roots with [`Showroom::new`]. The `showroom` binary runs it in its own window, headless or as a sweep; the game
//! shows it as one of its screens.

pub mod app;
pub mod car;
pub mod catalog;
pub mod headless;

pub use app::Showroom;
