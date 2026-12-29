//! The Saves page: the careers, what can be done with one, and a new one. A page of rows
//! ([`crate::options::RowPage::Saves`]) with a few levels; what it shows is the session's list of careers, which the
//! game is given from outside ([`crate::garage::careers`]), so a replay shows the same.

use input::prompt::CROSS;
use input::{Dir, MenuAction, PointerButton, Source};
use menu::garage::ImportRow;
use menu::options::{Kind, Model, Outcome, Row};

use crate::garage::cards::Offers;
use crate::garage::careers::{Career, Careers, Found, Leave, NAME_MOST, Next, Op, Summary, tidy_name};
use crate::library::short;
use crate::options::RowPage;
use crate::{Game, GameEvent, GameState, Session};

/// The characters a name is made of, in the order a controller steps through them.
const LETTERS: &str = " ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-.'!&";

/// The key Backspace as typed text.
pub const ERASE: char = '\u{8}';

/// Which list of rows the page shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Level {
    #[default]
    List,
    /// What can be done with career n.
    Career(u32),
    /// Asked before it is done.
    Delete(u32),
    Revert(u32),
    /// A new career.
    New,
}

/// A name being changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    text: Vec<char>,
    /// The character under the caret (past the last one: a new one).
    at: usize,
}

/// The page's state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Page {
    pub level: Level,
    /// The title screen opened it for a new career: nothing is behind [`Level::New`].
    pub new_only: bool,
    /// The new career: its name (None: the default), and what it starts with (0: nothing, else import n - 1; past the
    /// imports, the files that cannot be used).
    name: Option<String>,
    start: usize,
    pub edit: Option<Edit>,
}

impl Page {
    /// Back goes out of the page from here.
    pub fn at_root(&self) -> bool {
        self.edit.is_none() && (self.level == Level::List || (self.level == Level::New && self.new_only))
    }

    /// For the state dump.
    pub fn text(&self) -> String {
        format!("{:?} {} {:?} {} {:?}", self.level, self.new_only, self.name, self.start, self.edit)
    }
}

impl Edit {
    pub fn new(s: &str) -> Edit {
        let text: Vec<char> = s.chars().collect();
        Edit { at: text.len(), text }
    }

    fn text(&self) -> String {
        self.text.iter().collect()
    }

    /// A typed character goes in before the caret's ([`ERASE`] takes the one before it out).
    pub fn typed(&mut self, c: char) {
        if c == ERASE {
            if self.at > 0 {
                self.at -= 1;
                self.text.remove(self.at);
            }
        } else if LETTERS.contains(c) && self.text.len() < NAME_MOST {
            self.text.insert(self.at, c);
            self.at += 1;
        }
    }

    /// The controller's way: the character under the caret one step on or back, the caret to the side.
    fn step(&mut self, d: Dir) {
        match d {
            Dir::Left => self.at = self.at.saturating_sub(1),
            Dir::Right => self.at = (self.at + 1).min(self.text.len()).min(NAME_MOST - 1),
            Dir::Up | Dir::Down => {
                let all: Vec<char> = LETTERS.chars().collect();
                let n = all.len();
                let up = d == Dir::Up;
                let room = self.text.len() < NAME_MOST;
                match self.text.get_mut(self.at) {
                    Some(c) => {
                        let k = all.iter().position(|x| x == c).unwrap_or(0);
                        *c = all[if up { k + 1 } else { k + n - 1 } % n];
                    }
                    None if room => self.text.push(if up { 'A' } else { 'a' }),
                    None => {}
                }
            }
        }
    }

    /// The character under the caret out.
    fn cut(&mut self) {
        if self.at < self.text.len() {
            self.text.remove(self.at);
        } else {
            self.typed(ERASE);
        }
    }
}

/// How often the memory cards are looked at while they are shown, in ticks.
const LOOK_TICKS: u64 = crate::TICK_RATE.ticks_in(2);
/// How many of a card file's name fit its row.
const FILE_NAME: usize = 34;

/// The Garage page's rows of the memory cards: the saves, then the files that cannot be used.
pub(crate) fn import_rows(s: &Session) -> Vec<ImportRow> {
    let good = s.imports.iter().map(|i| ImportRow {
        name: i.name.clone(),
        cars: i.garage.cars.len(),
        credits: i.credits,
        refused: None,
    });
    let bad = s.refused.iter().map(|r| ImportRow {
        name: r.name.clone(),
        cars: 0,
        credits: None,
        refused: Some(r.why.clone()),
    });
    good.chain(bad).collect()
}

fn row(key: &'static str, name: &str, value: String, note: String, kind: Kind) -> Row {
    Row { key, name: name.into(), value, note, kind }
}

fn cars(n: u32) -> String {
    if n == 1 { "1 car".into() } else { format!("{n} cars") }
}

/// A career in one line: its car, credits, cars and day.
fn line(s: &Summary) -> String {
    let mut v = Vec::new();
    if !s.car.is_empty() {
        v.push(s.car.clone());
    }
    v.push(format!("{} Cr.", menu::garage::thousands(s.credits)));
    v.push(cars(s.cars));
    v.push(format!("day {}", s.day));
    v.join(", ")
}

impl Game {
    /// Career `n` as the page shows it: the one played as it is now, not as its file was.
    fn shown(&self, c: &Career) -> Career {
        let running = self.session.careers.as_ref().is_some_and(|l| l.running == c.slot);
        if !running {
            return c.clone();
        }
        let g = &self.garage;
        let car = g.current.and_then(|i| self.menu.garage.rows().get(i)).map_or(String::new(), |r| r.name.clone());
        let now = Summary {
            name: g.name.clone(),
            car,
            credits: g.progress.credits,
            cars: g.cars.len() as u32,
            day: g.progress.day,
        };
        Career { save: Found::Good(now), played: "playing now".into(), ..c.clone() }
    }

    fn career(&self, n: u32) -> Option<Career> {
        self.session.careers.as_ref().and_then(|l| l.get(n)).map(|c| self.shown(c))
    }

    fn is_running(&self, n: u32) -> bool {
        self.session.careers.as_ref().is_some_and(|l| l.running == n)
    }

    /// The name a new career gets when the player gives none.
    fn new_name(&self) -> String {
        format!("Career {}", self.session.careers.as_ref().map_or(1, Careers::next))
    }

    pub(crate) fn saves_model(&self) -> Model {
        let gt2 = self.session.titles.iter().any(|t| t == "gt2");
        let Some(list) = &self.session.careers else {
            let note = "There is no save folder in this session, so nothing you do is kept.";
            return Model::page("Saves", vec![row("none", "No saves", String::new(), note.into(), Kind::Show)], Vec::new());
        };
        let page = &self.saves;
        let editing = page.edit.as_ref().map(Edit::text);
        // (a career that went while its rows were shown: the list)
        let of = |n: u32| self.career(n);
        let model = match &page.level {
            Level::List => None,
            Level::New => {
                let name = editing.clone().or_else(|| page.name.clone()).unwrap_or_else(|| self.new_name());
                let found = self.session.imports.len() + self.session.refused.len();
                let at = page.start.checked_sub(1);
                let refused = at.and_then(|k| self.session.refused.get(k.checked_sub(self.session.imports.len())?));
                let (value, note) = match (at.and_then(|k| self.session.imports.get(k)), refused) {
                    (Some(i), _) => (
                        format!("{}, {}", short(&i.name, FILE_NAME), cars(i.garage.cars.len() as u32)),
                        "The cars of this memory card and 10,000 Cr. The card is only read.".to_string(),
                    ),
                    (None, Some(r)) => (short(&r.name, FILE_NAME), format!("Cannot be used: {}.", r.why)),
                    (None, None) => {
                        let cards = match found {
                            0 => "Gran Turismo 2 memory cards in the saves folder show here too.".to_string(),
                            1 => "Left and right: 1 memory card in the saves folder.".to_string(),
                            n => format!("Left and right: {n} memory cards in the saves folder."),
                        };
                        ("Fresh start".to_string(), format!("10,000 Cr. and no car. {cards}"))
                    }
                };
                let go = if !gt2 {
                    let note = "Gran Turismo 2 is needed for a career. The Library page installs it.";
                    row("no-gt2", "Start", "Not yet".into(), note.into(), Kind::Show)
                } else if refused.is_some() {
                    row("no-card", "Start", "Not yet".into(), "Choose another card, or a fresh start.".into(), Kind::Show)
                } else {
                    row("go", "Start", String::new(), format!("{CROSS} starts it at the dealerships."), Kind::Act)
                };
                let rows = vec![
                    row("name", "Name", name, format!("{CROSS} changes it, with the keyboard or the controller."), Kind::Text),
                    row("start", "Start with", value, note, Kind::Choice),
                    go,
                ];
                let about = vec![
                    "To bring your Gran Turismo 2 cars, put a copy of your memory card into the".to_string(),
                    "saves folder: .mcr, .mcd, .gme, .vmp, .mcs and others. It shows here by itself.".to_string(),
                ];
                Some(("New Game".to_string(), rows, about))
            }
            Level::Career(n) => of(*n).map(|c| (c.name(), self.career_rows(&c, editing), Vec::new())),
            Level::Delete(n) => of(*n).map(|c| {
                let rows = vec![
                    row("no", "No, keep it", String::new(), String::new(), Kind::Act),
                    row("yes", "Yes, delete it", String::new(), "This cannot be undone.".into(), Kind::Act),
                ];
                let mut about = vec!["This career and its backup are deleted. Ghosts stay.".to_string()];
                about.extend(c.save.good().map(line));
                (format!("Delete {}?", c.name()), rows, about)
            }),
            Level::Revert(n) => of(*n).map(|c| {
                let rows = vec![
                    row("no", "No, leave it", String::new(), String::new(), Kind::Act),
                    row("yes", "Yes, go back", String::new(), String::new(), Kind::Act),
                ];
                let mut about: Vec<String> = Vec::new();
                about.extend(c.save.good().map(|s| format!("Now: {}", line(s))));
                about.extend(c.backup.good().map(|s| format!("Backup: {}", line(s))));
                about.push(match c.save {
                    Found::Unread => "The save that cannot be read is kept under another name.".into(),
                    _ => "The save as it is now becomes the backup, so going back once more undoes this.".into(),
                });
                (format!("{}: go back to the backup?", c.name()), rows, about)
            }),
        };
        let (title, rows, about) = model.unwrap_or_else(|| {
            let mut rows: Vec<Row> = list
                .list
                .iter()
                .map(|c| self.shown(c))
                .map(|c| {
                    let (value, note) = match (&c.save, &c.backup) {
                        (Found::Good(s), _) => {
                            let when = if self.is_running(c.slot) {
                                "You are playing it now.".into()
                            } else {
                                format!("Played last {}.", c.played)
                            };
                            (line(s), when)
                        }
                        (_, Found::Good(s)) => {
                            let what = if c.save == Found::Unread { "The save cannot be read" } else { "The save is missing" };
                            (format!("Backup: {}", line(s)), format!("{what}; its backup can be."))
                        }
                        _ => ("Cannot be read".into(), "Neither the save nor its backup can be read. The files are left as they are.".into()),
                    };
                    let mark = if self.is_running(c.slot) { "> " } else { "" };
                    row("career", &format!("{mark}{}", c.name()), value, note, Kind::Act)
                })
                .collect();
            rows.push(row("new", "New career", String::new(), "Begins another one. This one stays as it is.".into(), Kind::Act));
            let about = vec![
                "A career is saved after every change. The save before it is kept as its backup.".to_string(),
                "> is the career you are playing.".to_string(),
            ];
            ("Saves".into(), rows, about)
        });
        Model { wide: true, ..Model::page(&title, rows, about) }
    }

    fn career_rows(&self, c: &Career, editing: Option<String>) -> Vec<Row> {
        let mut v = Vec::new();
        if let Found::Good(s) = &c.save {
            let running = self.is_running(c.slot);
            let (name, note) = if running {
                ("Go on", "You are playing this one.".to_string())
            } else {
                ("Load", format!("Played last {}. The career you are playing now is saved.", c.played))
            };
            v.push(row("load", name, line(s), note, Kind::Act));
            let own = editing.unwrap_or_else(|| c.name());
            v.push(row("rename", "Name", own, format!("{CROSS} changes it, with the keyboard or the controller."), Kind::Text));
            v.push(row("copy", "Copy", String::new(), "Makes another career like this one.".into(), Kind::Act));
        }
        match &c.backup {
            Found::Good(s) => {
                v.push(row("backup", "Go back to the backup", line(s), "The save before the last change.".into(), Kind::Act));
            }
            Found::Unread => v.push(row("no-backup", "Backup", "Cannot be read".into(), String::new(), Kind::Show)),
            Found::Missing => {}
        }
        if self.is_running(c.slot) {
            let note = "The career you are playing cannot be deleted. Load another one first.";
            v.push(row("no-delete", "Delete", "Not now".into(), note.into(), Kind::Show));
        } else {
            v.push(row("delete", "Delete", String::new(), "Asks first.".into(), Kind::Act));
        }
        v
    }

    /// The page shown at `level`, its first row highlighted.
    fn saves_level(&mut self, level: Level) {
        self.saves.level = level;
        self.saves.edit = None;
        self.rows_sync(RowPage::Saves);
        self.menu.saves.go_to(0);
    }

    /// Back to the list, on career `n`.
    fn saves_list(&mut self, n: u32) {
        self.saves_level(Level::List);
        let at = self.session.careers.as_ref().and_then(|l| l.list.iter().position(|c| c.slot == n));
        self.menu.saves.go_to(at.unwrap_or(0));
    }

    /// The page is entered: from the title's New Game (`new`), or at its list. The folder is read again.
    pub(crate) fn saves_enter(&mut self, new: bool) {
        self.saves = Page { new_only: new, ..Page::default() };
        self.saves_level(if new { Level::New } else { Level::List });
        self.events.push(GameEvent::Career(Op::Look));
    }

    /// The careers as the disk has them now.
    pub(crate) fn careers_read(&mut self, c: Careers) {
        self.session.careers = Some(c);
        // (a career shown that is gone)
        if let Level::Career(n) | Level::Delete(n) | Level::Revert(n) = self.saves.level
            && self.career(n).is_none()
        {
            self.saves_list(n);
        }
    }

    /// The memory cards as they are now; what was chosen or highlighted stays so by its name.
    pub(crate) fn cards_read(&mut self, o: Offers) {
        let names = |s: &Session| -> Vec<String> {
            s.imports.iter().map(|i| i.name.clone()).chain(s.refused.iter().map(|r| r.name.clone())).collect()
        };
        let was = self.saves.start.checked_sub(1).and_then(|k| names(&self.session).into_iter().nth(k));
        (self.session.imports, self.session.refused) = (o.good, o.bad);
        self.saves.start = was.and_then(|n| names(&self.session).into_iter().position(|x| x == n)).map_or(0, |k| k + 1);
        self.menu.garage.set_imports(import_rows(&self.session));
    }

    /// Asks for the memory cards as they are while a page shows them: as it opens, then every two seconds.
    pub(crate) fn cards_look(&mut self) {
        let shown = self.session.cards.is_some()
            && self.state == GameState::Menu
            && (self.menu.garage.shows_offers() || (self.menu.saves.is_open() && self.saves.level == Level::New));
        if shown && (!self.cards_shown || self.clock.tick().is_multiple_of(LOOK_TICKS)) {
            self.events.push(GameEvent::Cards);
        }
        self.cards_shown = shown;
    }

    /// Text typed on the keyboard, for the name being changed.
    pub(crate) fn typed(&mut self, c: char) {
        if let Some(e) = self.saves.edit.as_mut() {
            e.typed(c);
        }
    }

    /// An action while a name is changed. False: it is none of the name's.
    pub(crate) fn name_action(&mut self, a: MenuAction) -> bool {
        let Some(e) = self.saves.edit.as_mut() else { return false };
        match a {
            MenuAction::Move(d) => e.step(d),
            MenuAction::ButtonX => e.cut(),
            MenuAction::Back | MenuAction::PointerPress(PointerButton::Secondary) => self.saves.edit = None,
            MenuAction::Select | MenuAction::Start | MenuAction::PointerPress(PointerButton::Primary) => {
                let name = tidy_name(&e.text());
                self.saves.edit = None;
                match (self.saves.level.clone(), name) {
                    (Level::New, name) => self.saves.name = name,
                    (Level::Career(n), Some(name)) => self.rename(n, name),
                    _ => {}
                }
            }
            _ => {}
        }
        true
    }

    fn rename(&mut self, n: u32, name: String) {
        if self.career(n).is_none_or(|c| c.name() == name) {
            return;
        }
        if self.is_running(n) {
            self.garage.name = Some(name);
            let now = self.now();
            self.career_changed(now);
        } else {
            self.events.push(GameEvent::Career(Op::Rename(n, name)));
        }
    }

    /// The session ends, and `next` goes on in its place (the window or the script's run makes it).
    fn leave_for(&mut self, next: Next) {
        self.leave = Some(next);
        self.quit = true;
    }

    /// What the game ended for, when it was for another career.
    pub fn leaving(&self) -> Option<Box<Leave>> {
        let next = self.leave.clone()?;
        let mut session = self.session.clone();
        session.garage = self.garage.clone();
        session.saved = self.saved.clone();
        if let Some(s) = &mut session.saved {
            s.tick = 0;
        }
        if session.ghosts.is_some() {
            session.ghosts = Some(crate::ghost::KeptGhosts(self.ghosts.clone()));
        }
        Some(Box::new(Leave { next, session }))
    }

    pub(crate) fn saves_outcome(&mut self, out: Outcome, src: Source, now: f64) {
        let level = self.saves.level.clone();
        match (out, level) {
            (Outcome::Leave, Level::Career(n)) => self.saves_list(n),
            (Outcome::Leave, Level::Delete(n) | Level::Revert(n)) | (Outcome::Act("no"), Level::Delete(n) | Level::Revert(n)) => {
                self.saves_level(Level::Career(n));
            }
            (Outcome::Leave, Level::New) if !self.saves.new_only => {
                let end = self.session.careers.as_ref().map_or(0, |c| c.list.len());
                self.saves_level(Level::List);
                self.menu.saves.go_to(end);
            }
            (Outcome::Leave, _) => {
                self.menu.saves.close();
                self.saves = Page::default();
                self.menu.menu.to_side(&self.menu.layout);
            }
            (Outcome::Act("career"), _) => {
                let at = self.menu.saves.sel;
                let slot = self.session.careers.as_ref().and_then(|l| l.list.get(at)).map(|c| c.slot);
                if let Some(n) = slot {
                    self.saves_level(Level::Career(n));
                }
            }
            (Outcome::Act("new"), _) => {
                self.saves.name = None;
                self.saves.start = 0;
                self.saves_level(Level::New);
            }
            (Outcome::Act("load"), Level::Career(n)) => {
                if self.is_running(n) {
                    // the career is played already: its menu
                    self.menu.saves.close();
                    self.from_title = None;
                    self.menu.menu.side = None;
                    self.menu.menu.go_page(&self.menu.layout, 0, now);
                } else {
                    self.leave_for(Next::Load(n));
                }
            }
            (Outcome::Act("copy"), Level::Career(n)) => self.events.push(GameEvent::Career(Op::Copy(n))),
            (Outcome::Act("delete"), Level::Career(n)) if !self.is_running(n) => self.saves_level(Level::Delete(n)),
            (Outcome::Act("backup"), Level::Career(n)) => self.saves_level(Level::Revert(n)),
            (Outcome::Act("yes"), Level::Delete(n)) if !self.is_running(n) => {
                self.events.push(GameEvent::Career(Op::Delete(n)));
                self.saves_level(Level::Career(n));
            }
            (Outcome::Act("yes"), Level::Revert(n)) => {
                self.events.push(GameEvent::Career(Op::Revert(n)));
                if self.is_running(n) {
                    // (the backup is played from now on: the career is read again)
                    self.leave_for(Next::Load(n));
                } else {
                    self.saves_level(Level::Career(n));
                }
            }
            (Outcome::Step { key: "start", by, round }, Level::New) => {
                let n = (self.session.imports.len() + self.session.refused.len()) as i32 + 1;
                let to = self.saves.start as i32 + by;
                self.saves.start = if round { to.rem_euclid(n) } else { to.clamp(0, n - 1) } as usize;
            }
            (Outcome::Act("name"), Level::New) => {
                let name = self.saves.name.clone().unwrap_or_else(|| self.new_name());
                self.name_edit(&name, src);
            }
            (Outcome::Act("rename"), Level::Career(n)) => {
                if let Some(c) = self.career(n) {
                    self.name_edit(&c.name(), src);
                }
            }
            (Outcome::Act("go"), Level::New) if self.saves.start <= self.session.imports.len() => {
                let name = self.saves.name.clone().unwrap_or_else(|| self.new_name());
                self.leave_for(Next::New { name, import: self.saves.start.checked_sub(1) });
            }
            _ => {}
        }
    }

    /// The name's row begins to be changed: at its end for the keyboard, on its first letter for a controller.
    fn name_edit(&mut self, name: &str, src: Source) {
        let mut e = Edit::new(name);
        if matches!(src, Source::Pad(_)) {
            e.at = 0;
        }
        self.saves.edit = Some(e);
    }

    /// Where the name's caret is, while one is changed.
    pub(crate) fn name_caret(&self) -> Option<usize> {
        self.saves.edit.as_ref().map(|e| e.at)
    }
}

#[cfg(test)]
mod tests;
