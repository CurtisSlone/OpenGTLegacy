//! A GT4 disc as OVol disc parts: every file the disc holds but the movies, as stored, split the
//! way the earlier port's `gt4-ovol disc 1` adapter split it (its `gt4-ovol/src/disc.rs`), so its 48 parts and their
//! files come out the same:
//!
//! | Part | Files (names as stored) |
//! |---|---|
//! | `<folder>` (`<folder>-<sub>` when the folder is over [`SPLIT_BYTES`] stored; `<folder>-(files)` for the members directly in it) | every `GT4.VOL` member under it but movies, as the volume stores it (a compressed member keeps `C5 EE F7 FF`, the size and the deflate stream), `GT4.VOL/<path>` |
//! | `l1` | the `GT4L1.VOL` members but movies, `GT4L1.VOL/<path>` |
//! | `vol-rest` | `GT4.VOL.rest`, `GT4L1.VOL.rest`: every byte of each volume no member holds (decoy header, encrypted ToC, padding between members) in the earlier port's [`Rest`] container |
//! | `cd` | the image's other files, `cd/<path>` (a second-layer file: `cd1/<path>`) |
//!
//! Not stored: the movies (`.pss`, MPEG-2 program streams; [`is_movie`]), as the earlier port left them out
//! (no movies).
//!
//! Member bytes are the volume's own: only GT4's ToC is encrypted (it is stored as is, inside `vol-rest`); members
//! are plain, and compressed ones stay compressed. The disc's identity (provenance only) is its serial and 8 hex
//! of a SHA-256 over both volumes' ToCs as stored (`SCUS-97328#<8 hex>`).

use std::collections::BTreeMap;

use ovol::format::{Error, sha256};
use title_disc::disc::DiscFiles;
pub use title_disc::disc::serial;
use title_disc::image::Image;

use crate::vol::{Gt4Disc, VOLS};

/// The part holding the bytes of each volume no member holds.
pub const VOL_REST: &str = "vol-rest";
/// The part holding the image's files other than the volumes.
pub const CD: &str = "cd";
/// The part holding the second layer's members.
pub const L1: &str = "l1";
/// A folder whose stored members are more than this is split by its second level.
pub const SPLIT_BYTES: u64 = 192 << 20;
/// The rest container's magic.
pub const REST_MAGIC: &[u8; 16] = b"OVOL-GT4-REST-01";

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// A movie (not stored), by its name.
pub fn is_movie(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".pss")
}

/// The disc's identity: `<serial>#<8 hex>` (the hash over the volumes' ToCs as stored, in volume order).
pub fn identity(gt4: &Gt4Disc) -> Result<String, Error> {
    let mut b = Vec::new();
    for t in gt4.tocs.keys() {
        b.extend(gt4.file(t).ok_or_else(|| Error(format!("{t}: unreadable")))?);
    }
    Ok(format!("{}#{}", serial(gt4), &hex(&sha256(&b))[..8]))
}

/// The content ID of a disc part (`gt4-disc-scus97328<8 hex>-bgm-us`).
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
    format!("gt4-disc-{disc}-{}", p.trim_matches('-'))
}

/// The part a volume member (not a movie) belongs to; `folders` holds each first-layer top folder's stored bytes
/// (movies left out).
fn member_part(path: &str, folders: &BTreeMap<String, u64>) -> String {
    let Some((vol, p)) = path.split_once('/') else {
        return CD.into();
    };
    if vol != VOLS[0] {
        return L1.into();
    }
    let top = p.split('/').next().unwrap_or(p);
    if folders.get(top).copied().unwrap_or(0) <= SPLIT_BYTES {
        return top.into();
    }
    let mut it = p.split('/');
    let (a, b, c) = (it.next().unwrap_or_default(), it.next().unwrap_or_default(), it.next());
    if c.is_some() {
        format!("{a}-{b}")
    } else {
        format!("{a}-(files)")
    }
}

/// The first layer's top folders by stored bytes (movies left out).
fn folders(gt4: &Gt4Disc) -> BTreeMap<String, u64> {
    let mut size = BTreeMap::new();
    for (p, m) in &gt4.members {
        let Some(rest) = p.strip_prefix(VOLS[0]).and_then(|r| r.strip_prefix('/')) else {
            continue;
        };
        if !is_movie(rest) {
            *size
                .entry(rest.split('/').next().unwrap_or(rest).to_string())
                .or_default() += m.stored;
        }
    }
    size
}

/// The first layer's size in sectors (PVD +80): a file at or past it sits on the second layer.
fn layer0_sectors(img: &Image) -> Result<u64, Error> {
    let pvd = img
        .sector(16)
        .map_err(|e| Error(format!("primary volume descriptor: {e}")))?;
    let b = pvd
        .get(80..84)
        .ok_or_else(|| Error("primary volume descriptor: short".into()))?;
    Ok(u64::from(u32::from_le_bytes([b[0], b[1], b[2], b[3]])))
}

/// The image's files other than the volumes, by their stored names (`cd/<path>`, `cd1/<path>`), with their disc
/// paths; movies left out.
fn others(img: &Image) -> Result<Vec<(String, String)>, Error> {
    let l0 = layer0_sectors(img)?;
    let mut v: Vec<(String, String)> = img
        .files
        .iter()
        .filter(|(n, _)| !VOLS.iter().any(|x| n.eq_ignore_ascii_case(x)) && !is_movie(n))
        .map(|(n, f)| {
            (
                format!("{}/{n}", if u64::from(f.lba) >= l0 { "cd1" } else { "cd" }),
                n.clone(),
            )
        })
        .collect();
    v.sort();
    Ok(v)
}

/// Every part, sorted, with the files it holds: (stored name, what to read); movies left out. The listing alone: no
/// file is read.
pub fn listing(gt4: &Gt4Disc, img: &Image) -> Result<BTreeMap<String, Vec<(String, Src)>>, Error> {
    let f = folders(gt4);
    let mut parts: BTreeMap<String, Vec<(String, Src)>> = BTreeMap::new();
    for p in gt4.members.keys().filter(|p| !is_movie(p)) {
        parts
            .entry(member_part(p, &f))
            .or_default()
            .push((p.clone(), Src::Member(p.clone())));
    }
    for (name, path) in others(img)? {
        parts.entry(CD.into()).or_default().push((name, Src::Disc(path)));
    }
    for (k, vol) in VOLS.iter().enumerate() {
        if img.files.contains_key(*vol) {
            parts
                .entry(VOL_REST.into())
                .or_default()
                .push((format!("{vol}.rest"), Src::Rest(k)));
        }
    }
    for files in parts.values_mut() {
        files.sort_by(|a, b| a.0.cmp(&b.0));
        if let Some(w) = files.windows(2).find(|w| w[0].0 == w[1].0) {
            return Err(Error(format!("{}: two files of one name", w[0].0)));
        }
    }
    Ok(parts)
}

/// Where a stored file's bytes come from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Src {
    /// A volume member (`GT4.VOL/<path>`), as stored.
    Member(String),
    /// An image file (`SCUS_973.28`), whole.
    Disc(String),
    /// A volume's rest ([`VOLS`] index).
    Rest(usize),
}

/// The bytes of a volume no member holds, as runs: magic, u64 the volume's size, u64
/// run count, runs x {u64 offset, u64 length}, then the runs' bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rest {
    /// The volume's size.
    pub len: u64,
    /// (offset, length) runs.
    pub runs: Vec<(u64, u64)>,
    /// The runs' bytes, in order.
    pub bytes: Vec<u8>,
}

impl Rest {
    /// The stored form.
    pub fn encode(&self) -> Vec<u8> {
        let mut v = REST_MAGIC.to_vec();
        v.extend_from_slice(&self.len.to_le_bytes());
        v.extend_from_slice(&(self.runs.len() as u64).to_le_bytes());
        for (o, l) in &self.runs {
            v.extend_from_slice(&o.to_le_bytes());
            v.extend_from_slice(&l.to_le_bytes());
        }
        v.extend_from_slice(&self.bytes);
        v
    }

    /// Reads the stored form back.
    pub fn decode(b: &[u8]) -> Result<Rest, Error> {
        if b.get(..16) != Some(&REST_MAGIC[..]) {
            return Err(Error("not a GT4 volume rest".into()));
        }
        let u = |o: usize| {
            b.get(o..o + 8)
                .map(|x| u64::from_le_bytes([x[0], x[1], x[2], x[3], x[4], x[5], x[6], x[7]]))
                .ok_or_else(|| Error("rest: cut short".into()))
        };
        let len = u(16)?;
        let n = usize::try_from(u(24)?).map_err(|_| Error("rest: run count".into()))?;
        if n > b.len() / 16 {
            return Err(Error(format!("rest: {n} runs in {} bytes", b.len())));
        }
        let mut runs = Vec::with_capacity(n);
        for i in 0..n {
            runs.push((u(32 + 16 * i)?, u(40 + 16 * i)?));
        }
        let bytes = b.get(32 + 16 * n..).unwrap_or_default().to_vec();
        if bytes.len() as u64 != runs.iter().map(|r| r.1).sum::<u64>() {
            return Err(Error("rest: bytes and runs differ in length".into()));
        }
        Ok(Rest { len, runs, bytes })
    }
}

/// Volume `k`'s rest: the byte ranges no member (movies included) holds, read from the image.
pub fn rest(gt4: &Gt4Disc, img: &Image, k: usize) -> Result<Rest, Error> {
    let vol = VOLS[k];
    let len = img.size(vol).ok_or_else(|| Error(format!("{vol}: not in this image")))?;
    let mut r: Vec<(u64, u64)> = gt4
        .members
        .values()
        .filter(|m| m.vol == k && m.stored > 0)
        .map(|m| (m.offset, m.offset + m.stored))
        .collect();
    r.sort_unstable();
    let mut runs = Vec::new();
    let mut pos = 0u64;
    let mut gap = |a: u64, b: u64| {
        if b > a {
            runs.push((a, b - a));
        }
    };
    for (a, b) in r {
        gap(pos, a.min(len));
        pos = pos.max(b);
    }
    gap(pos, len);
    let total: u64 = runs.iter().map(|r| r.1).sum();
    let mut bytes = Vec::with_capacity(usize::try_from(total).map_err(|_| Error(format!("{vol}: rest too large")))?);
    for &(o, l) in &runs {
        let n = usize::try_from(l).map_err(|_| Error(format!("{vol}: run too large")))?;
        let b = img
            .range(vol, o, n)
            .ok_or_else(|| Error(format!("{vol}: {l} bytes at {o} unreadable")))?;
        if b.len() != n {
            return Err(Error(format!("{vol}: {l} bytes at {o} run past its end")));
        }
        bytes.extend_from_slice(&b);
    }
    Ok(Rest { len, runs, bytes })
}

/// One stored file's bytes.
pub fn read(gt4: &Gt4Disc, img: &Image, src: &Src) -> Result<Vec<u8>, Error> {
    match src {
        Src::Member(p) => gt4.file(p).ok_or_else(|| Error(format!("{p}: unreadable"))),
        Src::Disc(p) => {
            let f = img.files.get(p).ok_or_else(|| Error(format!("{p}: not on the disc")))?;
            img.read_file(f).map_err(|e| Error(format!("{p}: {e}")))
        }
        Src::Rest(k) => Ok(rest(gt4, img, *k)?.encode()),
    }
}

/// One part's files: (name as stored, bytes), sorted by name.
pub fn part_files(gt4: &Gt4Disc, img: &Image, files: &[(String, Src)]) -> Result<Vec<(String, Vec<u8>)>, Error> {
    files.iter().map(|(n, s)| Ok((n.clone(), read(gt4, img, s)?))).collect()
}

#[cfg(test)]
mod tests;
