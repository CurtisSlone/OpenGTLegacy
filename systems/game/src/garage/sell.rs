//! Selling a car: what the car brings and what the sale does
//! to the garage and the credits.
//!
//! ```text
//! sell = price / 4 * wear + parts / 4        wear = max(0.5, 1 - km / 200,000)
//! ```
//!
//! `price` is the car's price new (`catalog::sale::worth`), `parts` the shop prices of the parts owned with it: they
//! go with the car, and fitted or not a part sells for the same quarter. Whole credits, each term
//! rounded down. GT2 gives a quarter of the price and nothing else, so a new car with no parts brings the same.
//! A prize car brings at most the most one payment pays (GT4 gives cars of up to 7,500,000
//! Cr.).

use std::path::PathBuf;

use career::parts::Grade;
use menu::garage::Quote;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::car::Car;
use ovol::models::records::tuning::Offered;

use super::{Came, Garage, OwnedCar};

/// The distance (m) at which the wear share would reach zero, and the least share kept, in meters of it.
const WEAR_M: u64 = 200_000_000;
const WEAR_LEAST_M: u64 = WEAR_M / 2;
/// A car and its parts sell for one part in this many of their price.
pub(super) const SHARE: u64 = 4;

/// What a car with price `price` new, `mileage_m` meters driven and parts worth `parts` brings.
pub fn sell_price(price: u32, mileage_m: u64, parts: u64) -> i64 {
    let left = WEAR_M.saturating_sub(mileage_m).max(WEAR_LEAST_M);
    let car = u128::from(price) * u128::from(left) / u128::from(WEAR_M * SHARE);
    let parts = u128::from(parts / SHARE);
    i64::try_from(car + parts).unwrap_or(i64::MAX)
}

/// What the parts owned with `car` count for ([`super::parts::Part::worth`]), added up, from its record in the install
/// at `root` (a part the record gives no price adds nothing).
pub fn parts_worth(root: &std::path::Path, car: &OwnedCar) -> Result<u64, String> {
    if car.parts.is_empty() {
        return Ok(0);
    }
    let ovol = ovol::io::Ovol::shared(root).map_err(|e| e.to_string())?;
    let key = Key {
        id: car.id.clone(),
        kind: Kind::Car.tag(),
        sub: 0,
    };
    let record = ovol
        .read_record::<Car>(&key)
        .ok_or_else(|| format!("{}: no car record installed", car.id))?
        .map_err(|e| format!("{}: {e}", car.id))?;
    let options = record.tuning.map(|t| t.parts).unwrap_or_default();
    Ok(car
        .parts
        .iter()
        .filter_map(|p| {
            if let Some(k) = career::parts::kinds::find(&p.kind) {
                return u64::try_from(p.worth(k.price_of(p.stage)?)).ok();
            }
            let exact = options.iter().find(|o| o.kind == p.kind && o.stage == p.stage);
            // (an exclusive is the car's own highest stage)
            let sold = || options.iter().filter(|o| o.kind == p.kind && o.offered == Offered::Sold && o.stage < p.stage);
            let item = match p.grade() {
                Grade::Exclusive => exact.filter(|o| o.offered == Offered::Sold).or(sold().max_by_key(|o| o.stage)),
                _ => exact,
            }?;
            let item = item.price?;
            u64::try_from(p.worth(i64::from(item))).ok()
        })
        .sum())
}

impl Garage {
    /// What car `k` brings, its row on the Garage page giving its price new and its install: or why it cannot be
    /// sold.
    pub fn quote(&self, k: usize, price: Option<u32>, root: Option<&PathBuf>) -> Result<Quote, String> {
        let car = self.cars.get(k).ok_or_else(|| format!("garage: no car {k}"))?;
        let root = root.ok_or("This car is not installed, so it cannot be sold now.")?;
        let price = price.ok_or("This car has no price yet, so it cannot be sold.")?;
        let parts = parts_worth(root, car)?;
        let get = sell_price(price, car.mileage_m.unwrap_or(0), parts);
        Ok(Quote {
            price,
            mileage_m: car.mileage_m,
            parts: car.parts.len(),
            get: match car.came {
                Came::Prize => career::payout::Rules::OURS.paid(get),
                _ => get,
            },
            credits: self.progress.credits,
        })
    }

    /// Sells car `k` for `get` credits: the car and its parts leave the garage. Selling the current car leaves no
    /// current car (GT2). An imported car is remembered, so that importing the save again does not bring it back.
    pub fn sell(&mut self, k: usize, get: i64) -> Result<OwnedCar, String> {
        if k >= self.cars.len() {
            return Err(format!("garage: no car {k} (the garage has {})", self.cars.len()));
        }
        self.progress.earn(get)?;
        let car = self.cars.remove(k);
        self.current = match self.current {
            Some(c) if c == k => None,
            Some(c) if c > k => Some(c - 1),
            c => c,
        };
        if car.came == Came::Imported {
            self.sold_imports.push((car.id.clone(), car.color));
        }
        Ok(car)
    }
}

#[cfg(test)]
mod tests;
