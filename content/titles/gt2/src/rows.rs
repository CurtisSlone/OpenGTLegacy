//! GT2's row source: the car database (`carparam/usa_gtmode_data.dat`, inflated) as rows for the generated fills.
//!
//! The container is `GTDT` (resident `80076C84` / `800769F8`): `GTDT`, u16 at +6 = twice the block count, then
//! per block {u32 offset, u32 size}. Block `i` holds whole records of [`BLOCKS`]`[i]` (the record sizes are the
//! layouts' own; `Rows::add` refuses a block that is not whole records). A car's own row is the `DbCar` whose id is
//! its packed code ([`car_key`]: `resident/80060834`).

use std::collections::BTreeMap;

use ovol::format::Error;
use title_disc::disc::DiscFiles;
use ovol::models::records::car::Description;
use ovol::models::records::gt2_rows::CarRows;
use ovol::models::records::paths::Sink;
use ovol::models::records::spec::CarSpec;
use ovol::models::records::value::Value;

use crate::layouts::{self, Ctx, DbCar, DbRacingModify, Rows};

/// The car database's blocks in order: the structure each holds (`8009210C`'s record sizes).
pub const BLOCKS: [&str; 31] = [
    "DbBrake",
    "DbBrakeController",
    "DbSteer",
    "DbChassis",
    "DbLightweight",
    "DbRacingModify",
    "DbEngine",
    "DbPortPolish",
    "DbEngineBalance",
    "DbDisplacement",
    "DbComputer",
    "DbNaTune",
    "DbTurboKit",
    "DbDrivetrain",
    "DbFlywheel",
    "DbClutch",
    "DbPropellerShaft",
    "DbGear",
    "DbSuspension",
    "DbIntercooler",
    "DbMuffler",
    "DbLsd",
    "DbTiresFront",
    "DbTiresRear",
    "DbTireSize",
    "DbTireCompound",
    "DbTireForceVol",
    "DbAsc",
    "DbTcs",
    "DbWheel",
    "DbCar",
];

fn u16_at(d: &[u8], o: usize) -> Result<usize, Error> {
    d.get(o..o + 2)
        .map(|b| usize::from(u16::from_le_bytes([b[0], b[1]])))
        .ok_or(Error("GTDT: short".into()))
}

fn u32_at(d: &[u8], o: usize) -> Result<usize, Error> {
    d.get(o..o + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
        .ok_or(Error("GTDT: short".into()))
}

/// A `GTDT` container's blocks.
pub fn gtdt(d: &[u8]) -> Result<Vec<&[u8]>, Error> {
    if d.get(..4) != Some(b"GTDT") {
        return Err(Error("not GTDT".into()));
    }
    let n = u16_at(d, 6)? / 2;
    (0..n)
        .map(|i| {
            let (off, len) = (u32_at(d, 8 + 8 * i)?, u32_at(d, 12 + 8 * i)?);
            d.get(off..off + len)
                .ok_or(Error(format!("GTDT block {i}: past the end")))
        })
        .collect()
}

/// The car database's rows, and its car rows by id.
pub struct Database {
    /// Every block's rows.
    pub rows: Rows,
    /// The `DbCar` rows by car id.
    pub cars: BTreeMap<u32, Vec<u8>>,
    /// The `DbRacingModify` rows in table order (their index is the key `DbCar` +14 links by).
    pub racing: Vec<Vec<u8>>,
    /// Every table typed (`gt2_rows::CarRows`, the classic adapter's rows): the shop reads these.
    pub typed: CarRows,
}

/// Reads the car database (`usa_gtmode_data.dat`, inflated).
pub fn database(d: &[u8]) -> Result<Database, Error> {
    from_blocks(&gtdt(d)?)
}

/// The car database from typed rows (an installed game's, or a mod's changed copy): each table written back to
/// GT2's bytes, which is its read's exact inverse, and read as the disc's are.
pub fn database_of(typed: &CarRows) -> Result<Database, Error> {
    let bytes = crate::classic_rows::car_rows_bytes(typed);
    from_blocks(&bytes.iter().map(Vec::as_slice).collect::<Vec<_>>())
}

/// A car's spec and description as an install fills them from its rows ([`fill_car`] and its price, or
/// [`fill_race_body`] for a race body). None: the car has no row and is no race body.
pub fn figures(db: &Database, code: &str) -> Result<Option<(CarSpec, Description)>, Error> {
    let (mut spec, mut description) = (CarSpec::default(), Description::default());
    match car_key(code).and_then(|k| db.cars.get(&k)) {
        Some(r) => {
            fill_car(db, code, &mut spec, &mut description)?;
            let head = DbCar::read(r).map_err(|e| Error(format!("{code}: {}", e.0)))?;
            description.price = u32::try_from(head.price).ok();
        }
        None => match race_body(db, code)? {
            Some(body) => drop(fill_race_body(db, &body, &mut spec, &mut description)?),
            None => return Ok(None),
        },
    }
    Ok(Some((spec, description)))
}

fn from_blocks(blocks: &[&[u8]]) -> Result<Database, Error> {
    if blocks.len() != BLOCKS.len() {
        return Err(Error(format!(
            "car database: {} blocks, not {}",
            blocks.len(),
            BLOCKS.len()
        )));
    }
    let mut rows = Rows::default();
    let mut cars = BTreeMap::new();
    for (b, name) in blocks.iter().zip(BLOCKS) {
        rows.add(name, name, b).map_err(|e| Error(format!("{name}: {}", e.0)))?;
    }
    let racing = blocks[5].chunks(DbRacingModify::SIZE).map(<[u8]>::to_vec).collect();
    for c in blocks[30].chunks(DbCar::SIZE) {
        let r = DbCar::read(c).map_err(|e| Error(e.0))?;
        cars.insert(r.id, c.to_vec());
    }
    let typed = crate::classic_rows::car_rows(blocks)?;
    Ok(Database {
        rows,
        cars,
        racing,
        typed,
    })
}

/// A 5-character car code packed into GT2's car id: each character's index in `-0123456789a..z`, 6 bits each,
/// first character highest (`resident/80060834`).
pub fn car_key(code: &str) -> Option<u32> {
    if code.len() != 5 {
        return None;
    }
    ovol::models::records::codes::pack_code(code)
}

/// A car id's 5-character code (the inverse of [`car_key`]).
pub fn car_code(key: u32) -> String {
    ovol::models::records::codes::code_text(key)
}

/// Fills a car's spec and description from its database row (`code`: its 5-character GT2 code). Returns the
/// title's own values (`title.<...>` paths).
pub fn fill_car(
    db: &Database,
    code: &str,
    spec: &mut CarSpec,
    description: &mut Description,
) -> Result<BTreeMap<String, Value>, Error> {
    let key = car_key(code).ok_or(Error(format!("{code:?}: not a car code")))?;
    let row = db.cars.get(&key).ok_or(Error(format!("{code}: no car database row")))?;
    let mut sink = Sink::car(spec, description);
    let mut ctx = Ctx {
        rows: &db.rows,
        sink: &mut sink,
    };
    layouts::fill("DbCar", row, "", &mut ctx)
        .ok_or(Error("no DbCar layout".into()))?
        .map_err(|e| Error(format!("{code}: {}", e.0)))?;
    Ok(std::mem::take(&mut sink.title))
}

/// A race body: a racing modification row naming the body's code, and its owner, the road car.
pub struct RaceBody {
    /// The racing modification row's index in its table.
    pub index: usize,
    /// Its bytes.
    pub row: Vec<u8>,
    /// The road car's code.
    pub road: String,
    /// The road car's `DbCar` row.
    pub road_row: Vec<u8>,
    /// The body's weight factor, percent (+12).
    pub mass_pct: u8,
    /// The body's roll inertia factor, percent (+13).
    pub roll_pct: u8,
}

/// The race body `code` is, if a `DbRacingModify` row names it as its body (`body_id`, +8) and its owner (+0) has a
/// `DbCar` row (ovl4 `gt_fit_part`, part 34: the shop fits the row and puts its body code at garage +0x8C; the car
/// and its physics stay the road car's with this row as its racing modification).
pub fn race_body(db: &Database, code: &str) -> Result<Option<RaceBody>, Error> {
    let Some(key) = car_key(code) else { return Ok(None) };
    for (index, row) in db.racing.iter().enumerate() {
        let r = DbRacingModify::read(row).map_err(|e| Error(format!("DbRacingModify {index}: {}", e.0)))?;
        if u32::try_from(r.body_id).ok() != Some(key) || r.owner == key {
            continue;
        }
        let Some(road_row) = db.cars.get(&r.owner) else {
            continue;
        };
        return Ok(Some(RaceBody {
            index,
            row: row.clone(),
            road: car_code(r.owner),
            road_row: road_row.clone(),
            mass_pct: r.mass_factor,
            roll_pct: r.roll_factor,
        }));
    }
    Ok(None)
}

/// The `DbCar` field linking the racing modification row (`part_racing_modify`, u16 at +14).
const PART_RACING_MODIFY: usize = 14;

/// Fills a race body's spec as its road car's with the body's racing modification fitted: the road car's row with
/// `part_racing_modify` pointing at the body's row, then the weight and roll inertia scaled by the body's factors
/// (resident `80077124`: `weight = (s16)(weight * pct / 100)`; roll inertia `x %`). Returns the road car's title
/// values (as its own fill gives them).
pub fn fill_race_body(
    db: &Database,
    body: &RaceBody,
    spec: &mut CarSpec,
    description: &mut Description,
) -> Result<BTreeMap<String, Value>, Error> {
    let mut row = body.road_row.clone();
    let index =
        u16::try_from(body.index).map_err(|_| Error(format!("racing modification {}: past u16", body.index)))?;
    row.get_mut(PART_RACING_MODIFY..PART_RACING_MODIFY + 2)
        .ok_or_else(|| Error("DbCar: short".into()))?
        .copy_from_slice(&index.to_le_bytes());
    let mut sink = Sink::car(spec, description);
    let mut ctx = Ctx {
        rows: &db.rows,
        sink: &mut sink,
    };
    layouts::fill("DbCar", &row, "", &mut ctx)
        .ok_or(Error("no DbCar layout".into()))?
        .map_err(|e| Error(format!("{}: {}", body.road, e.0)))?;
    let title = std::mem::take(&mut sink.title);
    drop(sink);
    let b = &mut spec.body;
    b.mass_kg = b.mass_kg.map(|m| (m * f64::from(body.mass_pct) / 100.0).trunc());
    b.inertia.roll_kgm2 = b.inertia.roll_kgm2.map(|r| r * f64::from(body.roll_pct) / 100.0);
    Ok(title)
}

/// The car database's disc path.
pub const CARDB: &str = "carparam/usa_gtmode_data.dat.gz";

pub use crate::gz::gunzip;

/// Opens the car database from a disc's files.
pub fn open(files: &dyn DiscFiles) -> Result<Database, Error> {
    let gz = files
        .file(CARDB)
        .ok_or_else(|| Error(format!("{CARDB}: not in this image")))?;
    database(&gunzip(&gz)?)
}

/// The stem hash GT2 finds a course's `.crsinfo` row by (resident `80082F14`: `h = rotl32(h, 6) + c` over the
/// `/crsobj` stem's bytes); ovl0 `80060DC4` searches the table's entry +4 for it.
pub fn crs_hash(stem: &str) -> u32 {
    ovol::models::records::codes::course_key(stem)
}

/// A course's root structures in its own files: the `.tro` header (gunzipped), and its `.crsinfo` row, found as the
/// race does by the stem hash, in the `.crsinfo` of the disc the files come from.
/// A course whose stem the table does not hold (the port's own built courses) gets no `.crsinfo` root: the stock
/// game would fall back to row 0, so there is no disc row to fill from.
pub fn course_roots(files: &dyn DiscFiles, inputs: &[String]) -> Result<Vec<title_disc::disc::Root>, Error> {
    let mut out = Vec::new();
    let Some(p) = inputs.iter().find(|i| i.starts_with("crsobj/") && i.ends_with(".tro")) else {
        return Ok(out);
    };
    // The race build loads `crsobj/<name>.tro`; the disc's crsobj item stores it gzipped as `<name>.tro.gz`.
    let d = files.file(p).or_else(|| files.file(&format!("{p}.gz")));
    let d = d.ok_or_else(|| Error(format!("{p}: not in this image")))?;
    let file = if d.starts_with(&[0x1F, 0x8B]) { gunzip(&d)? } else { d };
    out.push(title_disc::disc::Root {
        structure: "TroHeader".into(),
        file,
        at: 0,
    });
    let stem = p.trim_start_matches("crsobj/").trim_end_matches(".tro");
    let Some(ci) = files.paths().into_iter().find(|q| q.ends_with(".crsinfo")) else {
        return Err(Error(".crsinfo: not in this image".into()));
    };
    let d = files
        .file(&ci)
        .ok_or_else(|| Error(format!("{ci}: listed but not readable")))?;
    let count = u16_at(&d, 6)?;
    let h = crs_hash(stem) as usize;
    for k in 0..count {
        if u32_at(&d, 8 + 24 * k + 4)? == h {
            out.push(title_disc::disc::Root {
                structure: "CrsinfoEntry".into(),
                file: d,
                at: 8 + 24 * k,
            });
            break;
        }
    }
    Ok(out)
}
