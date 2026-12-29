//! A GT1 disc as OVol disc parts: one part per disc file, the file whole as its one source entry, split
//! the way the earlier port's `gt1-ovol disc` adapter split it, so the parts and their files come out byte for byte the
//! same. A Form 2 file is stored in the `PSX-XA` container under `<name>.xa` ([`crate::disc`]).
//!
//! | Part | File |
//! |---|---|
//! | `<file>` (`CARINF.DAT`, `SCUS_941.94`, `MUSIC.DAT.xa`, ...) | the file as [`Gt1Disc`] serves it |
//!
//! Not stored: the movies (`STREAM.DAT.xa`, 270 MB; [`LEFT_OUT`]), as the earlier port's OVol left them out
//! (no movies).
//!
//! The disc's identity (provenance only, never checked against a list) is its serial alone (`SCUS-94194`), the
//! identity the earlier port's OVol's part IDs carry (`gt1-disc-scus94194-carinf-dat`). GT1 has no volume tables to
//! hash as GT2's identity does, so a modded copy that keeps the serial gets the same identity.

use ovol::format::Error;
use title_disc::disc::DiscFiles;

use crate::disc::Gt1Disc;

/// Disc files not stored as parts: the movies.
pub const LEFT_OUT: [&str; 1] = ["STREAM.DAT.xa"];

/// The disc's identity: its serial.
pub fn identity(gt1: &Gt1Disc) -> String {
    gt1.serial.clone()
}

/// The content ID of a disc part (`gt1-disc-scus94194-carinf-dat`).
pub fn part_id(identity: &str, part: &str) -> String {
    let disc: String = identity
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_ascii_lowercase();
    let p: String = part
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    format!("gt1-disc-{disc}-{}", p.trim_matches('-'))
}

/// The parts (one per stored file, by its served name), sorted.
pub fn parts(gt1: &Gt1Disc) -> Vec<String> {
    gt1.paths()
        .into_iter()
        .filter(|p| !LEFT_OUT.contains(&p.as_str()))
        .collect()
}

/// One part's files: (name as stored, bytes). A part is one file, stored under its own name.
pub fn part_files(gt1: &Gt1Disc, part: &str) -> Result<Vec<(String, Vec<u8>)>, Error> {
    if LEFT_OUT.contains(&part) {
        return Err(Error(format!("{part}: not stored (movies)")));
    }
    let b = gt1
        .file(part)
        .ok_or_else(|| Error(format!("{part}: not in this image")))?;
    Ok(vec![(part.to_string(), b)])
}

#[cfg(test)]
mod tests;
