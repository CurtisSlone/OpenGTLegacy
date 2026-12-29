//! Which physics a race runs, as data: the model and, for modern, its knobs in the form a recording keeps. Chosen
//! per race and written into the recording's start files. Nothing here reads the environment or a process-wide
//! value. [`Level`] names the profiles; each profile's settings are in its own crate.

use modern_core::settings::ModernGlobals;
use modern_core::settings::generations::DEFAULTS_GENERATION;

/// The physics model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ModelKind {
    /// GT2's classic integer tick, exact.
    #[default]
    Classic,
    /// The modern core: f64, real units, 60 to 600 steps a second.
    Modern,
}

impl ModelKind {
    pub fn parse(s: &str) -> Option<ModelKind> {
        match s {
            "classic" => Some(ModelKind::Classic),
            "modern" => Some(ModelKind::Modern),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ModelKind::Classic => "classic",
            ModelKind::Modern => "modern",
        }
    }
}

/// The modern model's knobs as a recording keeps them: the step rate, the defaults generation and the knobs set
/// by name on top (`name=value,name=value`). [`ModernKnobs::globals`] gives the typed settings they stand for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModernKnobs {
    /// Steps per second: 120; 60, 150, 300 and 600 also divide the race clock, and 360 runs
    /// three steps in each tick of a 120 Hz world.
    pub rate: u32,
    /// The defaults generation (1 to [`DEFAULTS_GENERATION`]).
    pub generation: u8,
    /// Knobs by name over the generation's defaults (empty: none).
    pub set: String,
}

impl Default for ModernKnobs {
    /// 120 steps a second, the newest generation, nothing set.
    fn default() -> Self {
        ModernKnobs {
            rate: 120,
            generation: DEFAULTS_GENERATION,
            set: String::new(),
        }
    }
}

impl ModernKnobs {
    /// The settings the step reads ([`modern_core::settings::knobs::resolve`]). Err: a generation out of range or a
    /// knob that does not read.
    pub fn globals(&self) -> Result<ModernGlobals, String> {
        modern_core::settings::knobs::resolve(self.generation, &self.set)
    }

    /// Checks the rate ([`modern_core::state::check_rate`]) and the knobs.
    pub fn check(&self) -> Result<(), String> {
        modern_core::state::check_rate(self.rate)?;
        self.globals().map(|_| ())
    }
}

/// The physics a race runs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PhysicsChoice {
    pub model: ModelKind,
    /// Read only when `model` is modern.
    pub modern: ModernKnobs,
}

impl PhysicsChoice {
    pub fn classic() -> PhysicsChoice {
        PhysicsChoice::default()
    }

    /// Modern with the newest defaults.
    pub fn modern() -> PhysicsChoice {
        PhysicsChoice {
            model: ModelKind::Modern,
            modern: ModernKnobs::default(),
        }
    }
}

/// The physics profiles by name, for the Options page and the leagues.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    /// GT2's own physics, 30 steps a second.
    Classic,
    /// Modern at 60 steps a second: the most forgiving handling, a little more grip, gentle collisions.
    Amateur,
    /// Modern at 120 steps a second, on tires that start a race cold and wear slowly.
    Professional,
    /// Modern at 360 steps a second, nearest to a real car's handling, with tires that warm up and overheat and
    /// walls that cost more speed.
    Master,
}

impl Level {
    pub const ALL: [Level; 4] = [Level::Classic, Level::Amateur, Level::Professional, Level::Master];

    /// The name in game.cfg.
    pub fn key(self) -> &'static str {
        match self {
            Level::Classic => "classic",
            Level::Amateur => "amateur",
            Level::Professional => "professional",
            Level::Master => "master",
        }
    }

    /// The name on a page.
    pub fn name(self) -> &'static str {
        match self {
            Level::Classic => "Classic",
            Level::Amateur => "Amateur",
            Level::Professional => "Professional",
            Level::Master => "Master",
        }
    }

    pub fn parse(s: &str) -> Option<Level> {
        Level::ALL.into_iter().find(|l| l.key() == s)
    }
}

#[cfg(test)]
mod tests;
