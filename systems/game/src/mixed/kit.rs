//! An opponent's brand parts: a kit of one engine maker, one of the drivetrain, one of the chassis and
//! one of the tires, all of one tier, fitted as GT Auto fits them on a garage car ([`crate::garage`]) and raced as that car
//! would be. There is no second set of effects: what the player can buy for the same car is what the opponent has.
//!
//! The parts are part of the race's field by their serial numbers ([`super::Rival::Car`]), so a recording rolls nothing.
//! A maker has every stage of its turbos and NA tunes, so a stage of one has the lower ones climbed.

use career::parts::roll::{Today, roll_now};
use career::parts::{Brand, Family, Grade, makers, serial, vendor};

use super::data::PoolCar;
use super::entry::{Maker, Raced};
use super::pick::Dice;
use crate::difficulty::{Table, table};
use crate::garage::parts::Origin;
use crate::garage::shop::{Refusal, Shop};
use crate::garage::{Garage, OwnedCar};

/// Who made a car's parts.
#[derive(Clone, Copy, Debug)]
pub struct Makers {
    engine: &'static Brand,
    drivetrain: &'static Brand,
    chassis: &'static Brand,
    tires: &'static Brand,
}

impl Makers {
    /// One maker of each family, of one of `tiers`. None: no tier asked for.
    pub fn draw(tiers: &[Grade], dice: &mut Dice) -> Option<Makers> {
        let grade = *tiers.get(dice.below(tiers.len()))?;
        let mut one = |of: Vec<&'static Brand>| {
            let of: Vec<_> = of.into_iter().filter(|b| b.grade == grade).collect();
            of.get(dice.below(of.len())).copied()
        };
        Some(Makers {
            engine: one(vendor::vendors().collect())?,
            drivetrain: one(makers::makers("flywheel", 1))?,
            chassis: one(makers::makers("brakes", 1))?,
            tires: one(makers::makers("tires", 1))?,
        })
    }

    fn of(&self, f: Family) -> Option<&'static Brand> {
        match f {
            Family::Engine => Some(self.engine),
            Family::Drivetrain => Some(self.drivetrain),
            Family::Chassis => Some(self.chassis),
            Family::Tires => Some(self.tires),
            _ => None,
        }
    }
}

/// A car with a kit on.
#[derive(Clone, Debug, PartialEq)]
pub struct Tuned {
    pub serials: Vec<String>,
    pub raced: Raced,
    /// The stage of its tires (0: its own).
    pub tires: u8,
}

/// The parts of the first `n` kits that car `id` is offered (kind, stage): the highest stage of each kind, and of a turbo and an NA
/// tune the one the car is made for (`turbo`: it has one as it comes). `but`: none of this kind.
fn parts(shop: &Shop, t: &Table, id: &str, turbo: bool, n: usize, but: &str) -> Result<Vec<(&'static str, u8)>, Refusal> {
    let offers = shop.offers(id)?;
    let mut on: Vec<(&'static str, u8)> = Vec::new();
    for (kind, stage) in t.kits.iter().take(n).flatten() {
        let Some(item) = offers.iter().map(|o| o.item).find(|i| i.kind().id == kind && i.stage() == *stage) else { continue };
        match on.iter_mut().find(|p| p.0 == kind) {
            Some(p) => p.1 = p.1.max(*stage),
            None => on.push((item.kind().id, *stage)),
        }
    }
    let has = |k: &str| on.iter().any(|p| p.0 == k);
    let not = if has("turbo") && has("na_tune") { if turbo { "na_tune" } else { "turbo" } } else { "" };
    on.retain(|p| p.0 != not && p.0 != but);
    Ok(on)
}

/// Car `c` with the first `n` kits of `by`'s, its bonuses rolled from `seed`. None: it is offered none of their parts. `but`: no
/// part of this kind, where the race does not let it in.
pub fn fit(maker: &Maker<'_>, c: &PoolCar, stock: &Raced, by: &Makers, n: usize, seed: u32, but: &str) -> Result<Option<Tuned>, String> {
    let shop = maker.shop()?;
    let mut serials = Vec::new();
    let mut tires = 0;
    let mut g = Garage::test(&[&c.id]);
    for (kind, stage) in parts(shop, table(), &c.id, stock.turbo, n, but).map_err(|e| format!("{}: {e}", c.id))? {
        let Some(b) = career::parts::table::family_of(kind, stage).and_then(|f| by.of(f)) else { continue };
        let draw = |w: &str| {
            let x = crate::record::fnv1a(format!("{} {kind} {stage} {w}", c.id).as_bytes());
            Dice::new(seed ^ x as u32, (x >> 32) as u32).next()
        };
        let Some(s) = roll_now(b, kind, stage, Today { vendors: true, makers: true }, &draw).and_then(|m| serial(kind, stage, &m)) else { continue };
        // (a part the car does not take is left out, as a player could not buy it)
        if put(&mut g, shop, &s).is_ok() {
            tires = if kind == "tires" { stage } else { tires };
            serials.push(s);
        }
    }
    if serials.is_empty() {
        return Ok(None);
    }
    let raced = maker.of_garage(&c.root, &g.cars[0], 0, Default::default())?.raced;
    Ok(Some(Tuned { serials, raced, tires }))
}

fn put(g: &mut Garage, shop: &Shop, serial: &str) -> Result<u32, Refusal> {
    g.give_graded(shop, 0, serial, (Origin::Shop, None), true)
}

impl Maker<'_> {
    /// The lap of car `id` with the parts `serials` as a share of its own, by the difficulty's measured figures.
    pub fn lap_with(&self, id: &str, serials: &[String], p: super::data::Profile) -> Result<f64, String> {
        let (stock, root) = self.build(id, 0, Default::default())?;
        let raced = self.of_garage(&root, &owned(self.shop()?, id, serials)?, 0, Default::default())?.raced;
        let tires = serials.iter().filter_map(|s| career::parts::decode(s).ok()).find(|d| d.0 == "tires").map_or(0, |d| d.1);
        let t = Tuned { serials: Vec::new(), raced, tires };
        Ok(super::rivals::lap_with(&table().gains[p as usize], &stock.raced, &t))
    }
}

/// Car `id` with the parts `serials` on, as a garage car.
pub fn owned(shop: &Shop, id: &str, serials: &[String]) -> Result<OwnedCar, String> {
    let mut g = Garage::test(&[id]);
    for s in serials {
        put(&mut g, shop, s).map_err(|e| format!("{id}: {s}: {e}"))?;
    }
    g.cars.pop().ok_or_else(|| format!("{id}: no car"))
}
