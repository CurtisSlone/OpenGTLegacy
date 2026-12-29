//! GT3's row source: `database/paramdb_eu.db` as rows for the generated fills, and the label tables
//! (`.id_db_idx_eu.db`, `.id_db_str_eu.db`) that name each row id.
//!
//! paramdb: u32 table count at +4, u32 data start at +8, then (count + 1) u32 table offsets at +16 (relative to the
//! start); a table: u16 row count at +8, u16 row size at +10, rows from +16. Table `i` holds rows of
//! [`TABLES`]`[i]`, stored under the table name `t<ii>` (`t07`): a layout serving several tables is linked with
//! `"table": "t07"`. Row ids are 8-byte label hashes; the label tables map them to names (the extractor's
//! `paramdb` and `names`).

use std::collections::BTreeMap;

use ovol::format::Error;
use title_disc::disc::DiscFiles;
use ovol::models::records::car::{CarFacts, Description};
use ovol::models::records::paths::Sink;
use ovol::models::records::spec::CarSpec;
use ovol::models::records::value::Value;

use crate::layouts::{self, Ctx, Rows};

/// paramdb's tables in order: the structure each holds.
pub const TABLES: [&str; 36] = [
    "Gt3Brakes",
    "Gt3BrakeController",
    "Gt3Steering",
    "Gt3Chassis",
    "Gt3WeightReduction",
    "Gt3RacingModify",
    "Gt3Engine",
    "Gt3PowerPart",
    "Gt3EngineTune",
    "Gt3PowerPart",
    "Gt3PowerPart",
    "Gt3EngineTune",
    "Gt3Turbo",
    "Gt3Drivetrain",
    "Gt3Flywheel",
    "Gt3Clutch",
    "Gt3Propshaft",
    "Gt3Gearbox",
    "Gt3Suspension",
    "Gt3PowerPart",
    "Gt3PowerPart",
    "Gt3Lsd",
    "Gt3Tcs",
    "Gt3Asc",
    "Gt3Wheel",
    "Gt3TireSize",
    "Gt3SurfaceGrip",
    "Gt3TireCompound",
    "Gt3Tires",
    "Gt3Tires",
    "Gt3Car",
    "Gt3PresetCar",
    "Gt3Event",
    "Gt3Regulation",
    "Gt3CourseRow",
    "Gt3PresetCar",
];

/// The car table's index.
pub const CAR_TABLE: usize = 30;

fn at<const N: usize>(d: &[u8], o: usize, what: &str) -> Result<[u8; N], Error> {
    d.get(o..o + N)
        .and_then(|b| b.try_into().ok())
        .ok_or_else(|| Error(format!("{what}: short at {o:#x}")))
}

fn u16_at(d: &[u8], o: usize, w: &str) -> Result<usize, Error> {
    Ok(usize::from(u16::from_le_bytes(at(d, o, w)?)))
}

fn u32_at(d: &[u8], o: usize, w: &str) -> Result<usize, Error> {
    Ok(u32::from_le_bytes(at(d, o, w)?) as usize)
}

fn u64_at(d: &[u8], o: usize, w: &str) -> Result<u64, Error> {
    Ok(u64::from_le_bytes(at(d, o, w)?))
}

/// The table name rows of paramdb table `i` are stored under.
pub fn table_name(i: usize) -> String {
    format!("t{i:02}")
}

/// A paramdb table: (index, row size, rows back to back).
pub type Table<'a> = (usize, usize, &'a [u8]);

/// paramdb's tables.
pub fn tables(b: &[u8]) -> Result<Vec<Table<'_>>, Error> {
    let (n, start) = (u32_at(b, 4, "paramdb")?, u32_at(b, 8, "paramdb")?);
    let offs: Vec<usize> = (0..=n)
        .map(|i| u32_at(b, 16 + 4 * i, "paramdb"))
        .collect::<Result<_, _>>()?;
    (0..n)
        .map(|i| {
            let t = b
                .get(start + offs[i]..start + offs[i + 1])
                .ok_or_else(|| Error(format!("paramdb table {i}: past the end")))?;
            let (cnt, size) = (u16_at(t, 8, "table")?, u16_at(t, 10, "table")?);
            let rows = t
                .get(16..16 + cnt * size)
                .ok_or_else(|| Error(format!("paramdb table {i}: short")))?;
            Ok((i, size, rows))
        })
        .collect()
}

/// A string table's (STDB: `paramstr`, `paramunistr`, `.id_db_str`) strings as stored: u32 count at +4, u32 offsets
/// from +16, each string {u16 size, bytes}; each cut at its first NUL.
pub fn stdb(strings: &[u8]) -> Result<Vec<Vec<u8>>, Error> {
    let n = u32_at(strings, 4, "strings")?;
    (0..n)
        .map(|i| {
            let o = u32_at(strings, 16 + 4 * i, "strings")?;
            let len = u16_at(strings, o, "strings")?;
            let s = strings
                .get(o + 2..o + 2 + len)
                .ok_or_else(|| Error("strings: short".into()))?;
            let end = s.iter().position(|c| *c == 0).unwrap_or(s.len());
            Ok(s[..end].to_vec())
        })
        .collect()
}

/// A GT3 string as text, where it holds only what this decoder knows (None otherwise): ASCII; `0x81` then a byte,
/// that byte as a Latin-1 letter (`Citro\x81\xebn`, the only use on the PAL disc); the EUC-JP middle dot
/// `0xA1 0xA6` (`V\xa1\xa6spec`). Other EUC-JP text (the Japanese names) is left out.
pub fn text(b: &[u8]) -> Option<String> {
    let mut out = String::new();
    let mut i = 0;
    while let Some(&c) = b.get(i) {
        match c {
            0x00..=0x7F => out.push(char::from(c)),
            0x81 => {
                i += 1;
                out.push(char::from(*b.get(i).filter(|x| **x >= 0xA0)?));
            }
            0xA1 if b.get(i + 1) == Some(&0xA6) => {
                i += 1;
                out.push('\u{30FB}');
            }
            _ => return None,
        }
        i += 1;
    }
    Some(out)
}

/// Labels by row id, from the label index and string tables.
pub fn labels(idx: &[u8], strings: &[u8]) -> Result<BTreeMap<u64, String>, Error> {
    let names: Vec<String> = stdb(strings)?
        .into_iter()
        .map(|s| s.iter().map(|c| char::from(*c)).collect())
        .collect();
    (0..u32_at(idx, 4, "label index")?)
        .map(|i| {
            let id = u64_at(idx, 8 + 16 * i, "label index")?;
            let s = u64_at(idx, 16 + 16 * i, "label index")? as usize;
            let name = names
                .get(s)
                .ok_or_else(|| Error(format!("label {i}: string {s} missing")))?;
            Ok((id, name.clone()))
        })
        .collect()
}

/// paramdb's rows, and the car rows by label.
pub struct Database {
    /// Every table's rows (table names `t<ii>`).
    pub rows: Rows,
    /// The car table's rows by label.
    pub cars: BTreeMap<String, Vec<u8>>,
}

/// Reads paramdb with its labels.
pub fn database(paramdb: &[u8], idx: &[u8], strings: &[u8]) -> Result<Database, Error> {
    let tabs = tables(paramdb)?;
    if tabs.len() != TABLES.len() {
        return Err(Error(format!("paramdb: {} tables, not {}", tabs.len(), TABLES.len())));
    }
    let names = labels(idx, strings)?;
    let mut rows = Rows::default();
    let mut cars = BTreeMap::new();
    for (i, size, b) in tabs {
        rows.add(&table_name(i), TABLES[i], b)
            .map_err(|e| Error(format!("table {i}: {}", e.0)))?;
        if i == CAR_TABLE {
            for r in b.chunks(size.max(1)) {
                let id = u64_at(r, 0, "car row")?;
                let label = names.get(&id).cloned().unwrap_or_else(|| format!("{id:016x}"));
                cars.insert(label, r.to_vec());
            }
        }
    }
    Ok(Database { rows, cars })
}

/// Fills a car's spec and description from its paramdb row (`label`: its label, as the car files are named).
/// Returns the title's own values.
pub fn fill_car(
    db: &Database,
    label: &str,
    spec: &mut CarSpec,
    description: &mut Description,
) -> Result<BTreeMap<String, Value>, Error> {
    fill_car_facts(db, label, spec, description).map(|x| x.0)
}

/// [`fill_car`], with the car's title facts (`car.facts.<...>` paths: the stock racing modification's race body).
pub fn fill_car_facts(
    db: &Database,
    label: &str,
    spec: &mut CarSpec,
    description: &mut Description,
) -> Result<(BTreeMap<String, Value>, CarFacts), Error> {
    let row = db
        .cars
        .get(label)
        .ok_or_else(|| Error(format!("{label}: no paramdb car row")))?;
    let mut sink = Sink::car(spec, description);
    let mut ctx = Ctx {
        rows: &db.rows,
        sink: &mut sink,
    };
    layouts::fill(TABLES[CAR_TABLE], row, "", &mut ctx)
        .ok_or_else(|| Error("no car layout".into()))?
        .map_err(|e| Error(format!("{label}: {}", e.0)))?;
    Ok((std::mem::take(&mut sink.title), std::mem::take(&mut sink.facts)))
}

/// Opens paramdb (the European files, the PAL disc's) from a disc's files.
pub fn open(files: &dyn DiscFiles) -> Result<Database, Error> {
    let get = |p: &str| files.file(p).ok_or_else(|| Error(format!("{p}: not in this image")));
    database(
        &get("database/paramdb_eu.db")?,
        &get("database/.id_db_idx_eu.db")?,
        &get("database/.id_db_str_eu.db")?,
    )
}

/// A course's root structures: its course file (`courses/<region>/<name>`, the first the origin names), whose 48
/// slot words at 0 give the sections; slot 28 is the GTRW runway, whose offsets count from its own start
/// (`Gt3GtrwHeader` at 0).
pub fn course_roots(files: &dyn DiscFiles, inputs: &[String]) -> Result<Vec<title_disc::disc::Root>, Error> {
    let Some(p) = inputs.iter().find(|i| i.starts_with("courses/")) else {
        return Ok(Vec::new());
    };
    let b = files.file(p).ok_or_else(|| Error(format!("{p}: not in this image")))?;
    let g = u32_at(&b, 28 * 4, p)?;
    if g == 0 {
        return Ok(Vec::new());
    }
    let file = b
        .get(g..)
        .ok_or_else(|| Error(format!("{p}: GTRW at {g:#x} past the end")))?
        .to_vec();
    Ok(vec![title_disc::disc::Root {
        structure: "Gt3GtrwHeader".into(),
        file,
        at: 0,
    }])
}
