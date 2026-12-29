//! GT4's data records from the disc: each car file's `Car` filled from its SpecDB rows (the generated
//! fills, [`rows::fill_car`](crate::rows::fill_car) with the rows it read tracked), its `Origin`, and the volume's
//! `Catalog` from the built cars. The drawing data (`Car::visual`) is step 4's: a car built here has an empty
//! visual.
//!
//! A car is a file `GT4.VOL/car/lod/<code>` (no extension; 807 on the NTSC-U disc). Its SpecDB row:
//! the `GENERIC_CAR` row labeled `<code>`, else the `VARIATIONamerican` rows whose
//! model code (a string id into `american_StrDB.sdb`) is `<code>` give a variation id, the `CAR_VARIATION_american`
//! row pointing at it gives the label, and the `GENERIC_CAR` row of that label is the car's. Its US English name is
//! `CAR_NAME_american` (same label) +0, a string id. A car file with no such row (85) is no car of GT4's list; the
//! installer presents it as the car GT4's insert facts name (`assets/insert/gt4.yaml` `data_from`; found
//! by [`same_body`]: description, spec and rows), else builds it with what the disc gives without SpecDB: its ID
//! and origin (the file marks it "not in game").

use std::collections::{BTreeMap, BTreeSet};

use ovol::format::{Error, sha256};
use ovol::insert::Decided;
use title_disc::disc::DiscFiles;
use ovol::models::records::car::{Car, CarFacts, CarKind, Description, MeshSet, Visual};
use ovol::models::records::catalog::{CarLine, Catalog, Region, SourceFacts};
use ovol::models::records::mesh::Positions;
use ovol::models::records::model::RowRef;
use ovol::models::records::origin::{Found, Input, Origin, Step, Tool};
use ovol::models::records::paths::Sink;
use ovol::models::records::spec::CarSpec;
use ovol::models::records::value::Value;

use crate::layouts::{self, Fill, FillError, Rows, TABLES};
use crate::rows::{self, Database};
use crate::vol::Gt4Disc;

/// The car files' folder.
pub const CAR_LOD: &str = "GT4.VOL/car/lod/";
/// The tool that makes the data records, as their origin names it.
pub const TOOL: &str = "ovol-install gt4data";
/// Its version: another version makes the records stale. 2: car files with no SpecDB row presented as the linked
/// car with the same body. 3: makers (maker ids, [`maker_of`]; the family's for a car with no row and no stand-in).
/// 4: the wheels placed as GT4 places them (`crate::draw::wheels`). 5: the insertion file applied last (the
/// stand-ins and two makers from GT4's insert facts, no family maker); a TIRESIZE rim below 61 read as whole
/// inches ([`rim_inches`]). 6: maker id 24 (MG TF, MGF) is `mg-rover`, one MG dealer (was
/// `mg-mini`). 7: the cars' drawing facts (`Car.draw`: the GS state of every batch drawn, part roles, the
/// light-shadow hull, sheen and mask passes, the wheel inputs and the LOD switches). 8: the spec fixes:
/// the stock LSD rows into `spec.diffs`, the stock TURBINEKIT row into `spec.engine.turbo`,
/// `description.kind` Race for `GENERIC_CAR` category 1, the stock box's gear count in `Car.facts`.
/// 9: the course's time of day (`Course.time`, from `Env0`'s car light 0 and flags).
/// 10: the course look (`Course.look`: each material's light, the visibility lists, the lamp glows; the
/// backdrop, after-cars set and billboards as resident groups).
/// 11 (CARLIGHT2): the cars' lighting materials (`Car.paint_lighting` from the body `MDLS` +0x40 table, each lit
/// material's `gs.material` the entry most of its lit triangles name).
/// 12: the course draw facts: coplanar layers of the course model's faces (`Cell.draw`,
/// ovol `layers`).
/// 13: each course material's wrap from its texture's GS CLAMP register (COURSEWRAP; 0 and 3 repeat).
/// 14: course faces culled as GT4's programs cull their shapes (GT4CULL): the faces of a shape drawn with one face
/// culled on single-sided material copies (`#C`), the rest two sided.
/// 15: each road triangle's shade (`Physics.road_shade`, SHADEDATA: the `RNW4` vertices' sun and sky bytes +0x0E,
/// +0x0F) and the course's shade levels (`Course.sky_light`, `Env0` +0xAB0..+0xACC and the car ambient +0xEF0).
/// 16: the engine sound sets as `EngineSound` records in `sound.ovf` (CARSOUND) and each car's `engine_sound`
/// naming its set (`SpecdbEngine.sound`; a stand-in car keeps its linked car's).
/// 17: the snow courses (SNOWFX, `Physics.snow`: SpecDB `COURSE` +0x10 course type 3).
/// 18: each car's `tuning`, GT2's 50 shop items as generated part options,
/// written when the installer finds a GT2 install, else None (a car with no spec of its own stays None).
/// 19: the events, licenses and awards as `Event`, `License` and `Award` records in `career.ovf` (`crate::career`);
/// the wheel faces of 77 cars drawn with the face picture, not the barrel's shading strip
/// (`draw::view`).
/// 20: each course section's plane through GT4's stored cross-section, not square to the way to the next section's
/// point (`crate::course::physics::sections`): the planes' normals and the sections of the
/// triangles and walls.
/// 21: each course's finished racing lines (`RaceLines`, `systems/course`'s rules).
/// 22: the walls' feet on the road beside them (`Physics::seat_walls`).
/// Each car material's wrap from its texture's GS CLAMP register, as the courses' (a body half that repeats one picture).
/// 23: the rims' and the tires' own lighting materials follow the body's in `Car.paint_lighting`, and their materials name
/// those; before, they named the body's by the same number (tires as bright as the paint).
pub const VERSION: u32 = 23;

/// SpecDB `COURSE` +0x10: the course type (layout `SpecdbCourse.course_type`; RaceSpec__getCourseType).
pub const COURSE_TYPE_AT: usize = 0x10;
/// The snow course type (`nursnow`, `icerace` and their `r_` forms on the NTSC-U disc).
pub const COURSE_TYPE_SNOW: u8 = 3;

/// The title value holding a car's engine sound number (layout `SpecdbEngine.json`).
pub const SOUND_SET_TITLE: &str = "gt4.specdb.specdb_engine.sound";

/// The engine sound set a car's title values name (None: no SpecDB engine row).
pub fn sound_set(title: &BTreeMap<String, Value>) -> Option<u32> {
    match title.get(SOUND_SET_TITLE) {
        Some(Value::Int(n)) => u32::try_from(*n).ok(),
        _ => None,
    }
}

/// SpecDB with the label and string tables the car lookup needs.
pub struct Specdb {
    /// The disc's SpecDB folder ([`rows::specdb`]).
    pub dir: String,
    /// The rows of every table a layout names.
    pub db: Database,
    /// `GENERIC_CAR` row by label.
    pub generic: BTreeMap<String, u32>,
    /// A car file's code -> its `GENERIC_CAR` label, through VARIATION and CAR_VARIATION.
    pub by_model: BTreeMap<String, String>,
    /// US English names by label (`CAR_NAME_american` +0).
    pub names: BTreeMap<String, String>,
    /// A `GENERIC_CAR` label's variation id (its first `CAR_VARIATION_american` row, +0).
    pub variation_of: BTreeMap<String, u32>,
    /// The `VARIATIONamerican` rows by variation id, in the file's order: (color order +4, color name +12).
    pub colors: BTreeMap<u32, Vec<(u32, String)>>,
    /// Each course's type by its `COURSE` label (the course code): +0x10, getCourseType (0 tarmac, 1 wet, 2 dirt,
    /// 3 snow; layout `SpecdbCourse.course_type`).
    pub course_types: BTreeMap<String, u8>,
}

/// File `name` of the SpecDB folder `dir` ([`rows::specdb`]).
fn file(files: &dyn DiscFiles, dir: &str, name: &str) -> Result<Vec<u8>, Error> {
    let p = format!("{dir}{name}");
    rows::vol_entry(&files.file(&p).ok_or_else(|| Error(format!("{p}: not in this image")))?)
}

fn u32_at(b: &[u8], o: usize) -> Result<u32, Error> {
    b.get(o..o + 4)
        .map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]))
        .ok_or_else(|| Error(format!("row: offset {o} past its end")))
}

/// The rows of a table in the SpecDB folder `dir` with their labels: (row id, label, row bytes). Rows a label file does
/// not name get "".
pub(crate) fn labeled(files: &dyn DiscFiles, dir: &str, table: &str) -> Result<Vec<(u32, String, Vec<u8>)>, Error> {
    let labels: BTreeMap<u32, String> = rows::labels(&file(files, dir, &format!("{table}.idi"))?)
        .map_err(|e| Error(format!("{table}.idi: {}", e.0)))?
        .into_iter()
        .collect();
    let rows = rows::gtdb(&file(files, dir, &format!("{table}.dbt"))?).map_err(|e| Error(format!("{table}: {}", e.0)))?;
    Ok(rows
        .into_iter()
        .map(|(id, r)| (id, labels.get(&id).cloned().unwrap_or_default(), r))
        .collect())
}

impl Specdb {
    /// Reads SpecDB, its car labels and US English strings from a disc's files.
    pub fn open(files: &dyn DiscFiles) -> Result<Specdb, Error> {
        let db = rows::open(files)?;
        let dir = &rows::specdb(files)?;
        let strs = rows::strings(&file(files, dir, "american_StrDB.sdb")?)
            .map_err(|e| Error(format!("american_StrDB.sdb: {}", e.0)))?;
        let s = |id: u32| strs.get(id as usize).cloned();
        let generic: BTreeMap<String, u32> = labeled(files, dir, "GENERIC_CAR")?
            .into_iter()
            .map(|(id, l, _)| (l, id))
            .filter(|x| !x.0.is_empty())
            .collect();
        let mut model_vid: BTreeMap<String, u32> = BTreeMap::new();
        let mut colors: BTreeMap<u32, Vec<(u32, String)>> = BTreeMap::new();
        for (id, _, r) in rows::gtdb(&file(files, dir, "VARIATIONamerican.dbt")?)
            .map_err(|e| Error(format!("VARIATIONamerican: {}", e.0)))?
            .into_iter()
            .map(|(id, r)| (id, (), r))
        {
            if let Some(code) = s(u32_at(&r, 0)?) {
                model_vid.entry(code).or_insert(id);
            }
            colors
                .entry(id)
                .or_default()
                .push((u32_at(&r, 4)?, s(u32_at(&r, 12)?).unwrap_or_default()));
        }
        let mut vid_label: BTreeMap<u32, String> = BTreeMap::new();
        let mut variation_of: BTreeMap<String, u32> = BTreeMap::new();
        for (_, label, r) in labeled(files, dir, "CAR_VARIATION_american")? {
            variation_of.entry(label.clone()).or_insert(u32_at(&r, 0)?);
            vid_label.entry(u32_at(&r, 0)?).or_insert(label);
        }
        let by_model = model_vid
            .into_iter()
            .filter_map(|(code, vid)| Some((code, vid_label.get(&vid)?.clone())))
            .collect();
        let mut names = BTreeMap::new();
        for (_, label, r) in labeled(files, dir, "CAR_NAME_american")? {
            if let Some(n) = s(u32_at(&r, 0)?) {
                names.insert(label, n.trim().to_string());
            }
        }
        let mut course_types = BTreeMap::new();
        for (_, label, r) in labeled(files, dir, "COURSE")? {
            let t = r
                .get(COURSE_TYPE_AT)
                .copied()
                .ok_or_else(|| Error(format!("COURSE {label}: row shorter than its course type")))?;
            if !label.is_empty() {
                course_types.insert(label, t);
            }
        }
        Ok(Specdb {
            dir: dir.clone(),
            db,
            generic,
            by_model,
            names,
            variation_of,
            colors,
            course_types,
        })
    }

    /// Course `code`'s loose ground is snow: its `COURSE` row's type is [`COURSE_TYPE_SNOW`] (GT4 swaps its smoke
    /// table's dirt row for the snow row there, SetupEffectParameters; `Physics::snow`).
    pub fn is_snow(&self, code: &str) -> bool {
        self.course_types.get(code) == Some(&COURSE_TYPE_SNOW)
    }

    /// What car `code`'s drawing reads from SpecDB: the
    /// axles from its stock CHASSIS (wheelbase +4), RACINGMODIFY (tracks +2, +4, insets +19, +20) and FRONTTIRE /
    /// REARTIRE sizes (TIRESIZE: aspect / 5 +0, rim x 10 in +2, width / 5 mm +3), each picked by `DEFAULT_PARTS`
    /// (kinds 5, 6, 24, 25 at 8 x kind); its stock ride heights ([`Specdb::ride_heights`]); and its colors. None of
    /// them when the car has no row.
    pub fn draw_rows(&self, code: &str) -> crate::draw::car::CarRows {
        let mut out = crate::draw::car::CarRows::default();
        let Some((id, label)) = self.row_of(code) else {
            return out;
        };
        if let Some(c) = self.variation_of.get(&label).and_then(|v| self.colors.get(v)) {
            out.colors = c.clone();
        }
        out.axles = self.axles(id);
        out.ride = self.ride_heights(code);
        out
    }

    /// The axles of `GENERIC_CAR` row `id` (see [`Specdb::draw_rows`]).
    fn axles(&self, id: u32) -> Option<(crate::draw::view::Axle, crate::draw::view::Axle)> {
        let rows = &self.db.rows;
        let row = |t: &str, id: u32| rows.get(t, i64::from(id));
        let part = |k: usize| {
            let g = row("GENERIC_CAR", id)?;
            let dp = row("DEFAULT_PARTS", u32_at(g, 0).ok()?)?;
            u32_at(dp, 8 * k).ok().filter(|&r| r != u32::MAX)
        };
        let u16_of = |b: &[u8], o: usize| b.get(o..o + 2).map(|x| u16::from_le_bytes([x[0], x[1]]));
        let wb = f32::from(u16_of(row("CHASSIS", part(5)?)?, 4)?) / 1000.0;
        let rm = row("RACINGMODIFY", part(6)?)?;
        let track = [u16_of(rm, 2)?, u16_of(rm, 4)?];
        // the hub's inset per side, s8 mm (half track = (track - 2 inset) / 2)
        let inset = [rm.get(19).copied()?, rm.get(20).copied()?].map(|b| f32::from(i8::from_le_bytes([b])) / 1000.0);
        let axle = |k: usize| -> Option<crate::draw::view::Axle> {
            let tire = row(
                if k == 0 { "FRONTTIRE" } else { "REARTIRE" },
                part(if k == 0 { 24 } else { 25 })?,
            )?;
            let t = row("TIRESIZE", u32_at(tire, 0).ok()?)?;
            let (aspect, rim, width) = (*t.first()?, *t.get(2)?, *t.get(3)?);
            let width = f32::from(width) * 5.0 / 1000.0;
            let rim = rim_inches(rim) * 0.0254 / 2.0;
            Some(crate::draw::view::Axle {
                z: if k == 0 { -wb / 2.0 } else { wb / 2.0 },
                x: f32::from(track[k]) / 2000.0,
                inset: inset[k],
                radius: rim + width * f32::from(aspect) * 5.0 / 100.0,
                rim_radius: rim,
                width,
            })
        };
        Some((axle(0)?, axle(1)?))
    }

    /// The stock ride heights (front, rear; meters) of a car file's `GENERIC_CAR` row: SUSPENSION (table 3,
    /// DEFAULT_PARTS kind 2) +4 and +10, the default of each axle's (min, max, default) u16 mm triple: the
    /// body's lift over the ground ([`crate::draw::wheels`]).
    pub fn ride_heights(&self, code: &str) -> Option<[f32; 2]> {
        let (id, _) = self.row_of(code)?;
        let rows = &self.db.rows;
        let row = |t: &str, id: u32| rows.get(t, i64::from(id));
        let g = row("GENERIC_CAR", id)?;
        let dp = row("DEFAULT_PARTS", u32_at(g, 0).ok()?)?;
        let su = row("SUSPENSION", u32_at(dp, 8 * 2).ok().filter(|&r| r != u32::MAX)?)?;
        let mm = |o: usize| {
            su.get(o..o + 2)
                .map(|x| f32::from(u16::from_le_bytes([x[0], x[1]])) / 1000.0)
        };
        Some([mm(4)?, mm(10)?])
    }

    /// A car file's `GENERIC_CAR` (row id, label), if it has one.
    pub fn row_of(&self, code: &str) -> Option<(u32, String)> {
        let label = if self.generic.contains_key(code) {
            code.to_string()
        } else {
            self.by_model.get(code)?.clone()
        };
        Some((*self.generic.get(&label)?, label))
    }
}

/// A TIRESIZE rim byte (+2) in inches: tenths of an inch, but a byte below 61 is whole inches (the game's tire
/// setup at `0034BA30`, `rimCode < 61`). Only the
/// 1886 carriages' rows use whole inches on the NTSC-U disc (`benz0001` 26 / 41, `dmlr0001` 34 / 45, front / rear).
pub fn rim_inches(raw: u8) -> f32 {
    if raw < 61 {
        f32::from(raw)
    } else {
        f32::from(raw) / 10.0
    }
}

/// The layout's linear rim (`raw x 0.00254` m, the generated fill) as the game reads it ([`rim_inches`]).
fn rim_m_as_game(m: f64) -> f64 {
    let raw = (m / 0.00254).round();
    if raw < 61.0 { m * 10.0 } else { m }
}

/// The car files' codes, sorted (`GT4.VOL/car/lod/<code>`, no extension).
pub fn car_codes(gt4: &Gt4Disc) -> Vec<String> {
    gt4.members
        .keys()
        .filter_map(|p| p.strip_prefix(CAR_LOD))
        .filter(|n| !n.contains('/') && !n.contains('.'))
        .map(String::from)
        .collect()
}

/// A car's content ID: `gt4-<code>`, lowercase, every other character `-` (`vw__0001` -> `gt4-vw--0001`).
pub fn car_id(code: &str) -> String {
    let n: String = code
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    format!("gt4-{}", n.trim_matches('-'))
}

/// A fill that notes every row it reads: (table, key) -> the row's bytes.
struct Tracked<'a, 'b> {
    rows: &'a Rows,
    sink: &'a mut Sink<'b>,
    read: BTreeMap<(String, i64), Vec<u8>>,
}

impl Fill for Tracked<'_, '_> {
    fn row(&mut self, table: &str, key: i64) -> Result<Option<Vec<u8>>, FillError> {
        let r = self.rows.get(table, key).map(<[u8]>::to_vec);
        if let Some(b) = &r {
            self.read.insert((table.to_string(), key), b.clone());
        }
        Ok(r)
    }
    fn set(&mut self, path: &str, v: Value) -> Result<(), FillError> {
        self.sink
            .set(path, v)
            .map_err(|e| FillError(format!("{path}: {}", e.0)))
    }
}

/// A car built from the disc.
pub struct BuiltCar {
    /// The car file's code.
    pub code: String,
    /// Its `GENERIC_CAR` row (None: no SpecDB row).
    pub row: Option<u32>,
    /// The record (visual empty: step 4).
    pub car: Car,
    /// Its origin.
    pub origin: Origin,
    /// The title's own values the fill gave (`title.gt4...`).
    pub title: BTreeMap<String, Value>,
}

/// A drawn car's level 0 body box: the min and max corner over the body instances of level 0 (the shadow, which
/// has no level, and the wheels' parts left out), meters, in the car frame. None: no
/// vertex.
pub fn lod0_box(v: &Visual) -> Option<[[f64; 3]; 2]> {
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    let mut any = false;
    let wheel_parts: Vec<u32> = v.wheels.iter().flat_map(|w| w.parts.iter().copied()).collect();
    for (_, inst) in v
        .body
        .parts
        .iter()
        .enumerate()
        .filter(|(n, i)| i.lod == Some(0) && !u32::try_from(*n).is_ok_and(|n| wheel_parts.contains(&n)))
    {
        let Some(m) = v.body.meshes.get(inst.mesh as usize) else {
            continue;
        };
        let mut add = |p: [f64; 3]| {
            let l = &inst.linear;
            for a in 0..3 {
                let w =
                    inst.origin[a] + f64::from(l[0][a]) * p[0] + f64::from(l[1][a]) * p[1] + f64::from(l[2][a]) * p[2];
                lo[a] = lo[a].min(w);
                hi[a] = hi[a].max(w);
            }
            any = true;
        };
        match &m.positions {
            Positions::F32(ps) => ps.iter().for_each(|p| add(p.map(f64::from))),
            Positions::Q16 { offset, scale, data } => data
                .iter()
                .for_each(|q| add([0, 1, 2].map(|a| f64::from(offset[a]) + f64::from(scale[a]) * f64::from(q[a])))),
        }
    }
    any.then_some([lo, hi])
}

/// The tolerance two boxes are the same body within, meters (1.5 mm).
pub const SAME_BODY_M: f64 = 0.0015;

/// GT4's makers as the installer names them, from the `game` volume: the maker id (`GENERIC_CAR` +15) to its
/// maker id (the makers' `gt4` codes; 0 (`-`, the
/// two Alpines and `org-0002`), 1 (not in the list) and 21 (`manufacturer`) have none), and the makers no GT4
/// maker id names, by how a car's US English name starts (lowercase; `assets/insert/gt4.yaml` `maker_spellings`).
#[derive(Clone, Debug, Default)]
pub struct MakerIds {
    /// The maker id of each GT4 id.
    pub by_id: BTreeMap<u8, String>,
    /// (the spelling, lowercase; the maker id), in file order.
    pub spellings: Vec<(String, String)>,
}

impl MakerIds {
    /// From what the installers take from the `game` volume.
    pub fn of(decided: &Decided) -> MakerIds {
        let by_id = decided.makers.makers.iter().filter_map(|m| Some((m.gt4?, m.id.clone()))).collect();
        MakerIds { by_id, spellings: decided.spellings("gt4") }
    }
}

/// The `GENERIC_CAR` maker value the fill gave (`title.gt4.specdb.specdb_generic_car.maker`).
const MAKER_PATH: &str = "gt4.specdb.specdb_generic_car.maker";

/// A car's maker (a maker id): its `GENERIC_CAR` maker id through `makers`; for an unmapped id, a makers its US
/// English name starts with (the ids `makers` has in words, then its spellings). None: neither.
pub fn maker_of(title: &BTreeMap<String, Value>, name: Option<&str>, makers: &MakerIds) -> Option<String> {
    let by_id = match title.get(MAKER_PATH) {
        Some(Value::Int(i)) => u8::try_from(*i).ok().and_then(|i| makers.by_id.get(&i)),
        _ => None,
    };
    if let Some(m) = by_id {
        return Some(m.clone());
    }
    let name = format!("{} ", name?.trim().to_lowercase());
    makers
        .by_id
        .values()
        .map(|m| (m.replace('-', " "), m.as_str()))
        .chain(makers.spellings.iter().map(|(s, m)| (s.clone(), m.as_str())))
        .filter(|(s, _)| name.starts_with(&format!("{s} ")))
        .max_by_key(|(s, _)| s.len())
        .map(|(_, m)| m.to_string())
}

/// The `GENERIC_CAR` category the fill gave (`title.gt4.specdb.specdb_generic_car.category`).
const CATEGORY_PATH: &str = "gt4.specdb.specdb_generic_car.category";

/// A car's kind from its `GENERIC_CAR` category (+17): 1 is a race car.
/// None for every other category: 0 is GT4's road car, but 2, 3 and 100 and up
/// ("special") are not traced, so the record keeps no kind for them and the presenter's road default applies.
pub fn kind_of(title: &BTreeMap<String, Value>) -> Option<CarKind> {
    match title.get(CATEGORY_PATH) {
        Some(Value::Int(1)) => Some(CarKind::Race),
        _ => None,
    }
}

/// A car code's maker part and number (`mazd0014` -> (`mazd`, 14)).
fn code_parts(code: &str) -> (&str, Option<u32>) {
    let cut = code.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    (&code[..cut], code[cut..].parse().ok())
}

/// The car a car file with no SpecDB row is presented as (`standin::same_body`): among the
/// `linked` cars (code, level 0 box) whose box size (length, width, height) is `own`'s within [`SAME_BODY_M`], the
/// same maker's first, then the nearest number, then the code. None: no linked car has the body.
pub fn same_body<'a>(code: &str, own: &[[f64; 3]; 2], linked: &'a [(String, [[f64; 3]; 2])]) -> Option<&'a str> {
    let size = |b: &[[f64; 3]; 2]| [0, 1, 2].map(|a| b[1][a] - b[0][a]);
    let mine = size(own);
    let same = |b: &[[f64; 3]; 2]| size(b).iter().zip(mine).all(|(x, y)| (x - y).abs() <= SAME_BODY_M);
    let (maker, n) = code_parts(code);
    linked
        .iter()
        .filter(|(c, b)| c != code && same(b))
        .map(|(c, _)| c.as_str())
        .min_by_key(|c| {
            let (m, k) = code_parts(c);
            (m != maker, k.zip(n).map_or(u32::MAX, |(a, b)| a.abs_diff(b)), *c)
        })
}

/// An empty visual (the drawing data is step 4's).
pub fn no_visual() -> Visual {
    Visual {
        lods: Vec::new(),
        body: MeshSet::default(),
        paints: Vec::new(),
        wheels: Vec::new(),
        lights: Vec::new(),
        night: None,
        placement: None,
    }
}

/// Builds car `code` from the disc's SpecDB; `disc` is the disc identity, `makers` name the makers.
pub fn car(sdb: &Specdb, disc: &str, code: &str, makers: &MakerIds) -> Result<BuiltCar, Error> {
    let (mut spec, mut description) = (CarSpec::default(), Description::default());
    let mut inputs = vec![format!("{CAR_LOD}{code}")];
    let mut refs = Vec::new();
    let mut title = BTreeMap::new();
    let mut facts = None;
    let found = sdb.row_of(code);
    if let Some((id, label)) = &found {
        let structure = TABLES
            .iter()
            .find(|(t, _)| *t == "GENERIC_CAR")
            .map(|x| x.1)
            .ok_or_else(|| Error("no layout names GENERIC_CAR".into()))?;
        let row = sdb
            .db
            .rows
            .get("GENERIC_CAR", i64::from(*id))
            .ok_or_else(|| Error(format!("GENERIC_CAR row {id}: none")))?
            .to_vec();
        let mut sink = Sink::car(&mut spec, &mut description);
        let mut ctx = Tracked {
            rows: &sdb.db.rows,
            sink: &mut sink,
            read: BTreeMap::new(),
        };
        ctx.read.insert(("GENERIC_CAR".into(), i64::from(*id)), row.clone());
        layouts::fill(structure, &row, "", &mut ctx)
            .ok_or_else(|| Error(format!("no {structure} layout")))?
            .map_err(|e| Error(format!("{code}: {}", e.0)))?;
        let read = std::mem::take(&mut ctx.read);
        title = std::mem::take(&mut sink.title);
        let f = std::mem::take(&mut sink.facts);
        drop(sink);
        facts = (f != CarFacts::default()).then_some(f);
        if let Some(k) = kind_of(&title) {
            description.kind = Some(k);
        }
        for t in &mut spec.tires {
            t.size.rim_m = t.size.rim_m.map(rim_m_as_game);
        }
        let tables: BTreeSet<&str> = read.keys().map(|k| k.0.as_str()).collect();
        inputs.extend(tables.iter().map(|t| format!("{}{t}.dbt", sdb.dir)));
        for ((table, key), b) in &read {
            refs.push(RowRef {
                file: format!("{}{table}.dbt", sdb.dir),
                table: table.clone(),
                row: u32::try_from(*key).ok(),
                sha: Some(sha256(b)),
            });
        }
        let name = sdb.names.get(label).filter(|n| !n.is_empty());
        if let Some(n) = name {
            description.names = vec![("en-US".into(), n.clone())];
        }
        description.maker = maker_of(&title, name.map(String::as_str), makers);
    }
    let origin = Origin {
        made_by: vec![Step {
            tool: Tool {
                name: TOOL.into(),
                version: Some(VERSION),
            },
            settings: Vec::new(),
        }],
        inputs: inputs.into_iter().map(|name| Input { name, sha: None }).collect(),
        parts: Vec::new(),
        found_on: vec![Found {
            disc: disc.into(),
            code: code.into(),
        }],
    };
    let car = Car {
        id: car_id(code),
        description,
        spec,
        rows: refs,
        tuning: None,
        engine_sound: None,
        visual: no_visual(),
        paint_lighting: None,
        draw: None,
        facts,
        paint_swatches: None,
    };
    Ok(BuiltCar {
        code: code.into(),
        row: found.map(|x| x.0),
        car,
        origin,
        title,
    })
}

/// The volume's catalog from built cars (courses: none built yet), sorted by content ID.
pub fn catalog(cars: &[&Car], disc: &str) -> Catalog {
    let region = Region::of_serial(disc.split('#').next().unwrap_or(disc));
    let mut lines: Vec<CarLine> = cars
        .iter()
        .map(|c| CarLine {
            id: c.id.clone(),
            description: c.description.clone(),
            power_w: c.spec.engine.rated.power_w,
            torque_nm: c.spec.engine.rated.torque_nm,
            mass_kg: c.spec.body.mass_kg,
            length_m: c.spec.body.length_m,
            displacement_cc: c.spec.engine.rated.displacement_cc,
            layout: c.spec.drivetrain.layout,
            source: SourceFacts {
                edition_of: c.id.split_once('~').map(|x| x.0.to_string()),
                region,
            },
        })
        .collect();
    lines.sort_by(|a, b| a.id.cmp(&b.id));
    Catalog {
        cars: lines,
        courses: Vec::new(),
    }
}

#[cfg(test)]
mod tests;
