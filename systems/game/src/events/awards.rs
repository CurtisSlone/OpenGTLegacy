//! The prize cars of sets: GT3 and GT4 give a car when every race of a cup, or of a whole
//! hall, is won. The rule is `career::award`'s; what an award gave is kept beside the events' results, under the
//! award's content ID (best 1, as many wins as times it gave), so a save needs nothing new.
//!
//! An event that cannot be raced yet ([`Book::not_yet`]) is not asked for, as with the events a locked hall asks
//! for. The awards for a share of a title's game are not given (OE6).

use career::award;
use career::payout;
use ovol::models::records::event::Award;

use super::book::Book;
use crate::garage::Garage;

/// The label of the facts line that counts a set (the disc names a cup, and not a whole hall).
pub(super) fn word(a: &Award) -> &'static str {
    if a.names.is_empty() { "Hall" } else { "Cup" }
}

/// The cars award `a` gave so far.
pub(super) fn given<'a>(garage: &'a Garage, a: &Award) -> &'a [String] {
    garage.events.results.get(&a.id).map_or(&[][..], |r| &r.given[..])
}

impl Book {
    /// The events of `a` that can be raced (none: the award is not for events, or cannot be read).
    fn asked<'a>(&'a self, a: &'a Award) -> Vec<&'a str> {
        let all = award::events(a).unwrap_or_default();
        all.into_iter().filter(|id| self.event(id).is_some_and(|e| self.not_yet(e).is_none())).collect()
    }

    /// The awards event `id` counts for, the smallest set first.
    pub(super) fn awards_of(&self, id: &str) -> Vec<&Award> {
        let mut v: Vec<(usize, &Award)> = self
            .awards
            .iter()
            .filter_map(|a| award::events(a).ok().filter(|l| l.contains(&id)).map(|l| (l.len(), a)))
            .collect();
        v.sort_by_key(|x| x.0);
        v.into_iter().map(|x| x.1).collect()
    }

    /// How many of the award's events are won, and how many it asks for (all, while none can be raced).
    pub(super) fn award_won(&self, a: &Award, garage: &Garage) -> (usize, usize) {
        let mut asked = self.asked(a);
        if asked.is_empty() {
            asked = award::events(a).unwrap_or_default();
        }
        (asked.iter().filter(|id| garage.events.wins(id) > 0).count(), asked.len())
    }

    /// The cars the awards of event `id` owe after its win, each with its award's content ID.
    pub(super) fn awards_due(&self, id: &str, garage: &Garage) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for a in self.awards_of(id) {
            let asked = self.asked(a);
            if !asked.contains(&id) {
                continue;
            }
            let wins = |e: &str| if asked.contains(&e) { garage.events.wins(e) } else { u32::MAX };
            let before = given(garage, a);
            let draw = garage.events.draw(&format!("award {} {}", a.id, before.len()));
            let due = award::due(a, &wins, before).map_err(|e| format!("{e:?}"));
            match due.and_then(|d| payout::pick(&d, draw).map(|p| p.iter().map(|p| p.car.clone()).collect::<Vec<_>>())) {
                Ok(cars) => out.extend(cars.into_iter().map(|c| (a.id.clone(), c))),
                Err(e) => crate::race::log(&format!("events: {}: {e}", a.id)),
            }
        }
        out
    }
}
