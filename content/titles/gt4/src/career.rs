//! GT4's events, missions and licenses as the generic career records, written by the installer
//! as `career.ovf` ([`crate::install`]). Cars and courses are content IDs.
//!
//! Where the facts are:
//!
//! * a race: SpecDB `RACE` (layout `SpecdbRace`), its opponents `specdb/GT4_US2560/RACES/<table><row>` (`ENEMY_CARS`
//!   rows), its permitted cars `ALLOW_ENTRY` (the `RACE` row's second reference, table 45: 244 of the 256 rows that
//!   have it name the `ALLOW_ENTRY` row labeled for their own event, the rest another event's list);
//! * which races make an event, and the hall: `gtmode.adc` `EventData` ([`crate::adhoc`]);
//! * prize cars, the cars of the license tests and missions: `US_carlist.adc` `PresentData`, `LicenseCarData`;
//! * names: `rtext.rt2` pages `EventName`, `MissionName`, `LicenseName`.
//!
//! The entry rules' codes are what `gtmode.adc` `getViolatedRegulatoin` tests them for: drivetrain 1 FR, 2 FF, 3 4WD,
//! 4 MR, 5 RR; aspiration 1 NA, 2 turbo, 3 supercharger; car type 1 road, 2 race, 3 open; tire 1 up to normal (tire
//! kind 2), 2 up to sports (kind 5), 3 dirt, 4 snow; power is a least value, weight and length are greatest values.
//! Countries: `MRaceData::getNeedCountry` (1 JP, 2 US, 3 GB, 4 IT, 5 FR, 6 DE, 7 all of Europe).
//!
//! How events become records:
//!
//! * a championship (`pr_tuning_0500`: rows `0501`..`0505`): one [`Event`] of kind `Series`; every row of one has
//!   the same prizes, rules and entry pool (checked);
//! * any other event is a set of races entered one at a time: one [`Event`] per race, and the prize car for winning
//!   the whole set an [`Award`] whose condition lists them. A set of one race pays its car itself.
//! * a mission or coffee break: an [`Event`] of kind `Challenge`; a license test: kind `LicenseTest`.
//!
//! Not mapped: the course events (free run, family cup, practice, photo drive), Arcade's five rows and the rows no
//! script names.

use std::collections::{BTreeMap, BTreeSet};

use ovol::format::Error;
use title_disc::disc::DiscFiles;
use ovol::models::records::event::{Award, Event, EventKind, License, Param, Prize, Race, Rewards};
use ovol::models::records::model::{Names, RowRef};
use ovol::models::records::value::Value;

use crate::adhoc::{self, Const};
use crate::data::{self, Specdb};
use crate::names;
use crate::rows;
use crate::vol::Gt4Disc;

/// The script with the halls' event lists.
pub const GTMODE: &str = "GT4.VOL/projects/gtmode/gtmode.adc";
/// The script with the prize cars and the cars given in tests and missions (the NTSC-U disc's).
pub const CARLIST: &str = "GT4.VOL/projects/gtmode/US_carlist.adc";
/// Credits per stored prize unit (CORE `0x4475A8`).
pub const CREDIT_SCALE: i64 = 100;
/// Championship points by place (CORE, the bytes after the `RACES` path format).
pub const POINTS: [u32; 6] = [10, 6, 4, 3, 2, 1];
/// The licenses, lowest first: level, code, the `LicenseName` text's key.
pub const LICENSES: [(&str, &str); 5] = [("B", "l0b"), ("A", "l0a"), ("IB", "lib"), ("IA", "lia"), ("S", "l0s")];
/// The race that opens the Extreme hall when won (`canEntryExtreme`); it needs every other Beginner and
/// Professional event won (`canEntryGTWorldChamp`).
pub const WORLD: &str = "pr_gtworld_1000";
/// The share of the game done that opens the Endurance hall, percent (`canEntryEndurance`: 250 of 1000).
pub const ENDURANCE_SHARE_PCT: i64 = 25;
/// The SpecDB tables read.
const TABLES: [&str; 6] = ["RACE", "COURSE", "GENERIC_CAR", "ENEMY_CARS", "DEFAULT_PARAM", "ALLOW_ENTRY"];
/// Tables of SpecDB the references name.
const T_RACE: u32 = 35;
const T_ENEMY: u32 = 38;
const T_ALLOW: u32 = 45;
const NONE: u32 = u32::MAX;

/// One `RACE` row, the fields the career and the race need (raw; the units are the field's doc).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RaceRow {
    /// Its label (`am_sunday_0001`).
    pub label: String,
    /// Its row id.
    pub row: u32,
    /// The course's code (the `COURSE` row's label).
    pub course: String,
    /// The permitted cars' `ALLOW_ENTRY` row.
    pub allowed: Option<u32>,
    /// Time limit, minutes (0 none): the race ends by the clock, with no lap count.
    pub limit_min: u16,
    /// Target times, ms, gold first (0 none).
    pub targets_ms: [u32; 3],
    /// Prize by place, credits / 100.
    pub prizes: [u16; 6],
    /// The championship's prize, credits / 100.
    pub title_prize: i16,
    /// Model years allowed (0 no limit).
    pub years: (i16, i16),
    /// Cars on the grid, the player's included.
    pub cars: u8,
    /// Laps (0 with a time limit).
    pub laps: u8,
    /// 0 a race, 1 a stop in the box, 2 timed to the goal, 3 laps, 6 behind the pace car.
    pub kind: u8,
    /// The entry rules' codes: license, drivetrain, aspiration, car type, tire, country.
    pub need: [u8; 6],
    /// Least power, PS.
    pub power_min_ps: u32,
    /// Greatest weight, kg.
    pub weight_max_kg: u32,
    /// Greatest length, mm.
    pub length_max_mm: u32,
    /// The course's section (-1: the whole course).
    pub section: i8,
    /// Cones to touch.
    pub pylons: u8,
    /// Seconds a hit costs (0 off, 255 the arcade pit lane rule).
    pub hit_penalty_s: u8,
    /// Per grid slot (the player's is 0): start place along the course, m from the line.
    pub start_m: [i32; 6],
    /// Per grid slot: start speed, km/h (0: slot 0's; slot 0 at 0: a standing start).
    pub start_kmh: [u8; 6],
    /// Per grid slot: seconds held at the start.
    pub hold_s: [u8; 6],
}

fn u16_at(b: &[u8], o: usize) -> u16 {
    b.get(o..o + 2).map_or(0, |x| u16::from_le_bytes([x[0], x[1]]))
}
fn u32_at(b: &[u8], o: usize) -> u32 {
    b.get(o..o + 4)
        .map_or(0, |x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]))
}

/// Bytes of a `RACE` row.
const RACE_LEN: usize = 151;

impl RaceRow {
    /// Reads a row; its course's label is the caller's lookup.
    pub fn read(label: &str, row: u32, b: &[u8], course: &BTreeMap<u32, String>) -> Result<RaceRow, Error> {
        if b.len() != RACE_LEN {
            return Err(Error(format!("RACE {label}: {} bytes, not {RACE_LEN}", b.len())));
        }
        let i16_at = |o: usize| u16_at(b, o).cast_signed();
        let time =
            |m: usize, ms: usize| u32::from(b[m]) * 60_000 + u32::from(b[m + 1]) * 1000 + u32::from(u16_at(b, ms));
        Ok(RaceRow {
            label: label.to_string(),
            row,
            course: course
                .get(&u32_at(b, 0))
                .cloned()
                .ok_or_else(|| Error(format!("RACE {label}: no COURSE row {}", u32_at(b, 0))))?,
            allowed: match (u32_at(b, 8), u32_at(b, 12)) {
                (NONE, _) => None,
                (r, T_ALLOW) => Some(r),
                (r, t) => {
                    return Err(Error(format!(
                        "RACE {label}: its second reference is row {r} of table {t}"
                    )));
                }
            },
            limit_min: u16_at(b, 0x18),
            targets_ms: [time(0x76, 0x1A), time(0x78, 0x1C), time(0x7A, 0x1E)],
            prizes: std::array::from_fn(|i| u16_at(b, 0x20 + 2 * i)),
            title_prize: i16_at(0x2C),
            years: (i16_at(0x38), i16_at(0x3A)),
            cars: b[0x3E],
            laps: b[0x43],
            kind: b[0x44],
            need: [b[0x45], b[0x46], b[0x48], b[0x49], b[0x4A], b[0x96]],
            power_min_ps: u32::from(b[0x92]) * 10,
            weight_max_kg: u32::from(b[0x94]) * 10,
            length_max_mm: u32::from(b[0x95]) * 100,
            section: b[0x89].cast_signed(),
            pylons: b[0x75],
            hit_penalty_s: b[0x88],
            start_m: std::array::from_fn(|i| match i {
                // the game uses the low 16 bits of slot 0's word
                0 => i32::from(i16_at(0x14)),
                _ => i32::from(i16_at(0x2E + 2 * (i - 1))),
            }),
            start_kmh: std::array::from_fn(|i| if i == 0 { b[0x42] } else { b[0x80 + i - 1] }),
            hold_s: std::array::from_fn(|i| if i == 0 { b[0x91] } else { b[0x8C + i - 1] }),
        })
    }
}

/// A car of an event's entry pool (`ENEMY_CARS`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PoolCar {
    /// Its `GENERIC_CAR` label.
    pub car: String,
    /// The parts it races with are not the car's own as sold (`DEFAULT_PARTS`).
    pub tuned: bool,
    /// Its engine's output, per mille (`DEFAULT_PARAM` +0x00).
    pub output_permille: u16,
}

/// Text pages by name: key -> text.
pub type TextPages = BTreeMap<&'static str, BTreeMap<String, String>>;

/// Everything the records are built from.
pub struct CareerTables {
    /// The disc's SpecDB folder ([`rows::specdb`]).
    pub dir: String,
    /// The `RACE` rows by label.
    pub races: BTreeMap<String, RaceRow>,
    /// Each race's entry pool by row id.
    pub pools: BTreeMap<u32, Vec<PoolCar>>,
    /// The permitted cars by `ALLOW_ENTRY` row: (its label, the cars' labels).
    pub allowed: BTreeMap<u32, (String, Vec<String>)>,
    /// The car file of a `GENERIC_CAR` label.
    pub file_of: BTreeMap<String, String>,
    /// The halls: (its name, its events' codes), in the script's order.
    pub halls: Vec<(String, Vec<String>)>,
    /// Power and Speed's codes.
    pub machine_tests: Vec<String>,
    /// The prize rows: condition, detail, type, content, paint.
    pub presents: Vec<[String; 5]>,
    /// The cars given, by set (`l0b` .. `l0s`, `l0c`, `l0m`).
    pub given: BTreeMap<String, Vec<String>>,
    /// Text pages per language: (tag, page name -> key -> text).
    pub texts: Vec<(String, TextPages)>,
}

/// The text pages read.
const PAGES: [&str; 3] = ["EventName", "MissionName", "LicenseName"];

fn script(gt4: &Gt4Disc, path: &str) -> Result<BTreeMap<String, Const>, Error> {
    let d = rows::vol_entry(&gt4.contents(path)?)?;
    adhoc::constants(&d).map_err(|e| Error(format!("{path}: {}", e.0)))
}

/// An `EventInfo("code", ..)` call's code.
fn event_code(c: &Const) -> Option<String> {
    match c {
        Const::Call(f, a) if f == "EventInfo" => a.first()?.text().map(String::from),
        _ => None,
    }
}

fn texts(c: Option<&Const>) -> Vec<String> {
    c.and_then(Const::list)
        .unwrap_or_default()
        .iter()
        .map(|x| match x {
            Const::Text(t) => t.clone(),
            Const::Int(n) => n.to_string(),
            _ => String::new(),
        })
        .collect()
}

impl CareerTables {
    /// Reads a disc.
    pub fn read(gt4: &Gt4Disc) -> Result<CareerTables, Error> {
        let sdb = Specdb::open(gt4)?;
        let dir = sdb.dir.clone();
        let by_row = |t: &str| -> Result<BTreeMap<u32, (String, Vec<u8>)>, Error> {
            Ok(data::labeled(gt4, &dir, t)?
                .into_iter()
                .map(|(id, l, b)| (id, (l, b)))
                .collect())
        };
        let course: BTreeMap<u32, String> = by_row("COURSE")?.into_iter().map(|(k, v)| (k, v.0)).collect();
        let cars = by_row("GENERIC_CAR")?;
        let params = by_row("DEFAULT_PARAM")?;
        let enemies = by_row("ENEMY_CARS")?;
        let label = |r: u32| cars.get(&r).map(|c| c.0.clone());

        let mut races = BTreeMap::new();
        for (row, l, b) in data::labeled(gt4, &dir, "RACE")? {
            races.insert(l.clone(), RaceRow::read(&l, row, &b, &course)?);
        }
        let mut pools = BTreeMap::new();
        for r in races.values() {
            let p = pool_file(&dir, r.row);
            let Some(d) = gt4.file(&p) else { continue };
            let d = rows::vol_entry(&d)?;
            let mut pool = Vec::new();
            for i in 0..u32_at(&d, 0) as usize {
                let at = 8 + 16 * i;
                let (e, t) = (u32_at(&d, at), u32_at(&d, at + 4));
                let bad = || Error(format!("{p}: entry {i} names row {e} of table {t}"));
                if t != T_ENEMY || at + 16 > d.len() {
                    return Err(bad());
                }
                let b = &enemies.get(&e).ok_or_else(bad)?.1;
                let car = u32_at(b, 0);
                pool.push(PoolCar {
                    car: label(car).ok_or_else(bad)?,
                    tuned: u32_at(b, 8) != NONE && cars.get(&car).is_some_and(|c| u32_at(&c.1, 0) != u32_at(b, 8)),
                    output_permille: params.get(&u32_at(b, 16)).map_or(1000, |x| u16_at(&x.1, 0)),
                });
            }
            pools.insert(r.row, pool);
        }
        let mut allowed = BTreeMap::new();
        for (id, (l, b)) in by_row("ALLOW_ENTRY")? {
            let cars = b
                .chunks_exact(8)
                .map(|c| u32_at(c, 0))
                .filter(|&r| r != NONE)
                .map(|r| label(r).ok_or_else(|| Error(format!("ALLOW_ENTRY {l}: no car {r}"))))
                .collect::<Result<_, _>>()?;
            allowed.insert(id, (l, cars));
        }
        let mut file_of: BTreeMap<String, String> = BTreeMap::new();
        for code in data::car_codes(gt4) {
            if let Some((_, l)) = sdb.row_of(&code) {
                let own = code == l;
                let e = file_of.entry(l).or_insert_with(|| code.clone());
                if own {
                    *e = code;
                }
            }
        }

        let gt = script(gt4, GTMODE)?;
        let mut halls = Vec::new();
        for (k, v) in &gt {
            let Some(name) = k.strip_prefix("EventData.").and_then(|n| n.strip_suffix("Events")) else {
                continue;
            };
            if matches!(name, "All" | "Course" | "PowerAndSpeed") {
                continue;
            }
            let l = v.list().unwrap_or_default();
            let hall = l.first().and_then(Const::text).unwrap_or(name).to_string();
            halls.push((hall, l.iter().filter_map(event_code).collect()));
        }
        let machine_tests = gt
            .get("EventData.PowerAndSpeedEvents")
            .and_then(Const::list)
            .unwrap_or_default()
            .iter()
            .flat_map(|x| x.list().unwrap_or_default())
            .filter_map(event_code)
            .collect();
        let cl = script(gt4, CARLIST)?;
        let col: [Vec<String>; 5] = ["condition", "detail", "type", "content", "content2"]
            .map(|c| texts(cl.get(&format!("PresentData.{c}_carlist"))));
        if col.iter().any(|c| c.len() != col[0].len()) || col[0].is_empty() {
            return Err(Error(format!(
                "{CARLIST}: PresentData's five lists are not of one length"
            )));
        }
        let presents = (0..col[0].len())
            .map(|i| std::array::from_fn(|k| col[k][i].clone()))
            .collect();
        let given = LICENSES
            .iter()
            .map(|l| l.1)
            .chain(["l0c", "l0m"])
            .map(|s| (s.to_string(), texts(cl.get(&format!("LicenseCarData.{s}_carlist")))))
            .collect();

        let mut lang = Vec::new();
        for (region, tag) in names::REGIONS {
            let p = format!("{}{region}/{}", names::PREFIX, names::FILE);
            if !gt4.members.contains_key(&p) {
                continue;
            }
            let d = gt4.contents(&p)?;
            let mut m = BTreeMap::new();
            for page in PAGES {
                m.insert(page, names::page(&d, page).map_err(|e| Error(format!("{p}: {}", e.0)))?);
            }
            lang.push((tag.to_string(), m));
        }
        Ok(CareerTables {
            dir,
            races,
            pools,
            allowed,
            file_of,
            halls,
            machine_tests,
            presents,
            given,
            texts: lang,
        })
    }

    /// The car's content ID, by its car file. An error when the disc has no file for it.
    fn car(&self, label: &str) -> Result<String, Error> {
        self.file_of
            .get(label)
            .map(|c| data::car_id(c))
            .ok_or_else(|| Error(format!("{label}: no car file for this car")))
    }

    fn names(&self, page: &str, key: &str) -> Names {
        self.texts
            .iter()
            .filter_map(|(tag, m)| {
                let t = m.get(page)?.get(key)?.trim();
                (!t.is_empty()).then(|| (tag.clone(), t.to_string()))
            })
            .collect()
    }

    /// The races of an event's code (`extractSubRaceCode`): the code less its last two digits and `01`, `02`, .. while
    /// the row exists; with none, the code itself.
    pub fn races_of(&self, code: &str) -> Vec<&RaceRow> {
        let base = code.get(..code.len().saturating_sub(2)).unwrap_or(code);
        let subs: Vec<&RaceRow> = (1..99)
            .map_while(|i| self.races.get(&format!("{base}{i:02}")))
            .collect();
        if subs.is_empty() {
            self.races.get(code).into_iter().collect()
        } else {
            subs
        }
    }
}

/// Whether an event's code is a championship: `<name>_<races:2><race:2>` with races above 0 and race 0.
pub fn is_championship(code: &str) -> bool {
    let d = code.len().checked_sub(4).and_then(|n| code.get(n..)).unwrap_or("");
    d.len() == 4 && d.bytes().all(|b| b.is_ascii_digit()) && &d[..2] != "00" && &d[2..] == "00"
}

/// An event's content ID (`pr_tuning_0500` -> `gt4-event-pr-tuning-0500`).
pub fn event_id(code: &str) -> String {
    format!("gt4-event-{}", code.to_ascii_lowercase().replace('_', "-"))
}

/// A license's content ID.
pub fn license_id(level: &str) -> String {
    format!("gt4-license-{}", level.to_ascii_lowercase())
}

fn text(name: &str, v: &str) -> Param {
    Param {
        name: name.into(),
        value: Value::Text(v.into()),
    }
}
fn int(name: &str, v: impl Into<i64>) -> Param {
    Param {
        name: name.into(),
        value: Value::Int(v.into()),
    }
}
fn ints<T: Into<i64>>(name: &str, v: impl IntoIterator<Item = T>) -> Param {
    Param {
        name: name.into(),
        value: Value::List(v.into_iter().map(|x| Value::Int(x.into())).collect()),
    }
}
fn list(name: &str, v: impl IntoIterator<Item = String>) -> Param {
    Param {
        name: name.into(),
        value: Value::List(v.into_iter().map(Value::Text).collect()),
    }
}

/// The entry rules of a row. A code the game's own check does not know is an error.
fn rules(t: &CareerTables, r: &RaceRow) -> Result<Vec<Param>, Error> {
    let bad = |what: &str, v: u8| {
        Error(format!(
            "RACE {}: {what} {v} is not a value GT4's entry check knows",
            r.label
        ))
    };
    let [_, drivetrain, aspiration, kind, tire, country] = r.need;
    let mut out = Vec::new();
    let mut coded = |name: &str, v: u8, labels: &[(&str, &str)]| -> Result<(), Error> {
        if v == 0 {
            return Ok(());
        }
        let (rename, label) = labels.get(usize::from(v) - 1).ok_or_else(|| bad(name, v))?;
        out.push(text(if rename.is_empty() { name } else { rename }, label));
        Ok(())
    };
    coded(
        "drivetrain",
        drivetrain,
        &[("", "FR"), ("", "FF"), ("", "4WD"), ("", "MR"), ("", "RR")],
    )?;
    coded(
        "aspiration",
        aspiration,
        &[("", "na"), ("", "turbo"), ("", "supercharger")],
    )?;
    coded("car_kind", kind, &[("", "road"), ("", "race"), ("", "open")])?;
    coded(
        "tires",
        tire,
        &[
            ("tires_max", "normal"),
            ("tires_max", "sports"),
            ("", "dirt"),
            ("", "snow"),
        ],
    )?;
    if r.power_min_ps > 0 {
        out.push(int("power_min", r.power_min_ps));
        out.push(text("power_unit", "ps"));
    }
    if r.weight_max_kg > 0 {
        out.push(int("weight_max_kg", r.weight_max_kg));
    }
    if r.length_max_mm > 0 {
        out.push(int("length_max_mm", r.length_max_mm));
    }
    if r.years.0 > 0 {
        out.push(int("year_min", r.years.0));
    }
    if r.years.1 > 0 {
        out.push(int("year_max", r.years.1));
    }
    let countries: &[&str] = match country {
        0 => &[],
        1 => &["JP"],
        2 => &["US"],
        3 => &["GB"],
        4 => &["IT"],
        5 => &["FR"],
        6 => &["DE"],
        7 => &["DE", "BE", "SE", "FR", "IT", "GB", "NL", "ES"],
        c => return Err(bad("country", c)),
    };
    if !countries.is_empty() {
        out.push(list("countries", countries.iter().map(|c| (*c).to_string())));
    }
    if let Some(a) = r.allowed {
        let (_, cars) = t
            .allowed
            .get(&a)
            .ok_or_else(|| Error(format!("RACE {}: no ALLOW_ENTRY row {a}", r.label)))?;
        out.push(list(
            "cars",
            cars.iter().map(|c| t.car(c)).collect::<Result<Vec<_>, _>>()?,
        ));
    }
    Ok(out)
}

fn license(r: &RaceRow) -> Result<Option<String>, Error> {
    match usize::from(r.need[0]) {
        0 => Ok(None),
        n => LICENSES
            .get(n - 1)
            .map(|l| Some(license_id(l.0)))
            .ok_or_else(|| Error(format!("RACE {}: license {n}", r.label))),
    }
}

fn race(t: &CareerTables, r: &RaceRow, given: Option<&str>) -> Result<Race, Error> {
    let mut params = vec![text("native_id", &r.label), int("grid", r.cars)];
    if let Some(c) = given {
        params.push(text("car", &t.car(c)?));
    }
    if r.limit_min > 0 {
        params.push(int("time_limit_min", r.limit_min));
    }
    if r.kind != 0 {
        params.push(int("test_kind", r.kind));
    }
    if r.section >= 0 {
        params.push(int("section", r.section));
    }
    if r.pylons > 0 {
        params.push(int("pylons", r.pylons));
    }
    if r.hit_penalty_s > 0 {
        params.push(int("hit_penalty_s", r.hit_penalty_s));
    }
    let n = usize::from(r.cars).min(6);
    if r.start_kmh.iter().any(|&v| v > 0) {
        params.push(ints(
            "start_speed_kmh",
            r.start_kmh[..n]
                .iter()
                .map(|&v| i64::from(if v == 0 { r.start_kmh[0] } else { v })),
        ));
    }
    if r.start_m.iter().any(|&v| v != 0) {
        params.push(ints("start_from_line_m", r.start_m[..n].iter().copied()));
    }
    if r.hold_s.iter().any(|&v| v > 0) {
        params.push(ints("start_hold_s", r.hold_s[..n].iter().copied()));
    }
    let timed = r.targets_ms.iter().any(|&v| v > 0);
    if timed {
        params.push(text("target_unit", "ms"));
    }
    let pool = t.pools.get(&r.row).map(Vec::as_slice).unwrap_or_default();
    Ok(Race {
        course: Some(crate::course::course_id(&r.course)),
        courses: Vec::new(),
        laps: (r.laps > 0).then_some(u32::from(r.laps)),
        // a test's only entry is the car given
        opponents: if r.cars > 1 {
            pool.iter().map(|c| t.car(&c.car)).collect::<Result<_, _>>()?
        } else {
            Vec::new()
        },
        targets: if timed {
            r.targets_ms
                .iter()
                .take_while(|&&v| v > 0)
                .map(|&v| i64::from(v))
                .collect()
        } else {
            Vec::new()
        },
        params,
    })
}

fn row(r: &RaceRow) -> RowRef {
    RowRef {
        file: "specdb".into(),
        table: "RACE".into(),
        row: Some(r.row),
        sha: None,
    }
}

fn credits(r: &RaceRow) -> Rewards {
    if r.prizes.iter().all(|&p| p == 0) {
        return Rewards::default();
    }
    Rewards {
        credits_by_place: r.prizes.iter().map(|&p| u32::from(p)).collect(),
        params: vec![int("scale", CREDIT_SCALE)],
        ..Default::default()
    }
}

/// The generic career records of GT4.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CareerRecords {
    /// The halls' events, Power and Speed, the missions, the license tests and coffee breaks.
    pub events: Vec<Event>,
    /// The licenses, lowest first.
    pub licenses: Vec<License>,
    /// The prize cars of sets of races, of groups of missions and of the share of the game done.
    pub awards: Vec<Award>,
}

/// The disc files the records come from: the SpecDB tables, the two scripts and the text files read; an event's also
/// its races' entry pools (by the `RACE` rows it names).
pub fn inputs(t: &CareerTables, event: Option<&Event>) -> Vec<String> {
    let mut out: Vec<String> = TABLES.iter().map(|x| format!("{}{x}.dbt", t.dir)).collect();
    out.extend([GTMODE.to_string(), CARLIST.to_string()]);
    let regions = names::REGIONS.iter().filter(|r| t.texts.iter().any(|x| x.0 == r.1));
    out.extend(regions.map(|(region, _)| format!("{}{region}/{}", names::PREFIX, names::FILE)));
    let rows = event.into_iter().flat_map(|e| &e.rows).filter_map(|r| r.row);
    out.extend(rows.filter(|r| t.pools.contains_key(r)).map(|r| pool_file(&t.dir, r)));
    out
}

/// The file of a race's entry pool.
fn pool_file(dir: &str, row: u32) -> String {
    format!("{dir}RACES/{T_RACE:08X}{row:08X}")
}

/// Builds the records.
pub fn career_records(t: &CareerTables) -> Result<CareerRecords, Error> {
    let mut out = CareerRecords::default();
    let won = |id: &str| -> Option<&[String; 5]> { t.presents.iter().find(|p| p[0] == "win" && p[1] == id) };
    // a set's prize names one of its codes: the same event less the last two digits
    let set_prize = |code: &str| -> Option<&[String; 5]> {
        won(code).or_else(|| {
            let base = code.get(..code.len().saturating_sub(2))?;
            t.presents
                .iter()
                .find(|p| p[0] == "win" && p[1].len() == code.len() && p[1].starts_with(base))
        })
    };
    let halls = |name: &str| {
        t.halls
            .iter()
            .find(|h| h.0 == name)
            .map(|h| h.1.as_slice())
            .unwrap_or_default()
    };
    let ids_of = |code: &str| -> Vec<String> {
        if is_championship(code) {
            vec![event_id(code)]
        } else {
            t.races_of(code).iter().map(|r| event_id(&r.label)).collect()
        }
    };
    let before_world: Vec<String> = halls("BeginnerHall")
        .iter()
        .chain(halls("ProfessionalHall").iter())
        .filter(|c| *c != WORLD)
        .flat_map(|c| ids_of(c))
        .collect();

    for (hall, codes) in &t.halls {
        let mut order = 0u32;
        for code in codes {
            let races = t.races_of(code);
            let first = *races
                .first()
                .ok_or_else(|| Error(format!("{hall}: no RACE row for {code}")))?;
            if races
                .iter()
                .any(|r| r.prizes != first.prizes || r.need != first.need || r.allowed != first.allowed)
            {
                return Err(Error(format!("{code}: its races pay or allow different things")));
            }
            let mut entry = rules(t, first)?;
            let mut requires = Vec::new();
            if code == WORLD {
                requires.clone_from(&before_world);
            } else if hall == "ExtremeHall" {
                requires.push(event_id(WORLD));
            } else if hall == "EnduranceHall" {
                entry.push(int("requires_share_pct", ENDURANCE_SHARE_PCT));
            }
            if !requires.is_empty() {
                entry.push(int("requires_place", 1));
            }
            // the text's key is the code less its race digits
            let key = code.get(..code.len().saturating_sub(5)).unwrap_or(code);
            let names = t.names("EventName", key);
            let prize = set_prize(code);
            let car = |p: &[String; 5], condition: &str| -> Result<Vec<Prize>, Error> {
                Ok(vec![Prize {
                    car: t.car(&p[3])?,
                    condition: condition.into(),
                    pick: "all".into(),
                }])
            };
            let event = |id: &str, kind: EventKind, order: u32, races: &[&RaceRow]| -> Result<Event, Error> {
                Ok(Event {
                    id: event_id(id),
                    names: names.clone(),
                    kind,
                    group: Some(hall.clone()),
                    order,
                    races: races.iter().map(|r| race(t, r, None)).collect::<Result<_, _>>()?,
                    license: license(first)?,
                    requires: requires.clone(),
                    rules: entry.clone(),
                    rewards: credits(first),
                    params: vec![text("source", "gt_mode"), text("native_id", id), text("set", code)],
                    rows: races.iter().map(|r| row(r)).collect(),
                })
            };
            if is_championship(code) {
                let mut e = event(code, EventKind::Series, order, &races)?;
                e.rewards.points_by_place = POINTS.to_vec();
                e.rewards.bonus = u32::try_from(first.title_prize).ok().filter(|&b| b > 0);
                if let Some(p) = prize {
                    e.rewards.prizes = car(p, "series_win")?;
                }
                out.events.push(e);
                order += 1;
                continue;
            }
            for r in &races {
                let kind = match hall.as_str() {
                    "EnduranceHall" => EventKind::Endurance,
                    "RallyHall" => EventKind::Rally,
                    _ => EventKind::Race,
                };
                let mut e = event(&r.label, kind, order, &[r])?;
                if let (1, Some(p)) = (races.len(), prize) {
                    e.rewards.prizes = car(p, "win")?;
                }
                out.events.push(e);
                order += 1;
            }
            if let (true, Some(p)) = (races.len() > 1, prize) {
                out.awards.push(Award {
                    id: format!("gt4-award-{}", key.replace('_', "-")),
                    names,
                    condition: vec![list("events", ids_of(code)), int("requires_place", 1)],
                    rewards: Rewards {
                        prizes: car(p, "complete")?,
                        ..Default::default()
                    },
                    rows: Vec::new(),
                });
            }
        }
    }

    // Power and Speed, missions, licenses: one race each
    let mut single = |label: &str,
                      kind: EventKind,
                      group: &str,
                      order: u32,
                      names: Names,
                      given: Option<&str>|
     -> Result<bool, Error> {
        let Some(r) = t.races.get(label) else {
            return Ok(false);
        };
        out.events.push(Event {
            id: event_id(label),
            names,
            kind,
            group: Some(group.into()),
            order,
            races: vec![race(t, r, given)?],
            license: license(r)?,
            requires: Vec::new(),
            rules: rules(t, r)?,
            rewards: credits(r),
            params: vec![text("source", "gt_mode"), text("native_id", label)],
            rows: vec![row(r)],
        });
        Ok(true)
    };
    for (i, code) in t.machine_tests.iter().enumerate() {
        single(
            code,
            EventKind::MachineTest,
            "PowerAndSpeed",
            i as u32,
            Names::new(),
            None,
        )?;
    }
    let given = |set: &str, i: usize| t.given.get(set).and_then(|g| g.get(i - 1)).map(String::as_str);
    let mut missions = Vec::new();
    for i in 1..99usize {
        let label = format!("usl0m{i:04}");
        let names = t.names("MissionName", &format!("TITLE_{i:02}"));
        if !single(
            &label,
            EventKind::Challenge,
            "MissionHall",
            i as u32 - 1,
            names,
            given("l0m", i),
        )? {
            break;
        }
        missions.push(event_id(&label));
    }
    let mut tests: Vec<Vec<String>> = Vec::new();
    for (k, (level, code)) in LICENSES.iter().enumerate() {
        let mut ids = Vec::new();
        for i in 1..99usize {
            let label = format!("us{code}{i:04}");
            let names = t.names("LicenseName", &format!("{code}{i:04}"));
            if !single(
                &label,
                EventKind::LicenseTest,
                level,
                i as u32 - 1,
                names,
                given(code, i),
            )? {
                break;
            }
            ids.push(event_id(&label));
        }
        tests.push(ids);
        let coffee = format!("usl0c{:04}", k + 1);
        let names = t.names("LicenseName", &coffee[2..]);
        single(&coffee, EventKind::Challenge, level, 100, names, given("l0c", k + 1))?;
    }

    for (k, ((level, code), tests)) in LICENSES.iter().zip(tests).enumerate() {
        let mut prizes = Vec::new();
        for p in t.presents.iter().filter(|p| p[1] == *code && p[2] == "car") {
            let condition = match p[0].as_str() {
                "license" => "pass",
                c @ ("all_silver" | "all_gold") => c,
                c => return Err(Error(format!("PresentData: condition {c} for license {code}"))),
            };
            prizes.push(Prize {
                car: t.car(&p[3])?,
                condition: condition.into(),
                pick: "all".into(),
            });
        }
        out.licenses.push(License {
            id: license_id(level),
            names: t.names("LicenseName", &format!("{code}0000")),
            level: (*level).to_string(),
            order: k as u32,
            requires: k
                .checked_sub(1)
                .map(|p| vec![license_id(LICENSES[p].0)])
                .unwrap_or_default(),
            tests,
            rewards: Rewards {
                prizes,
                ..Default::default()
            },
            params: vec![text("held_rule", "all_passed"), text("native_prefix", code)],
            rows: Vec::new(),
        });
    }

    for p in t.presents.iter().filter(|p| p[2] == "car") {
        let (id, condition) = match p[0].as_str() {
            "mission_1st" => {
                let (a, b) = p[1]
                    .split_once(',')
                    .and_then(|(a, b)| Some((a.trim().parse::<usize>().ok()?, b.trim().parse::<usize>().ok()?)))
                    .ok_or_else(|| Error(format!("PresentData: missions {:?}", p[1])))?;
                let ids = a
                    .checked_sub(1)
                    .and_then(|a| missions.get(a..b))
                    .ok_or_else(|| Error(format!("PresentData: missions {a} to {b}")))?;
                (
                    format!("gt4-award-missions-{a}-{b}"),
                    vec![list("events", ids.iter().cloned()), int("requires_place", 1)],
                )
            }
            "achievement" => {
                let pct: i64 = p[1]
                    .parse()
                    .map_err(|_| Error(format!("PresentData: achievement {:?}", p[1])))?;
                (format!("gt4-award-share-{pct}"), vec![int("share_pct", pct)])
            }
            _ => continue,
        };
        out.awards.push(Award {
            id,
            names: Names::new(),
            condition,
            rewards: Rewards {
                prizes: vec![Prize {
                    car: t.car(&p[3])?,
                    condition: "complete".into(),
                    pick: "all".into(),
                }],
                ..Default::default()
            },
            rows: Vec::new(),
        });
    }

    let mut seen = BTreeSet::new();
    for id in out
        .events
        .iter()
        .map(|e| &e.id)
        .chain(out.licenses.iter().map(|l| &l.id))
        .chain(out.awards.iter().map(|a| &a.id))
    {
        if !seen.insert(id.as_str()) {
            return Err(Error(format!("{id}: two records with one content ID")));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
