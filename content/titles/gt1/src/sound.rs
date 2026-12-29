//! GT1's engine sound sets as `EngineSound` records (CARSOUND).
//!
//! `SOUND.DAT` is a stored `GT-ARC` of 249 entries: 0..2 `INST` (effects), 3..248 the 246 `ENGN` banks in GT2's
//! format. A car's SPEC row names two banks: +0x176 its engine bank and +0x180 its stock
//! exhaust bank (a muffler replaces the exhaust bank; GTMAIN `8006BC20`); bank `b` is entry `b + 3`. The banks come
//! in groups of seven: an engine bank, then six exhaust banks that cars of the group share. A record is one
//! (engine, exhaust) pair the cars use, set number `engine x 1000 + exhaust`: its engine bank as `Engine` and the
//! stock exhaust bank as `Normal0`. The bytes stay in the `SOUND.DAT` part (file 0, `offset` the entry's start).
//! Not read yet: which exhaust bank each muffler picks, and GT1's blow-off (if its `INST` entries hold one).

use std::collections::{BTreeMap, BTreeSet};

use title_disc::disc::DiscFiles;
use ovol::models::records::engine_sound::{self, BankRole, BankSource, EngineBank, EngineSound};

use crate::parts;

/// The archive holding the banks (and the disc part).
pub const FILE: &str = "SOUND.DAT";

/// The title's prefix in the records' IDs.
pub const PREFIX: &str = "gt1";

/// The archive entry of bank 0.
pub const FIRST_BANK: usize = 3;

/// The SPEC row offsets of the engine bank and the stock exhaust bank.
pub const SPEC_ENGINE: usize = 0x176;
pub const SPEC_EXHAUST: usize = 0x180;

/// The set number of an (engine, exhaust) bank pair.
pub fn set_of(engine: u16, exhaust: u16) -> u32 {
    u32::from(engine) * 1000 + u32::from(exhaust)
}

/// A SPEC row's (engine, exhaust) banks (None: the row is too short).
pub fn banks_of(spec_row: &[u8]) -> Option<(u16, u16)> {
    let at = |o: usize| spec_row.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    Some((at(SPEC_ENGINE)?, at(SPEC_EXHAUST)?))
}

fn u32_at(d: &[u8], o: usize) -> Result<usize, String> {
    d.get(o..o + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
        .ok_or_else(|| format!("{FILE}: cut at {o:#x}"))
}

/// The archive's stored entries as (offset, size); an archive stored compressed is an error (the records point
/// into the stored bytes).
pub fn entries(d: &[u8]) -> Result<Vec<(usize, usize)>, String> {
    if d.get(..10) != Some(b"@(#)GT-ARC") {
        return Err(format!("{FILE}: not a GT-ARC"));
    }
    let (flags, n) = (
        u16::from_le_bytes([d[0x0C], d[0x0D]]),
        usize::from(u16::from_le_bytes([d[0x0E], d[0x0F]])),
    );
    if flags & 0x8000 != 0 {
        return Err(format!("{FILE}: stored compressed"));
    }
    (0..n)
        .map(|i| Ok((u32_at(d, 0x10 + 12 * i)?, u32_at(d, 0x18 + 12 * i)?)))
        .collect()
}

/// The records for `pairs` (the cars' bank pairs), with the files each reads, and notes for banks that do not read.
pub fn sets(
    disc: &dyn DiscFiles,
    identity: &str,
    pairs: &BTreeSet<(u16, u16)>,
) -> (Vec<(EngineSound, Vec<String>)>, Vec<String>) {
    let mut notes = Vec::new();
    let Some(d) = disc.file(FILE) else {
        notes.push(format!("sound {FILE}: not in this image"));
        return (Vec::new(), notes);
    };
    let list = match entries(&d) {
        Ok(l) => l,
        Err(e) => {
            notes.push(format!("sound {e}"));
            return (Vec::new(), notes);
        }
    };
    let part = parts::part_id(identity, FILE);
    let mut cache: BTreeMap<u16, Option<EngineBank>> = BTreeMap::new();
    let mut bank = |b: u16, role: BankRole, notes: &mut Vec<String>| -> Option<EngineBank> {
        let got = cache.entry(b).or_insert_with(|| {
            let k = usize::from(b) + FIRST_BANK;
            let read = list
                .get(k)
                .ok_or_else(|| format!("no entry {k}"))
                .and_then(|&(off, size)| {
                    let bytes = d
                        .get(off..off + size)
                        .ok_or_else(|| format!("entry {k} past the end"))?;
                    let (data, layers) = engine_sound::from_engn(bytes)?;
                    Ok(EngineBank {
                        role: BankRole::Engine,
                        source: BankSource {
                            part: part.clone(),
                            file: 0,
                            offset: u32::try_from(off).map_err(|_| "offset too large")?,
                            data,
                        },
                        layers,
                    })
                });
            read.map_err(|e| notes.push(format!("sound {FILE} bank {b}: left out: {e}")))
                .ok()
        });
        got.clone().map(|mut x| {
            x.role = role;
            x
        })
    };
    let mut out = Vec::new();
    for &(g, e) in pairs {
        let Some(engine) = bank(g, BankRole::Engine, &mut notes) else {
            continue;
        };
        let mut banks = vec![engine];
        banks.extend(bank(e, BankRole::Normal0, &mut notes));
        let set = set_of(g, e);
        out.push((
            EngineSound {
                id: engine_sound::id(PREFIX, set),
                set,
                banks,
                effects: Vec::new(),
            },
            vec![FILE.to_string()],
        ));
    }
    (out, notes)
}

#[cfg(test)]
mod tests;
