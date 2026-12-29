//! What a finish gives: the money by place every time, a championship's bonus, and the prize
//! car: an event with one car gives it on its first win; events that share a list of cars give one not given yet per
//! win until all are given. Which car, and its paint, come from the career's own seed ([`super::log`]). A win may give a
//! graded part as well ([`career::parts::prize`]): it goes into the garage, on no car.

use career::payout::{self, Finish, Rules};
use career::parts::Make;
use career::parts::prize::{self, Tier, Win, Won};
use ovol::models::records::event::Event;

use super::book::Book;
use crate::garage::{Came, Garage, OwnedCar};

/// What a finish gave.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settled {
    pub credits: i64,
    /// The prize car's content ID; its place in the garage is the last.
    pub car: Option<String>,
    /// The cars its sets gave, all won now ([`super::awards`]).
    pub sets: Vec<String>,
    /// The part, as it is in the garage.
    pub part: Option<Won>,
}

/// What a part won is drawn from.
#[derive(Clone, Copy, Debug)]
pub struct ToWin<'a> {
    /// What the car that won is offered ([`crate::garage::shop::Shop::can_win`]; [`prize::Career::offers`]).
    pub offers: &'a [(&'static str, u8)],
    /// Whose parts they are ([`crate::garage::shop::Shop::today`]).
    pub today: career::parts::roll::Today,
}

/// Draws a prize part for the career of `garage` from `from`, the draws named for `what`.
pub(super) fn draw_part<T>(
    garage: &Garage,
    from: ToWin<'_>,
    what: &str,
    f: impl FnOnce(&prize::Career<'_>) -> T,
) -> T {
    let owned: Vec<(&str, u8, &Make)> = garage.graded_parts().map(|(_, p, m)| (p.kind.as_str(), p.stage, m)).collect();
    let draw = |w: &str| garage.events.draw64(&format!("part {what} {w}"));
    f(&prize::Career { offers: from.offers, owned: &owned, today: from.today, draw: &draw })
}

/// The prize cars of `event` not given yet. An event with several shares them with the events of its group that
/// list the same ones.
pub fn left(book: &Book, garage: &Garage, event: &Event) -> Vec<String> {
    let list = |e: &Event| -> Vec<String> { e.rewards.prizes.iter().map(|p| p.car.clone()).collect() };
    let cars = list(event);
    let given = |id: &str| garage.events.results.get(id).map_or(&[][..], |r| &r.given[..]);
    let taken: Vec<&String> = if cars.len() > 1 {
        book.events
            .iter()
            .filter(|e| e.group == event.group && list(e) == cars)
            .flat_map(|e| given(&e.id))
            .collect()
    } else {
        given(&event.id).iter().collect()
    };
    cars.iter().filter(|c| !taken.contains(c)).cloned().collect()
}

/// Pays `finish` in `event` into `garage` and keeps its result. `paints`: how many paints a car has and the number the
/// garage keeps for the k-th. `parts`: what a part is drawn from (None: no
/// parts are won, the `graded-parts` option is off). A championship's round pays its money only; its end ([`Finish::Series`]) is the result
/// kept.
pub fn settle(
    book: &Book,
    garage: &mut Garage,
    event: &Event,
    finish: Finish,
    paint: &dyn Fn(&str, u32) -> Option<u32>,
    parts: Option<ToWin<'_>>,
) -> Result<Settled, String> {
    let pay = payout::payout(event, finish, &Rules::OURS);
    garage.progress.credits = payout::add_credits(garage.progress.credits, pay.credits, &Rules::OURS);
    let mut out = Settled { credits: pay.credits, ..Settled::default() };
    let place = match finish {
        Finish::Round { .. } => return Ok(out),
        Finish::Race { place } => place,
        Finish::Series { standing } => standing,
    };
    let here = left(book, garage, event);
    let open: Vec<_> = pay.candidates.into_iter().filter(|p| here.contains(&p.car)).collect();
    let wins = garage.events.wins(&event.id);
    let draw = garage.events.draw(&format!("prize {} {wins}", event.id));
    // (the record's pick is one per condition; a list of cars that are all given would give each at once)
    if let Some(p) = payout::pick(&open, draw)?.first() {
        give(garage, &p.car, &format!("{} {wins}", event.id), paint);
        out.car = Some(p.car.clone());
    }
    if let Some(from) = parts.filter(|_| place == 1) {
        let before = garage.events.results.get(&event.id).map_or(&[][..], |r| &r.given[..]);
        let tier = |e: &Event| Tier::of(e, &book.licenses);
        let win = Win { event, tier: tier(event), number: wins + 1, given: before, car: out.car.is_some() };
        out.part = draw_part(garage, from, &format!("{} {wins}", event.id), |c| {
            prize::of_win(&win, &|id| book.event(id).map(tier), c)
        });
        if let Some(w) = &out.part {
            garage.win_part(w)?;
        }
    }
    let given: Vec<String> = out.car.iter().cloned().chain(out.part.iter().filter_map(|w| w.keep.clone())).collect();
    garage.events.finished(&event.id, place, &given);
    if place == 1 {
        for (award, car) in book.awards_due(&event.id, garage) {
            let n = garage.events.wins(&award);
            give(garage, &car, &format!("{award} {n}"), paint);
            garage.events.finished(&award, 1, std::slice::from_ref(&car));
            out.sets.push(car);
        }
    }
    Ok(out)
}

/// A prize car into the garage, its paint drawn for `what`.
fn give(garage: &mut Garage, car: &str, what: &str, paint: &dyn Fn(&str, u32) -> Option<u32>) {
    let color = paint(car, garage.events.draw(&format!("paint {what}")));
    garage.cars.push(OwnedCar {
        color,
        mileage_m: Some(0),
        day: Some(garage.progress.day),
        ..OwnedCar::stock(car, Came::Prize)
    });
    garage.current.get_or_insert(garage.cars.len() - 1);
}

#[cfg(test)]
mod tests;
