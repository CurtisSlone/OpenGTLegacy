//! The dealers and their cars, apart from drawing: every installed car (the content volumes' catalogs, read the
//! Showroom's way) placed in exactly one dealer by its `Car` record's maker id ([`super::makers`]); cars whose maker
//! is missing or unknown go to one "Other" dealer at the end.

use std::collections::HashMap;

use catalog::cars::Installed;
use catalog::price::{Computed, From};
use catalog::sale::{Sale, sale, worth};

use super::makers::{MakerTable, Source};
use super::used::Used;

/// The "Other" dealer's id (no maker id has brackets).
pub const OTHER: &str = "(other)";

/// One installed car, or one car of the used-car lot.
#[derive(Clone, Debug, PartialEq)]
pub struct Car {
    /// The OVol root it is in (an index into the roots the catalogs were read from).
    pub root: usize,
    pub id: String,
    /// The volume's folder name: `gt1` .. `gt4`, `gtl`.
    pub title: String,
    pub name: String,
    pub year: Option<u16>,
    /// The maker id as the `Car` record has it.
    pub maker: Option<String>,
    /// Marked "not in game" by the title's insertion file: hidden unless asked for.
    pub hidden: bool,
    /// Whether it is for sale, at which price.
    pub sale: Sale,
    /// What it is worth new: its record's price, else the price rule's (None: neither has one).
    pub worth: Option<u32>,
    /// Where the price came from when it is the rule's (`catalog::price`), as the page says it.
    pub priced: Option<String>,
    /// The catalog's facts: rated power (W), weight (kg) and drive, where the title has them.
    pub power_w: Option<f64>,
    pub mass_kg: Option<f64>,
    pub layout: Option<ovol::models::records::spec::Layout>,
    /// On the Used Cars page: its place in the lot and its paint.
    pub used: Option<Used>,
}

/// One dealer: a maker (the top of a parent chain) or "Other".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dealer {
    pub id: String,
    pub name: String,
    pub country: Option<String>,
    /// Indices into [`Lineup::cars`], by title, then name.
    pub cars: Vec<usize>,
}

impl Dealer {
    pub fn is_other(&self) -> bool {
        self.id == OTHER
    }
}

/// Every car and every dealer that has at least one.
#[derive(Clone, Debug)]
pub struct Lineup {
    pub cars: Vec<Car>,
    /// By name, "Other" last.
    pub dealers: Vec<Dealer>,
    pub source: Source,
}

/// A title's order and label: `gt1` .. `gt4` first, then the rest by name.
pub fn title_rank(t: &str) -> (u8, &str) {
    match t {
        "gt1" => (1, t),
        "gt2" => (2, t),
        "gt3" => (3, t),
        "gt4" => (4, t),
        _ => (9, t),
    }
}

/// `gt2` -> `GT2`.
pub fn title_label(t: &str) -> String {
    t.to_ascii_uppercase()
}

/// Where a price of the rule came from: `Priced as in GT2`, `Priced like similar cars`.
fn priced_text(from: &From) -> String {
    match from {
        From::Twins(ids) => {
            let mut t: Vec<String> = ids.iter().filter_map(|i| Some(title_label(i.split_once('-')?.0))).collect();
            t.sort();
            t.dedup();
            format!("Priced as in {}", t.join(" and "))
        }
        From::Similar(_) => "Priced like similar cars".into(),
    }
}

impl Lineup {
    /// The cars of `installed`, in its order; `rule`: the price rule's prices ([`catalog::price::computed`]).
    pub fn cars_of(installed: &Installed, rule: &HashMap<String, Computed>) -> Vec<Car> {
        installed
            .cars
            .iter()
            .map(|e| Car {
                root: e.root,
                id: e.id.clone(),
                title: e.title.clone(),
                name: Installed::car_label(e),
                year: e.description.year,
                maker: e.description.maker.clone().filter(|m| !m.trim().is_empty()),
                hidden: e.not_in_game,
                sale: sale(&e.title, &e.id, &e.description, e.mass_kg, rule.get(&e.id)),
                worth: worth(&e.title, &e.description).or(rule.get(&e.id).map(|r| r.price)),
                priced: rule.get(&e.id).map(|r| priced_text(&r.from)),
                power_w: e.power_w,
                mass_kg: e.mass_kg,
                layout: e.layout,
                used: None,
            })
            .collect()
    }

    /// Every car in its dealer.
    pub fn build(cars: Vec<Car>, makers: &MakerTable) -> Lineup {
        let mut by_id: std::collections::BTreeMap<String, Dealer> = std::collections::BTreeMap::new();
        for (i, c) in cars.iter().enumerate() {
            let row = c.maker.as_deref().and_then(|m| makers.dealer_of(m));
            let (id, name, country) = match row {
                Some(r) => (r.id.clone(), r.name.clone(), r.country.clone()),
                None => (OTHER.to_string(), "Other".to_string(), None),
            };
            by_id
                .entry(id.clone())
                .or_insert_with(|| Dealer {
                    id,
                    name,
                    country,
                    cars: Vec::new(),
                })
                .cars
                .push(i);
        }
        let mut dealers: Vec<Dealer> = by_id.into_values().collect();
        for d in &mut dealers {
            d.cars.sort_by(|&a, &b| {
                let (x, y) = (&cars[a], &cars[b]);
                // (a used car comes again in another paint: by price)
                let price = |c: &Car| c.used.as_ref().and(c.sale.price());
                (title_rank(&x.title), x.name.to_lowercase(), price(x), &x.id).cmp(&(
                    title_rank(&y.title),
                    y.name.to_lowercase(),
                    price(y),
                    &y.id,
                ))
            });
        }
        dealers.sort_by(|a, b| (a.is_other(), a.name.to_lowercase()).cmp(&(b.is_other(), b.name.to_lowercase())));
        Lineup {
            cars,
            dealers,
            source: makers.source,
        }
    }

    /// The cars of dealer `d` shown (hidden ones only with `show_hidden`).
    pub fn shown(&self, d: usize, show_hidden: bool) -> Vec<usize> {
        self.dealers
            .get(d)
            .map(|x| {
                x.cars
                    .iter()
                    .copied()
                    .filter(|&c| show_hidden || !self.cars[c].hidden)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The dealers listed: those with at least one car shown.
    pub fn listed(&self, show_hidden: bool) -> Vec<usize> {
        (0..self.dealers.len())
            .filter(|&d| !self.shown(d, show_hidden).is_empty())
            .collect()
    }

    /// The titles dealer `d` has cars from (shown ones), in title order.
    pub fn titles(&self, d: usize, show_hidden: bool) -> Vec<String> {
        let mut t: Vec<String> = self
            .shown(d, show_hidden)
            .iter()
            .map(|&c| self.cars[c].title.clone())
            .collect();
        t.sort_by(|a, b| title_rank(a).cmp(&title_rank(b)));
        t.dedup();
        t
    }

    /// Every car is in exactly one dealer (the check the headless run and the tests make).
    pub fn check(&self) -> Result<(), String> {
        let mut seen = vec![0u32; self.cars.len()];
        for d in &self.dealers {
            for &c in &d.cars {
                *seen.get_mut(c).ok_or_else(|| format!("dealer {}: no car {c}", d.id))? += 1;
            }
        }
        let bad: Vec<String> = seen
            .iter()
            .enumerate()
            .filter(|(_, n)| **n != 1)
            .map(|(i, n)| format!("{} in {n} dealers", self.cars[i].id))
            .collect();
        if bad.is_empty() { Ok(()) } else { Err(bad.join(", ")) }
    }

    /// The "Other" dealer's cars (id, title, the maker as stored).
    pub fn others(&self) -> Vec<&Car> {
        self.dealers
            .iter()
            .filter(|d| d.is_other())
            .flat_map(|d| d.cars.iter().map(|&c| &self.cars[c]))
            .collect()
    }

    /// Cars per title, and how many of them have a maker id at all: (title, cars, with a maker).
    pub fn coverage(&self) -> Vec<(String, usize, usize)> {
        let mut m: std::collections::BTreeMap<(u8, String), (usize, usize)> = std::collections::BTreeMap::new();
        for c in &self.cars {
            let e = m.entry((title_rank(&c.title).0, c.title.clone())).or_default();
            e.0 += 1;
            if c.maker.is_some() {
                e.1 += 1;
            }
        }
        m.into_iter().map(|((_, t), (n, k))| (t, n, k)).collect()
    }
}

#[cfg(test)]
mod tests;
