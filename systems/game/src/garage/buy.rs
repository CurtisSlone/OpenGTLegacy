//! Buying a car: what a purchase does to the garage and the credits. The rule is
//! GT2's: fewer credits than the price refuse it, else the price is taken and
//! the car joins the end of the garage with its stock set-up and the price as its value. GT2's 100-car limit is
//! not kept. What is for sale, and at which price, is `catalog::sale`.

use super::{Came, Garage, OwnedCar};

/// One car to buy: its content ID, its color (`menu::paint`'s number; None: as installed), its price and how far it has
/// run (meters).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Purchase {
    pub id: String,
    pub color: Option<u32>,
    pub price: u32,
    pub mileage_m: u64,
}

impl Garage {
    /// Buys `p`: its place in the garage. Refused (nothing changed) when the career has too few credits. The new
    /// car becomes the current car only when there is none (GT2; its "get in now?" is the page's question).
    pub fn buy(&mut self, p: &Purchase) -> Result<usize, String> {
        let price = i64::from(p.price);
        let held = self.progress.credits;
        self.progress.spend(price).map_err(|_| {
            let cr = menu::dealers::buy::credits_text;
            format!("Not enough credits. You need {} more.", cr(price.saturating_sub(held)))
        })?;
        self.cars.push(OwnedCar {
            color: p.color,
            mileage_m: Some(p.mileage_m),
            value: Some(price),
            day: Some(self.progress.day),
            ..OwnedCar::stock(&p.id, Came::Bought)
        });
        let at = self.cars.len() - 1;
        self.current.get_or_insert(at);
        Ok(at)
    }

    /// A script's check of the garage (`expect ...`): `credits N`, `cars N`, `current ID|-`, or `last ID VALUE DAY`
    /// (the newest car, its value and the day it came). What it found, or how it differs.
    pub fn expect(&self, words: &str) -> Result<String, String> {
        let w: Vec<&str> = words.split_whitespace().collect();
        let opt = |v: Option<String>| v.unwrap_or_else(|| "-".into());
        let found = match w.first().copied() {
            Some("credits") => self.progress.credits.to_string(),
            Some("cars") => self.cars.len().to_string(),
            Some("current") => opt(self.current_car().map(|c| c.id.clone())),
            Some("last") => opt(self.cars.last().map(|c| {
                let value = opt(c.value.map(|v| v.to_string()));
                format!("{} {value} {}", c.id, opt(c.day.map(|d| d.to_string())))
            })),
            // `event ID BEST WINS`
            Some("event") if w.len() == 4 => {
                format!("{} {} {}", w[1], self.events.best(w[1]).unwrap_or(0), self.events.wins(w[1]))
            }
            _ => {
                let all = "credits N | cars N | current ID | last ID VALUE DAY | event ID BEST WINS";
                return Err(format!("expect {words:?}: {all}"));
            }
        };
        let want = w[1..].join(" ");
        if found == want {
            Ok(format!("expect {words}: yes"))
        } else {
            Err(format!("expect {words}: it is {found}"))
        }
    }
}

#[cfg(test)]
mod tests;
