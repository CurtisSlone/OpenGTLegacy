//! The course's TV camera table (`.tro` header +0x1C):
//! the cameras GT2's replays, attract demos and license demonstrations cut between as
//! the watched car goes round, typed as GT2 stores them. Read on its own from the inflated `.tro` ([`parse`]); the
//! install does not read it yet (no OVol record holds cameras).
//!
//! Layout: at the table, u16 n, u16 lap modulus, n pointers (file offsets); the records follow in pointer order,
//! each running to the next record (the last to the AI lines, header +0x20). A record: u16 type (the kind in the
//! low nibble; flag 0x2000 on some, never read), u16 first lap, u16 last lap, u16 section hint, s32 start and end
//! track distance, then the body by kind. Units are GT2's: positions and distances in course units (65,536 to the
//! meter), angles 4,096 to the turn, zoom as the projection distance H in pixels of GT2's 320 pixel wide picture.
//! Stored positions have z negated against the course's vertices; the camera code negates it back.

use ovol::format::Error;

use crate::draw::cdo::Rd;

/// A course's camera table.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TvCameras {
    /// Laps fold into 1..=modulus for the records' lap ranges (0: no folding).
    pub lap_modulus: u16,
    /// The records in table order: the first one that matches the car's lap and distance is used.
    pub records: Vec<TvCamera>,
}

/// One camera record: live while the watched car's (folded) lap is in `lap_first..=lap_last` and its track
/// distance in `start..end` (the range wraps at the course length when `end < start`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TvCamera {
    /// The type word as stored: the kind in bits 0..3; bit 13 set on some records (no reader in GT2).
    pub type_word: u16,
    pub lap_first: u16,
    pub lap_last: u16,
    /// The route section GT2's search for the camera's own section starts at.
    pub section_hint: u16,
    /// Track distances, course units.
    pub start: i32,
    pub end: i32,
    pub shot: TvShot,
}

/// What a record does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TvShot {
    /// Kind 0: the eye runs along the path as the car crosses the record's range, aimed 0.8 m above the car; H
    /// goes from `zoom[0]` to `zoom[1]` with the progress.
    Follow {
        zoom: [u16; 2],
        /// Body +4, never read (25 on four records, else 0).
        unread: u32,
        path: CamPath,
    },
    /// Kind 1: a fixed eye and direction (it does not turn to the car); H = `zoom`.
    Fixed {
        zoom: i32,
        /// As stored (z negated against the vertices).
        eye: [i32; 3],
        /// As stored; GT2 builds the camera matrix of (yaw, pitch, roll) = (-angles[1], -angles[0], angles[2]).
        angles: [i16; 3],
        /// Body +22, the record's padding.
        pad: i16,
    },
    /// Kind 2: one of the 13 on-board views (the race overlay's view table) with H = `zoom`.
    OnBoard { view: u16, zoom: u16 },
    /// Kind 3: the eye on the path, aimed at the car, H so the car keeps its size on the screen (`scale`), held
    /// to at most `zoom_high` and then at least `zoom_low`.
    Tracking {
        zoom_high: u16,
        zoom_low: u16,
        scale: u16,
        /// Body +6 and +8, never read.
        unread: (u16, u32),
        path: CamPath,
    },
    /// A kind GT2 has no camera for, or a body that does not fill its record: the body as bytes. GT2 leaves the
    /// camera where it was.
    Undecoded { body: Vec<u8> },
}

/// A camera path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CamPath {
    /// Path kind 0: points joined by straight lines.
    Linear(Vec<LinearPoint>),
    /// Path kind 1: cubic segments.
    Cubic(Vec<CubicSegment>),
}

/// A point of a linear path, with the length of the segment that ends at it (0 on the first point).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LinearPoint {
    pub length: i32,
    pub point: [i32; 3],
}

/// A cubic segment: per axis `point + scale x (c0 w^3 + c1 w^2 + c2 w)`, w from 0 to 1 over the segment (24-bit
/// fractions).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CubicSegment {
    pub length: i32,
    pub point: [i32; 3],
    pub scale: u32,
    pub coef: [[i32; 3]; 3],
}

/// The record head's length.
pub const HEAD_LEN: usize = 0x10;

impl TvCamera {
    /// The kind: 0 follow, 1 fixed, 2 on-board, 3 tracking.
    pub fn kind(&self) -> u16 {
        self.type_word & 15
    }
}

impl TvCameras {
    /// How many records are follow, fixed, on-board, tracking and undecoded.
    pub fn counts(&self) -> [usize; 5] {
        let mut n = [0; 5];
        for r in &self.records {
            n[match r.shot {
                TvShot::Follow { .. } => 0,
                TvShot::Fixed { .. } => 1,
                TvShot::OnBoard { .. } => 2,
                TvShot::Tracking { .. } => 3,
                TvShot::Undecoded { .. } => 4,
            }] += 1;
        }
        n
    }
}

/// A path at `o` and the offset after it.
fn path(r: &Rd, o: usize) -> Result<(CamPath, usize), Error> {
    let kind = r.u16(o)?;
    let n = usize::from(r.u16(o + 2)?);
    let a3 = |p: usize| -> Result<[i32; 3], Error> { Ok([r.i32(p)?, r.i32(p + 4)?, r.i32(p + 8)?]) };
    let at = o + 4;
    match kind {
        0 => {
            let pts = (0..n)
                .map(|i| {
                    let p = at + 16 * i;
                    Ok(LinearPoint {
                        length: r.i32(p)?,
                        point: a3(p + 4)?,
                    })
                })
                .collect::<Result<Vec<_>, Error>>()?;
            Ok((CamPath::Linear(pts), at + 16 * n))
        }
        1 => {
            let segs = (0..n)
                .map(|i| {
                    let p = at + 56 * i;
                    Ok(CubicSegment {
                        length: r.i32(p)?,
                        point: a3(p + 4)?,
                        scale: r.u32(p + 16)?,
                        coef: [a3(p + 20)?, a3(p + 32)?, a3(p + 44)?],
                    })
                })
                .collect::<Result<Vec<_>, Error>>()?;
            Ok((CamPath::Cubic(segs), at + 56 * n))
        }
        k => Err(Error(format!("camera path kind {k} at {o:#x}"))),
    }
}

/// The body of a record of `kind` at `b`, and the offset after it.
fn body(r: &Rd, kind: u16, b: usize) -> Result<(TvShot, usize), Error> {
    Ok(match kind {
        0 => {
            let (p, end) = path(r, b + 8)?;
            let shot = TvShot::Follow {
                zoom: [r.u16(b)?, r.u16(b + 2)?],
                unread: r.u32(b + 4)?,
                path: p,
            };
            (shot, end)
        }
        1 => (
            TvShot::Fixed {
                zoom: r.i32(b)?,
                eye: [r.i32(b + 4)?, r.i32(b + 8)?, r.i32(b + 12)?],
                angles: [r.i16(b + 16)?, r.i16(b + 18)?, r.i16(b + 20)?],
                pad: r.i16(b + 22)?,
            },
            b + 24,
        ),
        2 => (
            TvShot::OnBoard {
                view: r.u16(b)?,
                zoom: r.u16(b + 2)?,
            },
            b + 4,
        ),
        3 => {
            let (p, end) = path(r, b + 12)?;
            let shot = TvShot::Tracking {
                zoom_high: r.u16(b)?,
                zoom_low: r.u16(b + 2)?,
                scale: r.u16(b + 4)?,
                unread: (r.u16(b + 6)?, r.u32(b + 8)?),
                path: p,
            };
            (shot, end)
        }
        k => return Err(Error(format!("camera kind {k}"))),
    })
}

/// One record in `o..end`. A body that does not decode as its kind, or does not end where the record does, is kept
/// as bytes ([`TvShot::Undecoded`]).
fn record(r: &Rd, o: usize, end: usize) -> Result<TvCamera, Error> {
    let type_word = r.u16(o)?;
    let b = o + HEAD_LEN;
    let shot = match body(r, type_word & 15, b) {
        Ok((shot, e)) if e == end => shot,
        _ => TvShot::Undecoded {
            body: r.0.get(b..end).ok_or_else(|| Error(format!("camera record at {o:#x} runs past the file")))?.to_vec(),
        },
    };
    Ok(TvCamera {
        type_word,
        lap_first: r.u16(o + 2)?,
        lap_last: r.u16(o + 4)?,
        section_hint: r.u16(o + 6)?,
        start: r.i32(o + 8)?,
        end: r.i32(o + 12)?,
        shot,
    })
}

/// The camera table of an inflated `.tro`.
pub fn parse(d: &[u8]) -> Result<TvCameras, Error> {
    let r = &Rd(d);
    if d.get(..9) != Some(b"@(#)GT-PS") {
        return Err(Error("tro: no @(#)GT-PS tag".into()));
    }
    let ptr = |o: usize| -> Result<usize, Error> {
        let p = r.u32(o)? as usize;
        if p > d.len() {
            return Err(Error(format!("tro: pointer at {o:#x} = {p:#x} outside the file")));
        }
        Ok(p)
    };
    let (table, ai) = (ptr(0x1C)?, ptr(0x20)?);
    let n = usize::from(r.u16(table)?);
    let lap_modulus = r.u16(table + 2)?;
    let mut records = Vec::with_capacity(n);
    for i in 0..n {
        let o = ptr(table + 4 + 4 * i)?;
        let end = if i + 1 < n { ptr(table + 8 + 4 * i)? } else { ai };
        if end < o + HEAD_LEN {
            return Err(Error(format!("tro: camera {i} at {o:#x} is shorter than its head")));
        }
        records.push(record(r, o, end)?);
    }
    Ok(TvCameras { lap_modulus, records })
}

#[cfg(test)]
mod tests;
