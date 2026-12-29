//! GT Auto's stock of graded parts: one list for the whole career, new every ten days as
//! GT2's used cars are. Each kind and stage may have a Tuned part, a Works one, both or neither; a car is shown those
//! of the parts it is offered. Nothing is stored: the list is the career's draws for the period.

use super::kit::{self, Home};
use super::exclusive::Line;
use super::{Brand, Grade, Make, roll, table, vendor};

/// The days a stock stays (GT2's used car period).
pub const DAYS: u32 = 10;

/// How often a kind and stage is in stock, in percent: Tuned, Works.
const CHANCE: [(Grade, u64); 2] = [(Grade::Tuned, 40), (Grade::Works, 12)];

/// The kinds whose stages are climbed within one maker: a maker that is in stock has them all.
pub const LADDER: [&str; 2] = ["turbo", "na_tune"];

/// How often such a maker is in stock, in percent: Tuned, Works. The chance that one of its three stages was there when
/// each was drawn alone ([`CHANCE`]).
const MAKER_CHANCE: [(Grade, u64); 2] = [(Grade::Tuned, 78), (Grade::Works, 32)];

/// How often a kit's stock piece is there, in percent.
const KIT_CHANCE: u64 = 10;

/// How often a dealer has an exclusive of a model line, in percent.
const EXCLUSIVE_CHANCE: u64 = 50;

/// The period of `day`.
pub fn period(day: u32) -> u32 {
    day / DAYS
}

/// The days from `day` until the stock changes (1 to [`DAYS`]).
pub fn days_left(day: u32) -> u32 {
    DAYS - day % DAYS
}

/// One part of the stock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stocked {
    pub kind: &'static str,
    pub stage: u8,
    pub make: Make,
}

/// The stock of `period`, by kind and stage. `draw`: the career's draw for some words.
pub fn stock(period: u32, draw: &dyn Fn(&str) -> u64) -> Vec<Stocked> {
    let mut out = Vec::new();
    for (kind, stage) in table::rolling() {
        for (grade, chance) in CHANCE {
            let at = |w: &str| draw(&format!("stock {period} {kind} {stage} {} {w}", grade.code()));
            if at("in") % 100 >= chance {
                continue;
            }
            let makers: Vec<&'static Brand> = table::brands_of(kind, grade, false).collect();
            let Some(b) = makers.get((at("brand") % makers.len().max(1) as u64) as usize) else { continue };
            out.extend(roll(b, kind, stage, &at).map(|make| Stocked { kind, stage, make }));
        }
    }
    for (id, _, p) in kit::pieces().filter(|(_, _, p)| p.home == Home::Stock) {
        if draw(&format!("stock {period} kit {} {}", id.kit, id.piece)) % 100 < KIT_CHANCE {
            out.extend(id.make().map(|make| Stocked { kind: p.kind, stage: p.stage, make }));
        }
    }
    out
}

/// Maker `b` is in stock in `period` with its `kind` (one of [`LADDER`]).
pub fn maker_in(period: u32, kind: &str, b: &Brand, draw: &dyn Fn(&str) -> u64) -> bool {
    let chance = MAKER_CHANCE.iter().find(|(g, _)| *g == b.grade).map_or(0, |(_, n)| *n);
    draw(&format!("stock {period} {kind} maker {}", b.key)) % 100 < chance
}

/// Maker `b`'s stage `stage` of `kind` in `period`, the `copy`th one made (0: the one everybody sees first).
pub fn of_maker(
    period: u32,
    kind: &'static str,
    stage: u8,
    b: &'static Brand,
    copy: u32,
    draw: &dyn Fn(&str) -> u64,
) -> Option<Stocked> {
    let at = |w: &str| match copy {
        0 => draw(&format!("stock {period} {kind} {stage} {} {w}", b.grade.code())),
        n => draw(&format!("stock {period} {kind} {stage} {} {w} copy {n}", b.grade.code())),
    };
    roll(b, kind, stage, &at).map(|make| Stocked { kind, stage, make })
}

/// The engine vendors with their `kind` in stock in `period`, by tier ([`vendor`]): every Budget and Club one, and two to
/// four of the others. A Tuned vendor comes twice as often as a Works one.
pub fn vendors_in(period: u32, kind: &str, draw: &dyn Fn(&str) -> u64) -> Vec<&'static Brand> {
    let at = |w: &str| draw(&format!("stock {period} {kind} vendor {w}"));
    let weight = |b: &Brand| match b.grade {
        Grade::Tuned => 2,
        Grade::Works => 1,
        _ => 0,
    };
    let mut open: Vec<&'static Brand> = vendor::vendors().filter(|b| weight(b) > 0).collect();
    let mut here = Vec::new();
    for n in 0..2 + at("count") % 3 {
        let mut left = at(&n.to_string()) % open.iter().map(|b| weight(b)).sum::<u64>().max(1);
        let k = open.iter().position(|b| {
            let it = left < weight(b);
            left = left.saturating_sub(weight(b));
            it
        });
        here.extend(k.map(|k| open.remove(k).key));
    }
    vendor::vendors().filter(|b| weight(b) == 0 || here.contains(&b.key)).collect()
}

/// Vendor `b`'s stage `stage` of `kind`, the `copy`th one made: a Budget or Club one is the same all career, the others
/// are new every period.
pub fn of_vendor(
    period: u32,
    kind: &'static str,
    stage: u8,
    b: &'static Brand,
    copy: u32,
    draw: &dyn Fn(&str) -> u64,
) -> Option<Stocked> {
    let from = match b.grade {
        Grade::Budget | Grade::Club => "shelf".to_string(),
        _ => format!("stock {period}"),
    };
    let at = |w: &str| draw(&format!("{from} {kind} {stage} {} {w} copy {copy}", b.key));
    vendor::roll(b, kind, stage, &at).map(|make| Stocked { kind, stage, make })
}

/// What the dealer has of `line`'s exclusives in `period`, in the line's order: at most one copy of each, with its own
/// roll (None: none this time).
pub fn exclusives(line: &Line, period: u32, draw: &dyn Fn(&str) -> u64) -> [Option<Make>; 3] {
    line.parts.each_ref().map(|p| {
        let at = |w: &str| draw(&format!("exclusive {period} {} {} {w}", line.key, p.kind));
        (at("in") % 100 < EXCLUSIVE_CHANCE).then(|| line.roll(p, &at))
    })
}

#[cfg(test)]
mod tests;
