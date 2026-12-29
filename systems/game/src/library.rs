//! The Library page: the player's discs installed from inside the game.
//!
//! The player says which file is which game: each title's row steps through the disc images in the ROMS folder, and
//! Install reads each chosen file as that title. Nothing is guessed from a file or its name.
//!
//! **Mods** (the second tab;"the mod installer to do the add-on after the vanilla base install"): a
//! mod's cars and tracks added to a game that is installed, beside its own, and taken out again. The player says which file and
//! which game it was made from. Nothing of the game changes; the mod is named after its file.
//!
//! The page's rows are always the same ([`KEYS`], [`MOD_KEYS`]), so the game's state holds only where its highlight is. What is on
//! the disk and which files are chosen is no part of the state: the window's service has it on a thread of its own and
//! writes [`Status`], which only the drawing reads ([`model`]). What the player asks for goes out as an event ([`Ask`],
//! [`crate::GameEvent::Library`]), so a replay shows the page and does nothing.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use menu::options::{Kind, Model, Row, Tab};

/// The titles as the page lists them, which is the order they are installed in, with how many files an install of each
/// writes (counted; the percent shown is of these).
pub const TITLES: [(&str, &str, u32); 4] = [
    ("gt2", "Gran Turismo 2", 1262),
    ("gt1", "Gran Turismo", 474),
    ("gt3", "Gran Turismo 3", 382),
    ("gt4", "Gran Turismo 4", 970),
];

/// The rows: install or stop, the titles.
pub const KEYS: [&str; 5] = ["install", "gt2", "gt1", "gt3", "gt4"];

/// The rows of the Mods tab: the mod's file, the game it goes into, install or stop, remove (one of those installed).
pub const MOD_KEYS: [&str; 4] = ["mod-file", "mod-game", "mod-add", "mod-remove"];

/// The Mods tab's rows for a player's own mods: the car last driven in Arcade Mode written into the
/// MODS folder as files to edit, the mod folder chosen checked, and its changes written as one mod file to hand on.
/// Only from [`MORE_ROWS`] on: the page's state is where its highlight is, so a recording from before them keeps the
/// four rows of then.
pub const MOD_KEYS_MORE: [&str; 3] = ["mod-export-car", "mod-check", "mod-share"];

/// The ending of a mod file's name (`MODS/blueskyline.gtmod`), where a mod folder has none.
pub const MOD_FILE: &str = ".gtmod";

/// The first [`crate::pad::Controls::generation`] with [`MOD_KEYS_MORE`].
pub const MORE_ROWS: u8 = 9;

/// The Mods tab's row that writes the course last driven in Arcade Mode into the MODS folder, after Export car;
/// from [`TRACK_ROW`] on.
pub const MOD_KEY_TRACK: &str = "mod-export-track";

/// The first [`crate::pad::Controls::generation`] with [`MOD_KEY_TRACK`].
pub const TRACK_ROW: u8 = 10;

/// The titles mods can be added to (places in [`TITLES`]).
pub const MOD_TITLES: [usize; 4] = [0, 1, 2, 3];

/// What the page asks of the service.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Look at the disk again (the page was opened).
    Look,
    /// The first row: install the titles with a file chosen, or stop.
    Main,
    /// The next (or the one before) file of the ROMS folder for title `title` of [`TITLES`]; "none" is one of them.
    Pick { title: usize, step: i8 },
    /// The next (or the one before) file of the ROMS folder for the mod, game it goes into, installed mod.
    ModFile(i8),
    ModGame(i8),
    ModList(i8),
    /// Add the mod chosen, or stop.
    ModAdd,
    /// Take out the installed mod that is shown.
    ModRemove,
    /// Write the car last driven in Arcade Mode into the MODS folder as files to edit.
    ExportCar,
    /// Write the course last driven in Arcade Mode into the MODS folder as files to edit.
    ExportTrack,
    /// Check the mod folder or mod file chosen.
    ModCheck,
    /// Write the changes of the mod folder chosen as a mod file.
    ShareMod,
}

/// A car or a course as the service needs it to export it: its content ID, its title (`gt2`) and its name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Last {
    pub id: String,
    pub title: String,
    pub name: String,
}

impl Ask {
    /// What the player did to row `key` asks for: `by` a step, None: it was chosen (a row that is done).
    pub fn of(key: &str, by: Option<i32>) -> Option<Ask> {
        let step = by.map(|b| if b < 0 { -1 } else { 1 });
        Some(match (key, step) {
            ("install", None) => Ask::Main,
            ("mod-add", None) => Ask::ModAdd,
            ("mod-remove", None) => Ask::ModRemove,
            ("mod-export-car", None) => Ask::ExportCar,
            (MOD_KEY_TRACK, None) => Ask::ExportTrack,
            ("mod-check", None) => Ask::ModCheck,
            ("mod-share", None) => Ask::ShareMod,
            ("mod-file", Some(s)) => Ask::ModFile(s),
            ("mod-game", Some(s)) => Ask::ModGame(s),
            ("mod-remove", Some(s)) => Ask::ModList(s),
            (_, Some(step)) => Ask::Pick { title: TITLES.iter().position(|t| t.0 == key)?, step },
            _ => return None,
        })
    }
}

/// How a title is in the content folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Is {
    #[default]
    Missing,
    /// Installed; the file it came from when that is known.
    Installed(Option<String>),
    /// Installed, but this game makes other files from the same disc now.
    Old,
}

/// What the page knows of a title.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Title {
    pub is: Is,
    /// The file chosen for it.
    pub pick: Option<String>,
    /// Why its last install failed.
    pub failed: Option<String>,
    /// Its install left something out (what).
    pub partly: Option<String>,
}

/// What the service is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Doing {
    #[default]
    Nothing,
    /// Installing title `at` of [`TITLES`] (None: not begun), so many files written.
    Installing { at: Option<usize>, files: u32 },
    /// Adding a mod to title `at`, so far (percent).
    Adding { at: usize, percent: u32 },
    /// Taking a mod out of title `at`.
    Removing { at: usize },
    Stopping,
}

/// A mod that is installed: the title it is in, its tag and its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mod {
    pub title: usize,
    pub tag: String,
    pub name: String,
}

/// The mod file chosen: its name, and the name and the tag its cars and tracks get (the tag says which installed mod it takes
/// the place of).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Chosen {
    pub file: String,
    pub name: String,
    pub tag: String,
}

/// The Mods tab's.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub pick: Option<Chosen>,
    /// The game it goes into, a place in [`MOD_TITLES`].
    pub game: usize,
    pub installed: Vec<Mod>,
    /// The installed one shown.
    pub shown: usize,
    /// What there is to say: how the last one went, or what to do first.
    pub said: Option<String>,
    /// The chosen file is a mod folder or a mod file of the MODS folder (its game is the one it says).
    pub folder: bool,
    /// The car last driven in Arcade Mode, by name (what Export car writes).
    pub last_car: Option<String>,
    /// The course last driven in Arcade Mode, by name (what Export track writes).
    pub last_course: Option<String>,
    /// What each of [`MOD_KEYS_MORE`]'s rows said last, then [`MOD_KEY_TRACK`]'s.
    pub more: [Option<String>; 4],
}

impl Mods {
    /// The title the chosen mod goes into (a place in [`TITLES`]).
    pub fn title(&self) -> usize {
        MOD_TITLES[self.game.min(MOD_TITLES.len() - 1)]
    }
}

/// What the page shows of the disk.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub doing: Doing,
    pub titles: [Title; 4],
    /// How many disc images are in the ROMS folder.
    pub images: usize,
    /// How the last run ended, when there is something to say.
    pub said: Option<String>,
    pub mods: Mods,
    /// Games were installed that this run of the game does not have: it starts again for them.
    pub fresh: bool,
}

/// The state, shared by the service (writes) and the drawing (reads).
#[derive(Clone, Debug, Default)]
pub struct Status(Arc<Mutex<State>>);

impl Status {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn get(&self) -> State {
        self.lock().clone()
    }

    pub fn change(&self, f: impl FnOnce(&mut State)) {
        f(&mut self.lock());
    }

    /// Games were installed, and nothing is going on: the game may start again for them. `here`: the Library page is
    /// open, where a file still chosen means that the player is not done.
    pub fn fresh(&self, here: bool) -> bool {
        let s = self.lock();
        s.fresh && s.doing == Doing::Nothing && !(here && (s.picked() > 0 || s.mods.pick.is_some()))
    }
}

/// How far title `at` is with `files` written, percent: 100 is for a title that is done.
pub fn percent(at: usize, files: u32) -> u32 {
    TITLES.get(at).map_or(0, |t| (files * 100 / t.2.max(1)).min(99))
}

/// How many characters of a line fit the page (in the stand-in font, which is wider than GT2's).
const LINE: usize = 82;
/// How many of a file's name fit its row.
const NAME: usize = 38;

/// `s` in at most `most` characters, without a part nearer its start: the end tells files apart ("(Disc 2).cue").
pub(crate) fn short(s: &str, most: usize) -> String {
    let n = s.chars().count();
    if n <= most {
        return s.to_string();
    }
    let a = (most - 3) / 3;
    let b = most - 3 - a;
    s.chars().take(a).chain("...".chars()).chain(s.chars().skip(n - b)).collect()
}

/// `s` in lines that fit the page, at most `most` of them.
fn lines(s: &str, most: usize) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for w in s.split_whitespace().map(|w| short(w, LINE)) {
        match v.last_mut() {
            Some(l) if l.chars().count() + 1 + w.chars().count() <= LINE => {
                l.push(' ');
                l.push_str(&w);
            }
            _ => v.push(w),
        }
    }
    v.truncate(most);
    v
}

impl State {
    /// Title `i`'s chosen file, by its whole name where `more` characters beside it leave room.
    fn full(&self, i: usize, more: usize) -> String {
        short(self.titles[i].pick.as_deref().unwrap_or_default(), LINE - more)
    }

    /// How many titles have a file chosen.
    fn picked(&self) -> usize {
        self.titles.iter().filter(|t| t.pick.is_some()).count()
    }

    /// Whether a file is chosen for a title that is installed (Install replaces it).
    fn replaces(&self) -> bool {
        self.titles.iter().any(|t| t.pick.is_some() && matches!(t.is, Is::Installed(_)))
    }

    /// The line the title screen shows (None: nothing to say).
    pub fn news(&self) -> Option<String> {
        match self.doing {
            Doing::Installing { at: Some(a), files } => {
                TITLES.get(a).map(|t| format!("Installing {}, {}%", t.1, percent(a, files)))
            }
            Doing::Adding { at, percent } => TITLES.get(at).map(|t| format!("Adding a mod to {}, {percent}%", t.1)),
            Doing::Nothing if self.fresh => Some(AGAIN.into()),
            _ => None,
        }
    }

    /// What is going on, on the row that stops it (None: nothing).
    fn busy(&self) -> Option<(String, &'static str)> {
        let name = |at: usize| TITLES.get(at).map_or("", |t| t.1);
        Some(match self.doing {
            Doing::Nothing => return None,
            Doing::Stopping => ("Stopping ...".into(), ""),
            Doing::Installing { at, files } => (
                at.map_or("Starting ...".into(), |a| format!("{}, {}%", name(a), percent(a, files))),
                "You can play on. Stopping loses only the game being installed.",
            ),
            Doing::Adding { at, percent } => (
                format!("Mod for {}, {percent}%", name(at)),
                "You can play on. Stopping leaves the game as it is, without the mod.",
            ),
            Doing::Removing { at } => (format!("Removing from {}", name(at)), "You can play on."),
        })
    }

    /// The mods of title `i`, by name.
    fn mods_of(&self, i: usize) -> String {
        let of: Vec<&str> = self.mods.installed.iter().filter(|m| m.title == i).map(|m| m.name.as_str()).collect();
        of.join(", ")
    }

    fn main(&self) -> Row {
        let (name, value, note) = match self.busy() {
            Some((value, note)) => ("Stop", value, note.into()),
            None => {
                let n = self.picked();
                let value = match n {
                    0 if self.fresh => "Done".to_string(),
                    0 => "No file chosen".into(),
                    1 => "1 game".into(),
                    n => format!("{n} games"),
                };
                let waits = self.titles[0].pick.is_none();
                let note = match (&self.said, n) {
                    (_, 0) if self.fresh => AGAIN.into(),
                    (Some(s), _) => s.clone(),
                    (None, 0) if self.images == 0 => "Put your disc images into the ROMS folder next to the game.".into(),
                    (None, 0) => "Choose the file for each game below first.".into(),
                    (None, _) if waits && self.titles[0].is == Is::Missing => {
                        "Gran Turismo 2 is needed first: choose its file too.".into()
                    }
                    (None, _) if waits && self.titles[0].is == Is::Old => {
                        "Gran Turismo 2 needs installing again first: choose its file too.".into()
                    }
                    (None, _) if self.replaces() => {
                        "Replaces the installed games chosen below. A mod chosen takes its game's place.".into()
                    }
                    (None, _) => "Installs each game below that has a file chosen, from that file.".into(),
                };
                ("Install", value, note)
            }
        };
        Row { key: KEYS[0], name: name.into(), value, note, kind: Kind::Act }
    }

    fn title(&self, i: usize) -> Row {
        let (key, name, _) = TITLES[i];
        let t = &self.titles[i];
        let now = match self.doing {
            Doing::Installing { at: Some(a), files } if a == i => Some(percent(a, files)),
            _ => None,
        };
        let status = match (&t.failed, &t.is) {
            (Some(_), _) => "Failed",
            (_, Is::Missing) => "Not installed",
            (_, Is::Installed(_)) => "Installed",
            (_, Is::Old) => "Needs installing again",
        };
        let value = match (now, &t.pick) {
            (Some(p), _) => format!("Installing {p}%"),
            (_, Some(f)) => short(f, NAME),
            _ => status.into(),
        };
        let note = if now.is_some() {
            format!("The log is install-{key}.log in the content folder.")
        } else if t.failed.is_some() {
            match t.is {
                Is::Missing => "It was not installed. The reason is below.".into(),
                _ => "It was not installed. The installed files are as before. The reason is below.".into(),
            }
        } else if t.pick.is_some() {
            match t.is {
                Is::Missing => format!("{}: read as {name}.", self.full(i, name.len() + 11)),
                _ if !self.mods_of(i).is_empty() => {
                    short(&format!("Replaces the installed files; add {} again after it.", self.mods_of(i)), LINE)
                }
                _ => format!("{}: takes the place of the installed files.", self.full(i, 42)),
            }
        } else if t.partly.is_some() {
            "Installed, but not all of it could be read. What is missing is below.".into()
        } else {
            match &t.is {
                _ if self.images == 0 && t.is == Is::Missing => "There is no disc image in the ROMS folder.".into(),
                Is::Missing => format!("Left and right choose the file that is {name}."),
                Is::Installed(_) if !self.mods_of(i).is_empty() => {
                    short(&format!("With {}. Choose a file to install the game again.", self.mods_of(i)), LINE)
                }
                Is::Installed(Some(f)) => format!("From {}. Choose a file to install it again.", short(f, NAME)),
                Is::Installed(None) => "Choose a file to install it again.".into(),
                Is::Old => "This game reads more from the disc now: choose its file again.".into(),
            }
        };
        Row { key: KEYS[i + 1], name: name.into(), value, note, kind: Kind::Choice }
    }

    /// The text under the rows: what went wrong, else what to do.
    fn about(&self) -> Vec<String> {
        let mut v = Vec::new();
        for (t, (key, name, _)) in self.titles.iter().zip(TITLES) {
            if let Some(why) = t.failed.as_ref().or(t.partly.as_ref()) {
                let text = format!("{name}: {}. The log is install-{key}.log.", why.trim_end_matches('.'));
                v.extend(lines(&text, 4));
            }
        }
        if v.is_empty() {
            let text = [
                "Put disc images of your own games into the ROMS folder next to the game:",
                "a .cue with its .bin files, or a .iso. Then choose the file for each game",
                "above with left and right, and Install.",
                "Gran Turismo 2 comes first: the others build on it. All four take about 5.5 GB",
                "and 20 to 30 minutes. The images are only read, and can go afterwards.",
                "Closing the game stops an install. What is installed stays as it was.",
            ];
            v.extend(text.map(String::from));
        }
        v.truncate(8);
        v
    }
}

impl State {
    /// What the Mods tab says before the game starts again: how it went, too.
    fn again(&self) -> String {
        self.mods.said.as_ref().map_or(AGAIN.into(), |s| format!("{s} {}", AGAIN.trim_start_matches("Done. ")))
    }

    /// The Mods tab's rows; `more`: with the rows for a player's own mods.
    fn mod_rows(&self, generation: u8) -> Vec<Row> {
        let more = generation >= MORE_ROWS;
        let m = &self.mods;
        let game = TITLES[m.title()].1;
        let is = &self.titles[m.title()].is;
        let (name, value, note) = match (self.busy(), &m.pick) {
            (Some((value, note)), _) => ("Stop", value, note.to_string()),
            (None, None) if self.fresh => ("Install mod", "Done".into(), self.again()),
            (None, pick) => {
                let there = pick.as_ref().and_then(|p| m.installed.iter().find(|i| i.title == m.title() && i.tag == p.tag));
                let note = match (&m.said, pick, is) {
                    (Some(s), ..) => s.clone(),
                    (_, None, _) => "Choose the mod file first.".into(),
                    (_, _, Is::Missing) => format!("Install {game} first, on Games."),
                    (_, _, Is::Old) => format!("Install {game} again first, on Games."),
                    _ => match (there, pick) {
                        (Some(i), Some(p)) if i.name != p.name => format!("This replaces {}, which is installed.", i.name),
                        (Some(_), _) => "It is installed already. This replaces it.".into(),
                        _ => String::new(),
                    },
                };
                ("Install mod", String::new(), note)
            }
        };
        let row = |k: usize, name: &str, value: String, note: String, kind: Kind| Row {
            key: MOD_KEYS[k],
            name: name.into(),
            value,
            note: short(&note, LINE),
            kind,
        };
        let shown = m.installed.get(m.shown);
        let list = shown.map_or("None".into(), |i| format!("{}, {}", i.name, TITLES[i.title].1));
        let file = match &m.pick {
            None if self.images == 0 => "Put the mod's disc image into the ROMS folder next to the game.",
            _ => "",
        };
        let remove = match (&m.said, shown) {
            (None, None) if !self.fresh => String::new(),
            _ if self.fresh && m.pick.is_none() => self.again(),
            (said, _) => said.clone().unwrap_or_default(),
        };
        let mut rows = vec![
            row(0, "Mod file", m.pick.as_ref().map_or("None".into(), |p| short(&p.file, NAME)), file.into(), Kind::Choice),
            row(1, "Mod for", game.into(), if m.folder { "The game this mod was made for." } else { "" }.into(), Kind::Choice),
            row(2, name, value, note, Kind::Act),
            row(3, "Remove mod", short(&list, NAME), remove, Kind::ActOn),
        ];
        if more {
            let own = |k: usize, name: &str, value: Option<&String>, first: &str| Row {
                key: MOD_KEYS_MORE.get(k).copied().unwrap_or(MOD_KEY_TRACK),
                name: name.into(),
                value: value.map_or(String::new(), |v| short(v, NAME)),
                note: short(m.more[k].as_deref().unwrap_or(first), LINE),
                kind: Kind::Act,
            };
            let car = if m.last_car.is_none() { "Drive a car in Arcade Mode first." } else { "" };
            let choose = "Choose a folder of the MODS folder on the first row.";
            let check = if m.folder { "" } else { choose };
            let packed = m.pick.as_ref().is_some_and(|p| p.file.ends_with(MOD_FILE));
            let share = if m.folder && !packed { "" } else { choose };
            rows.push(own(0, "Export car", m.last_car.as_ref(), car));
            if generation >= TRACK_ROW {
                let course = if m.last_course.is_none() { "Drive a race in Arcade Mode first." } else { "" };
                rows.push(own(3, "Export track", m.last_course.as_ref(), course));
            }
            rows.extend([own(1, "Check mod", None, check), own(2, "Share mod", None, share)]);
        }
        rows
    }
}

/// What the page says before the game starts again.
pub const AGAIN: &str = "Done. The game starts again in a moment.";

/// The page as the disk is, with the text of tab `tab`, for a session of [`crate::pad::Controls::generation`]
/// `generation`.
pub fn model(s: &State, tab: usize, generation: u8) -> Model {
    let mut rows = vec![s.main()];
    rows.extend((0..TITLES.len()).map(|i| s.title(i)));
    let about = if tab == 1 { Vec::new() } else { s.about() };
    let tabs = vec![Tab::of("Games", rows), Tab::of("Mods", s.mod_rows(generation))];
    Model { title: "Library".into(), tabs, about, wide: true }
}

#[cfg(test)]
mod tests;
