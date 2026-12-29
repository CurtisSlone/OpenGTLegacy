//! A car's paints as the menus and the garage name them. The install holds each car's paints
//! (`Car.visual.paints`: a name, the title's code, the variant that draws it). The garage keeps a car's color as one
//! number ([`key`]), so a bought car and a car from a GT2 card read the same way:
//!
//! * a GT2 car: the paint's code letter, as GT2's own save keeps it (car record +4);
//!   Bought before the installs named the letters (GT2 version 13), it is the paint's place: numbers under 0x20, which
//!   are no letters;
//! * any other title's car: the paint's place in the record (its codes are words, not letters).

use ovol::io::Ovol;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::car::{Car, Paint};

/// Numbers under this are a paint's place, never a letter (GT2's letters are printable ASCII).
const FIRST_LETTER: u32 = 0x20;

/// How an owned car looks beside its model: its color, the garage's number ([`key`]; None: as installed), and its
/// wheels, the first word of its set-up (`draw::wheels`; None or one with no wheel in it: its own).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Trim {
    pub color: Option<u32>,
    pub wheel: Option<u32>,
}

impl From<Option<u32>> for Trim {
    /// A color on the car's own wheels.
    fn from(color: Option<u32>) -> Trim {
        Trim { color, wheel: None }
    }
}

/// A car's paints, with the color chip of each (empty: the install has none).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Paints {
    pub list: Vec<Paint>,
    pub chips: Vec<[u8; 3]>,
}

/// The paints of car `id` in `o` (empty: the car has none of its own).
pub fn read(o: &Ovol, id: &str) -> Result<Vec<Paint>, String> {
    read_all(o, id).map(|p| p.list)
}

/// The paints of car `id` in `o` and their chips.
pub fn read_all(o: &Ovol, id: &str) -> Result<Paints, String> {
    let key = Key {
        id: id.into(),
        kind: Kind::Car.tag(),
        sub: 0,
    };
    match o.read_record::<Car>(&key) {
        Some(Ok(c)) => Ok(Paints {
            list: c.visual.paints,
            chips: c.paint_swatches.unwrap_or_default(),
        }),
        Some(Err(e)) => Err(format!("{id}: {e}")),
        None => Err(format!("{id}: no car record")),
    }
}

/// GT2's code letter of a paint (None: not a GT2 car's, or the paint has none).
fn letter(id: &str, p: &Paint) -> Option<u32> {
    let mut c = p.code.chars();
    match (id.starts_with("gt2-"), c.next(), c.next()) {
        (true, Some(l), None) => Some(u32::from(l)),
        _ => None,
    }
}

/// The number the garage keeps for paint `k` of car `id`.
pub fn key(id: &str, paints: &[Paint], k: usize) -> Option<u32> {
    let p = paints.get(k)?;
    Some(letter(id, p).unwrap_or(k as u32))
}

/// The paint a kept number means: its place in `paints`. GT2 matches its letters without regard to case.
pub fn find(id: &str, paints: &[Paint], color: u32) -> Option<usize> {
    let low = |c: u32| char::from_u32(c).map(|c| c.to_ascii_lowercase());
    paints
        .iter()
        .position(|p| letter(id, p).is_some_and(|l| l == color))
        .or_else(|| {
            paints
                .iter()
                .position(|p| letter(id, p).is_some_and(|l| low(l) == low(color)))
        })
        .or_else(|| {
            let k = color as usize;
            paints.get(k).filter(|p| color < FIRST_LETTER || letter(id, p).is_none()).map(|_| k)
        })
}

/// The instance variant that draws car `id` in kept color `color` (0, the car as installed: no color kept, or one
/// the car does not have).
pub fn variant(o: &Ovol, id: &str, color: Option<u32>) -> u32 {
    let Some(color) = color else { return 0 };
    match read(o, id) {
        Ok(p) => find(id, &p, color).map_or(0, |k| p[k].variant),
        Err(e) => {
            crate::log(&format!("paint: {e}"));
            0
        }
    }
}

/// Paint `k`'s name as shown: its own, else its number (the records name an unnamed paint `paint 3 (x)`).
pub fn name(paints: &[Paint], k: usize) -> String {
    match paints.get(k) {
        Some(p) if !p.name.trim().is_empty() && !p.name.starts_with("paint ") => p.name.trim().to_string(),
        _ => format!("Paint {}", k + 1),
    }
}

#[cfg(test)]
mod tests;
