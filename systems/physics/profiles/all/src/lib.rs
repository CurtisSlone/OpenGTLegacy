//! The set of physics profiles. [`load`] makes the model of the physics a race runs; it is the one place that
//! names the profile crates. The rest maps a [`Level`] to the choice a recording keeps and back, per level set.
//!
//! A level set is a numbered state of all the levels' settings. A session keeps the set it began with
//! (`level-set` in game.cfg), so a level picked inside an older session gets the settings of that set:
//!
//! | Set | Amateur | Professional | Master |
//! |---|---|---|---|
//! | 1 | version 1 | version 1 | version 1 |
//! | 2 | 1 | 1 | 2 |
//! | 3 | 2 | 2 | 3 |
//! | 4 | 3 | 3 | 4 |
//! | 5 | 4 | 4 | 5 |
//! | 6, 7 | 5 | 5 | 6 |
//! | 8 | 6 | 6 | 7 |
//!
//! Each version is described in its profile's crate.

use classic_core::units::Classic;
use modern_core::settings::knobs::KnobText;
use modern_host::ModernModel;
use physics::{Level, ModelKind, ModernKnobs, Physics, PhysicsChoice};
use profile_classic::world::World;
use profile_classic_model::ClassicModel;

/// The level set of this build: the one a new session begins with.
pub const LEVEL_SET: u8 = 8;

/// The model of the physics `choice` names, with `world` as its race, before the first tick (`seed`: the race's
/// start seed). A choice that is a level's, in any level set, runs that profile's typed settings; any other modern
/// choice runs the core with its knobs as read. Err: a rate or a knob that cannot run.
pub fn load(world: World<Classic>, choice: &PhysicsChoice, seed: u64) -> Result<Physics, String> {
    if choice.model == ModelKind::Classic {
        return Ok(Physics::of(ClassicModel::new(world)));
    }
    choice.modern.check()?;
    let model = match version_of(&choice.modern) {
        Some((Level::Amateur, v)) => profile_amateur::model(world, seed, v)?,
        Some((Level::Professional, v)) => profile_professional::model(world, seed, v)?,
        Some((Level::Master, v)) => profile_master::model(world, seed, v)?,
        _ => ModernModel::new(world, choice.modern.rate, choice.modern.globals()?, seed)?,
    };
    Ok(Physics::of(model))
}

/// What this crate reads of a modern profile.
struct Modern {
    /// Physics steps a second.
    rate: u32,
    /// The newest version of its settings.
    newest: u8,
    /// A version's settings as a recording keeps them.
    text: fn(u8) -> Option<KnobText>,
}

/// A modern level's profile (None: Classic).
fn profile(level: Level) -> Option<Modern> {
    use {profile_amateur as amateur, profile_master as master, profile_professional as professional};
    let of = |rate, newest, text| Some(Modern { rate, newest, text });
    match level {
        Level::Classic => None,
        Level::Amateur => of(amateur::RATE, amateur::VERSION, amateur::knob_text),
        Level::Professional => of(professional::RATE, professional::VERSION, professional::knob_text),
        Level::Master => of(master::RATE, master::VERSION, master::knob_text),
    }
}

/// The modern level and version whose recorded text `knobs` is, if any.
fn version_of(knobs: &ModernKnobs) -> Option<(Level, u8)> {
    Level::ALL.into_iter().find_map(|level| {
        let p = profile(level)?;
        let same = |t: KnobText| (p.rate, t.generation, t.set) == (knobs.rate, knobs.generation, &*knobs.set);
        (1..=p.newest).find(|v| (p.text)(*v).is_some_and(same)).map(|v| (level, v))
    })
}

/// The version of a modern level's settings in level set `set` (a set above this build's reads as its own).
fn version_in(level: Level, set: u8) -> u8 {
    let master = level == Level::Master;
    match set {
        8.. if master => 7,
        8.. => 6,
        6 | 7 if master => 6,
        6 | 7 => 5,
        3..=5 if master => set,
        3..=5 => set - 1,
        2 if master => 2,
        _ => 1,
    }
}

/// The level's choice in this build ([`LEVEL_SET`]).
pub fn choice(level: Level) -> PhysicsChoice {
    choice_in(level, LEVEL_SET)
}

/// The level's choice in level set `set`, as a recording keeps it.
pub fn choice_in(level: Level, set: u8) -> PhysicsChoice {
    let Some(p) = profile(level) else {
        return PhysicsChoice::classic();
    };
    match (p.text)(version_in(level, set)) {
        Some(t) => PhysicsChoice {
            model: ModelKind::Modern,
            modern: ModernKnobs { rate: p.rate, generation: t.generation, set: t.set.into() },
        },
        // (every version a set names is one the profile has; the tests check each)
        None => PhysicsChoice::modern(),
    }
}

/// The level a choice is in this build, if it is one (classic with any modern knobs is Classic).
pub fn level_of(c: &PhysicsChoice) -> Option<Level> {
    level_of_in(c, LEVEL_SET)
}

/// The level a choice is in level set `set`.
pub fn level_of_in(c: &PhysicsChoice, set: u8) -> Option<Level> {
    if c.model == ModelKind::Classic {
        return Some(Level::Classic);
    }
    Level::ALL.into_iter().find(|l| choice_in(*l, set) == *c)
}

/// A choice's name on a page: the level's, or Modern for knobs that are no level's.
pub fn name(c: &PhysicsChoice) -> &'static str {
    level_of(c).map_or("Modern", Level::name)
}

/// A choice's word in game.cfg: the level's, or modern beside the `modern-` lines.
pub fn key(c: &PhysicsChoice) -> &'static str {
    level_of(c).map_or("modern", Level::key)
}

#[cfg(test)]
mod tests;
