//! A controller slot's menu actions ([`Slots`]): connects and disconnects, and the actions of each slot's states
//! through a [`PadMapper`]. The states come from `engine_controller` (its `feed::PadFeed`).

use engine_controller::PadSnapshot;

use crate::{MenuAction, PadMapper};

/// What a poll found.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PadEvent {
    /// A controller appeared in slot (0 to 3).
    Connected(u8),
    /// The controller in slot went away.
    Disconnected(u8),
    /// An action from slot.
    Action(u8, MenuAction),
}

/// How often an empty slot is checked, seconds.
pub const EMPTY_SLOT_CHECK: f64 = 1.0;

/// The slot bookkeeping, apart from the platform read (so it is testable anywhere).
#[derive(Debug, Default)]
pub struct Slots {
    mappers: [Option<PadMapper>; 4],
    next_check: [f64; 4],
}

impl Slots {
    /// True when slot `i` is due a read at `now` (connected, or an empty slot's check time).
    pub fn due(&self, i: usize, now: f64) -> bool {
        self.mappers[i].is_some() || now >= self.next_check[i]
    }

    /// Slot `i` read at `now`: `state` its snapshot, None when nothing is connected there.
    pub fn feed(&mut self, i: usize, state: Option<PadSnapshot>, now: f64, out: &mut Vec<PadEvent>) {
        let slot = i as u8;
        match (state, &mut self.mappers[i]) {
            (Some(s), Some(m)) => out.extend(m.update(&s, now).into_iter().map(|a| PadEvent::Action(slot, a))),
            (Some(s), None) => {
                out.push(PadEvent::Connected(slot));
                let mut m = PadMapper::default();
                // buttons held while plugging in do not fire
                let _ = m.update(&s, now);
                self.mappers[i] = Some(m);
            }
            (None, Some(_)) => {
                out.push(PadEvent::Disconnected(slot));
                self.mappers[i] = None;
                self.next_check[i] = now + EMPTY_SLOT_CHECK;
            }
            (None, None) => self.next_check[i] = now + EMPTY_SLOT_CHECK,
        }
    }

    /// The connected slots.
    pub fn connected(&self) -> Vec<u8> {
        (0..4u8).filter(|&i| self.mappers[i as usize].is_some()).collect()
    }
}

#[cfg(test)]
mod tests;
