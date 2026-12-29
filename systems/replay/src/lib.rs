//! Recordings of what was driven.
//!
//! * [`Track`]: one car's poses, one sample per simulation step: the body's place and rotation, the four wheels
//!   (steer, spin, place, camber) and what the car draw needs besides (light row, brake lamps, shine, the tires).
//!   Real units in and out ([`CarFrame`]); inside, integers on fixed steps ([`track::POSITION_STEP_M`] and the
//!   others), so what is played is exactly what is stored. [`Track::at`] gives the pose at any time between two
//!   samples; a cut ([`Track::cut`]: a reset, a seek) is never blended across.
//! * [`Track::encode`] / [`Track::decode`]: the compact coding with a version ([`codec`]). Damaged bytes, bytes cut
//!   short and a newer version are errors ([`Error`]), never a panic.
//!
//! A track is a picture of a drive, not its inputs: playing it never runs physics, so it shows what was driven under
//! any physics model and for any title's car and course. Nothing here knows a title, a game state or a file.

pub mod codec;
pub mod track;

pub use codec::Error;
pub use track::{At, CarFrame, Rate, Track, WheelFrame};
