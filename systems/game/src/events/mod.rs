//! GT Mode's events: the installed career records as the halls show them ([`book`]), what
//! a finish pays ([`settle`]), what the career keeps of it ([`log`]) and the game's steps from a hall to the race and back
//! (`run`). The page is `menu::events`, the rules the
//! `career` crate's; the race itself is [`crate::race`] on the event's own GT2 record.

mod awards;
pub mod book;
pub mod known;
pub mod leagues;
pub mod license;
#[cfg(test)]
pub(crate) mod live;
#[cfg(test)]
pub(crate) mod lane_live;
#[cfg(test)]
pub(crate) mod long_live;
pub mod log;
mod pages;
pub mod programs;
pub mod rally;
mod run;
pub mod settle;
pub mod shipped;
pub mod title;
mod words;

use menu::events::Hall;

use crate::race::EventCode;

/// The event being driven, from its start to the way back to its hall. A championship's rounds are one after the
/// other: its points are kept here only (leaving it gives it up, as in GT2).
#[derive(Clone, PartialEq, Eq)]
pub struct Running {
    /// The event's content ID, and what its race is asked for by (GT2's own ID; another title's: the content ID).
    pub event: String,
    pub code: EventCode,
    pub hall: Hall,
    /// The physics the league it was entered from sets, for all its rounds (None: the player's own).
    pub physics: Option<leagues::SetPhysics>,
    /// The field's seed (a championship's field is the same in each round).
    pub seed: u32,
    /// The round driven now, from 1 (0: a single race), and how many there are.
    pub round: u8,
    pub rounds: u8,
    /// The points so far, by car of the field (the player's first); empty before the first round's end.
    pub points: Vec<i64>,
    /// The round's result was paid: what comes next is the next round or the hall.
    pub paid: bool,
    /// The opponents, drawn once when the first race loads and kept to the last round (None: not drawn yet).
    pub field: Option<Vec<crate::mixed::Rival>>,
    /// Entered through the page before a race ([`crate::prerace`]): its later rounds have the page too. Not in the dump: the
    /// page is a state of its own there.
    pub page: bool,
}

impl std::fmt::Debug for Running {
    /// The derived text, with a league's physics and the field only when there is one (the dumps from before keep their text).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("Running");
        d.field("event", &self.event)
            .field("code", &self.code)
            .field("hall", &self.hall)
            .field("seed", &self.seed)
            .field("round", &self.round)
            .field("rounds", &self.rounds)
            .field("points", &self.points)
            .field("paid", &self.paid);
        if let Some(p) = &self.physics {
            d.field("physics", &p.level);
        }
        if let Some(x) = self.field.as_ref().filter(|x| !x.is_empty()) {
            d.field("field", &crate::mixed::words(x));
        }
        d.finish()
    }
}
