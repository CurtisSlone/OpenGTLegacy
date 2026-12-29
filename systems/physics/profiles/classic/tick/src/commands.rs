//! The AI's command (Command pattern): what GT2's computer driver, the game's own driver and a rolling start ask of a
//! car for one tick, written into its controls as is.

use crate::ids::PerWheel;
use classic_core::units::UnitSystem;

/// The AI's command for one tick.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AiCommand<U: UnitSystem> {
    pub steer: U::Angle,
    pub throttle: U::Pedal,
    pub brake: U::Pedal,
    pub clutch_request: U::Pedal,
    pub engine_throttle: U::Pedal,
    pub brake_demand: PerWheel<U::Pedal>,
    pub reverse: bool,
    /// Partial-throttle calls this tick (each adds one to the shift timer).
    pub shift_hold_ticks: u8,
}
