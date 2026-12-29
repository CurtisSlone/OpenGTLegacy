//! The careers in the save folder: as many as the player likes, a file each.
//!
//! `career.gtls` is the first, `career-2.gtls`, `career-3.gtls` ... the others ([`file_name`]), each with its one backup
//! (`engine-storage`). A career's number is its place in those names and never changes; its own name is in the file
//! ([`super::Garage::name`]). [`LAST`] is a line of text with the file of the career played last.
//!
//! The game's state knows the careers as a list ([`Careers`]), read from the folder at the start ([`scan`]) and again
//! after everything done to a file. What the player asks for goes out as an event ([`Op`]); the [`Desk`] does it on the
//! writer thread, in order with the autosaves, reads the folder again and has the list ready as a command for the next
//! tick. So the list in the state is what the disk had, a recording has it, and a replay touches no file.
//!
//! No file is ever written over by another career: a new career and a copy take a number that has neither a file nor a
//! backup ([`free_slot`]).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use engine_storage::Store;

use super::{Garage, file};
use crate::{GameCommand, GameEvent, Session, saved};

/// The file naming the career played last.
pub const LAST: &str = "last-career.txt";
/// The longest name, characters.
pub const NAME_MOST: usize = 24;

/// Career `slot`'s file (1: the first).
pub fn file_name(slot: u32) -> String {
    match slot {
        0 | 1 => file::FILE.to_string(),
        n => format!("career-{n}.gtls"),
    }
}

/// The career whose file is called `name` (None: it is no career's file).
pub fn slot_of(name: &str) -> Option<u32> {
    if name == file::FILE {
        return Some(1);
    }
    let n: u32 = name.strip_prefix("career-")?.strip_suffix(".gtls")?.parse().ok()?;
    (n > 1 && file_name(n) == name).then_some(n)
}

/// A name as it is kept: without spaces around it and no longer than [`NAME_MOST`] (None: nothing left).
pub fn tidy_name(s: &str) -> Option<String> {
    let t: String = s.trim().chars().filter(|c| !c.is_control()).take(NAME_MOST).collect();
    Some(t.trim_end().to_string()).filter(|t| !t.is_empty())
}

/// What a save says of its career.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub name: Option<String>,
    /// The current car's name (empty: none).
    pub car: String,
    pub credits: i64,
    pub cars: u32,
    pub day: u32,
}

impl Summary {
    fn of(g: &Garage, car: String) -> Summary {
        let p = &g.progress;
        Summary { name: g.name.clone(), car, credits: p.credits, cars: g.cars.len() as u32, day: p.day }
    }
}

/// A file as it was found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Found {
    #[default]
    Missing,
    /// It is there and cannot be read.
    Unread,
    Good(Summary),
}

impl Found {
    pub fn good(&self) -> Option<&Summary> {
        match self {
            Found::Good(s) => Some(s),
            _ => None,
        }
    }
}

/// A career in the save folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Career {
    pub slot: u32,
    pub save: Found,
    pub backup: Found,
    /// When it was played last, in words ("3 days ago").
    pub played: String,
}

impl Career {
    /// Its name: its own, its backup's, or its number.
    pub fn name(&self) -> String {
        let own = self.save.good().or(self.backup.good()).and_then(|s| s.name.clone());
        own.unwrap_or_else(|| format!("Career {}", self.slot))
    }
}

/// The careers a session knows, and which is the one played (it need not have a file yet).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Careers {
    pub running: u32,
    pub list: Vec<Career>,
}

impl Careers {
    /// The one played has a save to go on from.
    pub fn runs(&self) -> bool {
        self.get(self.running).is_some_and(|c| c.save.good().or(c.backup.good()).is_some())
    }

    pub fn get(&self, slot: u32) -> Option<&Career> {
        self.list.iter().find(|c| c.slot == slot)
    }

    /// The number a new career gets.
    pub fn next(&self) -> u32 {
        (1..).find(|n| self.get(*n).is_none()).unwrap_or(1)
    }

    /// As text: the running career's number, then a line a career of tab-separated words.
    pub fn text(&self) -> String {
        let clean = |s: &str| s.replace(['\t', '\n', '\r'], " ");
        let found = |f: &Found| match f {
            Found::Missing => "missing\t\t\t0\t0\t0".to_string(),
            Found::Unread => "unread\t\t\t0\t0\t0".to_string(),
            Found::Good(s) => {
                let name = clean(s.name.as_deref().unwrap_or(""));
                format!("good\t{name}\t{}\t{}\t{}\t{}", clean(&s.car), s.credits, s.cars, s.day)
            }
        };
        let mut t = format!("{}\n", self.running);
        for c in &self.list {
            t += &format!("{}\t{}\t{}\t{}\n", c.slot, clean(&c.played), found(&c.save), found(&c.backup));
        }
        t
    }

    pub fn parse(t: &str) -> Result<Careers, String> {
        let mut lines = t.lines();
        let running = lines.next().and_then(|l| l.parse().ok()).ok_or("careers: no first line")?;
        let mut list = Vec::new();
        for l in lines {
            let bad = || format!("careers: {l:?}");
            let w: Vec<&str> = l.split('\t').collect();
            let [slot, played, a @ ..] = &w[..] else { return Err(bad()) };
            if a.len() != 12 {
                return Err(bad());
            }
            let found = |w: &[&str]| -> Result<Found, String> {
                Ok(match w[0] {
                    "missing" => Found::Missing,
                    "unread" => Found::Unread,
                    "good" => Found::Good(Summary {
                        name: Some(w[1].to_string()).filter(|n| !n.is_empty()),
                        car: w[2].to_string(),
                        credits: w[3].parse().map_err(|_| bad())?,
                        cars: w[4].parse().map_err(|_| bad())?,
                        day: w[5].parse().map_err(|_| bad())?,
                    }),
                    _ => return Err(bad()),
                })
            };
            list.push(Career {
                slot: slot.parse().map_err(|_| bad())?,
                played: played.to_string(),
                save: found(&a[..6])?,
                backup: found(&a[6..])?,
            });
        }
        Ok(Careers { running, list })
    }
}

/// How long ago `t` was, in words.
fn ago(t: SystemTime) -> String {
    let s = SystemTime::now().duration_since(t).unwrap_or(Duration::ZERO).as_secs();
    match (s / 3600, s / 86400) {
        (0, _) => "less than an hour ago".into(),
        (1, _) => "an hour ago".into(),
        (h, 0) => format!("{h} hours ago"),
        (_, 1) => "a day ago".into(),
        (_, d) => format!("{d} days ago"),
    }
}

/// The numbers of the careers with a file or a backup in `dir`, in order.
fn slots(dir: &Path) -> Vec<u32> {
    let names = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.file_name());
    let mut v: Vec<u32> = names
        .filter_map(|n| n.to_str().and_then(|n| slot_of(n.strip_suffix(".bak").unwrap_or(n))))
        .collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// The lowest number with neither a file nor a backup in `dir`.
pub fn free_slot(dir: &Path) -> u32 {
    let there = slots(dir);
    (1..).find(|n| !there.contains(n)).unwrap_or(1)
}

/// The careers in `dir`, only read; the cars' names come from the install `roots`.
pub fn scan(dir: &Path, roots: &[PathBuf], running: u32) -> Careers {
    let store = Store::new(dir);
    let mut cars: Vec<(String, Option<String>, bool, u64)> = Vec::new();
    let mut read = |p: PathBuf| -> Result<Option<Garage>, ()> {
        match std::fs::read(p) {
            Ok(b) => match file::decode(&b) {
                Ok(g) => {
                    cars.extend(g.current_car().map(|c| (c.id.clone(), c.body.clone(), c.setup.is_some(), 0)));
                    Ok(Some(g))
                }
                Err(_) => Err(()),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(()),
        }
    };
    let files: Vec<_> = slots(dir)
        .into_iter()
        .map(|n| (n, read(store.path(&file_name(n))), read(store.backup_path(&file_name(n)))))
        .collect();
    let names: std::collections::HashMap<String, String> =
        menu::garage::rows_of(roots, &cars).into_iter().map(|r| (r.id, r.name)).collect();
    let found = |g: Result<Option<Garage>, ()>| match g {
        Err(()) => Found::Unread,
        Ok(None) => Found::Missing,
        Ok(Some(g)) => {
            let car = g.current_car().map(|c| names.get(&c.id).unwrap_or(&c.id).clone());
            Found::Good(Summary::of(&g, car.unwrap_or_default()))
        }
    };
    let when = |n: u32| {
        let at = |p: PathBuf| std::fs::metadata(p).and_then(|m| m.modified()).ok();
        let f = file_name(n);
        at(store.path(&f)).or_else(|| at(store.backup_path(&f))).map(ago).unwrap_or_default()
    };
    let list = files
        .into_iter()
        .map(|(slot, a, b)| Career { slot, save: found(a), backup: found(b), played: when(slot) })
        .collect();
    Careers { running, list }
}

/// The career to go on with: the one played last, else the first, else the one whose file is the newest, else the first
/// (which has no file then).
pub fn last(dir: &Path) -> u32 {
    let there = slots(dir);
    let said = std::fs::read_to_string(dir.join(LAST)).ok().and_then(|t| slot_of(t.trim()));
    if let Some(n) = said.filter(|n| there.contains(n)) {
        return n;
    }
    if there.contains(&1) {
        return 1;
    }
    let store = Store::new(dir);
    let time = |n: &u32| std::fs::metadata(store.path(&file_name(*n))).and_then(|m| m.modified()).ok();
    there.iter().copied().max_by_key(time).unwrap_or(1)
}

/// Writes down that career `slot` is the one played.
pub fn remember(dir: &Path, slot: u32) -> Result<(), String> {
    Store::new(dir).rewrite(LAST, format!("{}\n", file_name(slot)).as_bytes())
}

// ---- what is done to a file ----

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    /// Only read the folder again.
    Look,
    /// Not for the career that is played (its name is the garage's: an autosave has it).
    Rename(u32, String),
    Copy(u32),
    /// The file and its backup.
    Delete(u32),
    /// The backup becomes the save, and the save the backup; a save that cannot be read is set aside.
    Revert(u32),
}

impl Op {
    /// Does it in `dir`: what there is to say about it.
    pub fn run(&self, dir: &Path) -> Result<Option<String>, String> {
        let s = Store::new(dir);
        let read = |p: PathBuf| -> Result<Garage, String> {
            let b = std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
            file::decode(&b).map_err(|e| format!("{}: {e}", p.display()))
        };
        match self {
            Op::Look => Ok(None),
            Op::Rename(n, name) => {
                let f = file_name(*n);
                let mut g = read(s.path(&f))?;
                g.name = tidy_name(name);
                s.rewrite(&f, &file::encode(&g))?;
                Ok(None)
            }
            Op::Copy(n) => {
                let mut g = read(s.path(&file_name(*n)))?;
                let was = g.name.clone().unwrap_or_else(|| format!("Career {n}"));
                let cut: String = was.chars().take(NAME_MOST - " copy".len()).collect();
                let name = format!("{} copy", cut.trim_end());
                g.name = Some(name.clone());
                let to = free_slot(dir);
                // (its race under way first: a copy without it is a career all the same, a race without one is none)
                saved::forget(&s, &saved::file_name(to))?;
                saved::copy(&s, *n, to)?;
                s.create(&file_name(to), &file::encode(&g))?;
                Ok(Some(format!("Copied as {name}.")))
            }
            Op::Delete(n) => {
                // (its race first: one that is held leaves the career whole, and none is left behind for the next in its place)
                saved::forget(&s, &saved::file_name(*n))?;
                s.remove(&file_name(*n))?;
                Ok(Some("Deleted.".into()))
            }
            Op::Revert(n) => {
                let f = file_name(*n);
                let b = std::fs::read(s.backup_path(&f)).map_err(|e| format!("{}: {e}", s.backup_path(&f).display()))?;
                file::decode(&b).map_err(|e| format!("the backup: {e}"))?;
                if read(s.path(&f)).is_err() {
                    s.set_aside(&f, false)?;
                    s.rewrite(&f, &b)?;
                } else {
                    // (the save that was becomes the backup: going back again undoes it)
                    s.write(&f, &b)?;
                }
                Ok(Some("The backup is the save now.".into()))
            }
        }
    }
}

/// Does what the Saves page asks for (an observer of the game's events), on the writer thread.
#[derive(Clone)]
pub struct Desk {
    pub dir: PathBuf,
    pub roots: Vec<PathBuf>,
    pub running: u32,
    pub log: fn(&str),
    pub done: Done,
    pub health: super::SaveHealth,
}

/// What the desks have for the next tick, and the memory cards' files as they were last seen.
#[derive(Clone, Debug, Default)]
pub struct Done {
    back: Arc<Mutex<Vec<GameCommand>>>,
    pub(super) seen: super::cards::Seen,
}

impl Done {
    pub(super) fn put(&self, v: impl IntoIterator<Item = GameCommand>) {
        self.back.lock().unwrap_or_else(PoisonError::into_inner).extend(v);
    }

    /// What came for a game that is gone.
    pub fn drop_all(&self) {
        self.take();
        self.seen.forget();
    }

    pub fn take(&self) -> Vec<GameCommand> {
        std::mem::take(&mut *self.back.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl engine_core::Observer<GameEvent> for Desk {
    fn observe(&mut self, e: &GameEvent) {
        let GameEvent::Career(op) = e else { return };
        let (d, op) = (self.clone(), op.clone());
        engine_storage::writer::run(crate::files::OTHER, move || {
            let said = match op.run(&d.dir) {
                Ok(s) => {
                    // (a save still owed to that career would undo it as the career is left)
                    if let Op::Revert(n) = &op {
                        d.health.drop_career(&file_name(*n));
                    }
                    s
                }
                Err(e) => {
                    (d.log)(&format!("careers: {op:?}: {e}"));
                    Some("That did not work. The reason is in the game's log.".into())
                }
            };
            let mut v = vec![GameCommand::Careers(Box::new(scan(&d.dir, &d.roots, d.running)))];
            v.extend(said.map(|s| GameCommand::Note(s, 6.0)));
            d.done.put(v);
        });
    }
}

impl Session {
    /// Who looks at the memory cards again when asked (None: there is no folder of them, as in a replay).
    pub fn card_desk(&self, done: &Done, log: fn(&str)) -> Option<super::cards::Desk> {
        let place = self.cards.clone()?;
        Some(super::cards::Desk { place, log, done: done.clone() })
    }

    /// The save folder's keepers, observers of the game's events: the autosaves' writer, for the career played, and the
    /// desk for the rest (None: the session keeps no list of careers).
    pub fn keepers(&self, health: &super::SaveHealth, done: &Done, log: fn(&str)) -> Option<(super::Writer, Option<Desk>)> {
        let dir = self.store.clone()?;
        let running = self.careers.as_ref().map_or(1, |c| c.running);
        let w = super::Writer { store: Store::new(&dir), file: file_name(running), log, health: health.clone(), race: self.race_file };
        health.lock_race(self.race_file == saved::RaceFile::Locked);
        let d = || Desk { dir, roots: self.roots.clone(), running, log, done: done.clone(), health: health.clone() };
        Some((w, self.careers.is_some().then(d)))
    }
}

// ---- from one career to another ----

/// The career a session ends for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Next {
    Load(u32),
    /// A new one, with the cars of the import of that place in the session's list.
    New { name: String, import: Option<usize> },
}

/// A game that ended to go on with another career: which, and its session as it was at the end (its options, its
/// ghosts, its garage).
#[derive(Clone, Debug, PartialEq)]
pub struct Leave {
    pub next: Next,
    pub session: Session,
}

impl Leave {
    /// The session that goes on, and its first input. The writer must have written what the old game asked for
    /// (`saved`: it could). When the other career cannot be had, the old one goes on as it was, with the reason as its
    /// notice. `seed`: a career without a prize seed gets this one.
    pub fn begin(self, saved: bool, seed: Option<u64>, log: fn(&str)) -> (Session, Option<GameCommand>) {
        let old = self.session.clone();
        let running = old.careers.as_ref().map_or(1, |c| c.running);
        let got = if saved {
            self.other(seed)
        } else {
            Err("This career could not be saved, so it goes on. The reason is in the game's log.".into())
        };
        let (mut s, first, slot) = got.unwrap_or_else(|e: String| {
            log(&format!("careers: {e}"));
            (Session { notice: Some(e), ..old }, None, running)
        });
        s.skip_title = true;
        if let Some(dir) = &s.store {
            if let Err(e) = remember(dir, slot) {
                log(&format!("careers: {LAST}: {e}"));
            }
            s.careers = Some(scan(dir, &s.roots, slot));
        }
        log(&format!("careers: {} goes on, {} cars", file_name(slot), s.garage.cars.len()));
        (s, first)
    }

    fn other(self, seed: Option<u64>) -> Result<(Session, Option<GameCommand>, u32), String> {
        let mut s = self.session;
        let dir = s.store.clone().ok_or("There is no save folder.")?;
        s.notice = None;
        s.saved = None;
        s.race_file = Default::default();
        let (mut g, slot, first) = match self.next {
            Next::Load(n) => {
                let (g, note) = super::load(&dir, n)?;
                s.notice = note;
                let gone = || s.notice.clone().unwrap_or_else(|| "That career is not there any more.".into());
                let g = g.ok_or_else(gone)?;
                let race = saved::load(&dir, n);
                (s.saved, s.race_file) = (race.race, race.file);
                s.notice = s.notice.or(race.note);
                (g, n, None)
            }
            Next::New { name, import } => {
                let mut g = Garage { name: tidy_name(&name), ..Garage::default() };
                if let Some(k) = import {
                    let from = s.imports.get(k).ok_or("That memory card is not there any more.")?;
                    g.take_cars(&from.garage);
                }
                let first = GameCommand::ShowPage(NEW_PAGE.into());
                (g, free_slot(&dir), Some(first))
            }
        };
        if g.events.seed == 0 {
            g.events.seed = seed.unwrap_or(0);
        }
        if first.is_some() {
            let (store, no) = (Store::new(&dir), |e| format!("The new career could not be saved: {e}"));
            // (a race left behind by a career that is gone, before there is a career that would have it)
            saved::forget(&store, &saved::file_name(slot)).map_err(no)?;
            store.create(&file_name(slot), &file::encode(&g)).map_err(no)?;
        }
        s.garage = g;
        Ok((s, first, slot))
    }
}

/// The page a new career starts on.
pub const NEW_PAGE: &str = "Buy Cars";

#[cfg(test)]
mod tests;
