//! Vibration: the two motors every controller here has ([`Motors`]), and when a slot's are sent (`Shaker`).
//!
//! The game says each tick what every slot's motors should do ([`crate::feed::PadFeed::shake`]); the pad thread
//! sends it. It is sent when it changed, again every second while a motor runs, and it is nothing at all once the
//! game has not spoken for a quarter second (it loads, it stalls, it is gone), so no motor is left on.

use std::time::{Duration, Instant};

/// A running motor is told again this often (some controllers stop by themselves).
const AGAIN: Duration = Duration::from_secs(1);
/// The game's word counts this long.
pub(crate) const SILENT: Duration = Duration::from_millis(250);
/// What a controller did not take is tried again after this.
const RETRY: Duration = Duration::from_millis(100);

/// The motors' levels, 0 to 255: the heavy one (left, low) and the light one (right, high).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Motors {
    pub strong: u8,
    pub weak: u8,
}

impl Motors {
    pub const OFF: Motors = Motors { strong: 0, weak: 0 };

    pub(crate) fn pack(self) -> u16 {
        u16::from_be_bytes([self.strong, self.weak])
    }

    pub(crate) fn unpack(v: u16) -> Motors {
        let [strong, weak] = v.to_be_bytes();
        Motors { strong, weak }
    }
}

/// What one slot's controller was told last.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Shaker {
    /// None: not known (the last one was not taken).
    told: Option<Motors>,
    at: Option<Instant>,
}

impl Default for Shaker {
    /// A controller that comes is at rest: it is told nothing until it is to move.
    fn default() -> Self {
        Shaker { told: Some(Motors::OFF), at: None }
    }
}

impl Shaker {
    /// Whether `want` is to be sent at `now`.
    pub(crate) fn due(&self, want: Motors, now: Instant) -> bool {
        let since = self.at.map(|t| now.saturating_duration_since(t));
        match self.told {
            None => since.is_none_or(|s| s >= RETRY),
            Some(t) if t != want => true,
            Some(t) => t != Motors::OFF && since.is_none_or(|s| s >= AGAIN),
        }
    }

    /// `want` was sent at `now`; `taken`: the controller has it.
    pub(crate) fn sent(&mut self, want: Motors, taken: bool, now: Instant) {
        self.told = taken.then_some(want);
        self.at = Some(now);
    }

    /// The controller went away. If it was running, the next one in the slot is told to rest first.
    pub(crate) fn gone(&mut self) {
        if self.told != Some(Motors::OFF) {
            self.told = None;
        }
        self.at = None;
    }
}

#[cfg(test)]
mod tests;
