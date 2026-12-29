//! The ghosts' bytes for keeping them between sessions: the file
//! `ghosts.gtlg` in the save folder, read at the start ([`load`]) and written at every new ghost
//! ([`crate::GameEvent::SaveGhosts`], by the save's writer).
//!
//! Little-endian integers, no floats of its own, text as a u16 byte length and UTF-8 (`engine_storage::bytes`).
//! One ghost, the best lap, per course id, car id and physics model.
//!
//! ```text
//! u16 version (1)
//! u32 count
//! per ghost, the last used first:
//!   course id (text)  car id (text)  u8 physics (0 classic, 1 modern)
//!   u32 lap time, ms
//!   3 x u32 sector times, ms from the lap's start (0xFFFFFFFF: none)
//!   u32 byte length, the pose track (`replay::Track`'s own bytes: its own version and CRC)
//! ```
//!
//! The track is written without the wheels' steer and spin ([`replay::Track::without_wheel_turn`]): a ghost is
//! drawn without wheels. A newer version, a ghost twice, an unknown physics code, a track that does not read or
//! does not reach its lap time, or bytes past the last ghost refuse the data ([`decode`] gives the reason).
//!
//! [`file_encode`] / [`file_decode`] put this behind a header with a version and a CRC
//! (`engine_storage::bytes::seal`). It is a file of its own, so a damaged ghost file never costs the career.

use std::sync::Arc;

use engine_storage::bytes::{self, Fault, Reader, Refusal, Refuse, put_text};
use engine_storage::{Settled, Store};
use replay::Track;

use super::{Ghost, GhostKey, Ghosts};

/// The data's version.
pub const VERSION: u16 = 1;
/// The ghosts' own file in the save folder, and its magic.
pub const FILE: &str = "ghosts.gtlg";
pub const FILE_MAGIC: &[u8; 4] = b"GTLG";
/// The recommended most ghosts kept on disk ([`Ghosts::trim`] before [`encode`]).
pub const LIMIT: usize = 100;

const NONE: u32 = u32::MAX;

/// The ghosts as chunk data (the same ghosts, used in the same order, always give the same bytes).
pub fn encode(g: &Ghosts) -> Vec<u8> {
    let all = g.by_use();
    let mut d = Vec::new();
    d.extend_from_slice(&VERSION.to_le_bytes());
    d.extend_from_slice(&(all.len() as u32).to_le_bytes());
    for (key, ghost) in all {
        put_text(&mut d, &key.course);
        put_text(&mut d, &key.car);
        d.push(u8::from(key.modern));
        d.extend_from_slice(&ghost.lap_ms.to_le_bytes());
        for s in ghost.splits {
            d.extend_from_slice(&s.unwrap_or(NONE).to_le_bytes());
        }
        let t = ghost.track.without_wheel_turn().encode();
        d.extend_from_slice(&(t.len() as u32).to_le_bytes());
        d.extend_from_slice(&t);
    }
    d
}

/// The errors of the data's fields.
struct Fields;

impl Refuse for Fields {
    type Error = String;
    fn refuse(&self, fault: Fault) -> String {
        match fault {
            Fault::Text => "chunk GHST: text is not UTF-8".into(),
            Fault::Short { at } | Fault::Length { at } => format!("chunk GHST: short at byte {at}"),
            Fault::Chunk { .. } => "chunk GHST: short".into(),
        }
    }
}

/// The ghosts in chunk data `b` (with `show` at its default), or why the data is refused.
pub fn decode(b: &[u8]) -> Result<Ghosts, String> {
    let mut r = Reader::new(b, Fields);
    let version = r.u16()?;
    if version > VERSION {
        return Err(format!(
            "chunk GHST: version {version} is newer than this build reads ({VERSION})"
        ));
    }
    if version == 0 {
        return Err("chunk GHST: version 0".into());
    }
    let n = r.u32()? as usize;
    let mut list: Vec<(GhostKey, Ghost)> = Vec::new();
    for _ in 0..n {
        let course = r.text()?;
        let car = r.text()?;
        if course.is_empty() || car.is_empty() {
            return Err("chunk GHST: a ghost with no course or car".into());
        }
        let modern = match r.u8()? {
            0 => false,
            1 => true,
            c => return Err(format!("chunk GHST: {course} {car}: physics {c}")),
        };
        let lap_ms = r.u32()?;
        let mut splits = [None; 3];
        for s in &mut splits {
            *s = Some(r.u32()?).filter(|&v| v != NONE);
        }
        let len = r.u32()? as usize;
        let track = Track::decode(r.take(len)?).map_err(|e| format!("chunk GHST: {course} {car}: {e}"))?;
        if !track.end().is_some_and(|e| e + 1e-6 >= f64::from(lap_ms) / 1000.0) || track.at(0.0).is_none() {
            return Err(format!("chunk GHST: {course} {car}: the poses do not cover the lap"));
        }
        let key = GhostKey { course, car, modern };
        if list.iter().any(|(k, _)| *k == key) {
            return Err("chunk GHST: a course, car and physics twice".into());
        }
        list.push((key, Ghost { lap_ms, splits, track }));
    }
    if !r.done() {
        return Err(format!("chunk GHST: {} bytes past the ghosts", r.left()));
    }
    let mut g = Ghosts::default();
    // kept oldest first, so the order of use comes back
    for (key, ghost) in list.into_iter().rev() {
        g.keep(key, Arc::new(ghost));
    }
    Ok(g)
}

/// The ghosts as their own file: `"GTLG"`, u16 version (1), u16 flags (0), u32 CRC-32 of every byte after the
/// header, then [`encode`]'s data.
pub fn file_encode(g: &Ghosts) -> Vec<u8> {
    bytes::seal(FILE_MAGIC, VERSION, 0, &encode(g))
}

/// The ghosts in file bytes `b`, or why the file is refused.
pub fn file_decode(b: &[u8]) -> Result<Ghosts, String> {
    let not_one = || "not a GT Legacy ghost file (no GTLG header)".to_string();
    if b.len() < bytes::HEADER {
        return Err(not_one());
    }
    let refused = |e| match e {
        Refusal::Magic | Refusal::Short => not_one(),
        Refusal::Newer { found, reads } => {
            format!("ghost file version {found} is newer than this build reads ({reads})")
        }
        Refusal::Zero => "ghost file version 0".into(),
        Refusal::Check => "ghost file damaged (CRC)".into(),
    };
    let file = bytes::open(b, FILE_MAGIC, VERSION).map_err(refused)?;
    if file.word != 0 {
        return Err("ghost file: flags this build does not know".into());
    }
    decode(file.body().map_err(refused)?)
}

/// The ghosts kept in save folder `dir` (None: the file could not be read and could not be moved aside, so this
/// session must not write over it), and a line for the log. A file that does not read is moved aside, never written
/// over; its backup is used when that reads.
pub fn load(dir: &std::path::Path) -> (Option<Ghosts>, Option<String>) {
    match Store::new(dir).load(FILE, file_decode) {
        Settled::Nothing => (Some(Ghosts::default()), None),
        Settled::File(ghosts) => {
            let n = ghosts.len();
            (Some(ghosts), Some(format!("{n} kept")))
        }
        Settled::Refused { value, why, moved } => match moved {
            Ok(moved) => {
                let ghosts = value.unwrap_or_default();
                let n = ghosts.len();
                (Some(ghosts), Some(format!("{why}; {} file(s) moved aside, {n} kept", moved.len())))
            }
            Err(e) => (None, Some(format!("{why}; {e}; no ghosts are saved in this session"))),
        },
    }
}

#[cfg(test)]
mod tests;
