//! The classic AI on typed data (moves to `gt2-ai` at the crate
//! split): the driver (T5, [`driver`]), the race-state and pit step (T12, [`race_state`]), the rubber
//! band (T16, [`rubber_band`]), the course's AI lines and their queries ([`lines`]), the T5 / T12 systems on the
//! world ([`systems`]) and the branch marks ([`marks`]).

pub mod driver;
pub mod lines;
pub mod marks;
pub mod race_state;
pub mod recovery_fix;
pub mod rubber_band;
pub mod systems;
