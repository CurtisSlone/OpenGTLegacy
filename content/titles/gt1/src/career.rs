//! GT1's events and licenses as the generic career records, written by the installer as
//! `career.ovf` ([`crate::install`]). Cars and courses are content IDs.
//!
//! The tables are at fixed places of the programs. No serial is asked for:
//! what is read has to be events, tests, courses and cars the disc has ([`CareerTables::read`], [`career_records`]),
//! else it is an error and the installer leaves the events and licenses out.
//!
//! * the events: `GTMAIN.EXE`, 22 records (courses, money, the opponents' cars, prize cars, laps); the license tests;
//! * the license an event needs and the cars it takes: `GTMENU.EXE`'s entry checks, read at their calls
//!   ([`Check`]): the maker's country, the drivetrain, the lightweight cars' list, no parts, no race cars;
//! * both programs are packed ([`unpack`]).
//!
//! The events' names are pictures on the disc, not text: [`NAMES`] is what the 22 entry pages (`gtf-*.slt` of
//! MENU_IMG.ARC) say, typed in, each matched to its event by the license, the number of races, the cars it takes and
//! the courses. Not traced: the championships' points, the start, the licenses' gold and silver times and what they
//! pay, and the license tests' names.

use std::collections::{BTreeMap, BTreeSet};

use ovol::format::Error;
use title_disc::disc::DiscFiles;
use ovol::models::records::event::{Event, EventKind, License, Param, Prize, Race, Rewards};
use ovol::models::records::model::{Names, RowRef};
use ovol::models::records::value::Value;

use crate::cars::{self, Slot};
use crate::course;
use crate::disc::Gt1Disc;

/// The disc files the records come from.
pub const INPUTS: [&str; 3] = ["GTMAIN.EXE", "GTMENU.EXE", "SYSTEM.DAT"];
/// The licenses, lowest first.
pub const LICENSES: [&str; 3] = ["B", "A", "IA"];
/// Their names.
const LICENSE_NAMES: [&str; 3] = ["B License", "A License", "International A License"];
/// The events' names in the table's order, as the entry pages draw them (the single races: the page `SPOT RACE` and
/// the course).
pub const NAMES: [&str; EVENT_COUNT as usize] = [
    "Sunday Cup",
    "Clubman Cup",
    "Gran Turismo Cup",
    "Gran Turismo World Cup",
    "Normal Car World Speed Contest",
    "Hard-tuned Car Speed Contest",
    "Lightweight Sports Battle Stage",
    "FF Challenge",
    "FR Challenge",
    "4WD Challenge",
    "Spot Race: High Speed Ring",
    "Spot Race: Grand Valley East",
    "Spot Race: Autumn Ring Mini",
    "Spot Race: Trial Mountain",
    "Spot Race: Deep Forest",
    "Megaspeed Cup",
    "US-Japan Sports Car Championship",
    "Anglo-Japanese Sports Car Championship",
    "Anglo-American Sports Car Championship",
    "Grand Valley 300 km Endurance Race",
    "SS Route 11 All-night Endurance Race 1",
    "SS Route 11 All-night Endurance Race 2",
];
/// Where the programs run.
const BASE: u32 = 0x8001_0000;
/// GTMAIN: the event records, 24 bytes each.
const EVENTS: u32 = 0x8008_F544;
const EVENT_COUNT: u32 = 22;
/// GTMAIN: the license tests' lists by license.
const TESTS: u32 = 0x8008_FB1C;
/// GTMENU: the entry check of events 0 to 3, then the two jump tables (first event, table, events).
const CHECKS: [u32; 4] = [0x8002_10AC, 0x8002_10D0, 0x8002_10F4, 0x8002_1118];
const CHECK_TABLES: [(u32, u32, u32); 2] = [(4, 0x8005_4C78, 6), (15, 0x8005_4C90, 7)];
/// GTMENU: "is this license held" and "are events 0, 1 and 2 won".
const LICENSE_HELD: u32 = 0x8001_25A4;
const CUPS_WON: u32 = 0x8002_0FD4;
/// GTMENU: "is a part fitted" and "is the car of this class" (the class and its value are arguments 2 and 3).
const PART_FITTED: u32 = 0x8001_2B68;
const CAR_IS: u32 = 0x8001_2CAC;
/// GTMENU: the lightweight cars' codes.
const LIGHT_CARS: u32 = 0x8005_8314;
/// How far the calls of one event's check reach.
const CHECK_LEN: u32 = 0x78;

/// A packed program (GT1's `PSLZ` stub: {u32 last byte out, u32 size, u32 last byte in}, then LZ read backwards: a
/// flags byte, per bit a literal or a length byte + 3 and a distance of 1 or 2 bytes), as it lies in memory.
pub fn unpack(exe: &[u8]) -> Result<Vec<u8>, Error> {
    const MOST: usize = 2 << 20;
    let short = || Error("the program's packed text is cut short".into());
    let word = |b: &[u8], o: usize| -> Result<u32, Error> {
        let b = b.get(o..o + 4).ok_or_else(short)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let (at, size) = (word(exe, 0x18)?, word(exe, 0x1C)? as usize);
    let body = exe.get(0x800..0x800 + size).ok_or_else(short)?;
    let p = body
        .windows(4)
        .rposition(|w| w == b"PSLZ")
        .ok_or_else(|| Error("the program has no PSLZ header".into()))?;
    let (last, len, from) = (word(body, p + 4)?, word(body, p + 8)? as usize, word(body, p + 12)?);
    if len > MOST || last.wrapping_add(1).wrapping_sub(len as u32) != BASE {
        return Err(Error(format!(
            "the program unpacks to {len} bytes ending at {last:08X}: not this disc's"
        )));
    }
    // both ends run down: `s` is the next byte in, `d` the bytes of the output still to come
    let mut s = from.checked_sub(at).ok_or_else(short)? as usize;
    let mut next = || -> Result<u8, Error> {
        let b = *body.get(s).ok_or_else(short)?;
        s = s.wrapping_sub(1);
        Ok(b)
    };
    let mut out = vec![0u8; len];
    let mut d = len;
    while d > 0 {
        let mut flags = next()?;
        for _ in 0..8 {
            if d == 0 {
                break;
            }
            let b = next()?;
            if flags & 1 == 0 {
                d -= 1;
                out[d] = b;
            } else {
                let mut back = usize::from(next()?);
                if back & 0x80 != 0 {
                    back = (back & 0x7F) << 8 | usize::from(next()?);
                }
                for _ in 0..(usize::from(b) + 3).min(d) {
                    d -= 1;
                    out[d] = *out.get(d + back + 1).ok_or_else(short)?;
                }
            }
            flags >>= 1;
        }
    }
    Ok(out)
}

/// The most names a list holds.
const MOST_TEXTS: usize = 512;

/// An unpacked program read by address.
struct Program(Vec<u8>);

impl Program {
    fn at(&self, a: u32) -> Result<&[u8], Error> {
        a.checked_sub(BASE)
            .and_then(|o| self.0.get(o as usize..))
            .ok_or_else(|| Error(format!("{a:08X}: outside the program")))
    }
    fn word(&self, a: u32) -> Result<u32, Error> {
        match self.at(a)? {
            [a, b, c, d, ..] => Ok(u32::from_le_bytes([*a, *b, *c, *d])),
            _ => Err(Error(format!("{a:08X}: outside the program"))),
        }
    }
    fn text(&self, a: u32) -> Result<String, Error> {
        let b = self.at(self.word(a)?)?;
        Ok(b.iter()
            .take(64)
            .take_while(|c| **c != 0)
            .map(|c| char::from(*c))
            .collect())
    }
    /// A list of text pointers ended by 0.
    fn texts(&self, a: u32) -> Result<Vec<String>, Error> {
        let mut v = Vec::new();
        let at = |k: usize| a.wrapping_add(4 * k as u32);
        while self.word(at(v.len()))? != 0 {
            if v.len() == MOST_TEXTS {
                return Err(Error(format!("{a:08X}: not a list of names")));
            }
            v.push(self.text(at(v.len()))?);
        }
        Ok(v)
    }
}

/// One event's record.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EventRow {
    /// The courses' internal names, one per race.
    pub courses: Vec<String>,
    /// Laps of each race.
    pub laps: u32,
    /// Credits for the fastest qualifying lap.
    pub pole: u32,
    /// Credits by place.
    pub prizes: [u32; 6],
    /// Credits for winning the series.
    pub bonus: u32,
    /// The opponents' car codes.
    pub opponents: Vec<String>,
    /// The prize cars' codes: one is drawn.
    pub cars: Vec<String>,
    /// What its entry check asks for.
    pub check: Check,
}

/// An event's entry check.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Check {
    /// The license needed (an index of [`LICENSES`]).
    pub license: Option<usize>,
    /// It needs events 0, 1 and 2 won.
    pub needs_cups: bool,
    /// The cars it takes.
    pub cars: Takes,
}

/// The cars an event takes.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Takes {
    #[default]
    Any,
    /// Makers of these countries (ISO 3166).
    Countries(Vec<&'static str>),
    Drivetrain(&'static str),
    /// The cars of the lightweight list ([`CareerTables::light`]).
    Light,
    /// Cars as sold: no part fitted, no race car.
    Normal,
    /// No race car: neither one as made (`SPEC` +0x1A1) nor one by the racing modification.
    NoRaceCar,
}

impl Takes {
    /// The calls of a check, as (class, value) in order: class 0 the country by the code's first letter (0 Japan, 1
    /// the US, 2 the UK), 1 the drivetrain (`SPEC` +0x8A), 2 a race car as made, 3 the lightweight list, 4 the
    /// racing modification; 5 (the game's own) the parts. None: a set of calls this reader does not know.
    fn of(calls: &[(u32, u32)]) -> Option<Takes> {
        let country = |v: u32| ["JP", "US", "GB"].get(v as usize).copied();
        Some(match calls {
            [] => Takes::Any,
            [(0, a), (0, b)] => Takes::Countries(vec![country(*a)?, country(*b)?]),
            [(1, v)] => Takes::Drivetrain(["FR", "FF", "4WD"].get(*v as usize).copied()?),
            [(3, 0)] => Takes::Light,
            [(5, 0), (2, 0)] => Takes::Normal,
            [(2, 0), (4, 0)] => Takes::NoRaceCar,
            _ => return None,
        })
    }
}

/// One license test.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TestRow {
    /// 1 stop in the box, 2 a section against the clock, 3 the best of some laps, 4 five laps' total.
    pub kind: u32,
    /// The time to pass, as stored.
    pub limit: u32,
    /// The car's code.
    pub car: String,
    /// The course's internal name.
    pub course: String,
}

/// Everything the records are built from.
pub struct CareerTables {
    /// The events in the table's order.
    pub events: Vec<EventRow>,
    /// The tests by license.
    pub tests: Vec<Vec<TestRow>>,
    /// The lightweight cars' codes.
    pub light: Vec<String>,
    /// The content ID of a car code.
    pub car_of: BTreeMap<String, String>,
    /// The content ID of a course's internal name.
    pub course_of: BTreeMap<String, String>,
}

/// The entry check at `a`: its calls up to the next check.
fn check(menu: &Program, a: u32, others: &[u32]) -> Result<Check, Error> {
    let end = others.iter().copied().filter(|&o| o > a).min().unwrap_or(u32::MAX).min(a + CHECK_LEN);
    let bad = |at: u32, what: &str| Error(format!("GTMENU {at:08X}: {what}"));
    let mut out = Check::default();
    let mut calls = Vec::new();
    // arguments 1 to 3, as last set to a number (`addiu $4, $0, n`, `move $5, $0`)
    let mut args = [None; 3];
    let mut call: Option<u32> = None;
    for at in (a..end + 4).step_by(4) {
        let w = menu.word(at)?;
        match w {
            0x2404_0000..=0x2406_FFFF => args[(w >> 16) as usize - 0x2404] = Some(w & 0xFFFF),
            0x0000_2821 | 0x0000_2825 => args[1] = Some(0),
            0x0000_3021 | 0x0000_3025 => args[2] = Some(0),
            _ => {}
        }
        // a call runs after the instruction in its delay slot
        match call.take() {
            Some(CUPS_WON) => out.needs_cups = true,
            Some(LICENSE_HELD) => match args[0] {
                Some(n) if (1..=LICENSES.len()).contains(&(n as usize)) => out.license = Some(n as usize - 1),
                _ => return Err(bad(at, "not a license check")),
            },
            Some(PART_FITTED) => calls.push((5, 0)),
            Some(CAR_IS) => match args {
                [_, Some(class), Some(value)] => calls.push((class, value)),
                _ => return Err(bad(at, "not a check of the car")),
            },
            _ => {}
        }
        if w >> 26 == 3 && at < end {
            call = Some(0x8000_0000 | (w & 0x03FF_FFFF) << 2);
        }
    }
    out.cars = Takes::of(&calls).ok_or_else(|| bad(a, &format!("an entry check not known: {calls:?}")))?;
    Ok(out)
}

impl CareerTables {
    /// Reads a disc.
    pub fn read(gt1: &Gt1Disc) -> Result<CareerTables, Error> {
        let get = |p: &str| gt1.file(p).ok_or_else(|| Error(format!("{p}: not in this image")));
        let program = |p: &str| {
            unpack(&get(p)?)
                .map(Program)
                .map_err(|e| Error(format!("{p}: {}", e.0)))
        };
        let (main, menu) = (program("GTMAIN.EXE")?, program("GTMENU.EXE")?);
        let mut checks: BTreeMap<u32, u32> = (0..).zip(CHECKS).collect();
        for (first, table, n) in CHECK_TABLES {
            for k in 0..n {
                checks.insert(first + k, menu.word(table + 4 * k)?);
            }
        }
        let starts: Vec<u32> = checks.values().copied().collect();
        let mut events = Vec::new();
        for i in 0..EVENT_COUNT {
            let r = EVENTS + 24 * i;
            let money = main.word(r + 4)?;
            let cars = main.word(r + 16)?;
            let mut prizes = [0; 6];
            for (k, p) in (1..).zip(&mut prizes) {
                *p = main.word(money.wrapping_add(4 * k))?;
            }
            let courses = main.texts(main.word(r)?)?;
            let laps = main.word(r + 20)? & 0xFFFF;
            if courses.is_empty() || !(1..=999).contains(&laps) {
                return Err(Error(format!("{r:08X}: no event is here")));
            }
            events.push(EventRow {
                courses,
                laps,
                pole: main.word(money)?,
                prizes,
                bonus: main.word(money.wrapping_add(28))?,
                opponents: main.texts(main.word(r + 12)?)?,
                cars: if cars == 0 { Vec::new() } else { main.texts(cars)? },
                check: checks.get(&i).map_or(Ok(Check::default()), |&a| check(&menu, a, &starts))?,
            });
        }
        let mut tests = Vec::new();
        for c in 0..LICENSES.len() as u32 {
            let base = main.word(TESTS + 4 * c)?;
            let row = |t: u32| -> Result<TestRow, Error> {
                let r = base.wrapping_add(24 * t);
                let at = |o: u32| r.wrapping_add(o);
                let kind = main.word(r)?;
                if !(1..=4).contains(&kind) {
                    return Err(Error(format!("{r:08X}: no license test is here")));
                }
                Ok(TestRow {
                    kind,
                    limit: main.word(at(4))?,
                    car: main.text(at(8))?,
                    course: main.text(at(12))?,
                })
            };
            tests.push((0..8).map(row).collect::<Result<_, _>>()?);
        }
        let system = get("SYSTEM.DAT")?;
        Ok(CareerTables {
            events,
            tests,
            light: menu.texts(LIGHT_CARS)?,
            car_of: cars::bodies(&system)?
                .into_iter()
                .enumerate()
                .map(|(k, b)| (b.code, Slot::Body(k).id()))
                .collect(),
            course_of: course::list(&system)?
                .into_iter()
                .map(|e| (e.name.clone(), e.id()))
                .collect(),
        })
    }

    fn car(&self, code: &str) -> Result<String, Error> {
        self.car_of
            .get(code)
            .cloned()
            .ok_or_else(|| Error(format!("{code}: no car body of this code")))
    }
    fn course(&self, name: &str) -> Result<String, Error> {
        self.course_of
            .get(name)
            .cloned()
            .ok_or_else(|| Error(format!("{name}: no course of this name")))
    }
}

/// An event's content ID, by its place in the table (the disc gives the events no code).
pub fn event_id(n: usize) -> String {
    format!("gt1-event-{n:02}")
}

/// The game's own event on Special Stage City ([`crate::course::splice::CITY`]), in GT1's volume as its course is.
pub const CITY_EVENT: &str = "gt1-event-special-stage-city";

/// The SS Route 11 All-night Endurance Race 1, which takes any car.
const CITY_LIKE: usize = 20;

/// The endurance race on Special Stage City: 20 laps, about 200 km as raced, after the disc's own three.
/// What it asks for and pays are the disc's of its first Route 11 race ([`CITY_LIKE`]), without that one's prize car.
fn city_event(order: usize, like: &Event) -> Event {
    let race = |r: &Race| Race {
        course: Some(course::splice::CITY.id.into()),
        laps: Some(20),
        ..r.clone()
    };
    Event {
        id: CITY_EVENT.into(),
        names: vec![("en-US".into(), "Special Stage City 200 km".into())],
        kind: EventKind::Endurance,
        order: order as u32,
        races: like.races.iter().take(1).map(race).collect(),
        rewards: Rewards { prizes: Vec::new(), ..like.rewards.clone() },
        params: vec![text("source", "own")],
        rows: Vec::new(),
        ..like.clone()
    }
}

/// A license test's content ID.
pub fn test_id(level: &str, n: usize) -> String {
    format!("gt1-event-license-{}-{n}", level.to_ascii_lowercase())
}

/// A license's content ID.
pub fn license_id(level: &str) -> String {
    format!("gt1-license-{}", level.to_ascii_lowercase())
}

fn int(name: &str, v: impl Into<i64>) -> Param {
    Param {
        name: name.into(),
        value: Value::Int(v.into()),
    }
}
fn text(name: &str, v: &str) -> Param {
    Param {
        name: name.into(),
        value: Value::Text(v.into()),
    }
}
fn row(table: &str, n: usize) -> RowRef {
    RowRef {
        file: "GTMAIN.EXE".into(),
        table: table.into(),
        row: Some(n as u32),
        sha: None,
    }
}

/// The entry rules of an event.
fn rules(t: &CareerTables, c: &Check) -> Result<Vec<Param>, Error> {
    let list = |name: &str, v: Vec<String>| Param {
        name: name.into(),
        value: Value::List(v.into_iter().map(Value::Text).collect()),
    };
    let mut out = match &c.cars {
        Takes::Any => Vec::new(),
        Takes::Countries(v) => vec![list("countries", v.iter().map(|c| (*c).to_string()).collect())],
        Takes::Drivetrain(d) => vec![text("drivetrain", d)],
        Takes::Light => vec![list(
            "cars",
            t.light.iter().map(|c| t.car(c)).collect::<Result<_, _>>()?,
        )],
        Takes::Normal => vec![text("tuning", "none"), text("car_kind", "road")],
        Takes::NoRaceCar => vec![text("tuning", "no_racing_modification"), text("car_kind", "road")],
    };
    if c.needs_cups {
        out.push(int("requires_place", 1));
    }
    Ok(out)
}

/// The generic career records of GT1 (it has no completion awards in its tables).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CareerRecords {
    /// The events and the license tests.
    pub events: Vec<Event>,
    /// The licenses, lowest first.
    pub licenses: Vec<License>,
}

/// Builds the records.
pub fn career_records(t: &CareerTables) -> Result<CareerRecords, Error> {
    let mut out = CareerRecords::default();
    for (n, e) in t.events.iter().enumerate() {
        let series = e.courses.len() > 1;
        let opponents = e.opponents.iter().map(|c| t.car(c)).collect::<Result<Vec<_>, _>>()?;
        let races = e
            .courses
            .iter()
            .map(|c| {
                Ok(Race {
                    course: Some(t.course(c)?),
                    courses: Vec::new(),
                    laps: Some(e.laps),
                    opponents: opponents.clone(),
                    targets: Vec::new(),
                    params: vec![int("grid", 6), int("qualify_laps", 1)],
                })
            })
            .collect::<Result<_, Error>>()?;
        let prizes = e
            .cars
            .iter()
            .map(|c| {
                Ok(Prize {
                    car: t.car(c)?,
                    condition: if series { "series_win" } else { "win" }.into(),
                    pick: if e.cars.len() > 1 { "random_one" } else { "all" }.into(),
                })
            })
            .collect::<Result<_, Error>>()?;
        out.events.push(Event {
            id: event_id(n),
            names: NAMES.get(n).map(|s| ("en-US".into(), (*s).into())).into_iter().collect(),
            kind: match (series, e.laps) {
                (true, _) => EventKind::Series,
                (false, l) if l >= 30 => EventKind::Endurance,
                _ => EventKind::Race,
            },
            group: None,
            order: n as u32,
            races,
            license: e.check.license.map(|l| license_id(LICENSES[l])),
            requires: if e.check.needs_cups {
                (0..3).map(event_id).collect()
            } else {
                Vec::new()
            },
            rules: rules(t, &e.check)?,
            rewards: Rewards {
                credits_by_place: e.prizes.to_vec(),
                bonus: Some(e.bonus).filter(|&b| b > 0),
                prizes,
                // GT1 stores whole credits
                params: vec![int("scale", 1), int("pole_credits", e.pole)],
                ..Default::default()
            },
            params: vec![text("source", "gt_mode")],
            rows: vec![row("events", n)],
        });
    }
    let city = out.events.get(CITY_LIKE).map(|like| city_event(t.events.len(), like));
    out.events.extend(city);
    for (k, (level, tests)) in LICENSES.iter().zip(&t.tests).enumerate() {
        for (i, x) in tests.iter().enumerate() {
            out.events.push(Event {
                id: test_id(level, i + 1),
                names: Names::new(),
                kind: EventKind::LicenseTest,
                group: Some((*level).to_string()),
                order: i as u32,
                races: vec![Race {
                    course: Some(t.course(&x.course)?),
                    courses: Vec::new(),
                    laps: None,
                    opponents: Vec::new(),
                    targets: vec![i64::from(x.limit)],
                    params: vec![
                        text("car", &t.car(&x.car)?),
                        int("test_kind", x.kind),
                        text("target_unit", "ms"),
                    ],
                }],
                license: None,
                requires: Vec::new(),
                rules: Vec::new(),
                rewards: Rewards::default(),
                params: vec![text("source", "license")],
                rows: vec![row(&format!("license_{}", level.to_ascii_lowercase()), i)],
            });
        }
        out.licenses.push(License {
            id: license_id(level),
            names: vec![("en-US".into(), LICENSE_NAMES[k].into())],
            level: (*level).to_string(),
            order: k as u32,
            requires: k
                .checked_sub(1)
                .map(|p| vec![license_id(LICENSES[p])])
                .unwrap_or_default(),
            tests: (1..=tests.len()).map(|i| test_id(level, i)).collect(),
            rewards: Rewards::default(),
            params: vec![text("held_rule", "all_passed")],
            rows: Vec::new(),
        });
    }
    let mut seen = BTreeSet::new();
    match out.events.iter().find(|e| !seen.insert(e.id.as_str())) {
        Some(e) => Err(Error(format!("{}: two records with one content ID", e.id))),
        None => Ok(out),
    }
}

#[cfg(test)]
mod tests;
