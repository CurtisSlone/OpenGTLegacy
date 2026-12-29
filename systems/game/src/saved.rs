//! The long race under way, saved at the player's last pit stop: one a career, in a
//! file of its own beside the career's, so that a damaged one never costs the career.
//!
//! ```text
//! "GTLR"  u16 version (1)  u16 0  u32 length of the body  the body  u32 CRC-32 of the body
//! the body: chunks, each a tag of 4 letters, u32 length, bytes; unknown ones are passed over
//!   HEAD  text, a `key value` line each: the race asked for, its physics, the player's car; unknown keys are passed over
//!   EVNT  the event's record when it is one of the game's own
//!   STAT  the race itself ([`physics::kept`])
//! ```
//!
//! It is made when the stop begins and taken away when its race is finished, not when it is left. Continue and the pause
//! menu's Restart both build the race as at its start and put this into it.

use engine_storage::bytes::{Fault, Reader, Refuse, crc32, put_chunk};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use menu::events::{Hall, Row};
use ovol::format::codec::{decode_record, encode_record};
use physics::kept::{No, Notes};
use physics::{Level, ModelKind, PhysicsChoice};

use crate::DriveRequest;
use crate::drivers::{self, Choice};
use crate::events::leagues::SetPhysics;
use crate::events::programs::OwnEvent;
use crate::garage::SaveBytes;
use crate::mixed::Rival;
use crate::race::{RaceMode, RaceSession, ordinal};

const MAGIC: &[u8; 4] = b"GTLR";
const VERSION: u16 = 1;

/// The id of the row that goes on with it.
pub const SAVED: &str = "saved";

/// The saved race's file of career `slot`, beside [`crate::garage::careers::file_name`]'s.
pub fn file_name(slot: u32) -> String {
    match slot {
        0 | 1 => "race.gtlr".into(),
        n => format!("race-{n}.gtlr"),
    }
}

/// What a race taken up has from its save and not from the options of today. In neither the request's words nor the dump.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kept {
    pub physics: PhysicsChoice,
    /// The computer driver's version ([`crate::pad::Controls::computer_driver`]).
    pub driver: u8,
    /// The driver takes touches as allowed.
    pub rubs: bool,
    /// Its cars, the player's among them (None: the event's own number; a file without the `cars` line).
    pub cars: Option<usize>,
}

/// A race saved.
#[derive(Clone, PartialEq)]
pub struct SavedRace {
    /// The hall the event was entered from.
    pub hall: Hall,
    /// The race asked for, all of it settled: its field, its driver's styles, its league, its event's record.
    pub request: DriveRequest,
    /// The player's car: its place in the garage and its content ID.
    pub car: Option<(usize, String)>,
    pub top_speed: f64,
    /// The event's name, and where the race stands (`Lap 84 of 225, 6th, 2:17:33`).
    pub name: String,
    pub said: String,
    /// The lap the stop was on.
    pub lap: u32,
    /// The tick of this session it was made on (0: read from the file).
    pub tick: u64,
    state: Arc<Vec<u8>>,
}

impl std::fmt::Debug for SavedRace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SavedRace({}: {}, {} bytes)", self.name, self.said, self.state.len())
    }
}

/// Whether `r` is a race that is saved at its stops: an endurance event's, driven by one player.
pub fn is_long(r: &RaceSession) -> bool {
    r.endurance && r.racing == 1 && matches!(r.request.mode, RaceMode::Event { .. })
}

impl SavedRace {
    /// The race as it is now. None: it cannot be kept.
    pub fn of(r: &RaceSession, hall: Hall, car: Option<(usize, String)>, tick: u64) -> Option<SavedRace> {
        let state = Arc::new(r.model.keep()?);
        let w = r.model.world();
        let lap = w.cars.laps.rows.first().map_or(1, |l| l.lap.max(1)) as u32;
        let mut request = r.request.clone();
        request.kept = Some(Kept {
            physics: r.controls.physics.clone(),
            driver: r.controls.computer_driver,
            rubs: computer_driver::drivers_of(&w.race.drivers).is_none_or(|d| d.rubs),
            cars: Some(w.car_count()),
        });
        let of = if r.minutes.is_none() { format!(" of {}", r.laps) } else { String::new() };
        let place = r.place(0).map(|p| format!(", {}", ordinal(p))).unwrap_or_default();
        let s = physics::PhysicsModel::race(&r.model).clock as u32;
        let said = format!("Lap {lap}{of}{place}, {}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60);
        let name = r.event_name.replace(['\n', '\r'], " ");
        Some(SavedRace { hall, request, car, top_speed: r.top_speed, name, said, lap, tick, state })
    }

    /// It is the race that `req` asks for. The seed is drawn from the event and the day, and an entry costs a day, so two
    /// entries of one event differ.
    pub fn is_of(&self, req: &DriveRequest) -> bool {
        let of = |r: &DriveRequest| match r.mode {
            RaceMode::Event { code, seed, round } => Some((code, seed, round)),
            _ => None,
        };
        of(req).is_some() && of(req) == of(&self.request)
    }

    /// Puts it into the same race, just built, and says how for the log. When the course or a car has changed since, the cars
    /// go on from rest where they stood, and the second word is what the player is told. On an error `r` is as it was.
    pub fn restore(&self, r: &mut RaceSession) -> Result<(String, Option<&'static str>), String> {
        let how = match r.model.take_up(&self.state) {
            Ok(Notes { lacks, unknown }) => (format!("as it was (new here: {lacks:?}, gone: {unknown:?})"), None),
            Err(No::Other(why)) => {
                r.model.set_down(&self.state).map_err(|e| e.to_string())?;
                (format!("set down: {why}"), Some("From another version: the cars start from where they stood."))
            }
            Err(e) => return Err(e.to_string()),
        };
        r.camera.begin(&r.model)?;
        r.top_speed = self.top_speed;
        r.saved_lap = Some(self.lap);
        Ok(how)
    }

    /// Hall `h` lists it: the one it was entered from, and the endurance league.
    pub fn shown_in(&self, h: Hall) -> bool {
        h == self.hall || h == Hall::LongRaces
    }

    /// Its row, the first of its hall.
    pub fn row(&self, roots: &[PathBuf]) -> Row {
        Row {
            id: SAVED.into(),
            name: format!("Continue: {}", self.name),
            sub: self.said.clone(),
            course: self.request.course.clone(),
            refused: self.lacks(roots),
            ..Row::default()
        }
    }

    /// What it needs and the installs do not have.
    fn lacks(&self, roots: &[PathBuf]) -> Option<String> {
        use ovol::models::container::kind::Kind;
        let q = &self.request;
        let cars = q.field.iter().flatten().filter_map(|r| if let Rival::Car { id, .. } = r { Some(id) } else { None });
        let cars = cars.chain(&q.car).map(|id| (id, Kind::Car));
        let course = q.course.iter().filter(|c| c.contains('-')).map(|id| (id, Kind::Physics));
        let gone = cars.chain(course).find(|(id, kind)| crate::race::root_with(roots, id, *kind).is_none())?;
        let game = match gone.0.split('-').next() {
            Some("gt1") => "Gran Turismo 1",
            Some("gt3") => "Gran Turismo 3",
            Some("gt4") => "Gran Turismo 4",
            _ => "Gran Turismo 2",
        };
        Some(format!("Needs {game}"))
    }

    pub fn encode(&self) -> Result<SaveBytes, String> {
        let q = &self.request;
        let mut head = format!("build {}\nhall {}\nrequest {}\n", env!("CARGO_PKG_VERSION"), self.hall.screen(), q.words());
        let mut line = |k: &str, v: String| {
            head += &format!("{k} {v}\n");
        };
        if let Some(p) = q.paint {
            line("paint", p.to_string());
        }
        match &q.drivers {
            Some(Choice::Styles(s)) => line("styles", drivers::word(s)),
            _ => line("styles", "-".into()),
        }
        let k = q.kept.as_ref().ok_or("a saved race without its physics")?;
        let m = &k.physics.modern;
        line("physics", format!("{} {} {} {}", k.physics.model.name(), m.generation, m.rate, m.set).trim_end().into());
        line("driver", k.driver.to_string());
        line("rubs", if k.rubs { "on" } else { "off" }.into());
        if let Some(n) = k.cars {
            line("cars", n.to_string());
        }
        if let Some(l) = &q.league {
            line("league", format!("{} {}", l.league.screen(), l.level.key()));
        }
        if let Some((n, id)) = &self.car {
            line("car", format!("{n} {id}"));
        }
        line("top-speed", format!("{:?}", self.top_speed));
        line("lap", self.lap.to_string());
        line("name", self.name.clone());
        line("said", self.said.clone());
        let mut body = Vec::new();
        put_chunk(&mut body, b"HEAD", head.as_bytes());
        if let Some(e) = &q.own_event {
            put_chunk(&mut body, b"EVNT", &encode_record(&*e.0).map_err(|e| e.0)?);
        }
        put_chunk(&mut body, b"STAT", &self.state);
        let mut b = MAGIC.to_vec();
        b.extend_from_slice(&VERSION.to_le_bytes());
        b.extend_from_slice(&[0, 0]);
        b.extend_from_slice(&(body.len() as u32).to_le_bytes());
        b.extend_from_slice(&body);
        b.extend_from_slice(&crc32(&body).to_le_bytes());
        Ok(SaveBytes(b))
    }

    pub fn decode(b: &[u8]) -> Result<SavedRace, Refused> {
        fn u32_at(b: &[u8], at: usize) -> Option<u32> {
            Some(u32::from_le_bytes(b.get(at..at.checked_add(4)?)?.try_into().ok()?))
        }
        if b.get(..4) != Some(MAGIC) {
            return Err(Refused::Damaged("not a saved race"));
        }
        let cut = Refused::Damaged("cut short");
        let end = u32_at(b, 8).and_then(|n| (n as usize).checked_add(12)).ok_or(cut.clone())?;
        let body = b.get(12..end).ok_or(cut)?;
        if b.len() != end + 4 || u32_at(b, end) != Some(crc32(body)) {
            return Err(Refused::Damaged("its checksum does not fit"));
        }
        // whole, so what this build cannot read in it another one wrote
        let version = u16::from_le_bytes([b[4], b[5]]);
        if version != VERSION {
            return Err(Refused::Newer(format!("version {version}; this build reads {VERSION}")));
        }
        SavedRace::read_body(body).map_err(Refused::Newer)
    }

    fn read_body(body: &[u8]) -> Result<SavedRace, String> {
        let (mut head, mut event, mut state) = (None, None, None);
        let mut chunks = Reader::new(body, CutShort);
        while !chunks.done() {
            let (tag, data) = chunks.chunk()?;
            match &tag {
                b"HEAD" => head = Some(std::str::from_utf8(data).map_err(|_| "HEAD is not text")?),
                b"EVNT" => event = Some(OwnEvent::new(decode_record(data, "EVNT").map_err(|e| e.0)?)),
                b"STAT" => state = Some(data.to_vec()),
                _ => {}
            }
        }
        let mut s = read_head(head.ok_or("no HEAD")?)?;
        s.request.own_event = event;
        s.state = Arc::new(state.ok_or("no STAT")?);
        Ok(s)
    }
}

/// The error of a chunk the body's bytes end in.
struct CutShort;

impl Refuse for CutShort {
    type Error = String;
    fn refuse(&self, _: Fault) -> String {
        "a chunk is cut short".into()
    }
}

fn read_head(text: &str) -> Result<SavedRace, String> {
    let mut lines: std::collections::HashMap<&str, &str> = Default::default();
    for l in text.lines() {
        let (k, v) = l.split_once(' ').unwrap_or((l, ""));
        lines.insert(k, v);
    }
    let get = |k: &str| lines.get(k).copied();
    let need = |k: &str| get(k).ok_or_else(|| format!("no {k}"));
    let bad = |k: &str| format!("{k} {:?}", get(k).unwrap_or(""));
    let hall = Hall::parse(need("hall")?).ok_or_else(|| bad("hall"))?;
    let mut request = DriveRequest::parse(&need("request")?.split(' ').collect::<Vec<_>>())?;
    if !matches!(request.mode, RaceMode::Event { .. }) {
        return Err(bad("request"));
    }
    request.paint = get("paint").map(str::parse).transpose().map_err(|_| bad("paint"))?;
    request.drivers = Some(match need("styles")? {
        "-" => Choice::Gt2,
        s => Choice::Styles(drivers::parse(s)?),
    });
    let mut w = need("physics")?.splitn(4, ' ');
    let mut physics = PhysicsChoice { model: w.next().and_then(ModelKind::parse).ok_or_else(|| bad("physics"))?, ..Default::default() };
    physics.modern.generation = w.next().and_then(|n| n.parse().ok()).ok_or_else(|| bad("physics"))?;
    physics.modern.rate = w.next().and_then(|n| n.parse().ok()).ok_or_else(|| bad("physics"))?;
    physics.modern.set = w.next().unwrap_or("").into();
    physics.modern.check()?;
    let driver = need("driver")?.parse().map_err(|_| bad("driver"))?;
    if driver > computer_driver::DRIVER {
        return Err(bad("driver"));
    }
    request.league = match get("league") {
        None => None,
        Some(l) => {
            let (h, level) = l.split_once(' ').ok_or_else(|| bad("league"))?;
            let (league, level) = Hall::parse(h).zip(Level::parse(level)).ok_or_else(|| bad("league"))?;
            Some(SetPhysics { league, level, choice: physics.clone() })
        }
    };
    let cars = get("cars").map(str::parse).transpose().map_err(|_| bad("cars"))?;
    request.kept = Some(Kept { physics, driver, rubs: need("rubs")? == "on", cars });
    let car = get("car").and_then(|c| c.split_once(' ')).and_then(|(n, id)| Some((n.parse().ok()?, id.to_string())));
    Ok(SavedRace {
        hall,
        request,
        car,
        top_speed: get("top-speed").and_then(|v| v.parse().ok()).filter(|v: &f64| v.is_finite()).unwrap_or(0.0),
        name: need("name")?.into(),
        said: need("said")?.into(),
        lap: need("lap")?.parse().map_err(|_| bad("lap"))?,
        tick: 0,
        state: Default::default(),
    })
}

/// Why a file is no race this build can go on with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Cut short, changed, or something else.
    Damaged(&'static str),
    /// Whole, from a build that knows more.
    Newer(String),
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refused::Damaged(w) => write!(f, "damaged: {w}"),
            Refused::Newer(w) => write!(f, "from a newer build: {w}"),
        }
    }
}

/// What is in the place of the career's saved race as the session starts, for the writer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RaceFile {
    /// Nothing, or a race of the game's own.
    #[default]
    Ours,
    /// A newer build's, left there: moved aside before another race is written.
    Newer,
    /// One that could be neither read nor moved aside: no race is written in this session.
    Locked,
}

/// A newer build's race is in `name`'s place, or is its backup.
pub fn newer_there(s: &engine_storage::Store, name: &str) -> bool {
    let newer = |p: PathBuf| std::fs::read(p).is_ok_and(|b| matches!(SavedRace::decode(&b), Err(Refused::Newer(_))));
    newer(s.path(name)) || newer(s.backup_path(name))
}

/// Takes the saved race `name` and its backup away. None there is no error: most careers have none.
pub fn forget(s: &engine_storage::Store, name: &str) -> Result<(), String> {
    let forget = || {
        let there = [s.path(name), s.backup_path(name)].iter().any(|p| !matches!(p.try_exists(), Ok(false)));
        if there { s.remove(name) } else { Ok(()) }
    };
    engine_storage::again(forget, Result::is_ok)
}

/// Career `from`'s saved race for its copy `to`, when it has a whole one.
pub fn copy(s: &engine_storage::Store, from: u32, to: u32) -> Result<(), String> {
    let Ok(b) = std::fs::read(s.path(&file_name(from))) else { return Ok(()) };
    if let Err(Refused::Damaged(_)) = SavedRace::decode(&b) {
        return Ok(());
    }
    s.create(&file_name(to), &b)
}

/// What [`load`] found.
#[derive(Debug, Default, PartialEq)]
pub struct Found {
    pub race: Option<SavedRace>,
    /// What to tell the player.
    pub note: Option<String>,
    pub file: RaceFile,
}

/// The race saved with career `slot` in `dir`. One that cannot be read is moved aside under another name, as a career is, and
/// the career goes on without it; a newer build's stays where it is.
pub fn load(dir: &Path, slot: u32) -> Found {
    let name = file_name(slot);
    let s = engine_storage::Store::new(dir);
    let newer = std::cell::Cell::new(false);
    let check = |b: &[u8]| {
        SavedRace::decode(b).map_err(|e| {
            newer.set(newer.get() || matches!(e, Refused::Newer(_)));
            e.to_string()
        })
    };
    let got = s.read_again(&name, check, || newer.get());
    if newer.get() {
        crate::race::log(&format!("saved race: {}", got.map_or_else(|e| e, |_| "its backup is not used".into())));
        let note = Some("Your saved race needs a newer version of the game.".into());
        return Found { race: None, note, file: RaceFile::Newer };
    }
    let (race, why, moved) = match s.settle(&name, got) {
        engine_storage::Settled::Nothing => return Found::default(),
        engine_storage::Settled::File(race) => return Found { race: Some(race), ..Found::default() },
        engine_storage::Settled::Refused { value, why, moved } => (value, why, moved),
    };
    crate::race::log(&format!("saved race: {why}; set aside: {moved:?}"));
    let file = if moved.is_ok() { RaceFile::Ours } else { RaceFile::Locked };
    let note = match (&race, file) {
        (_, RaceFile::Locked) => "Your saved race is held by another program. No race is saved this time.",
        (Some(_), _) => "Your saved race could not be read. The one from the stop before was loaded.",
        (None, _) => "Your saved race could not be read. The career is as it was.",
    };
    Found { race, note: Some(note.into()), file }
}

#[cfg(test)]
mod live;

#[cfg(test)]
pub(crate) mod tests;
