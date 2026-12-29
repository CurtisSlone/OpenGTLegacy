//! GT4's row source: the SpecDB tables (`specdb/<db>/<TABLE>.dbt`, `GTDB`) as rows for the generated fills, keyed
//! by row id. Which structure a table holds comes from the layouts' `"tables"` (the generated [`TABLES`]).
//!
//! `GTDB`:
//! * 0x00 `GTDB`, u32 flags, u32 rows, u32 row size; 0x10 rows x {u32 row id, u32 stream offset}.
//! * The dictionary: u32 its size, u32 long-code entries, 256 x {u8 byte, u8 code length} looked up by the next 8
//!   bits of the stream (least significant bit first; length 0 = a longer code), then entries x {u8 length, u8 byte,
//!   u16 0, u32 code} for longer codes.
//! * Base rows: u32 their size, u32 count, count x row size bytes; the row streams start at the dictionary's end +
//!   that size.
//! * A row stream: u8 the number of codes, then codes. Code 0 is the header: low 6 bits the base row, high 2 bits
//!   the kind (0 the base row; 1 a literal row; 2 the base row patched: (row size + 7) / 8 flag codes, bit j = byte j
//!   replaced, then one code per replaced byte).
//! * A table with no rows stops after the header.

use std::collections::{BTreeMap, HashMap};

use ovol::format::Error;
use title_disc::disc::DiscFiles;
use ovol::models::records::car::Description;
use ovol::models::records::paths::Sink;
use ovol::models::records::spec::CarSpec;
use ovol::models::records::value::Value;

use crate::layouts::{self, Ctx, Rows, TABLES};

fn u32_at(d: &[u8], o: usize) -> Result<u32, Error> {
    d.get(o..o + 4)
        .map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]))
        .ok_or_else(|| Error(format!("GTDB: offset {o:#x} past the end")))
}

struct Bits<'a> {
    d: &'a [u8],
    o: usize,
    bit: usize,
}

impl Bits<'_> {
    fn peek(&self, n: usize) -> u32 {
        (0..n).fold(0u32, |v, i| {
            let b = self.bit + i;
            let byte = self.d.get(self.o + b / 8).copied().unwrap_or(0);
            v | u32::from((byte >> (b % 8)) & 1) << i
        })
    }
}

/// A `GTDB` table's rows: (row id, row bytes), in the file's order.
pub fn gtdb(d: &[u8]) -> Result<Vec<(u32, Vec<u8>)>, Error> {
    if d.get(..4) != Some(b"GTDB") {
        return Err(Error("not a GTDB table".into()));
    }
    let n = u32_at(d, 8)? as usize;
    let rs = u32_at(d, 12)? as usize;
    if n == 0 {
        return Ok(Vec::new());
    }
    let dic = 0x10 + 8 * n;
    let dsize = u32_at(d, dic)? as usize;
    let nlong = u32_at(d, dic + 4)? as usize;
    let lut: Vec<(u8, u8)> = (0..256)
        .map(|i| {
            (
                d.get(dic + 8 + 2 * i).copied().unwrap_or(0),
                d.get(dic + 9 + 2 * i).copied().unwrap_or(0),
            )
        })
        .collect();
    let mut long: HashMap<(u32, u8), u8> = HashMap::new();
    for i in 0..nlong {
        let e = dic + 8 + 512 + 8 * i;
        let (len, byte) = (
            *d.get(e).ok_or_else(|| Error("GTDB dictionary past the end".into()))?,
            *d.get(e + 1)
                .ok_or_else(|| Error("GTDB dictionary past the end".into()))?,
        );
        long.insert((u32_at(d, e + 4)?, len), byte);
    }
    let base = dic + dsize;
    let bsize = u32_at(d, base)? as usize;
    let nbase = u32_at(d, base + 4)? as usize;
    let base_rows: Vec<&[u8]> = (0..nbase)
        .map(|i| {
            d.get(base + 8 + rs * i..base + 8 + rs * (i + 1))
                .ok_or_else(|| Error("GTDB base rows past the end".into()))
        })
        .collect::<Result<_, _>>()?;
    let streams = base + bsize;
    let mut rows = Vec::with_capacity(n);
    for i in 0..n {
        let id = u32_at(d, 0x10 + 8 * i)?;
        let o = streams + u32_at(d, 0x14 + 8 * i)? as usize;
        let count = usize::from(
            *d.get(o)
                .ok_or_else(|| Error(format!("GTDB row {id}: stream past the end")))?,
        );
        let mut b = Bits { d, o: o + 1, bit: 0 };
        let mut codes = Vec::with_capacity(count);
        for _ in 0..count {
            let (byte, len) = lut[b.peek(8) as usize];
            if (1..=8).contains(&len) {
                codes.push(byte);
                b.bit += usize::from(len);
                continue;
            }
            let (x, l) = (9..=24u8)
                .find_map(|l| long.get(&(b.peek(usize::from(l)), l)).map(|&x| (x, l)))
                .ok_or_else(|| Error(format!("GTDB row {id}: no code at bit {}", b.bit)))?;
            codes.push(x);
            b.bit += usize::from(l);
        }
        let h = *codes
            .first()
            .ok_or_else(|| Error(format!("GTDB row {id}: empty stream")))?;
        let (bi, kind) = (usize::from(h & 0x3F), h >> 6);
        let br = || {
            base_rows
                .get(bi)
                .copied()
                .ok_or_else(|| Error(format!("GTDB row {id}: base row {bi} of {nbase}")))
        };
        let row = match kind {
            0 => br()?.to_vec(),
            1 => codes
                .get(1..1 + rs)
                .ok_or_else(|| Error(format!("GTDB row {id}: short literal row")))?
                .to_vec(),
            2 => {
                let nf = rs.div_ceil(8);
                let flags = codes
                    .get(1..1 + nf)
                    .ok_or_else(|| Error(format!("GTDB row {id}: short flags")))?;
                let mut vals = codes[1 + nf..].iter();
                let mut r = br()?.to_vec();
                for (j, x) in r.iter_mut().enumerate() {
                    if flags[j / 8] >> (j % 8) & 1 != 0 {
                        *x = *vals
                            .next()
                            .ok_or_else(|| Error(format!("GTDB row {id}: fewer values than flags")))?;
                    }
                }
                r
            }
            k => return Err(Error(format!("GTDB row {id}: kind {k} not decoded"))),
        };
        rows.push((id, row));
    }
    Ok(rows)
}

/// SpecDB's rows (every table a layout names), and the tables no layout names.
pub struct Database {
    /// Rows by (table, row id).
    pub rows: Rows,
    /// Tables in the folder that no layout's `"tables"` names.
    pub unnamed: Vec<String>,
}

/// Reads a SpecDB folder: `files` gives each `.dbt` file's (table name, bytes).
pub fn database<'a>(files: impl IntoIterator<Item = (String, &'a [u8])>) -> Result<Database, Error> {
    let by_table: BTreeMap<&str, &str> = TABLES.iter().copied().collect();
    let mut rows = Rows::default();
    let mut unnamed = Vec::new();
    for (table, d) in files {
        let Some(structure) = by_table.get(table.as_str()) else {
            unnamed.push(table);
            continue;
        };
        for (id, r) in gtdb(d).map_err(|e| Error(format!("{table}: {}", e.0)))? {
            rows.insert(&table, structure, i64::from(id), &r)
                .map_err(|e| Error(format!("{table} row {id}: {}", e.0)))?;
        }
    }
    Ok(Database { rows, unnamed })
}

/// Fills a car's spec and description from its GENERIC_CAR row (`id`: the car's row id, as its record's rows
/// name it). Returns the title's own values.
pub fn fill_car(
    db: &Database,
    id: u32,
    spec: &mut CarSpec,
    description: &mut Description,
) -> Result<BTreeMap<String, Value>, Error> {
    let structure = TABLES
        .iter()
        .find(|(t, _)| *t == "GENERIC_CAR")
        .map(|x| x.1)
        .ok_or_else(|| Error("no layout names GENERIC_CAR".into()))?;
    let row = db
        .rows
        .get("GENERIC_CAR", i64::from(id))
        .ok_or_else(|| Error(format!("GENERIC_CAR row {id}: none")))?;
    let mut sink = Sink::car(spec, description);
    let mut ctx = Ctx {
        rows: &db.rows,
        sink: &mut sink,
    };
    layouts::fill(structure, row, "", &mut ctx)
        .ok_or_else(|| Error(format!("no {structure} layout")))?
        .map_err(|e| Error(format!("car {id}: {}", e.0)))?;
    Ok(std::mem::take(&mut sink.title))
}

/// The SpecDB folder's path on the retail NTSC-U disc.
pub const SPECDB: &str = "GT4.VOL/specdb/GT4_US2560/";
/// Where a disc's SpecDB folders are.
const SPECDBS: &str = "GT4.VOL/specdb/";

/// The disc's US SpecDB folder: [`SPECDB`], else the first one named as a US build's (`GT4_PREMIUM_US2560` on the
/// Online Public Beta and the Spec II mod).
pub fn specdb(files: &dyn DiscFiles) -> Result<String, Error> {
    let paths = files.paths();
    let has = |dir: &str| paths.iter().any(|p| p.strip_prefix(dir) == Some("GENERIC_CAR.dbt"));
    if has(SPECDB) {
        return Ok(SPECDB.to_string());
    }
    paths
        .iter()
        .filter_map(|p| p.strip_prefix(SPECDBS)?.strip_suffix("/GENERIC_CAR.dbt"))
        .find(|n| n.contains("_US"))
        .map(|n| format!("{SPECDBS}{n}/"))
        .ok_or_else(|| Error(format!("{SPECDBS}: no US car database on this disc")))
}

/// A GT4.VOL entry's data: `C5 EE F7 FF`, the negated size (i32), raw deflate; any other entry is stored as is.
pub fn vol_entry(d: &[u8]) -> Result<Vec<u8>, Error> {
    if d.get(..4) != Some(&[0xC5, 0xEE, 0xF7, 0xFF]) {
        return Ok(d.to_vec());
    }
    let size = -i64::from(i32::from_le_bytes(
        d.get(4..8)
            .and_then(|b| b.try_into().ok())
            .ok_or(Error("VOL entry: short".into()))?,
    ));
    let out = miniz_oxide::inflate::decompress_to_vec_with_limit(&d[8..], 64 << 20)
        .map_err(|e| Error(format!("VOL entry: {e:?}")))?;
    if out.len() as i64 != size {
        return Err(Error(format!("VOL entry: {} bytes, header says {size}", out.len())));
    }
    Ok(out)
}

/// One text of a label or string table (`SpecdbText`): u16 length with the NUL, the text, the NUL.
fn text_at(d: &[u8], o: usize) -> Result<String, Error> {
    let len = d
        .get(o..o + 2)
        .map(|x| usize::from(u16::from_le_bytes([x[0], x[1]])))
        .ok_or_else(|| Error(format!("text at {o:#x} past the end")))?;
    let b = d
        .get(o + 2..o + 2 + len)
        .ok_or_else(|| Error(format!("text at {o:#x} past the end")))?;
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    Ok(String::from_utf8_lossy(&b[..end]).into_owned())
}

/// A table's row labels (`.idi`, layouts `SpecdbLabelsHeader` + `SpecdbLabelEntry` + `SpecdbText`): `GTID`, u32
/// count, u32 0, u32 the table id; count x {u32 text offset from the text area at 0x10 + 8 x count, u32 row id}.
/// Returns (row id, label) in the file's order.
pub fn labels(d: &[u8]) -> Result<Vec<(u32, String)>, Error> {
    if d.get(..4) != Some(b"GTID") {
        return Err(Error("not a GTID label file".into()));
    }
    let n = u32_at(d, 4)? as usize;
    let area = 0x10 + 8 * n;
    (0..n)
        .map(|i| {
            Ok((
                u32_at(d, 0x14 + 8 * i)?,
                text_at(d, area + u32_at(d, 0x10 + 8 * i)? as usize)?,
            ))
        })
        .collect()
}

/// A string table (`.sdb`, layouts `SpecdbStringsHeader` + `SpecdbStringOffset` + `SpecdbText`): `GTST`, u32
/// count, u32 1, u32 0; count x u32 text offsets from the text area at 0x10 + 4 x count. String id = index.
pub fn strings(d: &[u8]) -> Result<Vec<String>, Error> {
    if d.get(..4) != Some(b"GTST") {
        return Err(Error("not a GTST string table".into()));
    }
    let n = u32_at(d, 4)? as usize;
    let area = 0x10 + 4 * n;
    (0..n)
        .map(|i| text_at(d, area + u32_at(d, 0x10 + 4 * i)? as usize))
        .collect()
}

/// Opens SpecDB from a disc's files (every `.dbt` in the US folder, [`specdb`]).
pub fn open(files: &dyn DiscFiles) -> Result<Database, Error> {
    let dir = specdb(files)?;
    let mut tables = Vec::new();
    for p in files.paths() {
        let Some(name) = p.strip_prefix(dir.as_str()).and_then(|n| n.strip_suffix(".dbt")) else {
            continue;
        };
        let d = files
            .file(&p)
            .ok_or_else(|| Error(format!("{p}: listed but not readable")))?;
        tables.push((name.to_string(), vol_entry(&d)?));
    }
    if tables.is_empty() {
        return Err(Error(format!("{dir}: no tables on this disc")));
    }
    database(tables.iter().map(|(n, d)| (n.clone(), d.as_slice())))
}

/// A course's root structures: its course file (`crs/<name>` in GT4.VOL), 64 slot words at 0 with each section
/// running to the next higher offset; slot byte 0xDC is the RNW4 runway, whose offsets count from its own start
/// (`Rnw4Header` at 0).
pub fn course_roots(files: &dyn DiscFiles, inputs: &[String]) -> Result<Vec<title_disc::disc::Root>, Error> {
    let Some(name) = inputs.iter().find(|i| i.starts_with("crs/") && !i.contains('.')) else {
        return Ok(Vec::new());
    };
    let p = format!("GT4.VOL/{name}");
    let d = files
        .file(&p)
        .or_else(|| files.file(name))
        .ok_or_else(|| Error(format!("{p}: not in this image")))?;
    let b = vol_entry(&d)?;
    let words: Vec<u32> = (0..64).map(|k| u32_at(&b, 4 * k)).collect::<Result<_, _>>()?;
    let o = words[0xDC / 4] as usize;
    if o == 0 {
        return Ok(Vec::new());
    }
    let end = words[1..]
        .iter()
        .map(|w| *w as usize)
        .filter(|w| *w > o)
        .min()
        .unwrap_or(b.len());
    let file = b
        .get(o..end)
        .ok_or_else(|| Error(format!("{p}: runway {o:#x}..{end:#x} past the end")))?
        .to_vec();
    Ok(vec![title_disc::disc::Root {
        structure: "Rnw4Header".into(),
        file,
        at: 0,
    }])
}

#[cfg(test)]
mod tests;
