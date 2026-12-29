//! Editions: another disc's cars and courses beside an installed title's own, under their own IDs
//! and a label. What every title's edition build shares: the tag and label, what a car is compared by, and what a
//! build hands to the installer. Each title builds its own editions.

use std::collections::{BTreeMap, BTreeSet};

use ovol::format::{Error, sha256};
use ovol::io::read::Volume;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::catalog::Catalog;
use ovol::models::records::engine_sound::{self, EngineSound};
use ovol::models::records::origin::{Part, Sha};

use crate::addon::CourseFound;

/// A record as a content file holds it: its ID, kind, sub and bytes.
pub type Encoded = (String, Kind, u32, Vec<u8>);

/// The character between a stock ID and an edition's tag.
pub const MARK: char = '~';
/// The longest tag.
const MAX_TAG: usize = 16;
/// The longest label, bytes.
const MAX_LABEL: usize = 24;

/// An edition's tag in content IDs (`aspec`) and the label shown with its cars (`A-Spec`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edition {
    pub tag: String,
    pub label: String,
}

impl Edition {
    /// Checks the tag (a lowercase letter, then lowercase letters and digits, at most 16) and the label.
    pub fn new(tag: &str, label: &str) -> Result<Edition, Error> {
        let ok = tag.len() <= MAX_TAG
            && tag.starts_with(|c: char| c.is_ascii_lowercase())
            && tag.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
        if !ok {
            return Err(Error(format!(
                "edition {tag:?}: a tag is a lowercase letter, then lowercase letters and digits, at most {MAX_TAG}"
            )));
        }
        let label = label.trim();
        if label.is_empty() || label.len() > MAX_LABEL || label.chars().any(char::is_control) {
            return Err(Error(format!("label {label:?}: 1 to {MAX_LABEL} characters expected")));
        }
        Ok(Edition {
            tag: tag.to_string(),
            label: label.to_string(),
        })
    }

    /// `id` as this edition's (`gt2-evo5n` gives `gt2-evo5n~aspec`).
    pub fn id(&self, id: &str) -> String {
        format!("{id}{MARK}{}", self.tag)
    }

    /// Whether `id` is one of this edition's.
    pub fn holds(&self, id: &str) -> bool {
        tag_of(id) == Some(&self.tag)
    }

    /// The edition's two record files.
    pub fn classic_file(&self) -> String {
        format!("classic{MARK}{}.ovf", self.tag)
    }
    pub fn sound_file(&self) -> String {
        format!("sound{MARK}{}.ovf", self.tag)
    }
}

/// The label and the tag a disc image's file name gives its edition: the name without what is in brackets and
/// without the game's own name in front (`Gran Turismo 4 Spec II (Pt-Br).iso` for `Gran Turismo 4` gives `Spec II`,
/// `specii`); a name with nothing else in it gives what is in its first brackets (`Gran Turismo 4 (Japan).iso`:
/// `Japan`), else `Mod`. The label is what its cars and tracks are shown under; the tag is the label's letters and
/// digits, with four of its hash where they do not say all of it. An image with the tag of an installed edition
/// takes that one's place.
pub fn named(file: &str, game: &str) -> Edition {
    let stem = file.rsplit_once('.').map_or(file, |s| s.0);
    let (mut out, mut inside, mut depth) = (String::new(), String::new(), 0);
    let mut brackets = 0;
    for c in stem.chars() {
        match c {
            '(' | '[' => {
                depth += 1;
                brackets += 1;
            }
            ')' | ']' => depth = (depth - 1).max(0),
            _ if depth == 0 => out.push(if c == '_' || c.is_control() { ' ' } else { c }),
            _ if brackets == 1 => inside.push(c),
            _ => {}
        }
    }
    let tidy = |s: &str| {
        let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
        s.trim_matches(|c: char| !c.is_alphanumeric()).to_string()
    };
    let out = tidy(&out);
    let rest = match out.get(..game.len()) {
        // (not "Gran Turismo" of "Gran Turismo 2")
        Some(g) if g.eq_ignore_ascii_case(game) && !out[game.len()..].starts_with(char::is_alphanumeric) => {
            tidy(&out[game.len()..])
        }
        _ => out,
    };
    let label = [rest, tidy(&inside), "Mod".to_string()].into_iter().find(|l| !l.is_empty()).unwrap_or_default();
    let mut room = MAX_LABEL;
    let fits = |c: &char| {
        let left = room.checked_sub(c.len_utf8());
        room = left.unwrap_or(0);
        left.is_some()
    };
    let label = label.chars().take_while(fits).collect::<String>().trim().to_string();
    let mut tag: String = label.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase();
    let lost = label.chars().any(|c| c.is_alphanumeric() && !c.is_ascii_alphanumeric());
    if !tag.starts_with(|c: char| c.is_ascii_lowercase()) {
        tag.insert_str(0, "mod");
    }
    if lost || tag.len() > MAX_TAG {
        // (what does not fit tells two names apart too)
        let h = sha256(label.as_bytes());
        tag.truncate(MAX_TAG - 4);
        tag.push_str(&format!("{:02x}{:02x}", h[0], h[1]));
    }
    Edition { tag, label }
}

/// The edition tag of a content ID (None: stock).
pub fn tag_of(id: &str) -> Option<&str> {
    id.split_once(MARK).map(|(_, t)| t)
}

pub fn part(role: &str, bytes: &[u8]) -> Part {
    Part {
        role: role.to_string(),
        sha: sha256(bytes),
    }
}

/// The roles in which two identities differ.
pub fn differ(a: &[Part], b: &[Part]) -> Vec<String> {
    let of = |v: &[Part]| -> BTreeMap<String, Sha> { v.iter().map(|p| (p.role.clone(), p.sha)).collect() };
    let (a, b) = (of(a), of(b));
    a.keys()
        .chain(b.keys())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter(|r| a.get(*r) != b.get(*r))
        .cloned()
        .collect()
}

pub fn key(id: &str, kind: Kind) -> Key {
    Key {
        id: id.to_string(),
        kind: kind.tag(),
        sub: 0,
    }
}

pub fn record<T: ovol::models::records::Record>(v: &Volume, id: &str, kind: Kind) -> Result<T, Error> {
    v.read_record(&key(id, kind))
        .ok_or_else(|| Error(format!("{id}: no {kind:?} record in the installed volume")))?
        .map_err(|e| Error(format!("{id}: {e}")))
}

/// The hash of an engine sound set's banks, by role.
pub fn banks_hash(mut banks: Vec<(engine_sound::BankRole, Sha)>) -> Sha {
    banks.sort_by_key(|b| b.0);
    let mut s = Vec::new();
    for (role, sha) in banks {
        s.push(role as u8);
        s.extend(sha);
    }
    sha256(&s)
}

/// The hash of one bank: `file` whole, or of an archive (GT1's) the bank that starts at `offset`, as long as its header
/// says (its data's size at +0x10, the header's own at +0x14).
pub fn bank_sha(file: &[u8], offset: u32) -> Sha {
    let at = offset as usize;
    let word =
        |o: usize| file.get(at + o..at + o + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let end = at.saturating_add(word(0x10)).saturating_add(word(0x14));
    match offset {
        0 => sha256(file),
        _ => sha256(file.get(at..end).or_else(|| file.get(at..)).unwrap_or_default()),
    }
}

/// The bank bytes' hash of an installed engine sound set.
pub fn sound_hash(vol: &Volume, id: &str) -> Result<Sha, Error> {
    let e: EngineSound = record(vol, id, Kind::EngineSound)?;
    let mut banks = Vec::new();
    for b in &e.banks {
        let k = Key {
            id: b.source.part.clone(),
            kind: Kind::Source.tag(),
            sub: b.source.file,
        };
        let d = vol
            .unpacked(&k)
            .ok_or_else(|| Error(format!("{id}: {} file {} not installed", k.id, k.sub)))?
            .map_err(|e| Error(format!("{id}: {e}")))?;
        banks.push((b.role, bank_sha(&d, b.source.offset)));
    }
    Ok(banks_hash(banks))
}

/// How a disc's car relates to the installed cars.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Class {
    /// The same car as this installed one.
    Same(String),
    /// The installed car of the same code differs in these parts.
    Changed(Vec<String>),
    /// No installed car has its code.
    New,
}

/// One car of the disc, for the installer's report.
pub struct Line {
    pub code: String,
    pub class: Class,
    /// It has a row in the car database (else a body).
    pub filled: bool,
    pub name: String,
    pub maker: Option<String>,
    /// Where the maker came from.
    pub maker_from: &'static str,
    /// It is added to the install.
    pub added: bool,
}

/// A content file the edition writes.
pub enum Item {
    /// Records under the volume-relative path.
    Records(String, Vec<Encoded>),
    /// A disc part: its ID, its part name, and the names of its files as stored.
    Part(String, String, Vec<String>),
    /// No file: how far the build is (so many of so many cars and courses looked at).
    At(usize, usize),
}

/// What an edition build found and what the installer still writes.
#[derive(Default)]
pub struct Outcome {
    /// One line per car on the disc.
    pub lines: Vec<Line>,
    /// One per course on the disc.
    pub courses: Vec<CourseFound>,
    /// The added courses that its own disc's Arcade Mode does not offer, by ID.
    pub not_offered: BTreeSet<String>,
    /// The installed cars that are also on the disc: ID, the disc's code for each.
    pub also: BTreeMap<String, Vec<String>>,
    /// The catalog with the edition's cars and courses (the installed lines as they are).
    pub catalog: Catalog,
    /// The engine sound sets written for the edition.
    pub sets: usize,
    /// Race models that differ though the car they belong to is the installed one.
    pub notes: Vec<String>,
    pub left_out: Vec<String>,
}

#[cfg(test)]
mod tests;
