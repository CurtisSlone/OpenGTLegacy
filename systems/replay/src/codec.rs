//! The pose track's bytes (version 1). Little-endian. Every count is checked against the bytes that are there before
//! anything is read or reserved, so damaged or shortened bytes give an [`Error`].
//!
//! ```text
//!  0  "GTLP"
//!  4  u16 version (1)
//!  6  u16 columns (34 in version 1)
//!  8  u32 CRC-32 (IEEE) of every byte from offset 12
//! 12  u32 rate numerator, u32 rate denominator (samples a second)
//! 20  u32 origin: where time zero falls after sample 0, in 1/65536 of a sample
//! 24  6 x f32: the tires, front then rear (radius, width, sidewall; meters)
//! 48  u32 samples
//! 52  u32 cuts, then each cut's sample index as a varint step from the one before (the first from 0)
//!     then each column: u8 mode, varint byte length, the values
//! ```
//!
//! A column's values are the track's integers down the samples ([`crate::track`] names the columns and their
//! steps). Mode 0: one value, the same in every sample. Mode 1: each value's step from the one before (the first
//! from 0). Mode 2: each step's step from the step before. Turn columns (a wheel's spin) step the short way round.
//! A step is a zigzag varint; a step of 0 is followed by a varint: how many more zeros follow it. The writer
//! takes the mode that is shortest. So a column that never moves costs a few bytes, one that moves evenly (a
//! position at a steady speed, a rolling wheel) about a byte a sample.

use engine_storage::bytes::{Fault, Refuse};

/// The version this build writes, and the newest it reads.
pub const VERSION: u16 = 1;
pub const MAGIC: &[u8; 4] = b"GTLP";
/// The most samples a track may hold (about 9.7 hours at 30 samples a second): a bound on what bytes can ask the
/// reader to reserve.
pub const MAX_SAMPLES: usize = 1 << 20;
/// A turn column's units a turn.
pub(crate) const TURN: i32 = 4096;

/// Why bytes are not a track.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// Not this format (the first four bytes).
    Magic,
    /// Written by a newer build: `found` against the newest version this build reads.
    Newer { found: u16, reads: u16 },
    /// The bytes end early, do not match their check, or say something a writer never writes.
    Damaged(&'static str),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Magic => write!(f, "not a pose recording"),
            Error::Newer { found, reads } => {
                write!(
                    f,
                    "pose recording version {found} is newer than this build reads ({reads})"
                )
            }
            Error::Damaged(why) => write!(f, "pose recording damaged: {why}"),
        }
    }
}

impl std::error::Error for Error {}

pub(crate) fn put_varint(out: &mut Vec<u8>, mut v: u32) {
    while v >= 0x80 {
        out.push((v as u8 & 0x7F) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

/// The track's errors for what a reader could not read.
pub(crate) struct Damaged;

impl Refuse for Damaged {
    type Error = Error;
    fn refuse(&self, fault: Fault) -> Error {
        match fault {
            Fault::Length { .. } => Error::Damaged("a length past the bytes"),
            _ => Error::Damaged("the bytes end early"),
        }
    }
}

/// A reader over a track's bytes.
pub(crate) type Reader<'a> = engine_storage::bytes::Reader<'a, Damaged>;

/// The next varint: 7 bits a byte, the low bits first, at most 32 bits.
pub(crate) fn varint(r: &mut Reader<'_>) -> Result<u32, Error> {
    let mut v = 0u32;
    for k in 0..5 {
        let b = r.u8()?;
        let bits = u32::from(b & 0x7F);
        if k == 4 && bits > 0x0F {
            return Err(Error::Damaged("a number too large"));
        }
        v |= bits << (7 * k);
        if b & 0x80 == 0 {
            return Ok(v);
        }
    }
    Err(Error::Damaged("a number too long"))
}

fn zigzag(v: i32) -> u32 {
    ((v << 1) ^ (v >> 31)) as u32
}

fn unzigzag(v: u32) -> i32 {
    ((v >> 1) as i32) ^ -((v & 1) as i32)
}

/// The step from `a` to `b`: plain (wrapping), or the short way round a turn.
fn step(a: i32, b: i32, turn: bool) -> i32 {
    let d = b.wrapping_sub(a);
    if turn {
        d.wrapping_add(TURN / 2).rem_euclid(TURN) - TURN / 2
    } else {
        d
    }
}

/// The steps of `v` taken `order` times (1 or 2); only the first level goes the short way round.
fn steps(v: &[i32], order: u8, turn: bool) -> Vec<i32> {
    let mut out = Vec::with_capacity(v.len());
    let mut prev = 0;
    for (k, &x) in v.iter().enumerate() {
        out.push(if k == 0 { x } else { step(prev, x, turn) });
        prev = x;
    }
    if order == 2 {
        let mut prev = 0i32;
        for x in &mut out {
            let d = x.wrapping_sub(prev);
            prev = *x;
            *x = d;
        }
    }
    out
}

/// Steps as varints, a zero followed by how many more zeros come after it.
fn tokens(s: &[i32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    let mut k = 0;
    while k < s.len() {
        if s[k] == 0 {
            let run = s[k..].iter().take_while(|&&x| x == 0).count();
            put_varint(&mut out, 0);
            put_varint(&mut out, (run - 1) as u32);
            k += run;
        } else {
            put_varint(&mut out, zigzag(s[k]));
            k += 1;
        }
    }
    out
}

/// A column's mode and bytes: the shortest of the modes that hold it.
pub(crate) fn encode_column(v: &[i32], turn: bool) -> (u8, Vec<u8>) {
    if v.iter().all(|&x| x == v[0]) {
        let mut out = Vec::new();
        put_varint(&mut out, zigzag(v.first().copied().unwrap_or(0)));
        return (0, out);
    }
    let (a, b) = (tokens(&steps(v, 1, turn)), tokens(&steps(v, 2, turn)));
    if b.len() < a.len() { (2, b) } else { (1, a) }
}

/// A column's `n` values from its mode and bytes.
pub(crate) fn decode_column(mode: u8, bytes: &[u8], n: usize, turn: bool) -> Result<Vec<i32>, Error> {
    let mut r = Reader::new(bytes, Damaged);
    if mode == 0 {
        let v = unzigzag(varint(&mut r)?);
        if !r.done() {
            return Err(Error::Damaged("bytes past a column's value"));
        }
        return Ok(vec![v; n]);
    }
    if mode > 2 {
        return Err(Error::Damaged("a column mode no writer writes"));
    }
    // every step takes at least a byte, but for the zeros a run names: reserve what the bytes can hold at least
    let mut s: Vec<i32> = Vec::with_capacity(n.min(bytes.len().saturating_mul(2)));
    while s.len() < n {
        let z = varint(&mut r)?;
        if z == 0 {
            let run = varint(&mut r)? as usize + 1;
            if run > n - s.len() {
                return Err(Error::Damaged("a run past the column's end"));
            }
            s.resize(s.len() + run, 0);
        } else {
            s.push(unzigzag(z));
        }
    }
    if !r.done() {
        return Err(Error::Damaged("bytes past a column's values"));
    }
    if mode == 2 {
        let mut acc = 0i32;
        for x in &mut s {
            acc = acc.wrapping_add(*x);
            *x = acc;
        }
    }
    let mut prev = 0i32;
    for (k, x) in s.iter_mut().enumerate() {
        let v = if k == 0 { *x } else { prev.wrapping_add(*x) };
        prev = if turn && k > 0 { v.rem_euclid(TURN) } else { v };
        *x = prev;
    }
    Ok(s)
}

#[cfg(test)]
mod tests;
