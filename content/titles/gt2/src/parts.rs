//! A GT2 disc as OVol disc parts: every file the disc holds, as stored, split:
//!
//! | Part | Files (names as stored) |
//! |---|---|
//! | `<folder>` | every member under `GT2.VOL`'s top-level folder (`carobj/<code>.cdo.gz`; gzip members as stored) |
//! | `vol-root` | the members in `GT2.VOL`'s root (`.carinfoa`, `.carcolor`, `.crsinfo`, `crstim.arc`, ...) |
//! | `vol-tables` | `GT2.VOL`'s header and index (`vol/index.bin`) and directory (`vol/directory.bin`) |
//! | `cd` | the disc's other files whole (`cd/SCUS_944.88`, `cd/GT2.OVL`, `cd/SYSTEM.CNF`, `cd/FAULTY.PSX`, and XA files as `cd/<name>.xa`: the `PSX-XA` container below) |
//!
//! The disc's identity (provenance only, never checked against a list) is its serial and 8 hex of a SHA-256
//! over the volume's index and directory (`SCUS-94488#6c284791`): a modded copy that keeps the serial gets its own.
//!
//! An XA (Form 2) file is kept in the container the earlier port's extractor wrote: a 32-byte header (`PSX-XA\x1A\0`,
//! u32 version 1, u32 sectors, u32 first sector, u32 sector size 2336, zeros) and then every sector's 2336 bytes from
//! its subheader.

use std::collections::BTreeSet;

use ovol::format::{Error, sha256};
use title_disc::disc::DiscFiles;
pub use title_disc::disc::serial;
use title_disc::image::Image;
pub use title_disc::image::xa_file;

use crate::vol::{Gt2Disc, VOL};

/// The part holding `GT2.VOL`'s index and directory.
pub const VOL_TABLES: &str = "vol-tables";
/// The part holding `GT2.VOL`'s root members.
pub const VOL_ROOT: &str = "vol-root";
/// The part holding the disc's files other than `GT2.VOL`.
pub const CD: &str = "cd";
/// The installer's disc step, as each part's origin names it.
pub const TOOL: &str = "ovol-install gt2disc";
/// Its version: another version makes the parts stale.
pub const VERSION: u32 = 1;

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The volume's index (`vol/index.bin`) and directory (`vol/directory.bin`).
fn tables(gt2: &Gt2Disc) -> Result<[Vec<u8>; 2], Error> {
    let get = |n: u32| {
        gt2.file(&format!("vol/entry-{n}"))
            .ok_or_else(|| Error(format!("{VOL}: entry {n} unreadable")))
    };
    Ok([get(0)?, get(1)?])
}

/// The disc's identity: `<serial>#<8 hex>`.
pub fn identity(gt2: &Gt2Disc) -> Result<String, Error> {
    let [mut b, d] = tables(gt2)?;
    b.extend_from_slice(&d);
    Ok(format!("{}#{}", serial(gt2), &hex(&sha256(&b))[..8]))
}

/// The content ID of a disc part (`gt2-disc-scus944886c284791-carobj`).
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
    format!("gt2-disc-{disc}-{}", p.trim_matches('-'))
}

/// The parts, sorted.
pub fn parts(gt2: &Gt2Disc) -> Vec<String> {
    let mut v: BTreeSet<String> = [VOL_ROOT, VOL_TABLES, CD].into_iter().map(String::from).collect();
    v.extend(
        gt2.members
            .keys()
            .filter_map(|p| p.split_once('/').map(|(d, _)| d.to_string())),
    );
    v.into_iter().collect()
}

/// One part's files: (name as stored, bytes), sorted by name. `img` is the image `gt2` reads (its XA files are
/// read by sector).
pub fn part_files(gt2: &Gt2Disc, img: &Image, part: &str) -> Result<Vec<(String, Vec<u8>)>, Error> {
    let read = |p: &str| gt2.file(p).ok_or_else(|| Error(format!("{p}: unreadable")));
    let mut v = Vec::new();
    match part {
        VOL_TABLES => {
            let [i, d] = tables(gt2)?;
            v.push(("vol/directory.bin".to_string(), d));
            v.push(("vol/index.bin".to_string(), i));
        }
        VOL_ROOT => {
            for p in gt2.members.keys().filter(|p| !p.contains('/')) {
                v.push((p.clone(), read(p)?));
            }
        }
        CD => {
            for (n, f) in &img.files {
                if n.eq_ignore_ascii_case(VOL) || n.contains('/') {
                    continue;
                }
                if f.form2 {
                    v.push((format!("cd/{n}.xa"), xa_file(img, n)?));
                } else {
                    v.push((format!("cd/{n}"), read(n)?));
                }
            }
        }
        dir => {
            let pre = format!("{dir}/");
            for p in gt2.members.keys().filter(|p| p.starts_with(&pre)) {
                v.push((p.clone(), read(p)?));
            }
            if v.is_empty() {
                return Err(Error(format!("{VOL}: no folder {dir}")));
            }
        }
    }
    v.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(v)
}

#[cfg(test)]
mod tests;
