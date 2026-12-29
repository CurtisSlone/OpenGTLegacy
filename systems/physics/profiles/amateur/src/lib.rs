//! The Amateur profile: the modern core at 60 steps a second, with the most forgiving
//! handling of the three modern profiles, a little more grip, GT2's wall push and square cars in collisions.
//!
//! The settings are typed ([`settings`]), one set per version. [`knob_text`] is the same set in the text form a
//! recording keeps; a test holds the two equal.
//!
//! | Version | Core defaults | Settings over them |
//! |---|---|---|
//! | 1 | generation 10 | every car has the driving aids |
//! | 2 | generation 11 | and GT2's wall push, rigid square cars |
//! | 3 | generation 12 | and GT3's yaw inertia whole |
//! | 4 | generation 13 | no aids but the car's own, 6 percent more grip, no wear in a race without wear rules |
//! | 5 | generation 14 | as 4 (classic's clutch rule comes with the generation) |
//! | 6 | generation 15 | as 4 (one press of a shift button, one gear) |

use classic_core::units::Classic;
use modern_core::settings::knobs::KnobText;
use modern_core::settings::{CarModel, ModernGlobals, WallModel};
use modern_host::ModernModel;
use profile_classic::world::World;

/// Physics steps a second.
pub const RATE: u32 = 60;

/// The newest version of the settings: the one a new race runs.
pub const VERSION: u8 = 6;

/// Version `version`'s settings (1 to [`VERSION`]; None: no such version).
pub fn settings(version: u8) -> Option<ModernGlobals> {
    let defaults = ModernGlobals::generation;
    Some(match version {
        1 => ModernGlobals { aids: 1.0, ..defaults(10) },
        2 => ModernGlobals {
            aids: 1.0,
            wall_model: WallModel::Gt2,
            car_model: CarModel::Rigid,
            ..defaults(11)
        },
        3 => ModernGlobals {
            aids: 1.0,
            wall_model: WallModel::Gt2,
            car_model: CarModel::Rigid,
            yaw_inertia_gt3: 1.0,
            ..defaults(12)
        },
        4..=VERSION => ModernGlobals {
            wall_model: WallModel::Gt2,
            car_model: CarModel::Rigid,
            yaw_inertia_gt3: 1.0,
            grip_scale: 1.06,
            wear_races: false,
            wear_scale: 1.0,
            wear_cold: 1.0,
            ..defaults(version + 9)
        },
        _ => return None,
    })
}

/// Version `version`'s settings as a recording keeps them: the core's defaults generation and the knobs over it.
pub fn knob_text(version: u8) -> Option<KnobText> {
    const LATER: &str =
        "wall_model=gt2,car_model=rigid,yaw_inertia_gt3=1,grip_scale=1.06,wear_races=off,wear_scale=1,wear_cold=1";
    let (generation, set) = match version {
        1 => (10, "aids=1"),
        2 => (11, "aids=1,wall_model=gt2,car_model=rigid"),
        3 => (12, "aids=1,wall_model=gt2,car_model=rigid,yaw_inertia_gt3=1"),
        4..=VERSION => (version + 9, LATER),
        _ => return None,
    };
    Some(KnobText { generation, set })
}

/// A race on this profile: the core put into `world` with version `version`'s settings (`seed`: the race's start
/// seed, kept for the record). Err: no such version.
pub fn model(world: World<Classic>, seed: u64, version: u8) -> Result<ModernModel, String> {
    let settings = settings(version).ok_or_else(|| format!("Amateur has no settings version {version}"))?;
    ModernModel::new(world, RATE, settings, seed)
}

#[cfg(test)]
mod tests;
