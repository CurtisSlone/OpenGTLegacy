//! Older GT1, GT3 and GT4 cars for the used-car lots.
//! GT2's lots name GT2 cars only and stay as the disc has them; this rule adds the other titles' road cars beside them.
//! Nothing here is on a disc: it is the game's own rule, worked out from the installed catalogs, and no record holds
//! it.
//!
//! * **Which**: a road car the dealers sell (no concept car), of GT1, GT3 or GT4, no newer than the newest car on GT2's lots. GT1 names
//!   the year of only some cars: the rest count as [`GT1_YEAR`], the year GT1 came out.
//! * **When**: each car is on one lot in [`ONE_IN`], picked by its content ID and the lot's number, so a day always
//!   shows the same cars.
//! * **Price**: a car GT2's lots also have is priced from GT2's. Any other keeps the share of its price that its year
//!   has in [`KEEPS`]: what GT2's lots ask, over what GT3 and GT4 ask for the same model (103 pairs).
//!   The mileage then moves it by up to [`SWAY`], as far as GT2's rows mostly lie from their cars' prices.
//! * **Mileage**: 5,000 to 15,000 km for each year until 1999 (a car over 25 years old: a fifth of that), 180,000 km
//!   at most.

use std::collections::{HashMap, HashSet};

use crate::cars::{CarEntry, name_of};
use crate::price::{Computed, Facts};
use crate::sale::{Sale, sale};

/// The year GT1's cars without one count as.
pub const GT1_YEAR: i32 = 1997;
/// The year the lots are in (GT2's).
const NOW: i32 = 1999;
/// A car is on one lot in this many.
pub const ONE_IN: u64 = 3;
/// The share of its price a car of a year keeps: straight lines between these points, level past the ends.
pub const KEEPS: [(i32, f64); 6] = [(1970, 0.72), (1980, 0.35), (1990, 0.35), (1992, 0.45), (1995, 0.6), (1998, 0.7)];
/// How far the mileage moves a price, up (the lowest) and down (the highest).
pub const SWAY: f64 = 0.15;

/// A car that can be on a lot.
#[derive(Clone, Debug, PartialEq)]
pub struct Older {
    /// Its place in the catalogs' list of cars.
    pub car: usize,
    pub id: String,
    pub year: i32,
    /// Its used price at a middle mileage, credits.
    pub price: f64,
}

/// One of them on a lot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OnLot {
    pub price: u32,
    pub mileage_m: u64,
    /// Picks its paint: the remainder by how many it has.
    pub paint: usize,
}

/// The share of its price a car of `year` keeps.
pub fn keeps(year: i32) -> f64 {
    let (first, last) = (KEEPS[0], KEEPS[KEEPS.len() - 1]);
    if year <= first.0 {
        return first.1;
    }
    KEEPS
        .windows(2)
        .find(|w| year <= w[1].0)
        .map_or(last.1, |w| w[0].1 + (w[1].1 - w[0].1) * f64::from(year - w[0].0) / f64::from(w[1].0 - w[0].0))
}

/// The cars that can be on the lots, in the list's order. `rule`: the price rule's prices; `lots`: the content IDs of
/// the cars GT2's lots have.
pub fn older(cars: &[CarEntry], rule: &HashMap<String, Computed>, lots: &HashSet<&str>) -> Vec<Older> {
    let facts: Vec<Facts<'_>> = cars.iter().map(Facts::of).collect();
    let on_lots = || facts.iter().filter(|f| lots.contains(f.car.id.as_str()));
    let Some(newest) = on_lots().filter_map(|f| f.year).max() else {
        return Vec::new();
    };
    let mut twins: HashMap<(&str, &str), Vec<&Facts<'_>>> = HashMap::new();
    for f in on_lots() {
        if let Some(m) = &f.model {
            twins.entry((f.maker, m)).or_default().push(f);
        }
    }
    let mut out = Vec::new();
    for (k, f) in facts.iter().enumerate() {
        let c = f.car;
        let name = name_of(&c.description.names).unwrap_or("").to_lowercase();
        if f.racing || c.not_in_game || name.contains("concept") || !matches!(c.title.as_str(), "gt1" | "gt3" | "gt4") {
            continue;
        }
        let Sale::For(new) = sale(&c.title, &c.id, &c.description, c.mass_kg, rule.get(&c.id)) else {
            continue;
        };
        let twin = f.model.as_deref().and_then(|m| twins.get(&(f.maker, m))).and_then(|v| {
            v.iter().find(|t| t.price.is_some() && f.year.zip(t.year).is_none_or(|(a, b)| a == b))
        });
        let year = f.year.or(twin.and_then(|t| t.year)).or((c.title == "gt1").then_some(GT1_YEAR));
        let Some(year) = year.filter(|y| *y <= newest) else { continue };
        let price = match twin.and_then(|t| t.price) {
            Some(p) => f64::from(p),
            None => f64::from(new) * keeps(year),
        };
        out.push(Older {
            car: k,
            id: c.id.clone(),
            year,
            price,
        });
    }
    out
}

/// A number that is always the same for a car and a lot (FNV-1a, then mixed).
fn draw(id: &str, lot: usize) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in id.bytes().chain((lot as u64).to_le_bytes()) {
        h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    engine_core::splitmix::mix(h)
}

impl Older {
    /// The car on lot `lot` (None: not there this time).
    pub fn on(&self, lot: usize) -> Option<OnLot> {
        let h = draw(&self.id, lot);
        if !h.is_multiple_of(ONE_IN) {
            return None;
        }
        // where its mileage lies between the least and the most for its age, 0 to 1
        let worn = ((h >> 8) & 0xffff) as f64 / 65_535.0;
        let age = f64::from((NOW - self.year).max(1));
        let each = if age > 25.0 { 2_000_000.0 } else { 10_000_000.0 };
        let mileage = (age * each * (0.5 + worn)).min(180_000_000.0);
        let price = self.price * (1.0 + SWAY * (1.0 - 2.0 * worn));
        Some(OnLot {
            price: ((price / 10.0).round().max(1.0) * 10.0) as u32,
            mileage_m: mileage as u64,
            paint: ((h >> 32) & 0xffff) as usize,
        })
    }
}

#[cfg(test)]
mod tests;
