//! Rolling a graded part. The caller hands in the draws, as everywhere in this crate:
//! `draw` gives one number for a word, so the same career and the same part number always roll the same part.

use super::table::{self, Brand, GENERATION, ModDef};
use super::{Effect, Grade, Make, Modifier};

/// Two modifiers that would be one thing twice, or fight each other: a part never has both.
const CLASH: [(char, char); 8] = [('8', '9'), ('Q', '9'), ('P', 'A'), ('R', 'C'), ('G', 'D'), ('N', 'E'), ('F', 'X'), ('2', '6')];

pub(super) fn clash(a: &ModDef, b: &ModDef) -> bool {
    a.key == b.key
        || CLASH.contains(&(a.key, b.key))
        || CLASH.contains(&(b.key, a.key))
        || (a.trade_off() && b.trade_off())
        || (a.gain.0 == b.gain.0 && matches!(a.gain.0, Effect::Weight | Effect::BrakeBias))
}

/// Which makers make parts with a house style (a career plays with both; a recording may be from before them).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Today {
    /// The engine's ([`super::vendor`]).
    pub vendors: bool,
    /// The others' ([`super::makers`]).
    pub makers: bool,
}

/// A part as it is made today.
pub fn roll_now(brand: &Brand, kind: &str, stage: u8, today: Today, draw: &dyn Fn(&str) -> u64) -> Option<Make> {
    let on = if brand.family == table::Family::Engine { today.vendors } else { today.makers };
    if on || super::kinds::is(kind) || super::makers::is_new(brand) {
        super::vendor::roll(brand, kind, stage, draw)
    } else {
        roll(brand, kind, stage, draw)
    }
}

/// Rolls a part of `kind` and `stage` by `brand`: 1 or 2 modifiers on Tuned, 3 or 4 on Works (as many as the part
/// has to give), at most one trade-off, and always one on a Works part with 4 when the part has any. None: the brand
/// does not make the part, or it has no graded form.
pub fn roll(brand: &Brand, kind: &str, stage: u8, draw: &dyn Fn(&str) -> u64) -> Option<Make> {
    if super::kinds::is(kind) || table::family_of(kind, stage) != Some(brand.family) || table::part_key(kind, stage).is_none() || brand.since > GENERATION {
        return None;
    }
    let pool = table::mods_of(kind, stage, brand.grade);
    let count = (draw("count") % 2) as usize
        + match brand.grade {
            Grade::Standard | Grade::Kit | Grade::Exclusive | Grade::OneOff | Grade::Budget | Grade::Club => return None,
            Grade::Tuned => 1,
            Grade::Works => 3,
        };
    let mut picked: Vec<&ModDef> = Vec::new();
    if count == 4 {
        let trades: Vec<&ModDef> = pool.iter().copied().filter(|d| d.trade_off()).collect();
        if let Some(d) = pick(&trades, draw("trade")) {
            picked.push(d);
        }
    }
    while picked.len() < count {
        let open: Vec<&ModDef> = pool
            .iter()
            .copied()
            .filter(|d| picked.iter().all(|p| !clash(p, d)))
            .collect();
        match pick(&open, draw(&format!("mod {}", picked.len()))) {
            Some(d) => picked.push(d),
            None => break,
        }
    }
    // the list's order, so the same modifiers always read the same way round
    picked.sort_by_key(|d| pool.iter().position(|p| p.key == d.key));
    let mods = picked
        .into_iter()
        .map(|d| {
            let step = step(draw(&format!("step {}", d.key)));
            Modifier {
                key: d.key,
                step,
                effects: d.effects(brand, step),
            }
        })
        .collect();
    Some(Make {
        brand: brand.key.to_string(),
        generation: GENERATION,
        mods,
        kit: None,
        one_off: None,
    })
}

/// A modifier's step from one draw: the mean of two rolls, so middle values are common and the top steps rare.
pub(super) fn step(v: u64) -> u8 {
    (((v & 31) + (v >> 32 & 31) + (v >> 63)) / 2) as u8
}

pub(super) fn pick<'a>(from: &[&'a ModDef], draw: u64) -> Option<&'a ModDef> {
    from.get((draw % (from.len().max(1) as u64)) as usize).copied()
}

/// How good the rolls are, 0 to 1000: the mean of the steps. A modifier that rolls up or down counts by its size
/// (an exclusive's never does).
pub fn quality(make: &Make) -> u32 {
    let signed = make.grade() != Grade::Exclusive;
    let rolled = || make.mods.iter().filter(|m| m.key != super::vendor::HOUSE);
    let steps = rolled().map(|m| match m.key {
        'B' if signed && m.step < 16 => u32::from(15 - m.step) * 1000 / 15,
        'B' if signed => u32::from(m.step.min(31) - 16) * 1000 / 15,
        _ => u32::from(m.step.min(31)) * 1000 / 31,
    });
    let n = rolled().count() as u32;
    steps.sum::<u32>().checked_div(n).unwrap_or(0)
}

/// What a graded part costs, from GT2's price for the stage: times the grade's factor (Tuned 1.3, Works 2.0, Exclusive
/// 3.0, a one-off 2.5), times
/// 0.8 to 1.2 by how good the rolls are, to whole tens. Budget is 0.65 and Club 1.0, times 0.9 to 1.1. A kit's piece is
/// not rolled: 2.2 times.
pub fn price(standard: i64, make: &Make) -> i64 {
    let good = i64::from(quality(make));
    let (factor, q) = match make.grade() {
        Grade::Standard => return standard,
        Grade::Budget => (65, 900 + good / 5),
        Grade::Club => (100, 900 + good / 5),
        Grade::Tuned => (130, 800 + good * 400 / 1000),
        Grade::Works => (200, 800 + good * 400 / 1000),
        Grade::Exclusive => (300, 800 + good * 400 / 1000),
        Grade::OneOff => (250, 800 + good * 400 / 1000),
        Grade::Kit => return standard.saturating_mul(22) / 100 * 10,
    };
    standard.saturating_mul(factor).saturating_mul(q) / 1_000_000 * 10
}

#[cfg(test)]
mod tests;
