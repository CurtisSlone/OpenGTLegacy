//! The game's save file: `career.gtls` in the save folder, written whole and atomically by `engine-storage` with
//! one backup (`career.gtls.bak`).
//!
//! Little-endian integers, no floats. Text is a u16 byte length and UTF-8. The header, the chunk layout, the text
//! fields and the reader are `engine_storage::bytes`'; the chunks' fields and the versions are this file's.
//!
//! ```text
//! header   "GTLS"  u16 version (1 to 17)  u16 flags (0)  u32 CRC-32 (IEEE) of every byte after the header
//! chunk    tag (4 ASCII bytes)  u32 length  data
//! ```
//!
//! `GARG` (always): u32 car count, i32 current car (-1 none), then each car: id (text), body (text, empty: its own),
//! u8 flags (bit 0 color, 1 mileage, 2 set-up, 3 value, 4 day), then the flagged fields in that order (color u32,
//! mileage u64 meters, GT2's set-up block of 132 bytes, value i64 credits, day u32), then parts owned u64 (bit n:
//! GT2's shop item n; always the mask of the car's part instances, [`super::OwnedCar::owned_bits`]), dirt u16, how it
//! came u8 (0 imported, 1 test, 2 bought, 3 prize).
//!
//! `BEST` (written only when there are any): u32 count, then each Time Trial best lap: course id (text), car id
//! (text), u32 ms. A version-1 chunk: a reader that does not know it skips it.
//!
//! `PROG` (written only when the career is not a new one, 10,000 Cr. on day 1): u32 day, i64 credits (12 bytes,
//! the order of a GT2 slot file's `PROG`). A file with `PROG` is version 2; a file without it is version 1, so the
//! bytes of a new career, the garage's state hash and recorded replays do not depend on it. A build that reads
//! only version 1 refuses a file holding money rather than reading it and dropping the money on its next autosave.
//! A `PROG` in a version-1 file is refused.
//!
//! `PART` (written only when the part instances say more than `GARG`'s owned masks, [`Garage::parts_made`]): u32
//! the last part id given, u32 count, then each part, the cars' in car order and then the loose ones: id u32, car
//! index u32 (0xFFFFFFFF: loose), kind (text), stage u8, grade u8 (0 Standard, 1 Tuned, 2 Works, 3 a kit's
//! piece, 4 a dealer's exclusive), origin u8 (0 GT2 save, 1 shop, 2
//! prize, 3 dealer, 4 came with the car), flags u8 (bit 0: price known), then i64 credits paid when known, then u8
//! modifier count (0 on a Standard part; a graded part's, below). A file with `PART` is version 3, so an older
//! build refuses it rather than dropping the instances. Without `PART` the instances are the masks' bits, numbered
//! from 1 in car and item order. The cars' masks must equal what their instances give, or the file is refused.
//!
//! A graded part (its grade not 0, its modifier count at least 1) goes on after the count: brand key (text), u8 tables'
//! generation, then each modifier: key u8 (an ASCII character), step u8 (0 to 31), u8 effect count, then each effect:
//! code u8 ([`career::parts::Effect::code`]), amount i32. Its flags' bit 1 says it is fitted (one of a kind on a car).
//! The amounts are kept as rolled, so later tables do not change owned parts. A file with a graded part is version 8.
//!
//! A kit's piece (grade 3, its modifier count 1) goes on after the count: brand key (text), u8 tables' generation, u8 kit
//! and u8 piece ([`career::parts::PieceId`]). It is never rolled, so its amounts are the table's. A file with one is
//! version 9.
//!
//! An exclusive (grade 4) is kept as a graded part is: its brand key is `X` and its model line's key, its stage the one
//! its serial names. A file with one is version 11, so an older build refuses it rather than dropping the part.
//!
//! A part of the engine's vendors (tables' generation 2) is kept as a graded part is, with its
//! house style as one more modifier, of the key `*`. A file with one is version 12.
//!
//! A one-off (grade 7, tables' generation 3) is kept as a graded part is, its brand key the maker's, and
//! after the modifiers its name's number u16 and its name (text). A file with one is version 14.
//!
//! `SOLD` (written only when there are any): u32 count, then each imported car that was sold: id (text), u8 1
//! with a color, then the color u32. An import does not bring these again ([`Garage::take_cars`]). A file with `SOLD`
//! is version 4, so an older build refuses it rather than forgetting them.
//!
//! `SETS` (written only when there are any): u32 count, then each settings preset, in car order: car index u32,
//! slot u8 (0 to 2), the set-up block of 132 bytes. A file with `SETS` is version 5, for the same reason.
//!
//! `EVNT` (written only when there is anything in it): u64 the prize seed, u32 count, then each event finished, in
//! content ID order: id (text), best place u32, wins u32, u16 count of prize cars given, each a car id (text). A file
//! with `EVNT` is version 6.
//!
//! `LICN` (written only when a license test was passed): u32 count, then each test in content ID order: id (text),
//! grade u8 (0 none, 1 passed, 2 bronze, 3 silver, 4 gold, GT2's codes), near misses u8, best time u32 ms and its top
//! speed u32 in 0.01 mph. A file with `LICN` is version 7.
//!
//! `MTST` (written only when there are any): u32 count, then each car's best in a Machine Test run, in car ID order: car
//! id (text), run u8 (0 0-400 m, 1 0-1000 m, 2 top speed), time u32 ms (not 0), top speed u32 in 0.01 mph. A file with
//! `MTST` is version 10.
//!
//! `NAME` (written only when the career has a name): the name (text). A file with `NAME` is version 13, so an older build
//! refuses it rather than dropping the name; a career without one keeps the bytes it had.
//!
//! `ONCE` (written only when a one-off was bought): u32 the stock period whose one-off was bought last. A file with `ONCE` is
//! version 14, so an older build refuses it rather than offering the part again.
//!
//! A part of the kinds GT2 never sold ([`career::parts::kinds`]) is kept as a vendor's part is. `DIAL` (written only when a
//! setting of one is not as it came): u32 count, then each part: id u32, its two settings i8. A file with such a part is
//! version 15 (14 is the one-offs'), so an older build refuses it rather than dropping the part.
//!
//! A part by one of the makers of everything but the engine ([`career::parts::makers`]) is kept as a vendor's part is. A file
//! with one is version 16, for the same reason; a file with a rev limiter or torque camshafts ([`kinds::REVS`]) version 17.
//!
//! The version written is the lowest that holds the file's chunks. A newer version is refused (never guessed at).
//! Chunks a reader does not know are skipped; a later step that adds chunks the reader must not drop raises the
//! version the same way. A bad CRC, a short chunk, a missing `GARG`, a chunk twice, a current car past the list, an
//! unknown flag or code, or bytes past a chunk's fields refuse the file, and the backup is read instead.

use cardb::setup::SETUP_SIZE;
use engine_storage::bytes::{self, Fault, Refusal, Refuse, put_chunk, put_text};

use super::gtauto::PRESETS;
use super::machine::{MachineBests, MachineResult};
use super::parts::{Origin, Part, from_bits};
use super::{Came, Garage, OwnedCar, Progress};
use crate::events::log::{EventLog, EventResult};
use career::license::TestResult;
use career::parts::{Effect, Grade, Make, Modifier, OneOff, PieceId, kinds, makers, oneoff};
use career::parts::table::VENDORS;
use career::parts::vendor;

/// The save file's name in the save folder.
pub const FILE: &str = "career.gtls";
pub const MAGIC: &[u8; 4] = b"GTLS";
/// The newest version this build reads: a career with a part that takes the revs down ([`kinds::REVS`]).
pub const VERSION: u16 = 17;
/// The version of a file with one ([`career::parts::makers::is_part`]).
const VERSION_MAKERS: u16 = 16;
/// The version of a file with a part of the kinds GT2 never sold and none of those ([`career::parts::kinds`]).
const VERSION_KINDS: u16 = 15;
/// The version of a file of a career that has or had a one-off part, and none of those.
const VERSION_ONE_OFFS: u16 = 14;
/// The version of a file with `NAME` and none of those.
const VERSION_NAME: u16 = 13;
/// The version of a file with a part of the engine's vendors and no name.
const VERSION_VENDORS: u16 = 12;
/// The version of a file with a dealer's exclusive and none of those.
const VERSION_EXCLUSIVE: u16 = 11;
/// The version of a file with `MTST` and no exclusive.
const VERSION_MTST: u16 = 10;
/// The version of a file with a kit's piece and neither of those.
const VERSION_KIT: u16 = 9;
/// The version of a file with a graded part and no kit's piece.
const VERSION_GRADED: u16 = 8;
/// The version of a file with `LICN` and neither of those.
const VERSION_LICN: u16 = 7;
/// The version of a file with `EVNT` and no `LICN`.
const VERSION_EVNT: u16 = 6;
/// The version of a file with `SETS` and neither of those.
const VERSION_SETS: u16 = 5;
/// The version of a file with `SOLD` and neither of those.
const VERSION_SOLD: u16 = 4;
/// The version of a file with `PART` and none of those.
const VERSION_PART: u16 = 3;
/// The version of a file with `PROG` and none of those.
const VERSION_PROG: u16 = 2;
/// The version of a file with none of them.
const VERSION_PLAIN: u16 = 1;

const F_COLOR: u8 = 1;
const F_MILEAGE: u8 = 2;
const F_SETUP: u8 = 4;
const F_VALUE: u8 = 8;
const F_DAY: u8 = 16;

/// A part's flag: the price paid is known.
const P_PAID: u8 = 1;
/// A graded part's flag: it is fitted.
const P_ON: u8 = 2;
/// A part's car index when it is on no car.
const LOOSE: u32 = u32::MAX;

/// The file's bytes for `g` (the same garage always gives the same bytes).
pub fn encode(g: &Garage) -> Vec<u8> {
    let mut d = Vec::new();
    d.extend_from_slice(&(g.cars.len() as u32).to_le_bytes());
    let cur = g.current.and_then(|i| i32::try_from(i).ok()).unwrap_or(-1);
    d.extend_from_slice(&cur.to_le_bytes());
    for c in &g.cars {
        put_text(&mut d, &c.id);
        put_text(&mut d, c.body.as_deref().unwrap_or(""));
        let flags = [
            (c.color.is_some(), F_COLOR),
            (c.mileage_m.is_some(), F_MILEAGE),
            (c.setup.is_some(), F_SETUP),
            (c.value.is_some(), F_VALUE),
            (c.day.is_some(), F_DAY),
        ]
        .iter()
        .filter(|(on, _)| *on)
        .fold(0u8, |a, (_, f)| a | f);
        d.push(flags);
        if let Some(x) = c.color {
            d.extend_from_slice(&x.to_le_bytes());
        }
        if let Some(x) = c.mileage_m {
            d.extend_from_slice(&x.to_le_bytes());
        }
        if let Some(x) = &c.setup {
            d.extend_from_slice(x);
        }
        if let Some(x) = c.value {
            d.extend_from_slice(&x.to_le_bytes());
        }
        if let Some(x) = c.day {
            d.extend_from_slice(&x.to_le_bytes());
        }
        d.extend_from_slice(&c.owned_bits().to_le_bytes());
        d.extend_from_slice(&c.dirt.to_le_bytes());
        d.push(c.came.code());
    }
    let mut body = Vec::with_capacity(d.len() + 8);
    put_chunk(&mut body, b"GARG", &d);
    if !g.best_laps.is_empty() {
        let mut d = Vec::new();
        d.extend_from_slice(&(g.best_laps.len() as u32).to_le_bytes());
        for ((course, car), ms) in &g.best_laps {
            put_text(&mut d, course);
            put_text(&mut d, car);
            d.extend_from_slice(&ms.to_le_bytes());
        }
        put_chunk(&mut body, b"BEST", &d);
    }
    let mut version = VERSION_PLAIN;
    if !g.progress.is_new() {
        let mut d = g.progress.day.to_le_bytes().to_vec();
        d.extend_from_slice(&g.progress.credits.to_le_bytes());
        put_chunk(&mut body, b"PROG", &d);
        version = VERSION_PROG;
    }
    if !g.parts_are_bits() {
        let d = encode_parts(g);
        put_chunk(&mut body, b"PART", &d);
        version = VERSION_PART;
    }
    if !g.sold_imports.is_empty() {
        let mut d = Vec::new();
        d.extend_from_slice(&(g.sold_imports.len() as u32).to_le_bytes());
        for (id, color) in &g.sold_imports {
            put_text(&mut d, id);
            d.push(u8::from(color.is_some()));
            if let Some(x) = color {
                d.extend_from_slice(&x.to_le_bytes());
            }
        }
        put_chunk(&mut body, b"SOLD", &d);
        version = VERSION_SOLD;
    }
    let sets: Vec<(u32, u8, &[u8; SETUP_SIZE])> = g
        .cars
        .iter()
        .zip(0u32..)
        .flat_map(|(c, i)| c.presets.iter().zip(0u8..).filter_map(move |(p, k)| Some((i, k, p.as_ref()?))))
        .collect();
    if !sets.is_empty() {
        let mut d = Vec::new();
        d.extend_from_slice(&(sets.len() as u32).to_le_bytes());
        for (car, slot, b) in sets {
            d.extend_from_slice(&car.to_le_bytes());
            d.push(slot);
            d.extend_from_slice(b);
        }
        put_chunk(&mut body, b"SETS", &d);
        version = VERSION_SETS;
    }
    if !g.events.is_empty() {
        let mut d = Vec::new();
        d.extend_from_slice(&g.events.seed.to_le_bytes());
        d.extend_from_slice(&(g.events.results.len() as u32).to_le_bytes());
        for (id, r) in &g.events.results {
            put_text(&mut d, id);
            d.extend_from_slice(&r.best.to_le_bytes());
            d.extend_from_slice(&r.wins.to_le_bytes());
            let n = u16::try_from(r.given.len()).unwrap_or(u16::MAX);
            d.extend_from_slice(&n.to_le_bytes());
            for car in r.given.iter().take(usize::from(n)) {
                put_text(&mut d, car);
            }
        }
        put_chunk(&mut body, b"EVNT", &d);
        version = VERSION_EVNT;
    }
    if !g.events.tests.is_empty() {
        let mut d = Vec::new();
        d.extend_from_slice(&(g.events.tests.len() as u32).to_le_bytes());
        for (id, t) in &g.events.tests {
            put_text(&mut d, id);
            d.push(t.grade.map_or(0, |g| 4u8.saturating_sub(g as u8)));
            d.push(t.near_misses);
            let (ms, top) = t.best.unwrap_or((0, 0));
            d.extend_from_slice(&ms.to_le_bytes());
            d.extend_from_slice(&top.to_le_bytes());
        }
        put_chunk(&mut body, b"LICN", &d);
        version = VERSION_LICN;
    }
    let grades: std::collections::BTreeSet<Grade> = g.graded_parts().map(|(_, p, _)| p.grade()).collect();
    if !grades.is_empty() {
        version = if grades.contains(&Grade::Kit) { VERSION_KIT } else { VERSION_GRADED };
    }
    if !g.machine.is_empty() {
        let mut d = Vec::new();
        d.extend_from_slice(&(g.machine.len() as u32).to_le_bytes());
        for ((car, run), r) in &g.machine {
            put_text(&mut d, car);
            d.push(*run);
            d.extend_from_slice(&r.ms.to_le_bytes());
            d.extend_from_slice(&r.top.to_le_bytes());
        }
        put_chunk(&mut body, b"MTST", &d);
        version = VERSION_MTST;
    }
    if grades.contains(&Grade::Exclusive) {
        version = VERSION_EXCLUSIVE;
    }
    if g.graded_parts().any(|(.., m)| m.generation >= VENDORS) {
        version = VERSION_VENDORS;
    }
    if let Some(n) = &g.name {
        let mut d = Vec::new();
        put_text(&mut d, n);
        put_chunk(&mut body, b"NAME", &d);
        version = VERSION_NAME;
    }
    if let Some(p) = g.one_off_bought {
        put_chunk(&mut body, b"ONCE", &p.to_le_bytes());
    }
    if g.one_off_bought.is_some() || grades.contains(&Grade::OneOff) {
        version = VERSION_ONE_OFFS;
    }
    if g.graded_parts().any(|(_, p, _)| kinds::is(&p.kind)) {
        version = VERSION_KINDS;
        let dials: Vec<(&u32, &[i8; 2])> = g.cars.iter().flat_map(|c| &c.dials).collect();
        if !dials.is_empty() {
            let mut d = (dials.len() as u32).to_le_bytes().to_vec();
            for (id, [a, b]) in dials {
                d.extend_from_slice(&id.to_le_bytes());
                d.extend_from_slice(&[a.to_le_bytes()[0], b.to_le_bytes()[0]]);
            }
            put_chunk(&mut body, b"DIAL", &d);
        }
    }
    if g.graded_parts().any(|(_, p, m)| makers::is_part(&p.kind, m)) {
        version = VERSION_MAKERS;
    }
    if g.graded_parts().any(|(_, p, _)| kinds::REVS.contains(&p.kind.as_str())) {
        version = VERSION;
    }
    bytes::seal(MAGIC, version, 0, &body)
}

/// The `PART` chunk's data.
fn encode_parts(g: &Garage) -> Vec<u8> {
    let on_cars = g
        .cars
        .iter()
        .zip(0u32..)
        .flat_map(|(c, i)| c.parts.iter().map(move |p| (i, p)));
    let all: Vec<(u32, &Part)> = on_cars.chain(g.loose.iter().map(|p| (LOOSE, p))).collect();
    let mut d = Vec::new();
    d.extend_from_slice(&g.parts_made.to_le_bytes());
    d.extend_from_slice(&(all.len() as u32).to_le_bytes());
    for (car, p) in all {
        d.extend_from_slice(&p.id.to_le_bytes());
        d.extend_from_slice(&car.to_le_bytes());
        put_text(&mut d, &p.kind);
        d.extend_from_slice(&[p.stage, p.grade().code(), p.origin.code()]);
        let on = g.cars.get(car as usize).is_some_and(|c| c.graded_on.contains(&p.id));
        d.push(if p.paid.is_some() { P_PAID } else { 0 } | if on { P_ON } else { 0 });
        if let Some(x) = p.paid {
            d.extend_from_slice(&x.to_le_bytes());
        }
        let Some(m) = &p.make else {
            d.push(0);
            continue;
        };
        d.push(if m.kit.is_some() { 1 } else { m.mods.len() as u8 });
        put_text(&mut d, &m.brand);
        d.push(m.generation);
        if let Some(id) = m.kit {
            d.extend_from_slice(&[id.kit, id.piece]);
            continue;
        }
        for m in &m.mods {
            d.extend_from_slice(&[m.key as u8, m.step, m.effects.len() as u8]);
            for (e, v) in &m.effects {
                d.push(e.code());
                d.extend_from_slice(&v.to_le_bytes());
            }
        }
        if let Some(o) = &m.one_off {
            d.extend_from_slice(&o.number.to_le_bytes());
            put_text(&mut d, &o.name);
        }
    }
    d
}

/// A kit's piece, after its modifier count: it must be a part of that kind and stage.
fn decode_piece(r: &mut R<'_>, n: u8, (kind, stage): (&str, u8)) -> Result<Make, String> {
    let brand = r.text()?;
    let [generation, kit, piece] = r.arr()?;
    let id = PieceId { kit, piece };
    let p = id.piece().filter(|p| n == 1 && p.kind == kind && p.stage == stage);
    let make = id.make().filter(|m| p.is_some() && m.brand == brand);
    make.map(|m| Make { generation, ..m }).ok_or_else(|| format!("kit {kit} piece {piece} of brand {brand:?}"))
}

/// A graded part's make, after its modifier count `n`.
fn decode_make(r: &mut R<'_>, n: u8, grade: Grade) -> Result<Make, String> {
    let brand = r.text()?;
    let made = Make { brand: brand.clone(), generation: 0, mods: Vec::new(), kit: None, one_off: None };
    // (a one-off is a Tuned or a Works maker's)
    let one = grade == Grade::OneOff;
    if made.grade() != grade && !(one && matches!(made.grade(), Grade::Tuned | Grade::Works)) {
        return Err(format!("brand {brand:?} on a {} part", grade.name()));
    }
    let generation = r.arr::<1>()?[0];
    if one != (generation == oneoff::GENERATION) {
        return Err(format!("generation {generation} on a {} part", grade.name()));
    }
    let mut mods: Vec<Modifier> = Vec::with_capacity(n.into());
    for _ in 0..n {
        let [key, step, effects] = r.arr()?;
        let key = char::from(key);
        let style = key == vendor::HOUSE && generation >= VENDORS;
        if !(key.is_ascii_alphanumeric() || style) || step > 31 || mods.iter().any(|m| m.key == key) {
            return Err(format!("modifier {key:?} step {step}"));
        }
        let effects = (0..effects)
            .map(|_| {
                let code = r.arr::<1>()?[0];
                let e = Effect::of(code).ok_or_else(|| format!("effect {code}"))?;
                Ok((e, i32::from_le_bytes(r.arr()?)))
            })
            .collect::<Result<_, String>>()?;
        mods.push(Modifier { key, step, effects });
    }
    let name = |r: &mut R<'_>| {
        let o = OneOff { number: u16::from_le_bytes(r.arr()?), name: r.text()? };
        if o.name.is_empty() { Err("a one-off with no name".to_string()) } else { Ok(o) }
    };
    Ok(Make {
        brand,
        generation,
        mods,
        kit: None,
        one_off: one.then(|| name(r)).transpose()?,
    })
}

/// Reads the `PART` chunk `b` onto `cars` (whose masks from `GARG` are `bits`): the loose parts and the last id.
fn decode_parts(b: &[u8], cars: &mut [OwnedCar], bits: &[u64], version: u16) -> Result<(Vec<Part>, u32), String> {
    let mut r = R::new(b, Chunk("PART"));
    let made = u32::from_le_bytes(r.arr()?);
    let n = u32::from_le_bytes(r.arr()?);
    let mut seen = std::collections::HashSet::new();
    let mut loose = Vec::new();
    for _ in 0..n {
        let id = u32::from_le_bytes(r.arr()?);
        if id == 0 || id > made || !seen.insert(id) {
            return Err(format!("chunk PART: part id {id} (last given {made})"));
        }
        let car = u32::from_le_bytes(r.arr()?);
        let kind = r.text()?;
        let [stage, grade, origin, flags] = r.arr::<4>()?;
        if kind.is_empty() || stage == 0 || (kinds::is(&kind) && version < VERSION_KINDS) || (kinds::REVS.contains(&kind.as_str()) && version < VERSION) {
            return Err(format!("chunk PART: part {id}: kind {kind:?} stage {stage}"));
        }
        let grade = Grade::of(grade)
            .filter(|g| match g {
                Grade::Standard => true,
                Grade::Tuned | Grade::Works => version >= VERSION_GRADED,
                Grade::Kit => version >= VERSION_KIT,
                Grade::Exclusive => version >= VERSION_EXCLUSIVE,
                Grade::Budget | Grade::Club => version >= VERSION_VENDORS,
                Grade::OneOff => version >= VERSION_ONE_OFFS,
            })
            .ok_or_else(|| format!("chunk PART: part {id}: grade {grade}"))?;
        let origin = Origin::of(origin).ok_or_else(|| format!("chunk PART: part {id}: origin {origin}"))?;
        let on = flags & P_ON != 0;
        if flags & !(P_PAID | P_ON) != 0 || (on && (grade == Grade::Standard || car == LOOSE)) {
            return Err(format!("chunk PART: part {id}: flags {flags:#x}"));
        }
        let paid = (flags & P_PAID != 0).then(|| r.arr().map(i64::from_le_bytes)).transpose()?;
        let mods = r.arr::<1>()?[0];
        if (mods > 0) != (grade != Grade::Standard) {
            return Err(format!("chunk PART: part {id}: {mods} modifiers"));
        }
        let make = (mods > 0)
            .then(|| match grade {
                Grade::Kit => decode_piece(&mut r, mods, (&kind, stage)),
                _ => decode_make(&mut r, mods, grade).and_then(|m| match m.generation {
                    g if g >= VENDORS && version < VERSION_VENDORS => Err(format!("generation {g} in a version {version} file")),
                    _ if makers::is_part(&kind, &m) && version < VERSION_MAKERS => {
                        Err(format!("a part by {} in a version {version} file", m.brand))
                    }
                    _ => Ok(m),
                }),
            })
            .map(|m| m.map_err(|e| format!("chunk PART: part {id}: {e}")))
            .transpose()?;
        let p = Part {
            id,
            kind,
            stage,
            make,
            origin,
            paid,
        };
        match car {
            LOOSE => loose.push(p),
            k => {
                let c = cars.get_mut(k as usize).ok_or_else(|| format!("chunk PART: part {id}: car {k}"))?;
                if on {
                    if c.graded_of(&p.kind).is_some() {
                        return Err(format!("chunk PART: part {id}: two {} fitted", p.kind));
                    }
                    // (in number order, as the garage keeps it; a moved part is not)
                    c.graded_on.push(id);
                    c.graded_on.sort_unstable();
                }
                c.parts.push(p);
            }
        }
    }
    if !r.done() {
        return Err(format!("chunk PART: {} bytes past the parts", r.left()));
    }
    for (c, &b) in cars.iter().zip(bits) {
        if c.owned_bits() != b {
            return Err(format!(
                "chunk PART: car {}: parts {:#x}, GARG says {b:#x}",
                c.id,
                c.owned_bits()
            ));
        }
    }
    Ok((loose, made))
}

/// The `EVNT` chunk `b`.
fn decode_events(b: &[u8]) -> Result<EventLog, String> {
    let mut r = R::new(b, Chunk("EVNT"));
    let mut log = EventLog {
        seed: u64::from_le_bytes(r.arr()?),
        ..EventLog::default()
    };
    for _ in 0..u32::from_le_bytes(r.arr()?) {
        let id = r.text()?;
        let best = u32::from_le_bytes(r.arr()?);
        let wins = u32::from_le_bytes(r.arr()?);
        // a result has a place, and a win is place 1
        if id.is_empty() || best == 0 || (wins > 0) != (best == 1) {
            return Err(format!("chunk EVNT: event {id:?}: best place {best}, {wins} wins"));
        }
        let given = (0..u16::from_le_bytes(r.arr()?)).map(|_| r.text()).collect::<Result<_, _>>()?;
        if log.results.insert(id, EventResult { best, wins, given }).is_some() {
            return Err("chunk EVNT: an event twice".into());
        }
    }
    if !r.done() {
        return Err(format!("chunk EVNT: {} bytes past the events", r.left()));
    }
    Ok(log)
}

/// The `LICN` chunk `b`.
fn decode_tests(b: &[u8]) -> Result<std::collections::BTreeMap<String, TestResult>, String> {
    let mut r = R::new(b, Chunk("LICN"));
    let mut out = std::collections::BTreeMap::new();
    for _ in 0..u32::from_le_bytes(r.arr()?) {
        let id = r.text()?;
        let [grade, near_misses] = r.arr()?;
        let (ms, top) = (u32::from_le_bytes(r.arr()?), u32::from_le_bytes(r.arr()?));
        if id.is_empty() || grade > 4 || (grade > 0 && ms == 0) {
            return Err(format!("chunk LICN: test {id:?}: grade {grade}, time {ms}"));
        }
        let t = TestResult {
            grade: (grade > 0).then(|| 4 - u32::from(grade)),
            near_misses,
            best: (ms > 0).then_some((ms, top)),
        };
        if out.insert(id, t).is_some() {
            return Err("chunk LICN: a test twice".into());
        }
    }
    if !r.done() {
        return Err(format!("chunk LICN: {} bytes past the tests", r.left()));
    }
    Ok(out)
}

/// The `NAME` chunk `b`.
fn decode_name(b: &[u8]) -> Result<String, String> {
    let mut r = R::new(b, Chunk("NAME"));
    let name = r.text()?;
    if !r.done() || name.is_empty() {
        return Err(format!("chunk NAME: {name:?}, {} bytes past it", r.left()));
    }
    Ok(name)
}

/// Reads the `DIAL` chunk `b` onto `cars`, whose parts are read.
fn decode_dials(b: &[u8], cars: &mut [OwnedCar]) -> Result<(), String> {
    let mut r = R::new(b, Chunk("DIAL"));
    for _ in 0..u32::from_le_bytes(r.arr()?) {
        let id = u32::from_le_bytes(r.arr()?);
        let steps = r.arr::<2>()?.map(|b| i8::from_le_bytes([b]));
        let bad = || format!("chunk DIAL: part {id}: settings {steps:?}");
        let c = cars.iter_mut().find(|c| c.graded_on.contains(&id)).ok_or_else(bad)?;
        let kind = c.parts.iter().find(|p| p.id == id).map_or("", |p| &p.kind);
        let inside = |(at, s): (usize, &i8)| match kinds::dials_of(kind).find(|d| d.at == at) {
            Some(d) => (d.range.0..=d.range.1).contains(s),
            None => *s == 0,
        };
        if steps == [0; 2] || !steps.iter().enumerate().all(inside) || c.dials.insert(id, steps).is_some() {
            return Err(bad());
        }
    }
    if !r.done() {
        return Err(format!("chunk DIAL: {} bytes past the settings", r.left()));
    }
    Ok(())
}

/// The `MTST` chunk `b`.
fn decode_machine(b: &[u8]) -> Result<MachineBests, String> {
    let mut r = R::new(b, Chunk("MTST"));
    let mut out = MachineBests::new();
    for _ in 0..u32::from_le_bytes(r.arr()?) {
        let car = r.text()?;
        let [run] = r.arr()?;
        let (ms, top) = (u32::from_le_bytes(r.arr()?), u32::from_le_bytes(r.arr()?));
        if car.is_empty() || run > 2 || ms == 0 {
            return Err(format!("chunk MTST: car {car:?}: run {run}, time {ms}"));
        }
        if out.insert((car, run), MachineResult { ms, top }).is_some() {
            return Err("chunk MTST: a car and run twice".into());
        }
    }
    if !r.done() {
        return Err(format!("chunk MTST: {} bytes past the results", r.left()));
    }
    Ok(out)
}

/// The errors of a chunk's fields: the chunk's tag goes into the message.
struct Chunk(&'static str);

impl Refuse for Chunk {
    type Error = String;
    fn refuse(&self, fault: Fault) -> String {
        match fault {
            Fault::Text => format!("chunk {}: text is not UTF-8", self.0),
            _ => format!("chunk {}: short", self.0),
        }
    }
}

/// A reader of one chunk's fields.
type R<'a> = bytes::Reader<'a, Chunk>;

/// The errors of the walk over the file's chunks.
struct Chunks;

impl Refuse for Chunks {
    type Error = String;
    fn refuse(&self, fault: Fault) -> String {
        match fault {
            Fault::Chunk { tag } => format!("chunk {}: short", String::from_utf8_lossy(&tag)),
            _ => "short chunk header".into(),
        }
    }
}

/// The garage in file bytes `b`, or why the file is refused.
pub fn decode(b: &[u8]) -> Result<Garage, String> {
    let not_one = || "not a GT Legacy save (no GTLS header)".to_string();
    if b.len() < bytes::HEADER {
        return Err(not_one());
    }
    let refused = |e| match e {
        Refusal::Magic | Refusal::Short => not_one(),
        Refusal::Newer { found, reads } => format!("save version {found} is newer than this build reads ({reads})"),
        Refusal::Zero => "save version 0".into(),
        Refusal::Check => "save damaged (CRC)".into(),
    };
    let file = bytes::open(b, MAGIC, VERSION).map_err(refused)?;
    let version = file.version;
    let mut chunks = bytes::Reader::new(file.body().map_err(refused)?, Chunks);
    let mut garg = None;
    let mut best = None;
    let mut prog = None;
    let mut part = None;
    let mut sold = None;
    let mut sets = None;
    let mut evnt = None;
    let mut licn = None;
    let mut mtst = None;
    let mut name = None;
    let mut once = None;
    let mut dial = None;
    while !chunks.done() {
        let (tag, data) = chunks.chunk()?;
        if &tag == b"GARG" {
            if garg.is_some() {
                return Err("two GARG chunks".into());
            }
            garg = Some(data);
        } else if &tag == b"BEST" {
            if best.is_some() {
                return Err("two BEST chunks".into());
            }
            best = Some(data);
        } else if &tag == b"PROG" {
            if version < VERSION_PROG {
                return Err("chunk PROG in a version 1 file".into());
            }
            if prog.is_some() {
                return Err("two PROG chunks".into());
            }
            prog = Some(data);
        } else if &tag == b"PART" {
            if version < VERSION_PART {
                return Err(format!("chunk PART in a version {version} file"));
            }
            if part.is_some() {
                return Err("two PART chunks".into());
            }
            part = Some(data);
        } else if &tag == b"SOLD" {
            if version < VERSION_SOLD {
                return Err(format!("chunk SOLD in a version {version} file"));
            }
            if sold.is_some() {
                return Err("two SOLD chunks".into());
            }
            sold = Some(data);
        } else if &tag == b"SETS" {
            if version < VERSION_SETS {
                return Err(format!("chunk SETS in a version {version} file"));
            }
            if sets.is_some() {
                return Err("two SETS chunks".into());
            }
            sets = Some(data);
        } else if &tag == b"EVNT" {
            if version < VERSION_EVNT {
                return Err(format!("chunk EVNT in a version {version} file"));
            }
            if evnt.is_some() {
                return Err("two EVNT chunks".into());
            }
            evnt = Some(data);
        } else if &tag == b"LICN" {
            if version < VERSION_LICN {
                return Err(format!("chunk LICN in a version {version} file"));
            }
            if licn.is_some() {
                return Err("two LICN chunks".into());
            }
            licn = Some(data);
        } else if &tag == b"MTST" {
            if version < VERSION_MTST {
                return Err(format!("chunk MTST in a version {version} file"));
            }
            if mtst.is_some() {
                return Err("two MTST chunks".into());
            }
            mtst = Some(data);
        } else if &tag == b"NAME" {
            if version < VERSION_NAME {
                return Err(format!("chunk NAME in a version {version} file"));
            }
            if name.is_some() {
                return Err("two NAME chunks".into());
            }
            name = Some(data);
        } else if &tag == b"ONCE" {
            if version < VERSION_ONE_OFFS {
                return Err(format!("chunk ONCE in a version {version} file"));
            }
            if once.is_some() {
                return Err("two ONCE chunks".into());
            }
            once = Some(data);
        } else if &tag == b"DIAL" {
            if version < VERSION_KINDS {
                return Err(format!("chunk DIAL in a version {version} file"));
            }
            if dial.is_some() {
                return Err("two DIAL chunks".into());
            }
            dial = Some(data);
        }
    }
    let mut r = R::new(garg.ok_or("no GARG chunk")?, Chunk("GARG"));
    let n = u32::from_le_bytes(r.arr()?) as usize;
    let cur = i32::from_le_bytes(r.arr()?);
    let mut cars = Vec::with_capacity(n.min(4096));
    let mut bits = Vec::with_capacity(n.min(4096));
    for _ in 0..n {
        let id = r.text()?;
        if id.is_empty() {
            return Err("chunk GARG: a car with no id".into());
        }
        let body = Some(r.text()?).filter(|s| !s.is_empty());
        let flags = r.arr::<1>()?[0];
        if flags & !(F_COLOR | F_MILEAGE | F_SETUP | F_VALUE | F_DAY) != 0 {
            return Err(format!("chunk GARG: car {id}: flags {flags:#x}"));
        }
        let color = (flags & F_COLOR != 0).then(|| r.arr().map(u32::from_le_bytes)).transpose()?;
        let mileage_m = (flags & F_MILEAGE != 0).then(|| r.arr().map(u64::from_le_bytes)).transpose()?;
        let setup = (flags & F_SETUP != 0).then(|| r.arr::<SETUP_SIZE>()).transpose()?;
        let value = (flags & F_VALUE != 0).then(|| r.arr().map(i64::from_le_bytes)).transpose()?;
        let day = (flags & F_DAY != 0).then(|| r.arr().map(u32::from_le_bytes)).transpose()?;
        bits.push(u64::from_le_bytes(r.arr()?));
        let dirt = u16::from_le_bytes(r.arr()?);
        let code = r.arr::<1>()?[0];
        let came = Came::of(code).ok_or_else(|| format!("chunk GARG: car {id}: came {code}"))?;
        cars.push(OwnedCar {
            id,
            body,
            color,
            mileage_m,
            setup,
            presets: [None; PRESETS],
            parts: Vec::new(),
            graded_on: Vec::new(),
            dials: Default::default(),
            value,
            dirt,
            came,
            day,
        });
    }
    if !r.done() {
        return Err(format!("chunk GARG: {} bytes past the cars", r.left()));
    }
    let current = match cur {
        -1 => None,
        k => Some(
            usize::try_from(k)
                .ok()
                .filter(|&k| k < cars.len())
                .ok_or_else(|| format!("chunk GARG: current car {k} of {}", cars.len()))?,
        ),
    };
    let mut best_laps = std::collections::BTreeMap::new();
    if let Some(b) = best {
        let mut r = R::new(b, Chunk("BEST"));
        let n = u32::from_le_bytes(r.arr()?);
        for _ in 0..n {
            let course = r.text()?;
            let car = r.text()?;
            let ms = u32::from_le_bytes(r.arr()?);
            if best_laps.insert((course, car), ms).is_some() {
                return Err("chunk BEST: a course and car twice".into());
            }
        }
        if !r.done() {
            return Err(format!("chunk BEST: {} bytes past the laps", r.left()));
        }
    }
    let mut progress = Progress::default();
    if let Some(b) = prog {
        let mut r = R::new(b, Chunk("PROG"));
        progress.day = u32::from_le_bytes(r.arr()?);
        progress.credits = i64::from_le_bytes(r.arr()?);
        if !r.done() {
            return Err(format!("chunk PROG: {} bytes past the credits", r.left()));
        }
    }
    let mut sold_imports = Vec::new();
    if let Some(b) = sold {
        let mut r = R::new(b, Chunk("SOLD"));
        for _ in 0..u32::from_le_bytes(r.arr()?) {
            let id = r.text()?;
            let color = match r.arr::<1>()?[0] {
                0 => None,
                1 => Some(u32::from_le_bytes(r.arr()?)),
                f => return Err(format!("chunk SOLD: car {id}: flags {f:#x}")),
            };
            sold_imports.push((id, color));
        }
        if !r.done() {
            return Err(format!("chunk SOLD: {} bytes past the cars", r.left()));
        }
    }
    if let Some(b) = sets {
        let mut r = R::new(b, Chunk("SETS"));
        for _ in 0..u32::from_le_bytes(r.arr()?) {
            let car = u32::from_le_bytes(r.arr()?);
            let slot = r.arr::<1>()?[0];
            let block = r.arr::<SETUP_SIZE>()?;
            let here = cars.get_mut(car as usize).and_then(|c| c.presets.get_mut(usize::from(slot)));
            let here = here.ok_or_else(|| format!("chunk SETS: car {car} preset {slot}"))?;
            if here.replace(block).is_some() {
                return Err(format!("chunk SETS: car {car} preset {slot} twice"));
            }
        }
        if !r.done() {
            return Err(format!("chunk SETS: {} bytes past the presets", r.left()));
        }
    }
    let mut events = evnt.map(decode_events).transpose()?.unwrap_or_default();
    events.tests = licn.map(decode_tests).transpose()?.unwrap_or_default();
    let mut parts_made = 0;
    let loose = match part {
        Some(b) => {
            let (loose, made) = decode_parts(b, &mut cars, &bits, version)?;
            parts_made = made;
            loose
        }
        None => {
            for (c, &b) in cars.iter_mut().zip(&bits) {
                c.parts = from_bits(b, &mut parts_made);
            }
            Vec::new()
        }
    };
    if let Some(b) = dial {
        decode_dials(b, &mut cars)?;
    }
    Ok(Garage {
        cars,
        current,
        loose,
        parts_made,
        best_laps,
        progress,
        sold_imports,
        events,
        machine: mtst.map(decode_machine).transpose()?.unwrap_or_default(),
        one_off_bought: once
            .map(|b| b.try_into().map(u32::from_le_bytes).map_err(|_| format!("chunk ONCE: {} bytes", b.len())))
            .transpose()?,
        name: name.map(decode_name).transpose()?,
    })
}

/// Hex text of the bytes (the recording's `garage load` line).
pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Bytes from hex text.
pub fn unhex(s: &str) -> Result<Vec<u8>, String> {
    if !s.len().is_multiple_of(2) || !s.is_ascii() {
        return Err("hex: odd length or not ASCII".into());
    }
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).map_err(|_| format!("hex: {:?}", &s[2 * i..2 * i + 2])))
        .collect()
}

#[cfg(test)]
mod tests;
