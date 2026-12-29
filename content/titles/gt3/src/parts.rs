//! A GT3 disc as OVol disc parts: every file the disc holds, as stored (a gzip member is its gzip
//! stream), in parts, but the movies. The first 20 are split;
//! the files that adapter left out or kept with its car and course
//! records get four more parts:
//!
//! | Part | Files (names as stored) |
//! |---|---|
//! | `<folder>` | every member under `GT3.VOL`'s top-level folder (`database/paramdb_eu.db`), but those of `car-files` and `course-files` |
//! | `root` | the disc's `CORE.GT3`, `SCES_502.94` and `SYSTEM.CNF` (`image/<name>`) |
//! | `car-files` | each car's files (a nonempty `cars/day/<m>`, and `cars/eve`, `cars/night`, `menu/cars`, `wheel` `/<m>`) |
//! | `course-files` | each `courses/EU/<c>` course's files (it, its first menu course data `menu/course/<n>.cdt`, `logger/<c>`, `courses/UK`, `US`, `JP` `/<c>`) |
//! | `cd` | the disc's other files (`image/IOPRP224.IMG`, `image/<module>.IRX`) |
//! | `vol-tables` | `GT3.VOL`'s header: its directory and names (`vol/header`) |
//!
//! Not stored: the movies (every member under [`STREAM`]: `.pss`, `.ipic`;no movies).
//!
//! The disc's identity (provenance only) is its serial and 8 hex of a SHA-256 over the volume's header
//! (`SCES-50294#<8 hex>`): a modded copy that keeps the serial gets its own.

use std::collections::{BTreeMap, BTreeSet};

use ovol::format::{Error, sha256};
use title_disc::disc::DiscFiles;
pub use title_disc::disc::serial;

use crate::vol::{Gt3Disc, HEADER, VOL};

/// The part of the disc's main files.
pub const ROOT: &str = "root";
/// The part of the cars' files.
pub const CAR_FILES: &str = "car-files";
/// The part of the courses' files.
pub const COURSE_FILES: &str = "course-files";
/// The folder of the movies, left out.
pub const STREAM: &str = "stream";
/// The part of the disc's other files.
pub const CD: &str = "cd";
/// The part holding `GT3.VOL`'s header.
pub const VOL_TABLES: &str = "vol-tables";
/// The disc files of [`ROOT`]; every other one but `GT3.VOL` is in [`CD`].
pub const ROOT_FILES: [&str; 3] = ["CORE.GT3", "SCES_502.94", "SYSTEM.CNF"];
/// The folders a car's model code names a file in, beside `cars/day`.
pub const CAR_DIRS: [&str; 4] = ["cars/eve", "cars/night", "menu/cars", "wheel"];
/// The prefix of a disc file's name in a part.
const IMAGE: &str = "image/";

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The disc's identity: `<serial>#<8 hex>`.
pub fn identity(gt3: &Gt3Disc) -> Result<String, Error> {
    let h = gt3
        .file(HEADER)
        .ok_or_else(|| Error(format!("{VOL}: header unreadable")))?;
    Ok(format!("{}#{}", serial(gt3), &hex(&sha256(&h))[..8]))
}

/// The content ID of a disc part (`gt3-disc-sces50294<8 hex>-database`).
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
    format!("gt3-disc-{disc}-{}", p.trim_matches('-'))
}

/// The menu course data names a course looks for, its own first: `r_<x>` -> `<x>`; `L_<x><n>[a|b]` -> `<x>`, then
/// `<x>` less a `_dry` / `_wet` ending (`L_circle100_dry1` -> `circle100`).
pub fn cdt_names(name: &str) -> Vec<String> {
    let mut v = vec![name.to_string()];
    let mut push = |s: &str| {
        if !s.is_empty() && !v.iter().any(|x| x == s) {
            v.push(s.to_string());
        }
    };
    if let Some(b) = name.strip_prefix("r_") {
        push(b);
    }
    if let Some(b) = name.strip_prefix("L_") {
        let b = b
            .trim_end_matches(['a', 'b'])
            .trim_end_matches(|c: char| c.is_ascii_digit());
        push(b);
        for end in ["_dry", "_wet"] {
            if let Some(x) = b.strip_suffix(end) {
                push(x);
            }
        }
    }
    v
}

/// The cars: the nonempty `cars/day/<m>` files' model codes, sorted.
pub fn cars(gt3: &Gt3Disc) -> Vec<String> {
    gt3.members
        .iter()
        .filter_map(|(p, m)| p.strip_prefix("cars/day/").filter(|c| !c.contains('/') && m.size > 0))
        .map(str::to_string)
        .collect()
}

/// The courses: the `courses/EU/<c>` files' names, sorted.
pub fn courses(gt3: &Gt3Disc) -> Vec<String> {
    gt3.members
        .keys()
        .filter_map(|p| p.strip_prefix("courses/EU/").filter(|c| !c.contains('/')))
        .map(str::to_string)
        .collect()
}

/// A car's files on the disc, `cars/day/<m>` first.
pub fn car_files(gt3: &Gt3Disc, model: &str) -> Vec<String> {
    let mut v = vec![format!("cars/day/{model}")];
    v.extend(
        CAR_DIRS
            .iter()
            .map(|d| format!("{d}/{model}"))
            .filter(|p| gt3.members.contains_key(p)),
    );
    v
}

/// A course's files on the disc: `courses/EU/<c>`, its first menu course data, `logger/<c>`, the other regions'
/// copies.
pub fn course_files(gt3: &Gt3Disc, name: &str) -> Vec<String> {
    let mut v = vec![format!("courses/EU/{name}")];
    v.extend(
        cdt_names(name)
            .into_iter()
            .map(|n| format!("menu/course/{n}.cdt"))
            .find(|p| gt3.members.contains_key(p)),
    );
    for p in [
        format!("logger/{name}"),
        format!("courses/UK/{name}"),
        format!("courses/US/{name}"),
        format!("courses/JP/{name}"),
    ] {
        if gt3.members.contains_key(&p) {
            v.push(p);
        }
    }
    v
}

/// The disc's files outside `GT3.VOL`, by ISO name.
fn image_files(gt3: &Gt3Disc) -> Vec<String> {
    let members: BTreeSet<&str> = gt3.members.keys().map(String::as_str).collect();
    gt3.paths()
        .into_iter()
        .filter(|p| p != HEADER && !members.contains(p.as_str()))
        .collect()
}

/// Every part's file names (as stored, sorted), by part. Every file of the disc but the movies is in one part.
pub fn parts(gt3: &Gt3Disc) -> BTreeMap<String, Vec<String>> {
    let mut owner: BTreeMap<String, &str> = BTreeMap::new();
    for m in cars(gt3) {
        for p in car_files(gt3, &m) {
            owner.entry(p).or_insert(CAR_FILES);
        }
    }
    for c in courses(gt3) {
        for p in course_files(gt3, &c) {
            owner.entry(p).or_insert(COURSE_FILES);
        }
    }
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for p in gt3.members.keys() {
        if p.split_once('/').is_some_and(|(d, _)| d == STREAM) {
            continue;
        }
        let part = match owner.get(p) {
            Some(o) => (*o).to_string(),
            None => p.split_once('/').map_or(ROOT, |(d, _)| d).to_string(),
        };
        out.entry(part).or_default().push(p.clone());
    }
    for f in image_files(gt3) {
        let part = if ROOT_FILES.contains(&f.as_str()) { ROOT } else { CD };
        out.entry(part.to_string()).or_default().push(format!("{IMAGE}{f}"));
    }
    out.entry(VOL_TABLES.to_string()).or_default().push(HEADER.to_string());
    for v in out.values_mut() {
        v.sort();
    }
    out
}

/// One file of a part by its name as stored (`image/<name>` a disc file, `vol/header` the volume's header, else a
/// member: a gzip member's stream).
pub fn file(gt3: &Gt3Disc, name: &str) -> Result<Vec<u8>, Error> {
    let path = name.strip_prefix(IMAGE).unwrap_or(name);
    gt3.file(path).ok_or_else(|| Error(format!("{name}: unreadable")))
}

/// The bytes a file has once read the game's way (a gzip member inflated).
pub fn contents(gt3: &Gt3Disc, name: &str) -> Result<Vec<u8>, Error> {
    match name.strip_prefix(IMAGE) {
        Some(p) => gt3.file(p).ok_or_else(|| Error(format!("{name}: unreadable"))),
        None => gt3.contents(name),
    }
}

#[cfg(test)]
mod tests;
