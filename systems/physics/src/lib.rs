//! The physics contract. The game drives a race through [`PhysicsModel`]: it hands each car's [`DriverInput`] for a
//! tick and reads [`CarState`] and [`RaceView`] back, in real units. The models are the profiles' own crates
//! (`profiles/`); none is in this crate.
//!
//! * [`model`]: the contract's types, and [`Physics`], the chosen profile's model.
//! * [`choice`]: which physics a race runs, as data ([`PhysicsChoice`]), and the profiles' names ([`Level`]).
//! * [`race_world`]: a model's cars into the race world's physics columns (`race-state`): what the camera, the HUD
//!   and the drawing read.
//! * [`outputs`]: a tick's neutral outputs into the race world's physics columns: sound inputs, contacts, wheel
//!   effects and feel, what the sound, the wheel smoke and the vibration read.
//! * [`kept`]: a race in the middle written down and taken up again.
//! * [`grid`]: room for a grid of more than six cars, along a road the caller works out.
//! * [`RaceParts`]: the modern core's state read back from a classic race.

pub mod choice;
pub mod grid;
pub mod kept;
pub mod model;
pub mod outputs;
pub mod parts;
pub mod race_world;

pub use choice::{Level, ModelKind, ModernKnobs, PhysicsChoice};
pub use model::{
    CarLook, CarState, DriverInput, HudView, Physics, PhysicsModel, ProfileModel, RacePhase, RaceView, TickResult,
    TireSize, WheelPose,
};
pub use parts::RaceParts;
