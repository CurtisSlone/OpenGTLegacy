//! Used Cars: the Dealerships page over the title's used-car lot of the day
//! ([`ovol::models::records::used_lots`]) instead of the cars sold new. The maker comes first, then that maker's
//! cars; each row is one used car with its own price and its own paint, so the purchase sheet offers no other paint.
//!
//! The title's lot comes first in the list of rows; the other titles' older cars of the day follow
//! ([`catalog::used`]).
//!
//! The lot is picked by the career's day when the page opens and stays while it is open. A bought row stays on the
//! lot, as in GT2. The rows' place in the lot is what a purchase names ([`super::buy::Outcome::BuyUsed`]).

use std::collections::HashMap;
use std::sync::Arc;

use catalog::sale::Sale;
use catalog::used::Older;
use ovol::io::Ovol;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::used_lots::{GT2_ID, UsedLots};

use super::Dealers;
use super::data::{Car, Lineup};
use super::makers::MakerTable;
use crate::paint::Paints;

/// The name the Used Cars tile's `screen` uses.
pub const SCREEN: &str = "used-cars";

/// What a used car has that a new one does not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Used {
    /// Its row in the lot.
    pub row: usize,
    /// Its paint: the garage's number ([`crate::paint::key`]) and the name shown.
    pub color: Option<u32>,
    pub paint: String,
    /// The paint's color chip (None: the install has none).
    pub chip: Option<[u8; 3]>,
    /// How far it has run, meters (None: the title's own rows say nothing of it).
    pub mileage_m: Option<u64>,
}

/// What buying a used car takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub id: String,
    pub color: Option<u32>,
    pub price: u32,
    pub mileage_m: Option<u64>,
}

/// One day's lot as the page shows it.
#[derive(Clone, Debug)]
pub struct Lot {
    /// Its place in the rotation (None: no lots installed).
    pub index: Option<usize>,
    pub lineup: Lineup,
}

/// The installed lots: the first root that has the record.
pub(super) fn read(roots: &[content_library::Root]) -> Option<UsedLots> {
    let key = Key {
        id: GT2_ID.into(),
        kind: Kind::UsedLots.tag(),
        sub: 0,
    };
    roots.iter().find_map(|r| match r.ovol.read_record::<UsedLots>(&key)? {
        Ok(l) => Some(l),
        Err(e) => {
            crate::log(&format!("used cars: the lots do not read: {e}"));
            None
        }
    })
}

/// Lot `index`'s cars: one [`Car`] per row whose car is installed, the rest counted.
pub(super) fn cars_of(
    lots: &UsedLots,
    index: usize,
    installed: &[Car],
    mut paints: impl FnMut(&Car) -> Paints,
) -> (Vec<Car>, usize) {
    let by_id: HashMap<&str, &Car> = installed.iter().map(|c| (c.id.as_str(), c)).collect();
    let mut read: HashMap<&str, Paints> = HashMap::new();
    let (mut out, mut missing) = (Vec::new(), 0);
    for (row, r) in lots.lots.get(index).into_iter().flatten().enumerate() {
        let car = lots.cars.get(usize::from(r.car)).and_then(|c| by_id.get(c.car.as_str()));
        let Some(&car) = car else {
            missing += 1;
            continue;
        };
        let p = read.entry(&car.id).or_insert_with(|| paints(car));
        let k = usize::from(r.paint);
        out.push(Car {
            sale: Sale::For(r.price),
            priced: None,
            hidden: false,
            used: Some(Used {
                row,
                color: crate::paint::key(&car.id, &p.list, k),
                paint: crate::paint::name(&p.list, k),
                chip: p.chips.get(k).copied(),
                mileage_m: None,
            }),
            ..car.clone()
        });
    }
    (out, missing)
}

/// The other titles' older cars on lot `index`, their rows numbered from `first`.
pub(super) fn older_of(
    older: &[Older],
    index: usize,
    first: usize,
    installed: &[Car],
    mut paints: impl FnMut(&Car) -> Paints,
) -> Vec<Car> {
    let there = older.iter().filter_map(|o| Some((o.on(index)?, installed.get(o.car).filter(|c| c.id == o.id)?)));
    there
        .enumerate()
        .map(|(n, (o, car))| {
            let p = paints(car);
            let k = o.paint % p.list.len().max(1);
            Car {
                sale: Sale::For(o.price),
                priced: None,
                hidden: false,
                used: Some(Used {
                    row: first + n,
                    color: crate::paint::key(&car.id, &p.list, k),
                    paint: crate::paint::name(&p.list, k),
                    chip: p.chips.get(k).copied(),
                    mileage_m: Some(o.mileage_m),
                }),
                ..car.clone()
            }
        })
        .collect()
}

impl Dealers {
    /// Opens the page as Used Cars on career day `day` (reading the catalogs when they are not yet).
    pub fn open_used(&mut self, day: u32) {
        self.load();
        self.turn_lot(day);
        self.open_as(true);
        crate::log("screen Used Cars open");
    }

    /// Whether the page is Used Cars.
    pub fn is_used(&self) -> bool {
        self.used
    }

    /// The lot of career day `day` (a page open on one keeps it).
    pub fn turn_lot(&mut self, day: u32) {
        let Some(data) = self.data.clone().filter(|_| !(self.open && self.used)) else {
            return;
        };
        let lots = data.lots.as_ref();
        self.days_left = lots.map_or(0, |l| l.days_left(day));
        let index = lots.and_then(|l| l.lot_of(day));
        if self.lot.as_ref().is_some_and(|l| l.index == index) {
            return;
        }
        let t0 = std::time::Instant::now();
        let paints = |c: &Car| {
            let ovol: Option<&Ovol> = data.roots.get(c.root).map(|r| &*r.ovol);
            ovol.and_then(|o| crate::paint::read_all(o, &c.id).ok()).unwrap_or_default()
        };
        let (cars, missing) = match lots.zip(index) {
            Some((l, i)) => {
                let (mut cars, missing) = cars_of(l, i, &data.lineup.cars, paints);
                let first = l.lots.get(i).map_or(0, Vec::len);
                cars.extend(older_of(&data.older, i, first, &data.lineup.cars, paints));
                (cars, missing)
            }
            None => (Vec::new(), 0),
        };
        let lineup = Lineup::build(cars, &data.makers);
        crate::log(&match index {
            Some(i) => format!(
                "used cars: lot {} of {}: {} cars of {} makers, {missing} not installed, read in {:.2} s",
                i + 1,
                lots.map_or(0, |l| l.lots.len()),
                lineup.cars.len(),
                lineup.dealers.len(),
                t0.elapsed().as_secs_f64()
            ),
            None => "used cars: no lots installed".into(),
        });
        self.lot = Some(Arc::new(Lot { index, lineup }));
    }

    /// The used car at `row` of the lot turned to ([`Dealers::turn_lot`]).
    pub fn used_offer(&self, row: usize) -> Result<Offer, String> {
        let lot = self.lot.as_ref().ok_or("The used cars are not read.")?;
        let of = |c: &&Car| c.used.as_ref().is_some_and(|u| u.row == row);
        let car = lot.lineup.cars.iter().find(of);
        let car = car.ok_or_else(|| format!("No used car {} is on the lot today.", row + 1))?;
        let price = car.sale.price().ok_or("It has no price.")?;
        Ok(Offer {
            id: car.id.clone(),
            color: car.used.as_ref().and_then(|u| u.color),
            price,
            mileage_m: car.used.as_ref().and_then(|u| u.mileage_m),
        })
    }

    /// The Used Cars part of [`Dealers::place`] (nothing on the Dealerships page, so older dumps keep their text).
    pub(super) fn used_place(&self) -> String {
        match &self.lot {
            Some(l) if self.used => format!(" used lot {:?} days {}", l.index, self.days_left),
            _ => String::new(),
        }
    }

    /// The line under the page's title: the makers and cars of the day, and when the lot turns.
    pub(super) fn used_info(&self, makers: usize, cars: &str) -> String {
        let s = |n: usize| if n == 1 { "" } else { "s" };
        let d = self.days_left as usize;
        format!("{makers} maker{}, {cars}. New lot in {d} day{}.", s(makers), s(d))
    }
}

/// The installed makers, kept with the catalogs for the lots to come.
pub(super) type Makers = MakerTable;

#[cfg(test)]
mod tests;
