//! GT2's dealer colors: the color list a
//! dealer offers for a car, and how a color GT2 names (a dealer entry, a used-lot row, a saved car) picks one of the
//! car's drawn paints.
//!
//! * **The list** is the car's `.carinfoa` entry: up to 16 colors, each a code letter and a swatch, in the order
//!   the dealer shows them. `.carcolor` gives each entry a name index into `.cclatain` (ovl4 `80022354` /
//!   `8002239C`); index 0 is the empty name (GT2 then shows no name).
//! * **The drawn paints** are the car model's (`.cdp`): paint `p` has code letter `p` of the file. On the US
//!   Simulation disc every model's letters are its `.carinfoa` letters, in the same order (1,110 of 1,110), so
//!   dealer entry `j` is `Car.visual.paints[j]`.
//! * **A color named by letter** (a used-lot row's top byte, a garage car's color word at save +4, an event car's
//!   color spec) is matched against the letters with A-Z folded to a-z (resident `80060BA0`); a letter the list
//!   does not have takes entry 0 (`80060C38`, ovl4 `80018350`). A saved car with a racing modification runs another
//!   body: its letter is one of that body's list, not the road car's.

use std::collections::BTreeMap;

use ovol::format::Error;
use title_disc::disc::DiscFiles;

use crate::names;

/// The most colors a `.carinfoa` entry holds on the disc (the count field allows 32).
pub const MOST: usize = 16;

/// One color a dealer offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DealerColor {
    /// The code letter (ASCII; the model's paint code).
    pub code: u8,
    /// The swatch the menus draw (the stored 16-bit color).
    pub swatch: u16,
    /// The name (`.cclatain`), empty where the disc names none.
    pub name: String,
}

/// The place of the color `letter` names in a list of code letters: GT2's case-folded match (`80060BA0`); None
/// when no code matches (GT2 then takes entry 0).
pub fn place_of(codes: impl IntoIterator<Item = u8>, letter: u8) -> Option<usize> {
    codes.into_iter().position(|c| c.eq_ignore_ascii_case(&letter))
}

/// The paint (an index into the body's `Car.visual.paints`) a saved or used car's color letter draws: the letter's
/// place in the body's codes, else paint 0.
pub fn paint_of(codes: impl IntoIterator<Item = u8>, letter: u8) -> usize {
    place_of(codes, letter).unwrap_or(0)
}

/// Every model's dealer colors.
#[derive(Clone, Debug, Default)]
pub struct DealerColors {
    /// By car (GT2's packed car code), each in dealer order.
    pub cars: BTreeMap<u32, Vec<DealerColor>>,
}

impl DealerColors {
    /// The lists from `/.carinfoa`, `/.carcolor` and `/.cclatain`.
    pub fn read(carinfoa: &[u8], carcolor: &[u8], cclatain: &[u8]) -> Result<DealerColors, Error> {
        let info = names::carinfo(carinfoa)?;
        let mut by_index: Vec<(&u32, &names::Info)> = info.iter().collect();
        by_index.sort_by_key(|(_, i)| i.index);
        let counts: Vec<usize> = by_index.iter().map(|(_, i)| i.codes.len()).collect();
        let named = names::paint_names(carcolor, cclatain, &counts)?;
        let cars = by_index
            .into_iter()
            .zip(named)
            .map(|((key, i), n)| {
                let list = i
                    .codes
                    .chars()
                    .map(|c| u8::try_from(u32::from(c)).unwrap_or(0))
                    .zip(&i.swatches)
                    .zip(n)
                    .map(|((code, swatch), name)| DealerColor {
                        code,
                        swatch: *swatch,
                        name,
                    })
                    .collect();
                (*key, list)
            })
            .collect();
        Ok(DealerColors { cars })
    }

    /// The lists from a disc's files.
    pub fn open(disc: &dyn DiscFiles) -> Result<DealerColors, Error> {
        let file = |f: &str| disc.file(f).ok_or_else(|| Error(format!("{f}: not in this image")));
        DealerColors::read(&file(".carinfoa")?, &file(".carcolor")?, &file(".cclatain")?)
    }

    /// A car's colors in dealer order (empty: the car has no entry).
    pub fn of(&self, car: u32) -> &[DealerColor] {
        self.cars.get(&car).map_or(&[], Vec::as_slice)
    }

    /// The paint a color letter draws on body `body` ([`paint_of`] on the body's list).
    pub fn paint(&self, body: u32, letter: u8) -> usize {
        paint_of(self.of(body).iter().map(|c| c.code), letter)
    }
}

#[cfg(test)]
mod tests;
