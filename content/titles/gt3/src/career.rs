//! GT3's events and licenses as the generic career records, written by the installer as
//! `career.ovf` ([`crate::install`]). Cars and courses are content IDs.
//!
//! Where the facts are:
//!
//! * a race: paramdb table 32 (layout `Gt3Event`); its code tells its kind and its event (`Gtype_r_e_0501`: race 1
//!   of 5 of a championship; `Gsunday_e_0001`: race 1 of a set; `E`.. endurance; `D`.. dirt; `L`.. license tests;
//!   `M`.. machine tests);
//! * its opponents: rows of table 31 or 35 (a car with its parts and settings); its permitted cars: table 33;
//! * prize cars: `gameconf/product_eu.gcf`, section 0xF, a set of cars per event;
//! * names, and the league and place an event is listed at: the GT Mode menu (`menu/gt_mode.mbl`, an item per event
//!   with the page it opens, and the text of the layer it shows in `menu/<LANG>/gt_mode<N>.pmb`).
//!
//! A championship is one [`Event`] of kind `Series`; a set of races entered one at a time is one [`Event`] per race
//! and an [`Award`] for winning them all, as in GT4's mapping.

use std::collections::{BTreeMap, BTreeSet};

use ovol::format::Error;
use title_disc::disc::DiscFiles;
use ovol::models::records::event::{Award, Event, EventKind, License, Param, Prize, Race, Rewards};
use ovol::models::records::model::{Names, RowRef};
use ovol::models::records::value::Value;

use crate::data::{self, Paramdb};
use crate::names::{MENU_LANGS, decode};
use crate::parts;
use crate::rows::{self, CAR_TABLE};
use crate::vol::{Gt3Disc, Inflated};

/// Credits per stored prize unit (`getPrize`).
pub const CREDIT_SCALE: i64 = 100;
/// Championship points by place (`getChampionshipPoint`).
pub const POINTS: [u32; 6] = [10, 6, 4, 3, 2, 1];
/// The licenses: level, the tests' prefix. The rally license is outside the ladder.
pub const LICENSES: [(&str, &str); 6] = [
    ("B", "L0B"),
    ("A", "L0A"),
    ("IB", "LIB"),
    ("IA", "LIA"),
    ("S", "L0S"),
    ("R", "L0R"),
];
/// The PAL disc's paramdb, its label files, and the prize sets' file.
const FILES: [&str; 4] = [
    "database/paramdb_eu.db",
    "database/.id_db_idx_eu.db",
    "database/.id_db_str_eu.db",
    "gameconf/product_eu.gcf",
];
/// The GT Mode menu's pages.
const MENU: &str = "menu/gt_mode.mbl";
/// The opponents; the second holds the arcade cars, which the machine tests' rows name too.
const T_PRESETS: [usize; 2] = [31, 35];
const T_EVENT: usize = 32;
const T_REGULATION: usize = 33;
/// Most cars a race row lists.
const ENTRIES: usize = 32;

fn u8_at(b: &[u8], o: usize) -> u8 {
    b.get(o).copied().unwrap_or(0)
}
fn u16_at(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([u8_at(b, o), u8_at(b, o + 1)])
}
fn u32_at(b: &[u8], o: usize) -> usize {
    usize::from(u16_at(b, o)) | usize::from(u16_at(b, o + 2)) << 16
}
fn u64_at(b: &[u8], o: usize) -> u64 {
    u32_at(b, o) as u64 | (u32_at(b, o + 4) as u64) << 32
}
fn cstr(b: &[u8], o: usize) -> &[u8] {
    let s = b.get(o..).unwrap_or_default();
    &s[..s.iter().position(|c| *c == 0).unwrap_or(s.len())]
}
fn latin(b: &[u8]) -> String {
    b.iter().map(|c| char::from(*c)).collect()
}

/// One race row, the fields the career and the race need (raw).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RaceRow {
    /// Its code (`Gsunday_e_0001`).
    pub code: String,
    /// Its row number in table 32.
    pub row: u32,
    /// The course file's name.
    pub course: String,
    /// The opponents' entry codes.
    pub entries: Vec<String>,
    /// The permitted cars' list (table 33's code).
    pub regulation: Option<String>,
    /// Laps (0: none).
    pub laps: u8,
    /// Time limit, minutes (0: none).
    pub limit_min: u8,
    /// Cars on the grid, the player's included.
    pub cars: u8,
    /// License needed (1 B .. 6 R), drivetrain, aspiration, tuning, tires (9 dirt).
    pub need: [u8; 5],
    /// Prize by place, credits / 100.
    pub prizes: [u16; 6],
    /// The championship's bonus, credits / 100.
    pub bonus: u16,
    /// Target times, ms, gold first (0 none).
    pub targets_ms: [u32; 3],
    /// Start speed, km/h, and its place, m from the line.
    pub start_kmh: u8,
    /// See `start_kmh`.
    pub start_m: i16,
    /// A license test's kind (1 stop in the box, 2 timed to the goal, 3 laps).
    pub test_kind: u8,
}

/// An opponent (a table 31 row).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preset {
    /// Its car's label.
    pub car: String,
    /// It has parts the car as sold does not have.
    pub tuned: bool,
}

/// A prize set's car.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrizeCar {
    /// The car's label.
    pub car: String,
    /// The paint (-1: any).
    pub color: i32,
    /// The weight in the draw.
    pub weight: i32,
}

/// A menu item of an event or a license test: where it is listed and its texts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Listed {
    /// The page it opens, or its own name.
    pub key: String,
    /// The text by language.
    pub names: Names,
}

/// Everything the records are built from.
pub struct CareerTables {
    /// The race rows by code.
    pub races: BTreeMap<String, RaceRow>,
    /// The opponents by entry code.
    pub presets: BTreeMap<String, Preset>,
    /// The permitted-car lists by code: the cars' labels.
    pub regulations: BTreeMap<String, Vec<String>>,
    /// The prize sets by name.
    pub prizes: BTreeMap<String, Vec<PrizeCar>>,
    /// The content ID of a car label.
    pub car_of: BTreeMap<String, String>,
    /// The GT Mode menu's events and tests, in the menu's order.
    pub listed: Vec<Listed>,
    /// The disc files read.
    pub inputs: Vec<String>,
}

/// A label whose id the index holds; one of dashes only ends a list.
fn label(names: &BTreeMap<u64, String>, id: u64) -> Option<String> {
    names.get(&id).filter(|l| l.bytes().any(|c| c != b'-')).cloned()
}

/// The prize sets of a `product_eu.gcf` (section 0xF): every offset counts from its own structure.
fn prize_sets(b: &[u8]) -> BTreeMap<String, Vec<PrizeCar>> {
    const MOST: usize = 4096;
    let mut out = BTreeMap::new();
    for k in 0..u32_at(b, 0).min(64) {
        let s = u32_at(b, 4) + 8 * k;
        if u32_at(b, s) != 0xF {
            continue;
        }
        let base = u32_at(b, s + 4);
        let list = base + u32_at(b, base + 4);
        for i in 0..u32_at(b, base).min(MOST) {
            let g = base + u32_at(b, list + 4 * i);
            let rows = g + u32_at(b, g + 8);
            let cars = (0..u32_at(b, g + 4).min(MOST))
                .map(|j| {
                    let r = g + u32_at(b, rows + 4 * j);
                    PrizeCar {
                        car: latin(cstr(b, r + u32_at(b, r + 4))),
                        color: (u32_at(b, r + 8) as u32).cast_signed(),
                        weight: (u32_at(b, r + 12) as u32).cast_signed(),
                    }
                })
                .collect();
            out.insert(latin(cstr(b, g + u32_at(b, g))), cars);
        }
    }
    out
}

/// An `.mbl` page's item: (page, its layout's number, the item's name, the layer it shows, the page it opens).
type Item = (String, usize, String, String, String);

/// The items of a menu's pages (facts only).
fn menu_items(b: &[u8]) -> Vec<Item> {
    const MOST: usize = 10_000;
    let mut out = Vec::new();
    for p in 0..u32_at(b, 0).min(MOST) {
        let po = u32_at(b, u32_at(b, 4) + 4 * p);
        for i in 0..u32_at(b, po + 0x104).min(MOST) {
            let it = u32_at(b, u32_at(b, po + 0x108) + 4 * i);
            out.push((
                latin(cstr(b, po)),
                usize::from(u16_at(b, po + 0x40)),
                latin(cstr(b, it)),
                latin(cstr(b, it + 0x80)),
                latin(cstr(b, it + 0x100)),
            ));
        }
    }
    out
}

/// A page's title texts by layer: an event's (widget class `event_text`) or a license test's (`license_title`..).
fn titles(b: &[u8], page: &str) -> BTreeMap<String, Vec<u8>> {
    const N: usize = 64;
    const MOST: usize = 10_000;
    let mut out = BTreeMap::new();
    for p in 0..u32_at(b, 0).min(MOST) {
        let po = u32_at(b, u32_at(b, 4) + 4 * p);
        if cstr(b, po) != page.as_bytes() {
            continue;
        }
        for k in 0..u32_at(b, po + N + 8).min(MOST) {
            let lo = u32_at(b, u32_at(b, po + N + 12) + 4 * k);
            for (count, list) in [(lo + N, lo + N + 4), (lo + N + 8, lo + N + 12)] {
                for j in 0..u32_at(b, count).min(MOST) {
                    let e = u32_at(b, u32_at(b, list) + 4 * j);
                    let (class, style) = (u32_at(b, e + N + 0x18), u32_at(b, e + N + 0x28));
                    let wanted = cstr(b, e).starts_with(b"license_title")
                        || (u16_at(b, e + N + 2) & 1 != 0 && class != 0 && cstr(b, u32_at(b, class)) == b"event_text");
                    if wanted && u16_at(b, e + N) & 4 != 0 && style != 0 && u32_at(b, style + 8) != 0 {
                        let t = cstr(b, u32_at(b, style + 8));
                        if !t.is_empty() {
                            out.insert(latin(cstr(b, lo)), t.to_vec());
                        }
                    }
                }
            }
        }
    }
    out
}

/// The GT Mode menu's items, and the files that named one.
fn listed(files: &dyn DiscFiles, read: &mut Vec<String>) -> Vec<Listed> {
    let Some(m) = files.file(MENU) else {
        return Vec::new();
    };
    let mut open: BTreeMap<String, Option<Vec<u8>>> = BTreeMap::new();
    let mut out: Vec<Listed> = Vec::new();
    for (page, n, name, layer, link) in menu_items(&m) {
        if !(page.starts_with("r/") || page.starts_with("lc/")) || layer.is_empty() {
            continue;
        }
        let mut names = Names::new();
        for (dir, tag) in MENU_LANGS {
            let path = format!("menu/{dir}/gt_mode{n}.pmb");
            let b = open.entry(path.clone()).or_insert_with(|| files.file(&path));
            if let Some(t) = b
                .as_ref()
                .and_then(|b| titles(b, &page).remove(&layer))
                .and_then(|t| decode(&t))
            {
                names.push((tag.to_string(), t));
                if !read.contains(&path) {
                    read.push(path);
                }
            }
        }
        let key = if link.is_empty() { name } else { link };
        if !names.is_empty() && !out.iter().any(|l| l.key == key) {
            out.push(Listed { key, names });
        }
    }
    out
}

impl CareerTables {
    /// Reads a disc.
    pub fn read(gt3: &Gt3Disc) -> Result<CareerTables, Error> {
        let files = Inflated(gt3);
        let get = |p: &str| files.file(p).ok_or_else(|| Error(format!("{p}: not in this image")));
        let [pdb, idx, strings, gcf] = FILES;
        let pdb = get(pdb)?;
        let names = rows::labels(&get(idx)?, &get(strings)?)?;
        let tabs = rows::tables(&pdb)?;
        let table = |i: usize| -> Result<Vec<&[u8]>, Error> {
            let (_, size, b) = tabs
                .get(i)
                .copied()
                .ok_or_else(|| Error(format!("paramdb: no table {i}")))?;
            Ok(b.chunks_exact(size.max(1)).collect())
        };
        let mut races = BTreeMap::new();
        for (row, b) in table(T_EVENT)?.into_iter().enumerate() {
            let code = label(&names, u64_at(b, 0)).ok_or_else(|| Error(format!("event row {row}: no label")))?;
            let course = label(&names, u64_at(b, 8)).ok_or_else(|| Error(format!("{code}: no course")))?;
            let time = |o: usize| {
                u32::from(u8_at(b, o)) * 60_000 + u32::from(u8_at(b, o + 1)) * 1000 + u32::from(u16_at(b, o + 2))
            };
            let r = RaceRow {
                row: row as u32,
                course,
                entries: (0..ENTRIES)
                    .map_while(|i| label(&names, u64_at(b, 16 + 8 * i)))
                    .collect(),
                regulation: label(&names, u64_at(b, 400)),
                laps: u8_at(b, 409),
                limit_min: u8_at(b, 484),
                cars: u8_at(b, 437),
                need: [411, 502, 501, 500, 466].map(|o| u8_at(b, o)),
                prizes: std::array::from_fn(|i| u16_at(b, 468 + 2 * i)),
                bonus: u16_at(b, 482),
                targets_ms: [time(452), time(456), time(460)],
                start_kmh: u8_at(b, 408),
                start_m: u16_at(b, 486).cast_signed(),
                test_kind: u8_at(b, 410),
                code: code.clone(),
            };
            races.insert(code, r);
        }
        let cars: BTreeMap<u64, &[u8]> = table(CAR_TABLE)?.into_iter().map(|b| (u64_at(b, 0), b)).collect();
        let mut presets = BTreeMap::new();
        for b in T_PRESETS
            .iter()
            .map(|&i| table(i))
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .flatten()
        {
            let Some(id) = label(&names, u64_at(b, 0)) else {
                continue;
            };
            let car = label(&names, u64_at(b, 8)).ok_or_else(|| Error(format!("{id}: no car")))?;
            // the parts by slot: the entry's from +16, the car row's from +8, brakes to rear tires
            let tuned = cars.get(&u64_at(b, 8)).is_some_and(|c| {
                (0..24).any(|k| label(&names, u64_at(b, 16 + 8 * k)) != label(&names, u64_at(c, 8 + 8 * k)))
            });
            presets.insert(id, Preset { car, tuned });
        }
        let mut regulations = BTreeMap::new();
        for b in table(T_REGULATION)? {
            let Some(id) = label(&names, u64_at(b, 0)) else {
                continue;
            };
            let cars = b[8..]
                .chunks_exact(8)
                .map_while(|c| label(&names, u64_at(c, 0)))
                .collect();
            regulations.insert(id, cars);
        }
        let mut inputs: Vec<String> = FILES.iter().map(|f| f.to_string()).collect();
        inputs.push(MENU.into());
        let dbs: Vec<Paramdb> = data::paramdbs(&files)?;
        let mut car_of = BTreeMap::new();
        for m in parts::cars(gt3) {
            if let Some(l) = dbs.iter().find_map(|d| d.car_label(&m)) {
                car_of.entry(l).or_insert_with(|| data::car_id(&m));
            }
        }
        Ok(CareerTables {
            races,
            presets,
            regulations,
            prizes: prize_sets(&get(gcf)?),
            car_of,
            listed: listed(&files, &mut inputs),
            inputs,
        })
    }

    fn car(&self, label: &str) -> Result<String, Error> {
        self.car_of
            .get(label)
            .cloned()
            .ok_or_else(|| Error(format!("{label}: no car file for this car")))
    }
}

/// The kind of race a code names; None: not GT Mode's (Arcade, demos, unused rows).
fn kind_of(code: &str) -> Option<EventKind> {
    let b = code.as_bytes();
    let digits = code.len() >= 5 && b[code.len() - 4..].iter().all(u8::is_ascii_digit);
    match b.first()? {
        b'L' if code.len() == 7 && digits => Some(EventKind::LicenseTest),
        b'E' if digits => Some(EventKind::Endurance),
        b'D' if digits => Some(EventKind::Rally),
        b'M' if b.get(1).is_some_and(|c| b"14M".contains(c)) => Some(EventKind::MachineTest),
        b'G' if digits && &b[code.len() - 4..code.len() - 2] != b"00" => Some(EventKind::Series),
        b'G' if digits => Some(EventKind::Race),
        _ => None,
    }
}

/// An event's content ID (`Gsunday_e_0001` -> `gt3-event-gsunday-e-0001`).
pub fn event_id(code: &str) -> String {
    format!("gt3-event-{}", code.to_ascii_lowercase().replace('_', "-"))
}

/// A license's content ID.
pub fn license_id(level: &str) -> String {
    format!("gt3-license-{}", level.to_ascii_lowercase())
}

fn param(name: &str, value: Value) -> Param {
    Param {
        name: name.into(),
        value,
    }
}
fn text(name: &str, v: &str) -> Param {
    param(name, Value::Text(v.into()))
}
fn int(name: &str, v: impl Into<i64>) -> Param {
    param(name, Value::Int(v.into()))
}
fn list(name: &str, v: impl IntoIterator<Item = String>) -> Param {
    param(name, Value::List(v.into_iter().map(Value::Text).collect()))
}

fn rules(t: &CareerTables, r: &RaceRow) -> Result<Vec<Param>, Error> {
    let mut out = Vec::new();
    let [_, drivetrain, aspiration, tuning, tires] = r.need;
    for (name, v, labels) in [
        ("drivetrain", drivetrain, &["FF", "FR", "4WD", "MR", "RR"][..]),
        ("aspiration", aspiration, &["na", "turbo"]),
        ("tuning", tuning, &["racing_car", "tuned", "normal"]),
    ] {
        if v > 0 {
            let l = labels
                .get(usize::from(v) - 1)
                .ok_or_else(|| Error(format!("{}: {name} {v} is not a value the rule check knows", r.code)))?;
            out.push(text(name, l));
        }
    }
    match tires {
        0 => {}
        9 => out.push(text("tires", "dirt")),
        v => {
            return Err(Error(format!(
                "{}: tires {v} is not a value the rule check knows",
                r.code
            )));
        }
    }
    if let Some(l) = &r.regulation {
        let cars = t
            .regulations
            .get(l)
            .ok_or_else(|| Error(format!("{}: no car list {l}", r.code)))?;
        out.push(list(
            "cars",
            cars.iter().map(|c| t.car(c)).collect::<Result<Vec<_>, _>>()?,
        ));
    }
    Ok(out)
}

fn race(t: &CareerTables, r: &RaceRow, test: bool) -> Result<Race, Error> {
    let mut params = vec![text("native_id", &r.code), int("grid", r.cars)];
    let cars = r
        .entries
        .iter()
        .map(|e| {
            let p = t
                .presets
                .get(e)
                .ok_or_else(|| Error(format!("{}: no entry {e}", r.code)))?;
            t.car(&p.car)
        })
        .collect::<Result<Vec<_>, _>>()?;
    if let (true, Some(c)) = (test, cars.first()) {
        params.push(text("car", c));
        params.push(int("test_kind", r.test_kind));
    }
    if r.limit_min > 0 {
        params.push(int("time_limit_min", r.limit_min));
    }
    if r.start_kmh > 0 {
        params.push(int("start_speed_kmh", r.start_kmh));
    }
    if r.start_m != 0 {
        params.push(int("start_from_line_m", r.start_m));
    }
    let timed = r.targets_ms.iter().any(|&v| v > 0);
    if timed {
        params.push(text("target_unit", "ms"));
    }
    Ok(Race {
        course: Some(data::course_id(&r.course)),
        courses: Vec::new(),
        laps: (r.laps > 0 && r.limit_min == 0).then_some(u32::from(r.laps)),
        opponents: if test { Vec::new() } else { cars },
        targets: if timed {
            r.targets_ms.iter().map(|&v| i64::from(v)).collect()
        } else {
            Vec::new()
        },
        params,
    })
}

/// The generic career records of GT3.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CareerRecords {
    /// The leagues' events, the endurance and dirt races, the machine tests and the license tests.
    pub events: Vec<Event>,
    /// The licenses, the ladder's first, the rally license last.
    pub licenses: Vec<License>,
    /// The prize cars of sets of races, of leagues and of the share of the game done.
    pub awards: Vec<Award>,
}

/// Builds the records.
pub fn career_records(t: &CareerTables) -> Result<CareerRecords, Error> {
    let mut out = CareerRecords::default();
    // the events: the races whose codes differ in the race's number only (a championship's keep their count)
    let mut sets: BTreeMap<String, Vec<&RaceRow>> = BTreeMap::new();
    for r in t.races.values().filter(|r| kind_of(&r.code).is_some()) {
        sets.entry(match kind_of(&r.code) {
            Some(EventKind::Race | EventKind::Rally | EventKind::Series) => {
                format!("{}00", &r.code[..r.code.len() - 2])
            }
            _ => r.code.clone(),
        })
        .or_default()
        .push(r);
    }
    // the page an event opens is named by its code less the race's digits (a dirt event's with `_a` after it)
    let place = |stem: &str| {
        t.listed.iter().position(|l| {
            let page = l.key.rsplit('/').next().unwrap_or("");
            page.eq_ignore_ascii_case(stem) || page.strip_suffix("_a").is_some_and(|p| p.eq_ignore_ascii_case(stem))
        })
    };
    let prizes = |name: &str, condition: &str| -> Result<Vec<Prize>, Error> {
        let set = t.prizes.get(name).map(Vec::as_slice).unwrap_or_default();
        set.iter()
            .map(|p| {
                Ok(Prize {
                    car: t.car(&p.car)?,
                    condition: condition.into(),
                    pick: if set.len() > 1 { "random_one" } else { "all" }.into(),
                })
            })
            .collect()
    };
    let mut by_league: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (set, races) in &sets {
        let first = races[0];
        let kind = kind_of(set).unwrap_or(EventKind::Race);
        let test = kind == EventKind::LicenseTest;
        // a championship's races are entered as one
        if kind == EventKind::Series
            && races
                .iter()
                .any(|r| r.prizes != first.prizes || r.need != first.need || r.regulation != first.regulation)
        {
            return Err(Error(format!("{set}: its races pay or allow different things")));
        }
        let stem = if test {
            set.as_str()
        } else {
            &set[..set.len().saturating_sub(5)]
        };
        let at = place(stem);
        let shown = at.map(|i| &t.listed[i]);
        let group = if test {
            LICENSES.iter().find(|l| set.starts_with(l.1)).map(|l| l.0.to_string())
        } else {
            shown.and_then(|l| l.key.split('/').nth(1)).map(String::from)
        };
        let event = |id: &str, races: &[&RaceRow], n: usize| -> Result<Event, Error> {
            let first = races[0];
            let license = match usize::from(first.need[0]) {
                0 => None,
                n => Some(
                    LICENSES
                        .get(n - 1)
                        .map(|l| license_id(l.0))
                        .ok_or_else(|| Error(format!("{set}: license {n}")))?,
                ),
            };
            let mut rewards = Rewards::default();
            if first.prizes.iter().any(|&p| p > 0) {
                rewards.credits_by_place = first.prizes.iter().map(|&p| u32::from(p)).collect();
                rewards.params.push(int("scale", CREDIT_SCALE));
            }
            Ok(Event {
                id: event_id(id),
                names: shown.map(|l| l.names.clone()).unwrap_or_default(),
                kind: kind.clone(),
                group: group.clone(),
                order: (at.unwrap_or(t.listed.len()) * 10 + n) as u32,
                races: races.iter().map(|r| race(t, r, test)).collect::<Result<_, _>>()?,
                license,
                requires: Vec::new(),
                rules: rules(t, first)?,
                rewards,
                params: vec![text("source", "gt_mode"), text("native_id", id), text("set", set)],
                rows: races
                    .iter()
                    .map(|r| RowRef {
                        file: "paramdb_eu.db".into(),
                        table: rows::table_name(T_EVENT),
                        row: Some(r.row),
                        sha: None,
                    })
                    .collect(),
            })
        };
        let mut ids = Vec::new();
        if kind == EventKind::Series {
            let mut e = event(set, races, 0)?;
            e.rewards.points_by_place = POINTS.to_vec();
            e.rewards.bonus = Some(u32::from(first.bonus)).filter(|&b| b > 0);
            e.rewards.prizes = prizes(set, "series_win")?;
            ids.push(e.id.clone());
            out.events.push(e);
        } else {
            for (n, r) in races.iter().enumerate() {
                let mut e = event(&r.code, &[r], n)?;
                if races.len() == 1 {
                    e.rewards.prizes = prizes(set, "win")?;
                }
                ids.push(e.id.clone());
                out.events.push(e);
            }
            if races.len() > 1 && t.prizes.contains_key(set) {
                out.awards.push(Award {
                    id: format!("gt3-award-{}", stem.to_ascii_lowercase().replace('_', "-")),
                    names: shown.map(|l| l.names.clone()).unwrap_or_default(),
                    condition: vec![list("events", ids.clone()), int("requires_place", 1)],
                    rewards: Rewards {
                        prizes: prizes(set, "complete")?,
                        ..Default::default()
                    },
                    rows: Vec::new(),
                });
            }
        }
        if let (false, Some(g)) = (test, group) {
            by_league.entry(g).or_default().append(&mut ids);
        }
    }

    for (k, (level, prefix)) in LICENSES.iter().enumerate() {
        out.licenses.push(License {
            id: license_id(level),
            names: Names::new(),
            level: (*level).to_string(),
            order: k as u32,
            requires: if k == 0 || *level == "R" {
                Vec::new()
            } else {
                vec![license_id(LICENSES[k - 1].0)]
            },
            tests: sets
                .keys()
                .filter(|s| s.starts_with(prefix) && s.len() == 7)
                .map(|s| event_id(s))
                .collect(),
            rewards: Rewards {
                prizes: prizes(&format!("{prefix}0000"), "all_gold")?,
                ..Default::default()
            },
            params: vec![text("held_rule", "all_passed"), text("native_prefix", prefix)],
            rows: Vec::new(),
        });
    }
    for (set, share, leagues) in [
        ("achieve_half", 50, &[][..]),
        ("achieve_3_quoter", 75, &[]),
        ("achieve_complete", 100, &[]),
        ("gtmode_beginner_complete", 0, &["beginner"]),
        ("gtmode_amateur_complete", 0, &["amateur"]),
        ("gtmode_pro_complete", 0, &["pro"]),
        ("gtmode_dirt_complete", 0, &["dirt"]),
        ("gtmode_enduro_complete", 0, &["end"]),
        ("gtmode_complete", 0, &["beginner", "amateur", "pro", "dirt", "end"]),
    ] {
        if !t.prizes.contains_key(set) {
            continue;
        }
        let condition = if share > 0 {
            vec![int("share_pct", share)]
        } else {
            let ids = leagues
                .iter()
                .flat_map(|l| by_league.get(*l).cloned().unwrap_or_default());
            vec![list("events", ids), int("requires_place", 1)]
        };
        out.awards.push(Award {
            id: format!("gt3-award-{}", set.replace('_', "-")),
            names: Names::new(),
            condition,
            rewards: Rewards {
                prizes: prizes(set, "complete")?,
                ..Default::default()
            },
            rows: Vec::new(),
        });
    }
    let mut seen = BTreeSet::new();
    for id in out.events.iter().map(|e| &e.id).chain(out.awards.iter().map(|a| &a.id)) {
        if !seen.insert(id.as_str()) {
            return Err(Error(format!("{id}: two records with one content ID")));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
