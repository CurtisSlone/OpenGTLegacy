//! The player's garage (GARAGE): the cars owned, by content ID, and the current
//! car. Plain typed data, owned by the game ([`crate::Game::garage`]); saved in the game's own file ([`file`]) in the
//! save folder (`engine-storage`), never in OVol. A new player's garage is empty; a GT2 card or slot file can seed it
//! (read only, [`import`]).
//!
//! What a car keeps: its content ID, the body it runs (GT2's racing modification gives another body), its color,
//! the distance driven when known (GT2 keeps none), GT2's set-up block for GT2 cars (parts fitted and settings, as
//! the classic car builder reads it), the parts owned (instances, [`parts`]), the value (price paid plus parts
//! bought), the dirt, and how and when it came. Prices, parts tables and settings ranges are the content's (OVol),
//! not the save's.

pub mod cards;
pub mod careers;
pub mod buy;
pub mod exclusives;
pub mod file;
pub mod gtauto;
mod import;
pub mod kinds;
pub mod ladder;
pub mod machine;
pub mod parts;
pub mod progress;
pub mod sell;
pub mod shop;
pub mod wheels;

pub use import::*;
pub use progress::Progress;

use cardb::setup::SETUP_SIZE;

/// How a car came into the garage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Came {
    /// From a GT2 card or slot file.
    Imported,
    /// A test garage (`--test-garage`, the dev option).
    Test,
    /// Bought at a dealer ([`buy`]).
    Bought,
    /// A prize.
    Prize,
}

impl Came {
    pub fn code(self) -> u8 {
        match self {
            Came::Imported => 0,
            Came::Test => 1,
            Came::Bought => 2,
            Came::Prize => 3,
        }
    }

    pub fn of(code: u8) -> Option<Came> {
        Some(match code {
            0 => Came::Imported,
            1 => Came::Test,
            2 => Came::Bought,
            3 => Came::Prize,
            _ => return None,
        })
    }
}

/// What a garage car drives a race with: a GT2 car on its set-up, or another title's set-up block, and the graded
/// parts' modifiers.
pub type Tuned = (Option<GarageCar>, Option<[u8; SETUP_SIZE]>, career::parts::Totals);

/// One owned car.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnedCar {
    /// The car's content ID (`gt2-nr33n`, `gt4-...`).
    pub id: String,
    /// The body it runs when not its own (GT2's racing modification), by content ID.
    pub body: Option<String>,
    /// The color, when known: `menu::paint`'s number (a GT2 car's code letter, as GT2's save keeps it; another
    /// title's paint by its place).
    pub color: Option<u32>,
    /// Meters driven, when known (GT2 keeps none).
    pub mileage_m: Option<u64>,
    /// GT2's set-up block (parts fitted and settings) for a GT2 car; None: the car's stock set-up.
    pub setup: Option<[u8; SETUP_SIZE]>,
    /// The settings presets: whole set-up blocks, of which loading one takes the settings ([`gtauto`]).
    pub presets: [Option<[u8; SETUP_SIZE]>; gtauto::PRESETS],
    /// The parts owned with this car, fitted or not ([`parts`]; GT2's mask is [`OwnedCar::owned_bits`]).
    pub parts: Vec<parts::Part>,
    /// The graded parts of `parts` that are fitted, by id in order, at most one of a kind ([`parts`]).
    pub graded_on: Vec<u32>,
    /// The settings of the fitted parts of the kinds GT2 never sold, by part id, where they are not as the part came
    /// ([`career::parts::kinds::DIALS`]).
    pub dials: std::collections::BTreeMap<u32, [i8; 2]>,
    /// Credits: the price paid plus the parts bought, when known.
    pub value: Option<i64>,
    /// The dirt carried between races (GT2's unit).
    pub dirt: u16,
    pub came: Came,
    /// The game day it came on, when known.
    pub day: Option<u32>,
}

impl OwnedCar {
    /// A stock car (no set-up, no parts).
    pub fn stock(id: &str, came: Came) -> OwnedCar {
        OwnedCar {
            id: id.to_string(),
            body: None,
            color: None,
            mileage_m: None,
            setup: None,
            presets: [None; gtauto::PRESETS],
            parts: Vec::new(),
            graded_on: Vec::new(),
            dials: Default::default(),
            value: None,
            dirt: 0,
            came,
            day: None,
        }
    }

    /// The GT2 car code of a GT2 car (`gt2-xxxxx`), else None.
    pub fn gt2_code(&self) -> Option<u32> {
        let code = self.id.strip_prefix("gt2-")?;
        cardb::ids::CarId::from_code(code).map(|c| c.0)
    }
}

/// The garage.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Garage {
    /// The cars, in the order they came (no limit).
    pub cars: Vec<OwnedCar>,
    /// The current car (an index into `cars`).
    pub current: Option<usize>,
    /// The parts on no car.
    pub loose: Vec<parts::Part>,
    /// The last part id given (0: none yet).
    pub parts_made: u32,
    /// Time Trial best laps by (course, car) content IDs, in ms (kept in the save's `BEST` chunk;
    /// "the best ones should be kept between sessions").
    pub best_laps: std::collections::BTreeMap<(String, String), u32>,
    /// The career's credits and day (the save's `PROG` chunk, written only when not a new career's).
    pub progress: Progress,
    /// The imported cars that were sold (content ID and color): an import does not bring them again (the save's
    /// `SOLD` chunk, written only when there are any).
    pub sold_imports: Vec<(String, Option<u32>)>,
    /// The career's events: places, wins, prize cars given and the prize seed (the save's `EVNT` chunk).
    pub events: crate::events::log::EventLog,
    /// Each car's best Machine Test results (the save's `MTST` chunk, written only when there are any).
    pub machine: machine::MachineBests,
    /// The stock period whose one-off part was bought last ([`career::parts::oneoff`]; the save's `ONCE` chunk, written only when one
    /// was): there is one copy of each, so it is sold out, also when it was sold again.
    pub one_off_bought: Option<u32>,
    /// The career's name (the save's `NAME` chunk, written only when it has one).
    pub name: Option<String>,
}

impl Garage {
    pub fn is_empty(&self) -> bool {
        self.cars.is_empty()
    }

    /// A GT2 import into this career: `from`'s cars are added to the garage, and its current car becomes the current
    /// one when there is none. The credits, day and best laps stay this career's (an import brings cars only).
    /// A car an earlier import brought (same car and color) is not added again, sold since or not. The number of cars
    /// added.
    pub fn take_cars(&mut self, from: &Garage) -> usize {
        let key = |c: &OwnedCar| (c.id.clone(), c.color);
        let mut here: std::collections::BTreeMap<(String, Option<u32>), usize> = Default::default();
        for c in self.cars.iter().filter(|c| c.came == Came::Imported) {
            *here.entry(key(c)).or_default() += 1;
        }
        for sold in &self.sold_imports {
            *here.entry(sold.clone()).or_default() += 1;
        }
        let mut added = 0;
        for (i, car) in from.cars.iter().enumerate() {
            if let Some(n) = here.get_mut(&key(car)).filter(|n| **n > 0) {
                *n -= 1;
                continue;
            }
            let mut car = car.clone();
            // the parts' numbers go on from this career's
            let dials = std::mem::take(&mut car.dials);
            for p in &mut car.parts {
                self.parts_made = self.parts_made.saturating_add(1);
                for id in car.graded_on.iter_mut().filter(|id| **id == p.id) {
                    *id = self.parts_made;
                }
                if let Some(d) = dials.get(&p.id) {
                    car.dials.insert(self.parts_made, *d);
                }
                p.id = self.parts_made;
            }
            self.cars.push(car);
            added += 1;
            if self.current.is_none() && from.current == Some(i) {
                self.current = Some(self.cars.len() - 1);
            }
        }
        added
    }

    pub fn current_car(&self) -> Option<&OwnedCar> {
        self.current.and_then(|i| self.cars.get(i))
    }

    /// Makes car `i` the current car (an index past the end: an error, nothing changed).
    pub fn set_current(&mut self, i: usize) -> Result<(), String> {
        if i >= self.cars.len() {
            return Err(format!("garage: no car {i} (the garage has {})", self.cars.len()));
        }
        self.current = Some(i);
        Ok(())
    }

    /// The garage a GT2 save gives: every car by its content ID (GT2's own by code; a car the earlier port added
    /// by its content ID), its body when another, color, set-up, parts, value and dirt; the save's current car.
    pub fn from_save(s: &SaveGarage) -> Garage {
        let id_of = |code: u32| {
            s.added
                .iter()
                .find(|(c, _)| *c == code)
                .map(|(_, id)| id.clone())
                .or_else(|| crate::race_draw::car_id(code))
                .unwrap_or_else(|| format!("gt2-{}", GarageCar::code_text(code)))
        };
        let mut parts_made = 0;
        let cars = s
            .cars
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let d = s.details.get(i).copied().unwrap_or_default();
                let id = id_of(c.car);
                let body = (c.body != c.car).then(|| id_of(c.body));
                OwnedCar {
                    // GT2's set-up block only for GT2's own cars (an added car runs on its presented rows)
                    setup: id.starts_with("gt2-").then_some(c.setup),
                    presets: [None; gtauto::PRESETS],
                    id,
                    body,
                    color: Some(d.color),
                    mileage_m: None,
                    parts: parts::from_bits(d.parts, &mut parts_made),
                    graded_on: Vec::new(),
                    dials: Default::default(),
                    value: Some(d.value),
                    dirt: d.dirt,
                    came: Came::Imported,
                    day: None,
                }
            })
            .collect();
        Garage {
            cars,
            current: s.current,
            parts_made,
            ..Garage::default()
        }
    }

    /// The free drive on `course` (`-`: the default course) with the current car: a GT2 car with its set-up drives
    /// through GT2's car builder with that set-up (as `--garage`), any other car as the Arcade drives it.
    pub fn drive_request(&self, course: &str) -> Result<crate::DriveRequest, String> {
        let c = self.current_car().ok_or("the garage has no current car")?;
        let course = (course != "-").then(|| course.to_string());
        Ok(match (c.gt2_code(), c.setup) {
            (Some(code), Some(setup)) => {
                let body = c
                    .body
                    .as_deref()
                    .and_then(|b| b.strip_prefix("gt2-"))
                    .and_then(cardb::ids::CarId::from_code)
                    .map_or(code, |b| b.0);
                crate::DriveRequest {
                    course,
                    demo: 59,
                    garage: Some(GarageCar {
                        car: code,
                        body,
                        transmission: crate::race::ARCADE_TRANSMISSION,
                        setup,
                    }),
                    paint: c.color,
                    car: None,
                    own_setup: None,
                    parts: c.totals(),
                    mode: crate::race::RaceMode::Free,
                    tires: Default::default(),
                    field: None,
                    others: Vec::new(),
                    own_event: None,
                    league: None,
                    drivers: None,
                    kept: None,
                }
            }
            _ => crate::DriveRequest {
                course,
                demo: 59,
                garage: None,
                paint: c.color,
                car: Some(c.id.clone()),
                own_setup: c.setup.filter(|_| c.gt2_code().is_none()),
                parts: c.totals(),
                mode: crate::race::RaceMode::Free,
                tires: Default::default(),
                field: None,
                others: Vec::new(),
                own_event: None,
                league: None,
                drivers: None,
                kept: None,
            },
        })
    }

    /// A short text of the garage for the state dump: the count, the current car and an FNV-1a of the whole
    /// encoded garage (so any change shows).
    pub fn dump_line(&self) -> String {
        format!(
            "cars {} current {:?} {} hash {:016x}",
            self.cars.len(),
            self.current,
            self.current_car().map_or("-", |c| c.id.as_str()),
            crate::record::fnv1a(&file::encode(self))
        )
    }

    /// A test garage (the dev option `--test-garage IDS`): the cars named, stock, the first one current.
    pub fn test(ids: &[&str]) -> Garage {
        Garage {
            cars: ids.iter().map(|id| OwnedCar::stock(id, Came::Test)).collect(),
            current: (!ids.is_empty()).then_some(0),
            ..Garage::default()
        }
    }
}

/// A GT2 save offered for import (only read): its file name and the garage it gives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Import {
    pub name: String,
    pub garage: Garage,
    /// The save's credits, when read (shown on the offer only: an import brings cars, not GT2's money; C1).
    pub credits: Option<i64>,
}

impl Import {
    /// Reads a GT2 card or slot file at `path` (never written).
    pub fn read(path: &std::path::Path) -> Result<Import, String> {
        let s = SaveGarage::read(path)?;
        Ok(Import {
            name: cards::name_of(path),
            garage: Garage::from_save(&s),
            credits: s.credits,
        })
    }
}

/// The save file's bytes in an event (its Debug is the length, not the bytes).
#[derive(Clone, PartialEq, Eq)]
pub struct SaveBytes(pub Vec<u8>);

impl std::fmt::Debug for SaveBytes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SaveBytes({} bytes)", self.0.len())
    }
}

/// Writes the autosaves ([`crate::GameEvent::Save`]) and the ghosts to the save folder: on the writer thread (the tick never waits
/// for the disk), atomically, with one backup (`engine-storage`). `log` gets a line per write.
pub struct Writer {
    pub store: engine_storage::Store,
    /// The career's file in it ([`careers::file_name`]).
    pub file: String,
    pub log: fn(&str),
    pub health: SaveHealth,
    /// What was found in the place of the career's saved race.
    pub race: crate::saved::RaceFile,
}

/// Whether the save folder's files could be written the last time, for the draw side (the writes run on the writer
/// thread, after the tick that asked for them; nothing here reaches the game's state).
#[derive(Clone, Debug, Default)]
pub struct SaveHealth(std::sync::Arc<std::sync::Mutex<Health>>);

#[derive(Debug, Default)]
struct Health {
    /// The files whose last write failed, and why.
    failed: std::collections::BTreeMap<String, String>,
    /// A failure not told yet.
    news: Option<String>,
    /// The career still to be written.
    career: Option<OwedCareer>,
    /// The saved race still to be written or taken away.
    owed: Option<Owed>,
    /// No race is written in this session ([`crate::saved::RaceFile::Locked`]).
    race_locked: bool,
    /// The tick of the saved race written last.
    race_written: Option<u64>,
}

/// A career's last save, until it is on the disk.
#[derive(Debug)]
struct OwedCareer {
    store: engine_storage::Store,
    file: String,
    bytes: SaveBytes,
    log: fn(&str),
}

/// The saved race to write, or that it is over (None), until that was done.
#[derive(Debug)]
struct Owed {
    store: engine_storage::Store,
    name: String,
    /// Its career's file.
    career: String,
    race: Option<Box<crate::saved::SavedRace>>,
    /// A newer build's race may be in its place: it is moved aside first.
    newer: bool,
    log: fn(&str),
}

impl Owed {
    /// Why it could not be done. Ok(false): not yet, the career is not written.
    fn carry_out(&self, health: &SaveHealth) -> Result<bool, String> {
        use crate::saved;
        let newer = self.newer && saved::newer_there(&self.store, &self.name);
        let Some(s) = &self.race else {
            // (a race goes only after the career that it paid is on the disk)
            if health.lock().failed.contains_key(&self.career) {
                (self.log)(&format!("save: {} stays until {} is written", self.name, self.career));
                return Ok(false);
            }
            if newer {
                return Ok(true);
            }
            saved::forget(&self.store, &self.name)?;
            (self.log)(&format!("save: {} is over", self.name));
            return Ok(true);
        };
        let SaveBytes(b) = s.encode()?;
        if newer {
            let moved = self.store.set_aside(&self.name, true)?;
            (self.log)(&format!("save: a newer build's race moved aside: {moved:?}"));
        }
        self.store.write(&self.name, &b)?;
        (self.log)(&format!("save: {} written ({} bytes)", self.store.path(&self.name).display(), b.len()));
        Ok(true)
    }
}

impl SaveHealth {
    fn lock(&self) -> std::sync::MutexGuard<'_, Health> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// How writing file `name` went.
    pub fn wrote(&self, name: &str, r: &Result<(), String>) {
        let mut h = self.lock();
        match r {
            Ok(()) => {
                h.failed.remove(name);
                if h.failed.is_empty() {
                    h.news = None;
                }
            }
            Err(e) => {
                if h.failed.insert(name.to_string(), e.clone()).is_none() {
                    h.news = Some(e.clone());
                }
            }
        }
    }

    /// Something is not saved: the last write of one of the files failed.
    pub fn failing(&self) -> bool {
        !self.lock().failed.is_empty()
    }

    /// Writes the career that is still to be, if there is one: whether none is left. On the writer thread.
    fn career_now(&self) -> bool {
        let Some(o) = self.lock().career.take() else { return true };
        let r = engine_storage::again(|| o.store.write(&o.file, &o.bytes.0), Result::is_ok);
        self.wrote(&o.file, &r);
        match &r {
            Ok(()) => (o.log)(&format!("save: {} written ({} bytes)", o.store.path(&o.file).display(), o.bytes.0.len())),
            Err(e) => {
                (o.log)(&format!("save: not written: {e}"));
                self.lock().career.get_or_insert(o);
            }
        }
        r.is_ok()
    }

    /// Career `file` has another save now (its backup's): nothing is owed to it.
    pub(crate) fn drop_career(&self, file: &str) {
        let mine = {
            let mut h = self.lock();
            h.career.take_if(|o| o.file == file).is_some()
        };
        if mine {
            self.wrote(file, &Ok(()));
        }
    }

    /// Writes or takes away the saved race that is still to be, if there is one. On the writer thread: after each career
    /// that was written, and before the career or the game is left.
    fn race_now(&self) {
        let Some(o) = self.lock().owed.take() else { return };
        let r = o.carry_out(self);
        match &r {
            Ok(true) => {
                self.wrote(&o.name, &Ok(()));
                if let Some(s) = &o.race {
                    self.lock().race_written = Some(s.tick);
                }
                return;
            }
            Ok(false) => {}
            Err(e) => {
                (o.log)(&format!("save: {}: {e}", o.name));
                self.wrote(&o.name, &Err(e.clone()));
            }
        }
        self.lock().owed.get_or_insert(o);
    }

    /// Tries what could not be written or taken away once more: the career, then its saved race.
    pub fn race_again(&self) {
        let h = self.clone();
        engine_storage::writer::run(crate::files::OTHER, move || {
            h.career_now();
            h.race_now();
        });
    }

    /// The race under way is not on the disk as it was saved last.
    pub fn race_failing(&self) -> bool {
        let h = self.lock();
        h.race_locked || h.owed.as_ref().is_some_and(|o| h.failed.contains_key(&o.name))
    }

    /// The race saved at `tick` is on the disk.
    pub fn race_written(&self, tick: u64) -> bool {
        self.lock().race_written == Some(tick)
    }

    /// Whether this session writes no race.
    pub(crate) fn lock_race(&self, locked: bool) {
        self.lock().race_locked = locked;
    }

    /// Why a file could not be written, once each time it starts to fail.
    pub fn news(&self) -> Option<String> {
        self.lock().news.take()
    }
}

impl engine_core::Observer<crate::GameEvent> for Writer {
    fn observe(&mut self, e: &crate::GameEvent) {
        let (store, log, health) = (self.store.clone(), self.log, self.health.clone());
        let write = move |name: &str, b: &[u8]| {
            let r = store.write(name, b);
            health.wrote(name, &r);
            match &r {
                Ok(()) => log(&format!("save: {} written ({} bytes)", store.path(name).display(), b.len())),
                Err(e) => log(&format!("save: not written: {e}")),
            }
            r.is_ok()
        };
        match e {
            crate::GameEvent::Save(SaveBytes(b)) => {
                let owed = OwedCareer { store: self.store.clone(), file: self.file.clone(), bytes: SaveBytes(b.clone()), log };
                let health = self.health.clone();
                engine_storage::writer::run(crate::files::OTHER, move || {
                    health.lock().career = Some(owed);
                    if health.career_now() {
                        health.race_now();
                    }
                });
            }
            crate::GameEvent::SaveRace(s) => {
                use crate::saved::{self, RaceFile};
                if self.race == RaceFile::Locked {
                    return log("save: the saved race could not be moved aside, so none is written this time");
                }
                let name = saved::file_name(careers::slot_of(&self.file).unwrap_or(1));
                let newer = self.race == RaceFile::Newer;
                let owed = Owed { store: self.store.clone(), name, career: self.file.clone(), race: s.clone(), newer, log };
                let health = self.health.clone();
                engine_storage::writer::run(crate::files::OTHER, move || {
                    health.lock().owed = Some(owed);
                    health.race_now();
                });
            }
            // the bytes are made on the writer thread too: many ghosts take longer than a tick may
            crate::GameEvent::SaveGhosts(g) => {
                use crate::ghost::chunk;
                let g = g.0.clone();
                engine_storage::writer::run(crate::files::OTHER, move || {
                    write(chunk::FILE, &chunk::file_encode(&g));
                });
            }
            _ => {}
        }
    }
}

/// The garage of career `slot` in save folder `dir` (None: no save to go on from), and what to tell the player about it.
///
/// A save the game cannot read is never written over: it is moved aside under another
/// name (`career.gtls.unread-N`) and the backup is used; with no good backup both are moved aside and the garage
/// starts empty. An error: a file could not be moved aside, so the caller must not save in this session.
pub fn load(dir: &std::path::Path, slot: u32) -> Result<(Option<Garage>, Option<String>), String> {
    let name = careers::file_name(slot);
    let s = engine_storage::Store::new(dir);
    let names = |v: &[std::path::PathBuf]| {
        let v: Vec<_> = v.iter().filter_map(|p| p.file_name()).map(|n| n.to_string_lossy()).collect();
        v.join(", ")
    };
    match s.load(&name, file::decode) {
        engine_storage::Settled::Nothing => Ok((None, None)),
        engine_storage::Settled::File(garage) => Ok((Some(garage), None)),
        engine_storage::Settled::Refused { value: Some(garage), why, moved } => {
            let moved = moved.map_err(|e| format!("{why}; {e}"))?;
            crate::race::log(&format!("garage: {why}"));
            let note = match moved.as_slice() {
                [] => "Your save was missing. Its backup was loaded.".to_string(),
                m => format!("Your save could not be read. Its backup was loaded; the save is kept as {}.", names(m)),
            };
            Ok((Some(garage), Some(note)))
        }
        engine_storage::Settled::Refused { value: None, why, moved } => {
            let mut moved = moved.map_err(|e| format!("{why}; {e}"))?;
            crate::race::log(&format!("garage: {why}"));
            // (its race under way goes with it: the career that begins in its place must not have it)
            let race = s.set_aside(&crate::saved::file_name(slot), true);
            crate::race::log(&format!("garage: its saved race: {race:?}"));
            moved.extend(race.unwrap_or_default());
            Ok((
                None,
                Some(format!("Your save could not be read. It is kept as {}.", names(&moved))),
            ))
        }
    }
}

/// The units the Garage page shows (the Controls' speed units: mph gives lbs., km/h gives kg; power is in hp).
pub fn units(u: hud::Units) -> menu::garage::Units {
    match u {
        hud::Units::Mph => menu::garage::Units::Us,
        hud::Units::Kmh => menu::garage::Units::Metric,
    }
}

/// A car's name with its year (`'97`), once: many names already hold it ("Skyline GT '99", "RoadCar'97", GT4's
/// "CL 3.2 Type-S `01", some with more words after it).
pub fn with_year(name: &str, year: Option<u16>) -> String {
    let Some(y) = year else {
        return name.to_string();
    };
    let yy = format!("{:02}", y % 100);
    let has = name.match_indices(&yy).any(|(i, _)| {
        name[..i].ends_with(['\'', '`', '\u{2019}']) && !name[i + 2..].starts_with(|c: char| c.is_ascii_digit())
    });
    if has { name.to_string() } else { format!("{name} '{yy}") }
}

/// The top bar's current car: its name (with the year), and its power, weight and drive.
pub fn top_bar(row: Option<&menu::garage::Row>, u: hud::Units) -> (String, String) {
    let Some(r) = row else {
        return ("No current car".into(), "Pick one in the Garage".into());
    };
    let name = with_year(&r.name, r.year);
    let u = units(u);
    let mut line = Vec::new();
    if let Some(w) = r.power_w {
        line.push(menu::garage::power_text(w));
    }
    if let Some(m) = r.mass_kg {
        line.push(menu::garage::mass_text(m, u));
    }
    if let Some(l) = r.layout {
        line.push(menu::garage::layout_word(l).to_string());
    }
    (name, line.join(" / "))
}

/// The top bar's career texts: the current car (name, line), the credits and the day (C1: `bind` keys `car-name`,
/// `car-line`, `credits`, `day` in the layout).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TopBar {
    pub car: (String, String),
    pub credits: String,
    pub day: String,
}

impl TopBar {
    pub fn of(row: Option<&menu::garage::Row>, u: hud::Units, p: &Progress) -> TopBar {
        TopBar {
            car: top_bar(row, u),
            credits: p.credits_text(),
            day: p.day_text(),
        }
    }
}

/// The Arcade's Home Garage: the garage's cars (garage index, content ID), the current car first.
pub fn home(g: &Garage) -> Vec<(usize, String)> {
    let mut v: Vec<(usize, String)> = g.cars.iter().enumerate().map(|(i, c)| (i, c.id.clone())).collect();
    if let Some(c) = g.current.filter(|&c| c < v.len()) {
        let cur = v.remove(c);
        v.insert(0, cur);
    }
    v
}

/// Each of the garage's cars as it is owned (its body, color, and its figures from `shop`), by garage index.
pub fn looks(g: &Garage, shop: Option<&shop::Shop>) -> Vec<menu::arcade::Look> {
    g.cars
        .iter()
        .map(|c| {
            let f = shop.and_then(|s| s.figures(c));
            menu::arcade::Look {
                id: c.body.as_ref().unwrap_or(&c.id).clone(),
                color: c.color,
                wheel: c.wheel(),
                power_w: f.as_ref().and_then(|f| f.power_w),
                mass_kg: f.as_ref().and_then(|f| f.mass_kg),
                curve: f.as_ref().and_then(|f| f.curve.clone()),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests;
