//! Serial numbers: `BB-PPP-MsMsMsMs-G-C`, Crockford base 32 (no I, L, O or U).
//! `CV-NA2-P9B4R7-1-K` is a Corvane (Works) NA tune 2 with three modifiers. The serial says the brand, the part, each
//! modifier and its step, the tables' generation and a check character. A kit's piece has `K`, the kit's number and the
//! piece's in place of the modifiers: `CV-NA2-K13-1-6`. A dealer's exclusive has `X` and its model line's key in the
//! brand's place: `XR34-TB4-G9S5-1-C`.
//!
//! The second generation (the makers with a house style, [`vendor`] and [`super::makers`]) writes three characters a modifier, the third one when it
//! works: `0` always, `B` at low revs, `M` at middle, `H` at high ones; a part with none has `0` there:
//! `RH-NA2-P9HW40-2-T`, `DH-NA1-0-2-E`. The vendor's house style comes from its key and is not written.
//!
//! The third one is the one-offs' ([`oneoff`]): six groups, the fourth one the number of its name.

use super::table::{self, GENERATION};
use super::{Make, Modifier, PieceId, exclusive, oneoff, vendor};

/// The digits 0 to 31.
pub const ALPHABET: &str = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";

pub(super) fn digit(v: u8) -> char {
    char::from(ALPHABET.as_bytes()[usize::from(v & 31)])
}

pub(super) fn value(c: char) -> Option<u8> {
    ALPHABET.find(c).map(|i| i as u8)
}

/// The check character of everything before it: the characters' values times 1, 2, 3.. modulo 31. It catches one
/// wrong character (but not a 0 for a Z) and two neighbors swapped.
pub(super) fn check(s: &str) -> char {
    let sum: u32 = s.chars().filter_map(value).zip(1u32..).map(|(v, i)| u32::from(v) * i).sum();
    digit((sum % 31) as u8)
}

/// The serial of a graded part of this kind and stage. None: the kind has no graded form.
pub fn serial(kind: &str, stage: u8, make: &Make) -> Option<String> {
    let part = table::part_key(kind, stage)?;
    let mut s = format!("{}-{part}-", make.brand);
    match make.kit {
        Some(id) => s.extend(['K', digit(id.kit()?.number), digit(id.piece + 1)]),
        None if make.one_off.is_some() => s.push_str(&oneoff::write(kind, stage, make)?),
        None if make.generation == table::VENDORS => s.push_str(&vendor::write(make)),
        None => make.mods.iter().for_each(|m| s.extend([m.key, digit(m.step)])),
    }
    s.push('-');
    s.push(digit(make.generation));
    s.push('-');
    s.push(check(&s));
    Some(s)
}

/// The part kind, stage and make a serial names, or why it names none. The amounts are the generation's tables'.
pub fn decode(s: &str) -> Result<(&'static str, u8, Make), String> {
    let err = |why: String| format!("serial {s:?}: {why}");
    let fields: Vec<&str> = s.split('-').collect();
    if let [b, part, mods, number, "3", c] = fields[..]
        && c.chars().eq([check(&s[..s.len() - c.len()])])
    {
        let brand = table::brand(b).ok_or_else(|| err(format!("brand {b:?}")))?;
        let (kind, stage) = table::part_of_key(part).ok_or_else(|| err(format!("part {part:?}")))?;
        return Ok((kind, stage, oneoff::read(brand, kind, stage, mods, number).map_err(err)?));
    }
    let [b, part, mods, generation, c] = fields[..] else {
        return Err(err("not five groups".into()));
    };
    if !c.chars().eq([check(&s[..s.len() - c.len()])]) {
        return Err(err("the check character is wrong".into()));
    }
    let generation = match generation.chars().map(value).collect::<Vec<_>>()[..] {
        [Some(g)] if g == GENERATION || g == table::VENDORS => g,
        _ => return Err(err(format!("generation {generation:?}"))),
    };
    let vendors = generation == table::VENDORS;
    let part_of = || table::part_of_key(part).ok_or_else(|| err(format!("part {part:?}")));
    if !vendors && b.len() == 4 && b.starts_with('X') {
        let (kind, stage) = part_of()?;
        return Ok((kind, stage, exclusive::read(b, kind, stage, mods).map_err(err)?));
    }
    let brand = table::brand(b).ok_or_else(|| err(format!("brand {b:?}")))?;
    let (kind, stage) = part_of()?;
    if !vendors && let ['K', kit, piece] = mods.chars().collect::<Vec<_>>()[..] {
        let id = value(kit).zip(value(piece)).and_then(|(k, p)| PieceId::named(b, k, p));
        let id = id.filter(|id| id.piece().is_some_and(|p| p.kind == kind && p.stage == stage));
        let make = id.and_then(PieceId::make).ok_or_else(|| err(format!("kit piece {mods:?}")))?;
        return Ok((kind, stage, make));
    }
    if table::family_of(kind, stage) != Some(brand.family) {
        return Err(err(format!("{} makes no {kind}", brand.name)));
    }
    if vendors {
        return Ok((kind, stage, vendor::read(brand, kind, stage, mods).map_err(err)?));
    }
    if brand.since > generation || super::kinds::is(kind) {
        return Err(err(format!("{} has no parts of generation {generation}", brand.name)));
    }
    let defs = table::mods_of(kind, stage, brand.grade);
    let cs: Vec<char> = mods.chars().collect();
    if cs.is_empty() || !cs.len().is_multiple_of(2) {
        return Err(err(format!("modifiers {mods:?}")));
    }
    let mut out: Vec<Modifier> = Vec::new();
    for p in cs.chunks_exact(2) {
        let (key, step) = (p[0], value(p[1]).ok_or_else(|| err(format!("step {:?}", p[1])))?);
        let d = defs
            .iter()
            .find(|d| d.key == key && out.iter().all(|m| m.key != key))
            .ok_or_else(|| err(format!("modifier {key:?}")))?;
        out.push(Modifier {
            key,
            step,
            effects: d.effects(brand, step),
        });
    }
    Ok((
        kind,
        stage,
        Make {
            brand: b.to_string(),
            generation,
            mods: out,
            kit: None,
            one_off: None,
        },
    ))
}

#[cfg(test)]
mod tests;
