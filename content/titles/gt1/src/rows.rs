//! GT1's row source: `CARINF.DAT` as rows for the generated fills.
//!
//! * `CARINF.DAT` is one LZ stream with no wrapper; its inflated size is in SYSTEM.DAT's
//!   config, key `carinf.file=carinf.dat,<size>` ([`config`]).
//! * The inflated bytes are a GT-ARC (`@(#)GT-ARC`, u16 flags and u16 count at +0x0C, count x {u32 offset, u32
//!   stored, u32 size} at +0x10; flag 0x8000 = each entry LZ'd).
//! * Each entry is a block: its name at +4 (8 bytes), u16 record count at +0x0E, u32 record size at +0x14, records
//!   from +0x18. Rows are stored under the block's name (`SPEC`, `TURBINE`), or `<name><index:02>` when several
//!   blocks share a name (`EQUIP09`), keyed by the record's number from 1 (GT1's references are 1-based, 0 =
//!   none).
//! * A car's own row is the SPEC record whose first five bytes are its code.

use std::collections::BTreeMap;

use ovol::format::Error;
use title_disc::disc::DiscFiles;
use ovol::models::records::car::Description;
use ovol::models::records::paths::Sink;
use ovol::models::records::spec::CarSpec;
use ovol::models::records::value::Value;

use crate::layouts::{self, Ctx, Rows, TABLES};

fn byte(d: &[u8], o: usize) -> Result<u8, Error> {
    d.get(o).copied().ok_or_else(|| Error(format!("LZ: input ends at {o}")))
}

/// GT1's LZ, forwards (GTMAIN's decoder), to `size` bytes.
pub fn lz(src: &[u8], size: usize) -> Result<Vec<u8>, Error> {
    let mut out = Vec::with_capacity(size.min(src.len().saturating_mul(8)));
    let mut s = 0;
    while out.len() < size {
        let mut flags = byte(src, s)?;
        s += 1;
        for _ in 0..8 {
            if out.len() >= size {
                break;
            }
            let b = byte(src, s)?;
            s += 1;
            if flags & 1 != 0 {
                let mut d = usize::from(byte(src, s)?);
                s += 1;
                if d & 0x80 != 0 {
                    d = (d & 0x7F) << 8 | usize::from(byte(src, s)?);
                    s += 1;
                }
                let q = out
                    .len()
                    .checked_sub(d + 1)
                    .ok_or_else(|| Error("LZ: copy before the start".into()))?;
                for k in 0..usize::from(b) + 3 {
                    let x = out[q + k];
                    out.push(x);
                }
            } else {
                out.push(b);
            }
            flags >>= 1;
        }
    }
    out.truncate(size);
    Ok(out)
}

fn u16_at(d: &[u8], o: usize) -> Result<usize, Error> {
    d.get(o..o + 2)
        .map(|b| usize::from(u16::from_le_bytes([b[0], b[1]])))
        .ok_or_else(|| Error("short".into()))
}

fn u32_at(d: &[u8], o: usize) -> Result<usize, Error> {
    d.get(o..o + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
        .ok_or_else(|| Error("short".into()))
}

/// A GT-ARC's entries (inflated when the archive says so).
pub fn arc(d: &[u8]) -> Result<Vec<Vec<u8>>, Error> {
    if d.get(..10) != Some(b"@(#)GT-ARC") {
        return Err(Error("not a GT-ARC".into()));
    }
    let (flags, n) = (u16_at(d, 0x0C)?, u16_at(d, 0x0E)?);
    (0..n)
        .map(|i| {
            let (off, stored, size) = (
                u32_at(d, 0x10 + 12 * i)?,
                u32_at(d, 0x14 + 12 * i)?,
                u32_at(d, 0x18 + 12 * i)?,
            );
            if flags & 0x8000 != 0 {
                lz(
                    d.get(off..off + stored)
                        .ok_or_else(|| Error(format!("GT-ARC entry {i}: past the end")))?,
                    size,
                )
            } else {
                Ok(d.get(off..off + size)
                    .ok_or_else(|| Error(format!("GT-ARC entry {i}: past the end")))?
                    .to_vec())
            }
        })
        .collect()
}

/// A SYSTEM.DAT config value: the text after `<key>=` up to its NUL (the config is `key=value` strings; the game
/// looks keys up by name, GTMAIN `8007D27C`).
pub fn config(system: &[u8], key: &str) -> Option<String> {
    let pat: Vec<u8> = [&[0u8][..], key.as_bytes(), b"="].concat();
    let at = system.windows(pat.len()).position(|w| w == pat.as_slice())? + pat.len();
    let v = &system[at..];
    Some(v.iter().take_while(|c| **c != 0).map(|c| char::from(*c)).collect())
}

/// CARINF's inflated size from SYSTEM.DAT's config.
pub fn carinf_size(system: &[u8]) -> Result<usize, Error> {
    let v = config(system, "carinf.file").ok_or_else(|| Error("SYSTEM.DAT: no carinf.file key".into()))?;
    v.split_once(',')
        .and_then(|(_, n)| n.trim().parse().ok())
        .ok_or_else(|| Error(format!("carinf.file {v:?}: no size")))
}

/// CARINF's rows, and the SPEC records by car code.
pub struct Database {
    /// Every block's rows a layout names (keyed by record index).
    pub rows: Rows,
    /// The SPEC records by their first five bytes (the car code); a code on several records keeps the first.
    pub cars: BTreeMap<String, Vec<u8>>,
    /// Blocks no layout's `"tables"` names.
    pub unnamed: Vec<String>,
}

/// Reads CARINF (`carinf`: CARINF.DAT as stored; `system`: SYSTEM.DAT, for the inflated size).
pub fn database(carinf: &[u8], system: &[u8]) -> Result<Database, Error> {
    let blocks = arc(&lz(carinf, carinf_size(system)?)?)?;
    let names: Vec<String> = blocks
        .iter()
        .map(|e| {
            e.get(4..12)
                .map(|n| n.iter().take_while(|c| **c != 0).map(|c| char::from(*c)).collect())
                .unwrap_or_default()
        })
        .collect();
    let by_table: BTreeMap<&str, &str> = TABLES.iter().copied().collect();
    let mut rows = Rows::default();
    let mut cars = BTreeMap::new();
    let mut unnamed = Vec::new();
    for (i, (e, name)) in blocks.iter().zip(&names).enumerate() {
        let table = if names.iter().filter(|n| *n == name).count() > 1 {
            format!("{name}{i:02}")
        } else {
            name.clone()
        };
        let (cnt, rs) = (u16_at(e, 0x0E)?, u32_at(e, 0x14)?);
        let recs = e
            .get(0x18..0x18 + cnt * rs)
            .ok_or_else(|| Error(format!("{table}: records past the end")))?;
        if name == "SPEC" {
            for r in recs.chunks(rs.max(1)) {
                let code: String = r.iter().take(5).map(|c| char::from(*c)).collect();
                cars.entry(code).or_insert_with(|| r.to_vec());
            }
        }
        match by_table.get(table.as_str()) {
            Some(structure) => {
                // GT1's cross-block references are 1-based record numbers, 0 = none (GTMAIN 8006BB44 and
                // 8006B9D0 subtract 1), so a block's rows are keyed from 1 unless its layout names a key.
                for (k, r) in recs.chunks(rs.max(1)).enumerate() {
                    let key = match layouts::key_of(structure, r) {
                        Some(k) => k.map_err(|e| Error(format!("{table}: {}", e.0)))?,
                        None => k as i64 + 1,
                    };
                    rows.insert(&table, structure, key, r)
                        .map_err(|e| Error(format!("{table}: {}", e.0)))?;
                }
            }
            None => unnamed.push(table),
        }
    }
    Ok(Database { rows, cars, unnamed })
}

/// Fills a car's spec and description from its SPEC record (`code`: the five-character car code). Returns the
/// title's own values.
pub fn fill_car(
    db: &Database,
    code: &str,
    spec: &mut CarSpec,
    description: &mut Description,
) -> Result<BTreeMap<String, Value>, Error> {
    let structure = TABLES
        .iter()
        .find(|(t, _)| *t == "SPEC")
        .map(|x| x.1)
        .ok_or_else(|| Error("no layout names SPEC".into()))?;
    let row = db
        .cars
        .get(code)
        .ok_or_else(|| Error(format!("{code}: no SPEC record")))?;
    let mut sink = Sink::car(spec, description);
    let mut ctx = Ctx {
        rows: &db.rows,
        sink: &mut sink,
    };
    layouts::fill(structure, row, "", &mut ctx)
        .ok_or_else(|| Error(format!("no {structure} layout")))?
        .map_err(|e| Error(format!("{code}: {}", e.0)))?;
    // Then the car's stock EQUIP row (block 0, EQUIP +0 = the SPEC record number masked 0xFFF): its part rows
    // overwrite SPEC's values as the race build does (GTMAIN 8006BAB4 runs after the SPEC copy).
    // Which block a bought car starts from is not traced; block 0 is the stock set.
    if let Some(equip) = stock_equip(db, code)? {
        let structure = TABLES
            .iter()
            .find(|(t, _)| *t == "EQUIP00")
            .map(|x| x.1)
            .ok_or_else(|| Error("no layout names EQUIP00".into()))?;
        layouts::fill(structure, equip, "", &mut ctx)
            .ok_or_else(|| Error(format!("no {structure} layout")))?
            .map_err(|e| Error(format!("{code}: EQUIP00: {}", e.0)))?;
    }
    Ok(std::mem::take(&mut sink.title))
}

/// The car's row in EQUIP block 0 (its stock parts), found by its SPEC record number.
fn stock_equip<'a>(db: &'a Database, code: &str) -> Result<Option<&'a [u8]>, Error> {
    let Some(k) = (1..)
        .map_while(|k| db.rows.get("SPEC", k).map(|r| (k, r)))
        .find(|(_, r)| r.get(..5) == Some(code.as_bytes()))
        .map(|x| x.0)
    else {
        return Ok(None);
    };
    for i in 1.. {
        let Some(r) = db.rows.get("EQUIP00", i) else { break };
        if (u16_at(r, 0)? & 0xFFF) as i64 == k {
            return Ok(Some(r));
        }
    }
    Ok(None)
}

/// Opens CARINF from a disc's files.
pub fn open(files: &dyn DiscFiles) -> Result<Database, Error> {
    let get = |p: &str| files.file(p).ok_or_else(|| Error(format!("{p}: not in this image")));
    database(&get("CARINF.DAT")?, &get("SYSTEM.DAT")?)
}

/// A course's root structures, from its origin's input names (`COURSE.DAT#<n>`): the odd entry is the course's
/// `@(#)GT-PS` model, whose offsets count from the entry's start; `CourseHeader` sits at 0.
pub fn course_roots(files: &dyn DiscFiles, inputs: &[String]) -> Result<Vec<title_disc::disc::Root>, Error> {
    let Some(n) = inputs
        .iter()
        .filter_map(|i| i.strip_prefix("COURSE.DAT#").and_then(|n| n.parse::<usize>().ok()))
        .find(|n| n % 2 == 1)
    else {
        return Ok(Vec::new());
    };
    let d = files
        .file("COURSE.DAT")
        .ok_or_else(|| Error("COURSE.DAT: not in this image".into()))?;
    let m = arc(&d)?
        .into_iter()
        .nth(n)
        .ok_or_else(|| Error(format!("COURSE.DAT has no entry {n}")))?;
    if m.get(..9) != Some(b"@(#)GT-PS") {
        return Err(Error(format!("COURSE.DAT entry {n}: not a GT-PS model")));
    }
    Ok(vec![title_disc::disc::Root {
        structure: "CourseHeader".into(),
        file: m,
        at: 0,
    }])
}

#[cfg(test)]
mod tests;
