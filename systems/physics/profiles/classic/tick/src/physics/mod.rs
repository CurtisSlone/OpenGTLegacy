//! Classic physics on typed data (moves to `gt2-physics` at the crate split). So far: the spec
//! expansion ([`spec_expand`]) and its branch marks ([`marks`]), the race-start tables
//! ([`race_tables`]), and the tick's stages T1..T4 and T6..T8 (VS-10 / VS-11, [`classic`]).
//! (the physics crate's `modern`, the modern strategy: f64, SI, 120 Hz)

pub mod classic;
pub mod marks;

pub mod race_tables;
pub mod spec_expand;
