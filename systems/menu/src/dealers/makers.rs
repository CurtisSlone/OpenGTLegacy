//! Who makes a car, for the Dealerships screen: the installed `Makers` record (`meta/defs.ovf`, written by every
//! installer from the `game` volume's makers, built from assets/insert/makers.yaml), and nothing else. With no
//! record installed the table is empty and every car goes to "Other". Everything else in the screen asks this module
//! only.
//!
//! A maker's dealer ([`MakerTable::dealer_of`]) is the top of its `parent` chain: a tuner or brand with a parent is
//! sold by its parent's dealer (`nismo` under `nissan`); a row without a parent is its own dealer, whatever its kind.

use std::collections::BTreeMap;

use ovol::models::records::meta::{MakerKind, Makers};

/// What a maker row is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Maker,
    Tuner,
    Brand,
}

/// One maker as the screen uses it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MakerRow {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub parent: Option<String>,
    /// ISO 3166 alpha-2, lowercase (the first one where the record lists two).
    pub country: Option<String>,
}

/// Where the table came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The installed `Makers` record.
    Record,
    /// No `Makers` record installed: no makers.
    None,
}

impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Source::Record => "the installed Makers record",
            Source::None => "nowhere (no Makers record installed)",
        }
    }
}

/// Every maker by id.
#[derive(Clone, Debug)]
pub struct MakerTable {
    rows: BTreeMap<String, MakerRow>,
    pub source: Source,
}

/// The longest parent chain followed (a loop in the data stops there).
const MAX_DEPTH: usize = 8;

impl MakerTable {
    /// The installed record; None: an empty table.
    pub fn new(record: Option<&Makers>) -> MakerTable {
        match record {
            Some(m) => MakerTable::from_record(m),
            None => MakerTable {
                rows: BTreeMap::new(),
                source: Source::None,
            },
        }
    }

    /// From the `Makers` record.
    pub fn from_record(m: &Makers) -> MakerTable {
        let rows = m
            .makers
            .iter()
            .map(|x| {
                let name = catalog::cars::name_of(&x.names)
                    .map(str::to_string)
                    .unwrap_or_else(|| catalog::cars::maker_words(&x.id));
                let row = MakerRow {
                    id: x.id.clone(),
                    name,
                    kind: match x.kind {
                        MakerKind::Maker => Kind::Maker,
                        MakerKind::Tuner => Kind::Tuner,
                        MakerKind::Brand => Kind::Brand,
                    },
                    parent: x.parent.clone().filter(|p| !p.is_empty()),
                    country: x.country.as_deref().and_then(first_country),
                };
                (x.id.clone(), row)
            })
            .collect();
        MakerTable {
            rows,
            source: Source::Record,
        }
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// The dealer that sells maker `id`'s cars: the top of its parent chain (a parent the table does not know ends
    /// the chain at the row naming it). None: `id` is not in the table.
    pub fn dealer_of(&self, id: &str) -> Option<&MakerRow> {
        let mut row = self.rows.get(id)?;
        for _ in 0..MAX_DEPTH {
            match row.parent.as_deref().and_then(|p| self.rows.get(p)) {
                Some(up) if up.id != row.id => row = up,
                _ => break,
            }
        }
        Some(row)
    }
}

/// The first code of a country cell (`de,us` -> `de`).
fn first_country(s: &str) -> Option<String> {
    s.split([',', ' ', '/'])
        .map(str::trim)
        .find(|c| !c.is_empty())
        .map(str::to_ascii_lowercase)
}

/// A country code's name as the screen shows it (the code in capitals when not listed).
pub fn country_name(code: &str) -> String {
    match code {
        "au" => "Australia",
        "be" => "Belgium",
        "de" => "Germany",
        "es" => "Spain",
        "fr" => "France",
        "gb" => "United Kingdom",
        "it" => "Italy",
        "jp" => "Japan",
        "kr" => "Korea",
        "nl" => "Netherlands",
        "se" => "Sweden",
        "us" => "USA",
        other => return other.to_ascii_uppercase(),
    }
    .to_string()
}

#[cfg(test)]
mod tests;
