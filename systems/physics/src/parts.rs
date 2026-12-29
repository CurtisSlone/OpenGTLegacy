//! The modern strategy as its own type, read back from a classic race, which holds it through `profile_classic`'s
//! hook ([`profile_classic::hooks::Modern`]).

use classic_core::units::Classic;
use profile_classic::world::Race;

use modern_core::state::ModernPhysics;

/// A classic race's modern strategy, typed.
pub trait RaceParts {
    /// The modern strategy's state, when the race runs it.
    fn modern(&self) -> Option<&ModernPhysics>;
    fn modern_mut(&mut self) -> Option<&mut ModernPhysics>;
}

impl RaceParts for Race<Classic> {
    fn modern(&self) -> Option<&ModernPhysics> {
        modern_core::state::modern_of(&self.modern)
    }

    fn modern_mut(&mut self) -> Option<&mut ModernPhysics> {
        modern_core::state::modern_of_mut(&mut self.modern)
    }
}
