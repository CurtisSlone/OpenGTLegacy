//! Dealer exclusives: named parts made for one model line, sold at its maker's dealer. A model line is a nameplate
//! and generation, whatever title its cars come from. It is a tag beside the catalog, by content ID ([`list`]).
//!
//! An exclusive has a fixed set of gains with a narrow roll and no loss. Its serial starts with `X` and the line's key
//! (`XR34-TB4-G9S5-1-C`). It names its part kind at that kind's top stage, and goes on a car at the car's own highest.

mod list;

pub use list::LINES;

use super::table::{GENERATION, Range, at};
use super::{Effect, Make, Modifier, serial};

/// A model line and what its dealer sells for it.
#[derive(Debug, PartialEq, Eq)]
pub struct Line {
    /// Its three characters in a serial.
    pub key: &'static str,
    /// The maker whose dealer sells them.
    pub dealer: &'static str,
    pub name: &'static str,
    /// Its cars, by content ID.
    pub cars: &'static [&'static str],
    /// An engine, a drivetrain and a chassis part.
    pub parts: [Exclusive; 3],
}

#[derive(Debug, PartialEq, Eq)]
pub struct Exclusive {
    pub name: &'static str,
    /// The part it is, at its kind's top stage.
    pub kind: &'static str,
    pub stage: u8,
    /// The license it takes to buy it (`B`, `A`, `IA`).
    pub license: &'static str,
    /// What it costs over the line's cars, before the roll: three times the Standard part's price on the car.
    pub price: (u32, u32),
    /// Each modifier: its serial key, what it changes, and its range over the steps 0 to 31.
    pub mods: &'static [(char, Effect, Range)],
}

/// The line car `id` belongs to.
pub fn line_of(id: &str) -> Option<&'static Line> {
    LINES.iter().find(|l| l.cars.contains(&id))
}

/// The line a make's brand names (`XR34`).
pub fn line_of_brand(brand: &str) -> Option<&'static Line> {
    let key = brand.strip_prefix('X')?;
    LINES.iter().find(|l| l.key == key)
}

/// The line and the exclusive a part of `kind` and this make is (None: it is no exclusive).
pub fn named(kind: &str, make: &Make) -> Option<(&'static Line, &'static Exclusive)> {
    let l = line_of_brand(&make.brand)?;
    Some((l, l.part(kind)?))
}

impl Line {
    /// How its serials start, in a brand's place.
    pub fn brand(&self) -> String {
        format!("X{}", self.key)
    }

    /// Its exclusive of `kind` (it has at most one).
    pub fn part(&self, kind: &str) -> Option<&Exclusive> {
        self.parts.iter().find(|p| p.kind == kind)
    }

    /// Its part `p` with a step for each modifier.
    fn make(&self, p: &Exclusive, step: &dyn Fn(char) -> u8) -> Make {
        let mods = p.mods.iter().map(|&(key, e, range)| {
            let step = step(key).min(31);
            Modifier { key, step, effects: vec![(e, at(range, i32::from(step), 31))] }
        });
        Make { brand: self.brand(), generation: GENERATION, mods: mods.collect(), kit: None, one_off: None }
    }

    /// A copy of its part `p`, rolled (`draw`: one number for a word, as [`super::roll`](fn@super::roll)).
    pub fn roll(&self, p: &Exclusive, draw: &dyn Fn(&str) -> u64) -> Make {
        self.make(p, &|key| super::roll::step(draw(&format!("step {key}"))))
    }
}

/// The exclusive a serial's groups name: the brand (`XR34`), the part kind and stage, the modifiers' pairs.
pub(super) fn read(brand: &str, kind: &str, stage: u8, mods: &str) -> Result<Make, String> {
    let l = line_of_brand(brand).ok_or_else(|| format!("brand {brand:?}"))?;
    let p = l.part(kind).filter(|p| p.stage == stage);
    let p = p.ok_or_else(|| format!("no {kind} stage {stage} for the {}", l.name))?;
    let cs: Vec<char> = mods.chars().collect();
    let keys = cs.iter().step_by(2).copied();
    if !cs.len().is_multiple_of(2) || !keys.eq(p.mods.iter().map(|m| m.0)) {
        return Err(format!("modifiers {mods:?}"));
    }
    let steps = cs.chunks_exact(2).map(|c| serial::value(c[1]).ok_or_else(|| format!("step {:?}", c[1])));
    let steps = steps.collect::<Result<Vec<u8>, String>>()?;
    let of = |key| p.mods.iter().position(|m| m.0 == key).and_then(|i| steps.get(i).copied()).unwrap_or(0);
    Ok(l.make(p, &of))
}

#[cfg(test)]
mod tests;
