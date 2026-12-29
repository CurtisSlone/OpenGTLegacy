//! The part rules: what GT2's part rows change, measured on GT2's own cars, and the upgrade options that rule
//! makes for a car of another title. Deterministic: no hand values, no model; the same rows give the same numbers.
//!
//! * [`metrics`]: the race spec values that are measured, and the helpers that read a part row;
//! * [`measure`]: every shop item fitted on every GT2 car, as medians and spreads ([`measure::Effects`]);
//! * [`rule`]: the operations those medians make ([`rule::Rule`]) and the part options of one car
//!   ([`rule::generate`]).
//!
//! The installer calls [`rule::from_install`] on an installed GT2 and [`rule::tuning_for`] for each car of
//! another title. The `part-effects` tool writes the measurements as tables.

pub mod measure;
pub mod metrics;
pub mod rule;

#[cfg(test)]
mod tests;
