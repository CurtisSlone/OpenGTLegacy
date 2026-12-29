//! GT2's own course names and the catalog facts its `.crsinfo` gives: each
//! row's display name (+0x00, an offset from the file start to a NUL-ended ASCII string), its flags (+0x08: 0x08 the
//! two-player variant, 0x10 the reverse variant, 0x20 point to point), found by the stem hash as the race finds them
//! (resident `80082F14`, ovl0 `80060DC4`). The US disc's table is one language: US English.

use ovol::format::Error;
use title_disc::disc::DiscFiles;
use ovol::models::records::catalog::CourseLayout;
use ovol::models::records::model::Names;

use crate::rows::crs_hash;

/// The language tag of the US disc's names.
pub const LANG: &str = "en-US";

/// Flag 0x08: the two-player variant.
pub const TWO_PLAYER: u16 = 0x08;
/// Flag 0x10: the reverse variant.
pub const REVERSE: u16 = 0x10;
/// Flag 0x20: point to point (the last used split is the finish).
pub const POINT_TO_POINT: u16 = 0x20;

/// One `.crsinfo` row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrsInfo {
    /// The row's number.
    pub index: usize,
    /// The stem hash it is found by.
    pub hash: u32,
    /// The flags.
    pub flags: u16,
    /// The display name, as stored.
    pub name: String,
}

/// The disc's `.crsinfo` rows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CrsTable {
    /// Every row, in table order.
    pub rows: Vec<CrsInfo>,
}

fn u16_at(d: &[u8], o: usize) -> Result<u16, Error> {
    d.get(o..o + 2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .ok_or_else(|| Error(format!(".crsinfo: no u16 at {o:#x}")))
}

fn u32_at(d: &[u8], o: usize) -> Result<u32, Error> {
    d.get(o..o + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or_else(|| Error(format!(".crsinfo: no u32 at {o:#x}")))
}

impl CrsTable {
    /// Parses a `.crsinfo` (`CRS\0`, u16 version, u16 count, count x 24-byte rows, the names).
    pub fn parse(d: &[u8]) -> Result<CrsTable, Error> {
        if d.get(..4) != Some(b"CRS\0") {
            return Err(Error(".crsinfo: not a CRS table".into()));
        }
        let n = usize::from(u16_at(d, 6)?);
        let rows = (0..n)
            .map(|k| {
                let at = 8 + 24 * k;
                let o = u32_at(d, at)? as usize;
                let s = d
                    .get(o..)
                    .ok_or_else(|| Error(format!(".crsinfo row {k}: name at {o:#x} past the end")))?;
                let end = s
                    .iter()
                    .position(|&c| c == 0)
                    .ok_or_else(|| Error(format!(".crsinfo row {k}: name not ended")))?;
                Ok(CrsInfo {
                    index: k,
                    hash: u32_at(d, at + 4)?,
                    flags: u16_at(d, at + 8)?,
                    name: s[..end].iter().map(|&c| char::from(c)).collect(),
                })
            })
            .collect::<Result<_, Error>>()?;
        Ok(CrsTable { rows })
    }

    /// The disc's table (the member whose path ends in `.crsinfo`).
    pub fn read(disc: &dyn DiscFiles) -> Result<CrsTable, Error> {
        let path = disc
            .paths()
            .into_iter()
            .find(|q| q.ends_with(".crsinfo"))
            .ok_or_else(|| Error(".crsinfo: not in this image".into()))?;
        let d = disc.file(&path).ok_or_else(|| Error(format!("{path}: not readable")))?;
        Self::parse(&d)
    }

    /// Course `stem`'s row (the first with its stem hash, as the race searches).
    pub fn row(&self, stem: &str) -> Option<&CrsInfo> {
        let h = crs_hash(stem);
        self.rows.iter().find(|r| r.hash == h)
    }

    /// Course `stem`'s names: its display name in US English (empty: no row, or an empty name).
    pub fn names(&self, stem: &str) -> Names {
        self.row(stem)
            .filter(|r| !r.name.trim().is_empty())
            .map(|r| vec![(LANG.to_string(), r.name.clone())])
            .unwrap_or_default()
    }

    /// Course `stem`'s layout by its flags: point to point with flag 0x20, else a circuit (the race laps it).
    pub fn layout(&self, stem: &str) -> Option<CourseLayout> {
        self.row(stem).map(|r| {
            if r.flags & POINT_TO_POINT != 0 {
                CourseLayout::PointToPoint
            } else {
                CourseLayout::Circuit
            }
        })
    }

    /// The stem of the course that stem `stem` runs in reverse, among `stems`: for a row with flag 0x10, the one row
    /// without it, with the same two-player bit and the same display name; else the stem with its reverse mark taken
    /// off, if its row has neither flag difference (`pikes_rev` -> `pikes`: its name is "Pikes Peak Downhill"). None:
    /// not a reverse row, or no single such course.
    pub fn reverse_of(&self, stem: &str, stems: &[String]) -> Option<String> {
        let r = self.row(stem)?;
        if r.flags & REVERSE == 0 {
            return None;
        }
        let forward = |s: &str| {
            s != stem
                && self
                    .row(s)
                    .is_some_and(|f| f.flags & REVERSE == 0 && f.flags & TWO_PLAYER == r.flags & TWO_PLAYER)
        };
        let named: Vec<&String> = stems
            .iter()
            .filter(|s| forward(s) && self.row(s).is_some_and(|f| f.name == r.name))
            .collect();
        if let [one] = named.as_slice() {
            return Some((*one).clone());
        }
        let bare = unmark(stem)?;
        (named.is_empty() && stems.contains(&bare) && forward(&bare)).then_some(bare)
    }
}

/// A stem with its reverse mark taken off (`pikes_2p_rev` -> `pikes_2p`, `rev_autumn` -> `autumn`, `seattle_r` ->
/// `seattle`, `lagunareverse` -> `laguna`, `Rhighway` -> `highway`); None: no mark.
fn unmark(stem: &str) -> Option<String> {
    stem.strip_suffix("_rev")
        .or_else(|| stem.strip_prefix("rev_"))
        .or_else(|| stem.strip_suffix("_r"))
        .or_else(|| stem.strip_suffix("reverse").filter(|s| !s.is_empty()))
        .or_else(|| stem.strip_prefix('R'))
        .map(str::to_string)
}

#[cfg(test)]
mod tests;
