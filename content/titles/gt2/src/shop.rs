//! GT2's parts shop on the car database's rows: the 50 shop items (ids
//! 0..49, the order of the shop strings), which record each item finds for a car and its price,
//! as GT2's resident `80076480` does:
//!
//! * the item's table is its part kind's; its stage byte is the table's `stage` field (GT2 reads it at +8, +11 for
//!   the weight reduction, +14 for the racing modification: the layouts' `stage` fields sit there);
//! * the car's first record is found by GT2's binary search on the owner (`80077D90`) walked back
//!   (`80076728`), then the car's records are walked forward for the first one of the item's stage whose
//!   price's low byte is non-zero (`80076658`); none: the same search on the generic car `00000`; none again:
//!   the item is not offered;
//! * the price is that record's `price` (ovl4 `80017B04`).
//!
//! [`tuning`] writes this as the car's `Car.tuning`: one `PartOption` per item, in id order, kind and stage from
//! [`ITEMS`], `Sold` with its price when offered, else `Locked` with no price. `effect` stays empty (the classic
//! adapter applies GT2's parts through GT2's own rows) and `stock` is empty (the car's `DbCar` row names its stock
//! rows). [`part_kinds`] is the `PartKinds` record of GT2's kinds.

use ovol::models::records::gt2_rows::CarRows;
use ovol::models::records::meta::{PartKind, PartKinds};
use ovol::models::records::tuning::{Offered, PartOption, Tuning};

use crate::rows::car_key;

/// GT2's part kinds as `PartKinds` ids, in the order their operations apply (GT2's car database block order).
pub const KINDS: [(&str, &str); 21] = [
    ("brakes", "Brakes"),
    ("brake_controller", "Brake controller"),
    ("weight_reduction", "Weight reduction"),
    ("racing_modification", "Racing modification"),
    ("port_polish", "Port polish"),
    ("engine_balance", "Engine balance"),
    ("displacement", "Displacement"),
    ("computer", "Computer"),
    ("na_tune", "NA tune"),
    ("turbo", "Turbo"),
    ("flywheel", "Flywheel"),
    ("clutch", "Clutch"),
    ("driveshaft", "Driveshaft"),
    ("transmission", "Transmission"),
    ("suspension", "Suspension"),
    ("intercooler", "Intercooler"),
    ("muffler", "Muffler"),
    ("lsd", "LSD"),
    ("tires", "Tires"),
    ("asc", "ASC"),
    ("tcs", "TCS"),
];

/// The shop the kinds are sold in (GT2's tune shops; GT Auto in the game).
pub const SHOP: &str = "tune-shop";

/// The shop items by id (0..49): the part kind and the stage (1 for a kind with one
/// item; the tires' stage is the tire stage, 1 sports to 7 dirt, 6 simulation).
pub const ITEMS: [(&str, u8); 50] = [
    ("asc", 1),
    ("brakes", 1),
    ("brake_controller", 1),
    ("clutch", 1),
    ("clutch", 2),
    ("clutch", 3),
    ("computer", 1),
    ("displacement", 1),
    ("displacement", 2),
    ("engine_balance", 1),
    ("flywheel", 1),
    ("flywheel", 2),
    ("flywheel", 3),
    ("transmission", 1),
    ("transmission", 2),
    ("transmission", 3),
    ("intercooler", 1),
    ("intercooler", 2),
    ("weight_reduction", 1),
    ("weight_reduction", 2),
    ("weight_reduction", 3),
    ("lsd", 1),
    ("lsd", 2),
    ("lsd", 3),
    ("lsd", 4),
    ("lsd", 5),
    ("muffler", 1),
    ("muffler", 2),
    ("muffler", 3),
    ("na_tune", 1),
    ("na_tune", 2),
    ("na_tune", 3),
    ("port_polish", 1),
    ("driveshaft", 1),
    ("racing_modification", 1),
    ("suspension", 1),
    ("suspension", 2),
    ("suspension", 3),
    ("tcs", 1),
    ("tires", 1),
    ("tires", 2),
    ("tires", 3),
    ("tires", 4),
    ("tires", 5),
    ("tires", 6),
    ("tires", 7),
    ("turbo", 1),
    ("turbo", 2),
    ("turbo", 3),
    ("turbo", 4),
];

/// The item a kind and stage name (the inverse of [`ITEMS`]).
pub fn item_of(kind: &str, stage: u8) -> Option<u8> {
    ITEMS
        .iter()
        .position(|&(k, s)| k == kind && s == stage)
        .and_then(|i| u8::try_from(i).ok())
}

/// What GT2's search reads of one record: the owner, the stage byte and the price.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Head {
    pub owner: u32,
    pub stage: u8,
    pub price: u32,
}

/// The headers of every table the shop searches, read once.
pub struct Shop {
    /// By kind, in [`KINDS`] order.
    tables: Vec<Vec<Head>>,
    /// The generic car's id (`00000`).
    generic: u32,
}

macro_rules! heads {
    ($t:expr) => {
        $t.iter()
            .map(|r| Head {
                owner: r.owner,
                stage: r.stage,
                price: r.price,
            })
            .collect::<Vec<Head>>()
    };
}

/// GT2's binary search for the owner (`80077D90`: `lo = -1, hi = count`, the midpoint until `lo + 1 == hi`),
/// then the walk back to the car's first record (`80076728`).
fn first_of(t: &[Head], car: u32) -> Option<usize> {
    let (mut lo, mut hi) = (-1i64, t.len() as i64);
    let hit = loop {
        let mid = (lo + hi) >> 1;
        let v = usize::try_from(mid).ok().and_then(|i| t.get(i)).map_or(0, |h| h.owner);
        if v == car {
            break usize::try_from(mid).ok()?;
        }
        if v < car {
            lo = mid;
        } else {
            hi = mid;
        }
        if lo + 1 >= hi {
            return None;
        }
    };
    let mut r = hit;
    while r > 0 && t[r - 1].owner == car {
        r -= 1;
    }
    Some(r)
}

/// `80076658`: the car's first record of the stage whose price's low byte is set.
fn find_stage(t: &[Head], car: u32, stage: u8) -> Option<usize> {
    let first = first_of(t, car)?;
    t[first..]
        .iter()
        .take_while(|h| h.owner == car)
        .position(|h| h.stage == stage && h.price & 0xFF != 0)
        .map(|i| first + i)
}

impl Shop {
    /// The shop's view of the car database's rows.
    pub fn new(r: &CarRows) -> Shop {
        let tables = vec![
            heads!(r.brake),
            heads!(r.brake_controller),
            heads!(r.lightweight),
            heads!(r.racing_modify),
            heads!(r.port_polish),
            heads!(r.engine_balance),
            heads!(r.displacement),
            heads!(r.computer),
            heads!(r.na_tune),
            heads!(r.turbo_kit),
            heads!(r.flywheel),
            heads!(r.clutch),
            heads!(r.propeller_shaft),
            heads!(r.gear),
            heads!(r.suspension),
            heads!(r.intercooler),
            heads!(r.muffler),
            heads!(r.lsd),
            heads!(r.tires_front),
            heads!(r.asc),
            heads!(r.tcs),
        ];
        Shop {
            tables,
            generic: car_key("00000").unwrap_or(0),
        }
    }

    fn table(&self, kind: &str) -> Option<&[Head]> {
        let k = KINDS.iter().position(|(id, _)| *id == kind)?;
        self.tables.get(k).map(Vec::as_slice)
    }

    /// `80076480`: the row index item `item` (0..49) fits on car `car` (its packed code) in its kind's table
    /// (the car's own record of the stage with a price, else the generic car's), or None.
    pub fn find_item(&self, car: u32, item: u8) -> Option<usize> {
        let &(kind, stage) = ITEMS.get(usize::from(item))?;
        let t = self.table(kind)?;
        find_stage(t, car, stage).or_else(|| find_stage(t, self.generic, stage))
    }

    /// `80017B04`: the price of item `item` on car `car`, or None when the car cannot fit it.
    pub fn item_price(&self, car: u32, item: u8) -> Option<u32> {
        let &(kind, _) = ITEMS.get(usize::from(item))?;
        let i = self.find_item(car, item)?;
        self.table(kind)?.get(i).map(|h| h.price)
    }

    /// The car's `Car.tuning`: one option per shop item in id order.
    pub fn tuning(&self, car: u32) -> Tuning {
        let parts = ITEMS
            .iter()
            .enumerate()
            .map(|(id, &(kind, stage))| {
                let price = u8::try_from(id).ok().and_then(|i| self.item_price(car, i));
                PartOption {
                    kind: kind.to_string(),
                    stage,
                    price,
                    offered: if price.is_some() {
                        Offered::Sold
                    } else {
                        Offered::Locked
                    },
                    effect: Vec::new(),
                    params: Vec::new(),
                }
            })
            .collect();
        Tuning {
            parts,
            stock: Vec::new(),
        }
    }
}

/// The `PartKinds` record of GT2's kinds, sorted by id; `order` is the car database's block order.
pub fn part_kinds() -> PartKinds {
    let mut kinds: Vec<PartKind> = KINDS
        .iter()
        .enumerate()
        .map(|(i, &(id, name))| PartKind {
            id: id.to_string(),
            names: vec![("en-US".to_string(), name.to_string())],
            shop: Some(SHOP.to_string()),
            group: None,
            order: u16::try_from(i).unwrap_or(u16::MAX),
            params: Vec::new(),
        })
        .collect();
    kinds.sort_by(|a, b| a.id.cmp(&b.id));
    PartKinds { kinds }
}

#[cfg(test)]
mod tests;
