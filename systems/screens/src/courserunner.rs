//! CourseRunner as a library: [`Runner`] is an engine-ui `Tool`, made from already-open OVol
//! roots with [`Runner::new`]. The `courserunner` binary runs it in its own window, headless, for shots or as a
//! sweep; the game shows it as one of its screens.

pub mod camera;
pub mod courses;
pub mod facts;
pub mod film;
pub mod headless;
pub mod ui;
pub mod view;

pub use ui::Runner;
