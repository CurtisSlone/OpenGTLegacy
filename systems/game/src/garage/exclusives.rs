//! The dealer exclusives in the career: what a maker's dealer has of the
//! parts made for a car's model line today, who may buy one, and the purchase. The lines and the parts are
//! [`career::parts::exclusive`]'s. A part bought is loose in the garage; GT Auto fits it like any graded part
//! ([`super::shop`]), on cars of its line only.

use career::parts::exclusive::{Exclusive, Line, line_of};
use career::parts::{Grade, Make, stock};
use menu::dealers::exclusive::{Shelf, ShelfRow};
use menu::garage::Units;
use cardb::shop::Item;

use super::gtauto::{mod_line, stage_name};
use super::parts::{Origin, Part};
use super::shop::{Offer, Refusal, Shop, graded_price};
use super::Garage;

/// Whether the career holds the license of a level (`B`, `A`, `IA`).
pub type Holds<'a> = &'a dyn Fn(&str) -> bool;

/// An exclusive of a car's line, as its dealer has it today.
struct Today {
    part: &'static Exclusive,
    /// What the car is offered that the part goes on as (None: the car does not take it).
    offer: Option<Offer>,
    /// This period's copy (None: none, or it was bought).
    make: Option<Make>,
}

fn blank(p: &Exclusive, make: Option<Make>) -> Part {
    Part { make, origin: Origin::Dealer, ..Part::blank(p.kind, p.stage) }
}

impl Garage {
    /// Some car of `line` is in the garage.
    fn owns_one_of(&self, line: &Line) -> bool {
        self.cars.iter().any(|c| line.cars.contains(&c.id.as_str()))
    }

    /// The exclusives of `line` the dealer has today, without those bought from it and still owned.
    fn dealer_stock(&self, line: &Line) -> [Option<Make>; 3] {
        let all = stock::exclusives(line, stock::period(self.progress.day), &|w| self.events.draw64(w));
        all.map(|m| m.filter(|m| !self.graded_parts().any(|(.., mine)| mine == m)))
    }

    /// Car `id`'s line and its exclusives today (None: no line has the car).
    fn exclusives_today(&self, shop: &Shop, id: &str) -> Option<(&'static Line, [Today; 3])> {
        let line = line_of(id)?;
        // (a car that takes no parts, as a few race cars, is offered none)
        let offers = shop.offers(id).unwrap_or_default();
        let mut makes = self.dealer_stock(line);
        let today = [0, 1, 2].map(|k| {
            let part = &line.parts[k];
            let top = offers.iter().filter(|o| o.item.kind().id == part.kind && o.item.stage() <= part.stage);
            Today { part, offer: top.max_by_key(|o| o.item.stage()).copied(), make: makes[k].take() }
        });
        Some((line, today))
    }

    /// The price of `t` for this career, or why it cannot buy it.
    fn may_buy(&self, shop: &Shop, line: &Line, t: &Today, holds: Holds<'_>) -> Result<i64, Refusal> {
        let item = Item::of(t.part.kind, t.part.stage);
        let offer = t.offer.ok_or_else(|| {
            Refusal::NotOffered(item.map_or_else(|| t.part.kind.to_string(), |i| shop.kind_name(i.kind())))
        })?;
        if !self.owns_one_of(line) {
            return Err(Refusal::NotAnOwner(line.name.into()));
        }
        if !holds(t.part.license) {
            return Err(Refusal::License(t.part.license.into()));
        }
        let make = t.make.as_ref().ok_or_else(|| Refusal::SoldOut(stock::days_left(self.progress.day)))?;
        let (price, held) = (graded_price(offer.price, make), self.progress.credits);
        if held < price {
            return Err(Refusal::Credits { price, held });
        }
        Ok(price)
    }

    /// Buys exclusive `k` (0 to 2) of car `id`'s line at that car's price: it goes into the garage, on no car. Returns
    /// its name and the price. A refused purchase changes nothing.
    pub fn buy_exclusive(
        &mut self,
        shop: &Shop,
        id: &str,
        k: usize,
        holds: Holds<'_>,
    ) -> Result<(&'static str, i64), Refusal> {
        let none = || Refusal::Data(format!("no exclusive {k} for {id}"));
        let (line, today) = self.exclusives_today(shop, id).ok_or_else(none)?;
        let t = today.get(k).ok_or_else(none)?;
        let price = self.may_buy(shop, line, t, holds)?;
        let part = blank(t.part, t.make.clone());
        let id = self.next_part().map_err(Refusal::Data)?;
        self.progress.spend(price).map_err(Refusal::Data)?;
        self.loose.push(Part { id, paid: Some(price), ..part });
        Ok((t.part.name, price))
    }

    /// What the dealer's page shows under Dealer Exclusive for car `id` (None: no line has the car).
    pub fn shelf(&self, shop: &Shop, id: &str, holds: Holds<'_>, u: Units) -> Option<Shelf> {
        let (line, today) = self.exclusives_today(shop, id)?;
        let rows = today.iter().map(|t| {
            let item = t.offer.map(|o| o.item).or(Item::of(t.part.kind, t.part.stage));
            let part = item.map_or_else(String::new, |i| stage_name(i.kind(), i.stage(), &shop.kind_name(i.kind())));
            // the copy's own amounts, or what one can have
            let gives = |&(key, e, (lo, hi)): &(char, _, (i32, i32))| {
                let rolled = t.make.as_ref().and_then(|m| m.mods.iter().find(|m| m.key == key));
                match rolled.and_then(|m| m.effects.first()) {
                    Some(&(e, v)) => mod_line(e, v, u),
                    None => {
                        let (lo, hi) = (mod_line(e, lo, u), mod_line(e, hi, u));
                        menu::gtauto::Mod { name: lo.name, value: format!("{} to {}", lo.value, hi.value) }
                    }
                }
            };
            let mine = |p: &Part| p.grade() == Grade::Exclusive && p.kind == t.part.kind && p.made_for() == Some(line);
            ShelfRow {
                name: t.part.name.into(),
                part,
                license: t.part.license.into(),
                gives: t.part.mods.iter().map(gives).collect(),
                price: t.offer.zip(t.make.as_ref()).map(|(o, m)| graded_price(o.price, m)),
                owned: self.graded_parts().filter(|(_, p, _)| mine(p)).count(),
                refused: self.may_buy(shop, line, t, holds).err().map(|e| e.told()),
            }
        });
        Some(Shelf {
            car: id.into(),
            line: line.name.into(),
            days: stock::days_left(self.progress.day),
            rows: rows.collect(),
        })
    }
}

impl Part {
    /// The model line it was made for (None: it is no exclusive).
    pub fn made_for(&self) -> Option<&'static Line> {
        career::parts::exclusive::line_of_brand(&self.make.as_ref()?.brand)
    }
}

impl Refusal {
    /// The reason as the dealer's page tells it.
    fn told(&self) -> String {
        match self {
            Refusal::NotOffered(_) => "This car does not take it.".into(),
            Refusal::NotAnOwner(_) => "Only for owners of this model.".into(),
            Refusal::License(l) => format!("You need the {l} license."),
            Refusal::SoldOut(n) => format!("Sold out. New parts in {}.", days(*n)),
            Refusal::Credits { price, held } => {
                format!("Not enough credits: {} more needed.", menu::dealers::buy::credits_text(price - held))
            }
            e => e.to_string(),
        }
    }
}

/// `1 day`, `4 days`
fn days(n: u32) -> String {
    format!("{n} day{}", if n == 1 { "" } else { "s" })
}

impl crate::Game {
    /// The license levels the exclusives ask for that the career holds.
    fn held_licenses(&mut self) -> Vec<String> {
        self.event_book();
        let Some(b) = &self.event_book else { return Vec::new() };
        ["B", "A", "IA"].into_iter().filter(|l| b.holds_level(l, &self.garage)).map(String::from).collect()
    }

    /// The dealer's page shows the exclusives of the car it is on (none with graded parts off, and on Used Cars).
    /// `anew`: the garage, the credits or the day changed.
    pub(crate) fn show_exclusives(&mut self, anew: bool) {
        let c = &self.session.controls;
        let on = c.graded_parts && c.exclusives;
        let car = self.menu.dealers.shelf_car().filter(|id| on && line_of(id).is_some()).map(String::from);
        let shown = self.menu.dealers.shelf.as_ref().map(|s| s.car.as_str());
        if !anew && car.as_deref() == shown {
            return;
        }
        let shelf = car.and_then(|id| {
            if let Err(e) = self.open_shop() {
                crate::race::log(&format!("dealers: no exclusives: {e}"));
                return None;
            }
            let held = self.held_licenses();
            let units = super::units(self.session.controls.units);
            let holds = |l: &str| held.iter().any(|h| h == l);
            self.garage.shelf(self.shop.as_ref()?, &id, &holds, units)
        });
        self.menu.dealers.set_shelf(shelf);
    }

    /// Buys exclusive `k` of car `id`'s line, then saves. Its name, or why not.
    pub(crate) fn buy_exclusive(&mut self, id: &str, k: usize, now: f64) -> Result<String, String> {
        let c = &self.session.controls;
        let on = c.graded_parts && c.exclusives;
        let held = self.held_licenses();
        let got = self.open_shop().and_then(|()| match &self.shop {
            Some(shop) if on => {
                let holds = |l: &str| held.iter().any(|h| h == l);
                self.garage.buy_exclusive(shop, id, k, &holds).map_err(|e| e.told())
            }
            _ => Err("Graded parts are off.".into()),
        });
        match got {
            Ok((name, price)) => {
                let left = self.garage.progress.credits;
                self.events.push(crate::GameEvent::Said(format!(
                    "dealers: bought the exclusive {name} ({id}) for {price} Cr., {left} Cr. left"
                )));
                self.garage_changed(true, now);
                Ok(name.into())
            }
            Err(e) => {
                self.events.push(crate::GameEvent::Said(format!("dealers: exclusive {k} of {id} not bought: {e}")));
                Err(e)
            }
        }
    }
}
