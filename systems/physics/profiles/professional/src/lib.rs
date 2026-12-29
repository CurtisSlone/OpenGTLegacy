//! The Professional profile: the modern core at 120 steps a second on its defaults, between
//! GT3's handling and a real car's, on tires that start a race cold and wear slowly.
//!
//! The settings are typed ([`settings`]), one set per version. [`knob_text`] is the same set in the text form a
//! recording keeps; a test holds the two equal.
//!
//! | Version | Core defaults |
//! |---|---|
//! | 1 | generation 10 |
//! | 2 | generation 11 (rigid walls, cars with cut corners) |
//! | 3 | generation 12 (GT3's weight transfer, part of its yaw inertia, a quarter of the aids) |
//! | 4 | generation 13 (no aids but the car's own, cold tires and wear in every race) |
//! | 5 | generation 14 (classic's clutch rule) |
//! | 6 | generation 15 (one press of a shift button, one gear) |

use classic_core::units::Classic;
use modern_core::settings::knobs::KnobText;
use modern_core::settings::ModernGlobals;
use modern_host::ModernModel;
use profile_classic::world::World;

/// Physics steps a second.
pub const RATE: u32 = 120;

/// The newest version of the settings: the one a new race runs.
pub const VERSION: u8 = 6;

/// Version `version`'s settings (1 to [`VERSION`]; None: no such version).
pub fn settings(version: u8) -> Option<ModernGlobals> {
    let defaults = ModernGlobals::generation;
    (1..=VERSION).contains(&version).then(|| defaults(version + 9))
}

/// Version `version`'s settings as a recording keeps them: the core's defaults generation and the knobs over it.
pub fn knob_text(version: u8) -> Option<KnobText> {
    (1..=VERSION).contains(&version).then(|| KnobText { generation: version + 9, set: "" })
}

/// A race on this profile: the core put into `world` with version `version`'s settings (`seed`: the race's start
/// seed, kept for the record). Err: no such version.
pub fn model(world: World<Classic>, seed: u64, version: u8) -> Result<ModernModel, String> {
    let settings = settings(version).ok_or_else(|| format!("Professional has no settings version {version}"))?;
    ModernModel::new(world, RATE, settings, seed)
}

#[cfg(test)]
mod tests;
