//! The Master profile: the modern core at 360 steps a second, nearest to a real car's
//! handling, with tires that warm up and overheat and walls that cost more speed.
//!
//! The settings are typed ([`settings`]), one set per version. [`knob_text`] is the same set in the text form a
//! recording keeps; a test holds the two equal.
//!
//! | Version | Core defaults | Settings over them |
//! |---|---|---|
//! | 1 | generation 10 | tire heat |
//! | 2 | generation 10 | and wear at a fifth of GT2's speed |
//! | 3 | generation 11 | as 2 |
//! | 4 | generation 12 | and no added aids, half of GT3's yaw inertia |
//! | 5 | generation 13 | tire heat, tires warm from the start, half of GT3's yaw inertia, more wall friction |
//! | 6 | generation 14 | as 5 (classic's clutch rule comes with the generation) |
//! | 7 | generation 15 | as 5 (one press of a shift button, one gear) |

use classic_core::units::Classic;
use modern_core::settings::knobs::KnobText;
use modern_core::settings::ModernGlobals;
use modern_host::ModernModel;
use profile_classic::world::World;

/// Physics steps a second.
pub const RATE: u32 = 360;

/// The newest version of the settings: the one a new race runs.
pub const VERSION: u8 = 7;

/// Version `version`'s settings (1 to [`VERSION`]; None: no such version).
pub fn settings(version: u8) -> Option<ModernGlobals> {
    let defaults = ModernGlobals::generation;
    Some(match version {
        1 => ModernGlobals { tire_heat: true, ..defaults(10) },
        2 | 3 => ModernGlobals { tire_heat: true, wear_scale: 0.2, ..defaults(version + 8) },
        4 => ModernGlobals {
            tire_heat: true,
            wear_scale: 0.2,
            aids: 0.0,
            yaw_inertia_gt3: 0.5,
            ..defaults(12)
        },
        5..=VERSION => ModernGlobals {
            tire_heat: true,
            wear_cold: 0.0,
            yaw_inertia_gt3: 0.5,
            wall_friction: 0.4,
            ..defaults(version + 8)
        },
        _ => return None,
    })
}

/// Version `version`'s settings as a recording keeps them: the core's defaults generation and the knobs over it.
pub fn knob_text(version: u8) -> Option<KnobText> {
    let (generation, set) = match version {
        1 => (10, "tire_heat=on"),
        2 | 3 => (version + 8, "tire_heat=on,wear_scale=0.2"),
        4 => (12, "tire_heat=on,wear_scale=0.2,aids=0,yaw_inertia_gt3=0.5"),
        5..=VERSION => (version + 8, "tire_heat=on,wear_cold=0,yaw_inertia_gt3=0.5,wall_friction=0.4"),
        _ => return None,
    };
    Some(KnobText { generation, set })
}

/// A race on this profile: the core put into `world` with version `version`'s settings (`seed`: the race's start
/// seed, kept for the record). Err: no such version.
pub fn model(world: World<Classic>, seed: u64, version: u8) -> Result<ModernModel, String> {
    let settings = settings(version).ok_or_else(|| format!("Master has no settings version {version}"))?;
    ModernModel::new(world, RATE, settings, seed)
}

#[cfg(test)]
mod tests;
