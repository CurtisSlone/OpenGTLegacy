//! The event halls: GT Mode's events, entered with the current car, and the License Center,
//! whose tests bring their own. The Leagues and the Legacy Races pages' tiles and GT Mode's License Center open a hall
//! each ([`Hall`]).
//!
//! * The hall's pages across the top, as GT2 groups them (GT League: Nationals, Euro-Pacific, World); a page's events
//!   on the left with their course, laps and the best place; on the right the prize car turning, or the course, and
//!   under it what the event asks for and pays, and why the current car cannot enter.
//! * Left / Right change the page, Y shows the next prize car, A enters. In the License Center a page is a license and
//!   X plays a test's demonstration.
//! * A hall with the events of several titles shows the pages of one title at a time, GT2's first; X goes on to the
//!   next title's. A league ([`Hall::LEAGUES`]) starts with all of them together, and L1 / R1 go through its list a
//!   screen at a time.
//!
//! The page holds no rules: the game works everything out and hands it over as a [`Model`], and gets an [`Outcome`].

mod draw;

use std::path::PathBuf;
use std::sync::Arc;

use input::{Dir, MenuAction, PointerButton, Source};

use crate::list::{self, Rows};

/// A hall: the tile that opens it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Hall {
    #[default]
    League,
    Special,
    Endurance,
    Rally,
    License,
    /// The leagues: every title's events by license, then the endurance races.
    Open,
    Amateur,
    Professional,
    Master,
    LongRaces,
}

impl Hall {
    /// The leagues, in the order of the ladder.
    pub const LEAGUES: [Hall; 5] = [Hall::Open, Hall::Amateur, Hall::Professional, Hall::Master, Hall::LongRaces];

    pub const ALL: [Hall; 10] = [
        Hall::League,
        Hall::Special,
        Hall::Endurance,
        Hall::Rally,
        Hall::License,
        Hall::Open,
        Hall::Amateur,
        Hall::Professional,
        Hall::Master,
        Hall::LongRaces,
    ];

    pub fn is_league(self) -> bool {
        Hall::LEAGUES.contains(&self)
    }

    /// The name a tile's `screen` uses to open it.
    pub fn screen(self) -> &'static str {
        match self {
            Hall::League => "events-league",
            Hall::Special => "events-special",
            Hall::Endurance => "events-endurance",
            Hall::Rally => "events-rally",
            Hall::License => "events-license",
            Hall::Open => "events-open",
            Hall::Amateur => "events-amateur",
            Hall::Professional => "events-professional",
            Hall::Master => "events-master",
            Hall::LongRaces => "events-long",
        }
    }

    pub fn parse(screen: &str) -> Option<Hall> {
        Hall::ALL.into_iter().find(|h| h.screen() == screen)
    }

    pub fn title(self) -> &'static str {
        match self {
            Hall::League => "GT League",
            Hall::Special => "Events",
            Hall::Endurance => "Endurance",
            Hall::Rally => "Rally",
            Hall::License => "License Center",
            Hall::Open => "Open League",
            Hall::Amateur => "Amateur League",
            Hall::Professional => "Professional League",
            Hall::Master => "Master League",
            Hall::LongRaces => "Endurance League",
        }
    }
}

/// Where things are, design units.
pub(crate) mod at {
    pub use crate::dealers::at::{BACK, HINTS_MIN_W};
    pub use crate::list::at::{BOTTOM, HINTS_RIGHT, ROW_H, ROW_STEP, ROW_W, TITLE_Y, X};
    pub const W: f32 = 1440.0;
    /// The title whose pages show, beside Back.
    pub const GAME: [f32; 4] = [1060.0, 140.0, 400.0, 60.0];
    pub const INFO_Y: f32 = 244.0;
    pub const TAB_Y: f32 = 268.0;
    pub const TAB_H: f32 = 52.0;
    pub const TAB_GAP: f32 = 6.0;
    pub const TAB_W: f32 = 284.0;
    pub const TOP: f32 = 336.0;
    /// The picture (the car panel).
    pub const PANEL: [f32; 4] = crate::list::at::panel(TOP);
    /// The course over the car's picture.
    pub const CORNER: [f32; 4] = [1162.0, 348.0, 190.0, 150.0];
    /// The facts' values' left end.
    pub const FACT_X: f32 = crate::list::at::PANEL_X + 170.0;
    /// The most lines of facts (the physics' line not counted), a line's height, and the height there is for all of them.
    pub const FACTS: usize = 4;
    pub const FACT_STEP: f32 = 38.0;
    pub const FACTS_H: f32 = 208.0;
}

/// The list's rows: the events beside the picture.
const ROWS: Rows = Rows {
    x: at::X,
    top: at::TOP,
    bottom: at::BOTTOM,
    w: at::ROW_W,
    h: at::ROW_H,
    step: at::ROW_STEP,
};

/// A prize car.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PrizeCar {
    pub id: String,
    pub title: String,
    pub name: String,
    /// The OVol root it is in (None: not installed).
    pub root: Option<PathBuf>,
    /// Given before.
    pub given: bool,
    /// What it is, before its name (empty: a prize, or won).
    pub label: String,
}

/// One event of a page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    /// The event's content ID.
    pub id: String,
    pub name: String,
    /// Course and laps.
    pub sub: String,
    /// The right side: the license it needs; the best place.
    pub license: String,
    pub best: String,
    pub won: bool,
    /// The course's content ID (None: drawn when the race starts).
    pub course: Option<String>,
    /// What it asks for and pays, a label and a text each.
    pub facts: Vec<(String, String)>,
    pub cars: Vec<PrizeCar>,
    /// The part it gives for sure (empty: none, or parts are not prizes).
    pub part: String,
    /// Why the current car cannot enter.
    pub refused: Option<String>,
}

/// A page of the hall.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tab {
    pub name: String,
    /// The title it is of, in words (empty: the hall has one title's only).
    pub game: String,
    /// The line under the title while this page shows (empty: the hall's).
    pub info: String,
    pub rows: Vec<Row>,
}

/// Everything the hall shows, worked out by the game.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Model {
    pub hall: Hall,
    /// The current car with its power, and the credits.
    pub info: String,
    /// The physics its events run on (empty: the page does not say).
    pub physics: String,
    /// Why there are no events (then there are no tabs).
    pub empty: Option<String>,
    pub tabs: Vec<Tab>,
}

/// What an action asks the game for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Stay,
    Leave,
    /// Enter this event (its content ID).
    Enter(String),
    /// Play this license test's demonstration.
    Demo(String),
}

/// Where the focus is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Tabs,
    List,
}

/// What the pointer is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Back,
    Game,
    Tab(usize),
    Row(usize),
    Picture,
}

/// The page's state.
#[derive(Clone)]
pub struct EventHall {
    open: bool,
    pub model: Arc<Model>,
    pub focus: Focus,
    pub tab: usize,
    pub sel: usize,
    top: usize,
    /// The prize car shown, of the highlighted event's.
    pub car: usize,
    /// When the highlight came to rest (the picture's wait starts there).
    since: f64,
    pointer: Option<(f32, f32)>,
    pointer_active: bool,
    hover: Option<Hit>,
    wheel: f32,
}

impl Default for EventHall {
    fn default() -> EventHall {
        EventHall {
            open: false,
            model: Arc::default(),
            focus: Focus::List,
            tab: 0,
            sel: 0,
            top: 0,
            car: 0,
            since: 0.0,
            pointer: None,
            pointer_active: false,
            hover: None,
            wheel: 0.0,
        }
    }
}

impl EventHall {
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The hall of `model`: on the event it was left on when it is the same hall (back from a race; a row may have come before it
    /// or gone), else its first event.
    pub fn open(&mut self, model: Model, now: f64) {
        let same = self.model.hall == model.hall && !self.model.tabs.is_empty();
        let (tab, mut sel, top) = if same { (self.tab, self.sel, self.top) } else { (0, 0, 0) };
        if let (true, Some(was), Some(now)) = (same, self.row(), model.tabs.get(tab)) {
            let is = |r: &Row| r.id == was.id;
            if !now.rows.get(sel).is_some_and(is) {
                sel = now.rows.iter().position(is).unwrap_or(sel);
            }
        }
        *self = EventHall {
            open: true,
            model: Arc::new(model),
            tab,
            sel,
            top,
            since: now,
            pointer: self.pointer,
            ..EventHall::default()
        };
        self.clamp();
        self.car = self.first_car();
        crate::log(&format!(
            "screen {} open: {} pages, {} events",
            self.model.hall.title(),
            self.model.tabs.len(),
            self.model.tabs.iter().map(|t| t.rows.len()).sum::<usize>()
        ));
    }

    /// The highlight on the row `id` of the first page, when it is there.
    pub fn highlight(&mut self, id: &str) {
        if let Some(k) = self.model.tabs.first().and_then(|t| t.rows.iter().position(|r| r.id == id)) {
            (self.tab, self.sel) = (0, k);
            self.clamp();
            self.car = self.first_car();
        }
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    pub fn rows(&self) -> &[Row] {
        self.model.tabs.get(self.tab).map_or(&[], |t| &t.rows)
    }

    /// The event highlighted.
    pub fn row(&self) -> Option<&Row> {
        self.rows().get(self.sel)
    }

    /// The prize car shown.
    pub fn prize(&self) -> Option<&PrizeCar> {
        self.row()?.cars.get(self.car)
    }

    /// The first prize car not given yet, else the first.
    fn first_car(&self) -> usize {
        self.row().and_then(|r| r.cars.iter().position(|c| !c.given)).unwrap_or(0)
    }

    /// The course outline the drawing needs.
    pub fn outline_ids(&self) -> Vec<String> {
        self.row().and_then(|r| r.course.clone()).into_iter().collect()
    }

    fn clamp(&mut self) {
        self.tab = self.tab.min(self.model.tabs.len().saturating_sub(1));
        let n = self.rows().len();
        self.sel = self.sel.min(n.saturating_sub(1));
        self.top = list::keep(self.top, self.sel, n, ROWS.vis());
    }

    fn select(&mut self, i: usize, now: f64) {
        let i = i.min(self.rows().len().saturating_sub(1));
        if i != self.sel {
            self.sel = i;
            self.since = now;
            self.car = self.first_car();
        }
        self.clamp();
    }

    fn select_tab(&mut self, t: usize, now: f64) {
        let t = t.min(self.model.tabs.len().saturating_sub(1));
        if t != self.tab {
            (self.tab, self.sel, self.top) = (t, 0, 0);
            self.since = now;
            self.car = self.first_car();
        }
        self.clamp();
    }

    /// The pages of the title shown.
    pub fn shown(&self) -> std::ops::Range<usize> {
        let t = &self.model.tabs;
        let Some(on) = t.get(self.tab) else { return 0..0 };
        let from = t[..self.tab].iter().rposition(|x| x.game != on.game).map_or(0, |i| i + 1);
        let to = t[self.tab..].iter().position(|x| x.game != on.game).map_or(t.len(), |i| self.tab + i);
        from..to
    }

    /// Whether the hall has other titles' pages too.
    pub fn has_titles(&self) -> bool {
        self.shown().len() < self.model.tabs.len()
    }

    /// To the first page of the next title (the first after the last).
    fn next_title(&mut self, now: f64) {
        let to = self.shown().end;
        self.select_tab(if to < self.model.tabs.len() { to } else { 0 }, now);
    }

    fn next_car(&mut self, now: f64) {
        let n = self.row().map_or(0, |r| r.cars.len());
        if n > 1 {
            self.car = (self.car + 1) % n;
            self.since = now;
        }
    }

    /// A on the highlighted event.
    fn choose(&self) -> Outcome {
        match self.row() {
            Some(r) if r.refused.is_none() => Outcome::Enter(r.id.clone()),
            _ => Outcome::Stay,
        }
    }

    /// X on the highlighted license test.
    fn demo(&self) -> Outcome {
        match self.row() {
            Some(r) if self.model.hall == Hall::License && r.refused.is_none() => Outcome::Demo(r.id.clone()),
            _ => Outcome::Stay,
        }
    }

    /// The pages on the strip: those of the title shown.
    pub(crate) fn tab_rects(&self) -> Vec<(usize, [f32; 4])> {
        let shown = self.shown();
        let n = shown.len().max(1) as f32;
        let w = ((at::W - at::TAB_GAP * (n - 1.0)) / n).min(at::TAB_W);
        let x = |i: usize| at::X + (w + at::TAB_GAP) * (i - shown.start) as f32;
        shown.clone().map(|i| (i, [x(i), at::TAB_Y, w, at::TAB_H])).collect()
    }

    /// The rows on screen.
    pub(crate) fn row_rects(&self) -> Vec<(usize, [f32; 4])> {
        ROWS.rects(self.top, self.rows().len())
    }

    pub fn hit(&self, p: (f32, f32)) -> Option<Hit> {
        let within = |r: &[f32; 4]| list::inside(*r, p);
        if within(&at::BACK) {
            return Some(Hit::Back);
        }
        if self.has_titles() && within(&at::GAME) {
            return Some(Hit::Game);
        }
        if let Some((i, _)) = self.tab_rects().iter().find(|(_, r)| within(r)) {
            return Some(Hit::Tab(*i));
        }
        if within(&at::PANEL) && self.row().is_some_and(|r| r.cars.len() > 1) {
            return Some(Hit::Picture);
        }
        self.row_rects().iter().find(|(_, r)| within(r)).map(|(i, _)| Hit::Row(*i))
    }

    /// One action from `source` at game time `now` (pointer positions in design units).
    pub fn apply(&mut self, a: MenuAction, source: Source, now: f64) -> Outcome {
        match a {
            MenuAction::PointerMove { x, y } => {
                self.pointer = Some((x, y));
                self.pointer_active = true;
                self.hover = self.hit((x, y));
                if let Some(Hit::Row(i)) = self.hover {
                    self.focus = Focus::List;
                    self.select(i, now);
                }
                return Outcome::Stay;
            }
            MenuAction::PointerLeft => {
                self.pointer = None;
                self.hover = None;
                return Outcome::Stay;
            }
            _ => {}
        }
        self.pointer_active = source.is_pointer();
        let out = self.page_action(a, now);
        self.hover = self.pointer.and_then(|p| self.hit(p));
        out
    }

    fn page_action(&mut self, a: MenuAction, now: f64) -> Outcome {
        match a {
            MenuAction::Back | MenuAction::PointerPress(PointerButton::Secondary) => return Outcome::Leave,
            MenuAction::PointerPress(PointerButton::Primary) => match self.pointer.and_then(|p| self.hit(p)) {
                Some(Hit::Back) => return Outcome::Leave,
                Some(Hit::Game) => self.next_title(now),
                Some(Hit::Tab(t)) => self.select_tab(t, now),
                Some(Hit::Row(i)) => {
                    self.focus = Focus::List;
                    self.select(i, now);
                    return self.choose();
                }
                Some(Hit::Picture) => self.next_car(now),
                None => {}
            },
            MenuAction::PointerWheel(lines) => {
                self.wheel += lines;
                let whole = self.wheel.trunc();
                self.wheel -= whole;
                self.top = list::wheel(self.top, whole as i32, self.rows().len(), ROWS.vis());
            }
            MenuAction::ButtonY => self.next_car(now),
            MenuAction::ButtonX if self.model.hall == Hall::License => return self.demo(),
            MenuAction::ButtonX => self.next_title(now),
            // a league's lists are long: a screen at a time, as in the Garage
            MenuAction::PagePrev if self.model.hall.is_league() => {
                self.focus = Focus::List;
                self.select(self.sel.saturating_sub(ROWS.vis()), now)
            }
            MenuAction::PageNext if self.model.hall.is_league() => {
                self.focus = Focus::List;
                self.select(self.sel + ROWS.vis(), now)
            }
            MenuAction::PagePrev | MenuAction::Move(Dir::Left) => {
                self.select_tab(self.tab.saturating_sub(1).max(self.shown().start), now)
            }
            MenuAction::PageNext | MenuAction::Move(Dir::Right) => {
                self.select_tab((self.tab + 1).min(self.shown().end.saturating_sub(1)), now)
            }
            MenuAction::Move(Dir::Up) if self.focus == Focus::List => {
                if self.sel == 0 {
                    self.focus = Focus::Tabs;
                } else {
                    self.select(self.sel - 1, now);
                }
            }
            MenuAction::Move(Dir::Down) if self.focus == Focus::List => self.select(self.sel + 1, now),
            MenuAction::Move(Dir::Down) | MenuAction::Select if self.focus == Focus::Tabs => {
                if !self.rows().is_empty() {
                    self.focus = Focus::List;
                }
            }
            MenuAction::Select => return self.choose(),
            _ => {}
        }
        Outcome::Stay
    }

    /// The headless script's `events STEP`: `show ID`, `enter ID`, `demo ID` (an event of this hall by its content ID).
    pub fn script(&mut self, step: &str, now: f64) -> Result<Outcome, String> {
        let bad = || format!("events {step:?}: show ID | enter ID | demo ID, with a hall open");
        let (word, id) = step.split_once(' ').filter(|_| self.open).ok_or_else(bad)?;
        let place = self
            .model
            .tabs
            .iter()
            .enumerate()
            .find_map(|(t, x)| Some((t, x.rows.iter().position(|r| r.id == id)?)));
        let (t, i) = place.ok_or_else(|| format!("events: no event {id} in {}", self.model.hall.title()))?;
        self.select_tab(t, now);
        self.select(i, now);
        match word {
            "show" => Ok(Outcome::Stay),
            "enter" | "demo" => match self.row().and_then(|r| r.refused.clone()) {
                Some(why) => Err(format!("events: {id}: {why}")),
                None if word == "demo" => Ok(self.demo()),
                None => Ok(self.choose()),
            },
            _ => Err(bad()),
        }
    }

    /// The page's place as text (the game's state dump, while it is open).
    pub fn place(&self) -> String {
        format!(
            "{} focus {:?} tab {} sel {} top {} car {} event {} refused {:?}",
            self.model.hall.screen(),
            self.focus,
            self.tab,
            self.sel,
            self.top,
            self.car,
            self.row().map_or("-", |r| r.id.as_str()),
            self.row().and_then(|r| r.refused.as_deref()),
        )
    }
}

#[cfg(test)]
mod tests;
