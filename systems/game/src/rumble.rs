//! Vibration: what each controller's motors do after a tick ([`Game::motors`]).
//!
//! The levels are GT2's, made by the physics for every car on every level of it: the heavy motor from the front wheels'
//! slip, the suspension, curbs and hits, the light one in the first fifth of a second after a hit. They are read
//! from the race world's feel, which the race mutes. Read only: nothing in the game depends on them, and a recording
//! has none of it but the setting.

use engine_controller::rumble::Motors;

use crate::pad::players::PLAYERS;
use crate::state::{GameState, RaceStep};
use crate::Game;

/// How strong a player's controller vibrates (`vibration = off | low | medium | high`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Vibration {
    Off,
    Low,
    #[default]
    Medium,
    High,
}

impl Vibration {
    pub const ALL: [Vibration; 4] = [Vibration::Off, Vibration::Low, Vibration::Medium, Vibration::High];

    pub fn word(self) -> &'static str {
        ["off", "low", "medium", "high"][self as usize]
    }

    pub fn name(self) -> &'static str {
        ["Off", "Low", "Medium", "High"][self as usize]
    }

    pub fn parse(s: &str) -> Result<Vibration, String> {
        Vibration::ALL.into_iter().find(|v| v.word() == s).ok_or(format!("{s:?}: off, low, medium or high"))
    }

    /// The motors for GT2's two levels (0 to 255; on or off). Steps of 8, so that what nobody feels is not sent.
    pub fn motors(self, big: u8, small: bool) -> Motors {
        // (High: as GT2 says it)
        let of = |v: u32| ((v * [0, 35, 65, 100][self as usize]).div_ceil(100).div_ceil(8) * 8).min(255) as u8;
        Motors { strong: of(u32::from(big)), weak: of(if small { 255 } else { 0 }) }
    }
}

/// How long a changed setting is felt, ticks.
const BUZZ: u64 = crate::TICK_RATE.hz() * 3 / 10;

impl Game {
    /// Player `p`'s setting was changed: it is felt.
    pub(crate) fn buzz(&mut self, p: usize) {
        self.buzz = Some((p, self.clock.tick() + BUZZ));
    }

    /// The motors of each controller slot: the players' own cars' while they drive, all at rest in the menus, the pause, a
    /// replay and after the finish.
    pub fn motors(&self) -> [Motors; 4] {
        let c = &self.session.controls;
        let there = self.input.pads.map(|p| p.is_some());
        let mut out = [Motors::OFF; 4];
        let race = self.race.as_ref().filter(|_| matches!(self.state, GameState::Race(RaceStep::Holding | RaceStep::Racing)));
        for p in 0..PLAYERS {
            let Some(slot) = c.slot_of(p, there) else { continue };
            let buzzes = race.is_none() && self.buzz.is_some_and(|(q, until)| q == p && self.clock.tick() <= until);
            let (big, small) = match race {
                Some(r) if p < r.racing => r.rumble(p).unwrap_or_default(),
                _ if buzzes => (200, false),
                _ => continue,
            };
            out[slot] = c.players[p].vibration.motors(big, small);
        }
        out
    }
}

impl crate::race::RaceSession {
    /// GT2's two levels of player `p`'s car. None: the player does not drive it, or the race mutes it (the pause, a
    /// replay, past the finish).
    pub fn rumble(&self, p: usize) -> Option<(u8, bool)> {
        let f = self.camera.world.physics.feel.rows.get(p).copied().flatten()?;
        Some((f.big, f.small))
    }
}

#[cfg(test)]
mod tests;
