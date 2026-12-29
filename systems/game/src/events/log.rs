//! What the career keeps of its events: the best place and the wins of each, the prize
//! cars already given, and the seed every prize draw is made from. Kept with the garage (`EVNT` chunk,
//! [`crate::garage::file`]).
//!
//! A draw has no running state: it is a hash of the seed and of what it is for ([`EventLog::draw`]), so playing the
//! events in another order changes no prize, and a recording, which holds the garage it started with, gives the same
//! ones.

use std::collections::BTreeMap;

use career::license::TestResult;

/// What is kept of one event (or series).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EventResult {
    /// The best place (1: won). A series: the best final standing.
    pub best: u32,
    /// How many times it was won.
    pub wins: u32,
    /// The prize cars it gave (content IDs), in order.
    pub given: Vec<String>,
}

/// The career's events.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EventLog {
    /// The seed of the prize draws (0: not set; the window sets it from the clock, once).
    pub seed: u64,
    /// By event content ID.
    pub results: BTreeMap<String, EventResult>,
    /// The license tests' medals and best times, by test content ID (the save's `LICN` chunk).
    pub tests: BTreeMap<String, TestResult>,
}

impl EventLog {
    /// Nothing to save of the events (the tests have their own chunk).
    pub fn is_empty(&self) -> bool {
        self.seed == 0 && self.results.is_empty()
    }

    /// The best place in `event` (None: never finished).
    pub fn best(&self, event: &str) -> Option<u32> {
        self.results.get(event).map(|r| r.best)
    }

    /// How many times `event` was won.
    pub fn wins(&self, event: &str) -> u32 {
        self.results.get(event).map_or(0, |r| r.wins)
    }

    /// What is kept of license test `id` (nothing yet: the default).
    pub fn test(&self, id: &str) -> TestResult {
        self.tests.get(id).copied().unwrap_or_default()
    }

    /// A finish of `event` at `place` (from 1), with the prize cars it gave.
    pub fn finished(&mut self, event: &str, place: u32, given: &[String]) {
        let r = self.results.entry(event.to_string()).or_default();
        r.best = if r.best == 0 { place } else { r.best.min(place) };
        r.wins = r.wins.saturating_add(u32::from(place == 1));
        r.given.extend_from_slice(given);
    }

    /// The draw for `what` (`prize gt2-event-gta0001 0`): the same seed and words, the same number.
    pub fn draw(&self, what: &str) -> u32 {
        (self.draw64(what) >> 32) as u32
    }

    /// [`EventLog::draw`] with all 64 bits, for a draw that reads more than one number from it (a part's roll).
    pub fn draw64(&self, what: &str) -> u64 {
        // SplitMix64's step on the seed and the words' FNV-1a
        let mut z = self.seed ^ crate::record::fnv1a(what.as_bytes());
        engine_core::splitmix::next(&mut z)
    }
}

#[cfg(test)]
mod tests;
