//! The Options page: the settings, drawn in the content area of the side menu's Options item (a view
//! page, `"view": "options"`). Tabs (Game, Controllers, Display, Sound), each a list of rows; a tab with several sheets
//! (Controllers: one a player) has a selector over the rows.
//!
//! The Library and Saves pages are the same widget with rows of their own and one tab, which is not shown ([`Model::title`]
//! names the page, [`Model::about`] is text under the rows).
//!
//! The page knows no setting: the game gives it the tabs and rows ([`Model`]; a row is a key, a name, its value's
//! text, a line about it and what kind of row it is), and the page gives back what the player did to a row
//! ([`Outcome`]). A new setting is a new row of the game's, with nothing to change here.
//!
//! * Up / Down move, Left / Right change a value, Cross the next value (round to the first), L1 / R1 the tabs (Up from the
//!   first row reaches them, over the selector where there is one), Circle to the side menu (the page stays shown).
//! * A driving control's row: Cross, then the button or key to use. The game reads the button (the pads' states, not their menu
//!   actions: L2 is no menu action) and says when it has one ([`OptionsScreen::listening`]).
//! * The mouse: a click on a tab or a sheet shows it, a click on a row does what A does, a click on a row's arrows steps it, the
//!   wheel scrolls, a right click goes back.

use std::sync::Arc;

use engine_render::{Quad2d, Renderer};
use input::{Dir, MenuAction, PointerButton, Source};
use input::prompt::{CIRCLE, CROSS, L1_R1, PAUSE, SQUARE};

use crate::draw::page::{HINT_TOP, Page, view_frame};
use crate::draw::{Assets, View};
use crate::layout::{Align, Layout};
use crate::list;
use crate::list::look::{Colors, scrollbar};
use crate::state::Menu;

type Res<T> = Result<T, String>;

/// Where things are, design units (1920 x 1080).
mod at {
    pub use crate::list::at::{BOTTOM, HINTS_RIGHT, TITLE_Y, X};
    pub const W: f32 = 1440.0;
    pub const INFO_Y: f32 = 248.0;
    pub const TAB_Y: f32 = 270.0;
    pub const TAB_H: f32 = 56.0;
    /// A tab's width, up to four of them and with more.
    pub const TAB_W: f32 = 270.0;
    pub const TAB_W_MANY: f32 = 198.0;
    pub const TAB_GAP: f32 = 8.0;
    pub const TOP: f32 = 344.0;
    /// The selector's boxes, as wide as the tabs, and how far down the rows start under them.
    pub const PICK_H: f32 = 84.0;
    pub const PICK_STEP: f32 = 102.0;
    pub const ROW_W: f32 = 1100.0;
    pub const ROW_W_WIDE: f32 = 1400.0;
    pub const ROW_H: f32 = 56.0;
    pub const ROW_STEP: f32 = 62.0;
    /// The value's box in a row: from here to the row's right end, the arrows inside it.
    pub const VALUE_X: f32 = 560.0;
    /// The same in a wide row that has no arrows.
    pub const VALUE_X_WIDE: f32 = 440.0;
    pub const ARROW_W: f32 = 48.0;
    pub const HINTS_MIN_W: f32 = 730.0;
}

/// What kind of row it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// One of a few values: A goes round them.
    Choice,
    /// A level, 0 to 100 of its bar.
    Level(u8),
    /// A driving control: Cross, then the button.
    Bind,
    /// The same on the keyboard.
    Key,
    /// Something to do (A).
    Act,
    /// Something to do (A) with one of a few values (Left, Right).
    ActOn,
    /// One of a few values (Left, Right), or A, then a button on the one wanted.
    Pick,
    /// Shown only.
    Show,
    /// Text of the player's (A changes it; the game has the caret, [`OptionsScreen::caret`]).
    Text,
}

impl Kind {
    /// Left and Right change it.
    fn steps(self) -> bool {
        matches!(self, Kind::Choice | Kind::Level(_) | Kind::Pick | Kind::ActOn)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// The game's name for it.
    pub key: &'static str,
    pub name: String,
    pub value: String,
    /// One line about it, shown while it is highlighted.
    pub note: String,
    pub kind: Kind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tab {
    pub name: &'static str,
    /// One, or several to pick from over the rows.
    pub sheets: Vec<Sheet>,
    /// One line about the picking.
    pub note: &'static str,
}

impl Tab {
    /// A tab of rows alone.
    pub fn of(name: &'static str, rows: Vec<Row>) -> Tab {
        Tab { name, sheets: vec![Sheet { rows, ..Sheet::default() }], note: "" }
    }
}

/// A list of rows; its name and a word about it are the selector's.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sheet {
    pub name: &'static str,
    pub value: String,
    pub rows: Vec<Row>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Model {
    /// The page's name.
    pub title: String,
    pub tabs: Vec<Tab>,
    /// Lines under the last row.
    pub about: Vec<String>,
    /// Wider rows, with more room for their values.
    pub wide: bool,
}

impl Model {
    /// A page of one list of rows.
    pub fn page(title: &str, rows: Vec<Row>, about: Vec<String>) -> Model {
        Model { title: title.into(), tabs: vec![Tab::of("", rows)], about, wide: false }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Tabs,
    /// The selector of the tab's sheets.
    Picks,
    Rows,
}

/// What the pointer is over: a tab, a sheet's box, a row (a place in the tab's list), a row's arrow (-1, 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Tab(usize),
    Pick(usize),
    Row(usize),
    Arrow(usize, i32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Stay,
    /// Out of the page to the side menu.
    Leave,
    /// The row's value one step; `round`: past the last value the first comes.
    Step { key: &'static str, by: i32, round: bool },
    /// Wait for a button for this row ([`OptionsScreen::listen`]).
    Listen(&'static str),
    /// Do it.
    Act(&'static str),
}

/// The page's state.
#[derive(Clone)]
pub struct OptionsScreen {
    model: Arc<Model>,
    open: bool,
    pub tab: usize,
    /// The sheet shown, of a tab that has several.
    pub pick: usize,
    pub focus: Focus,
    pub sel: usize,
    top: usize,
    listening: Option<&'static str>,
    pointer: Option<(f32, f32)>,
    pointer_active: bool,
    hover: Option<Hit>,
    wheel: f32,
    /// The row of text is being changed: its caret, characters from its start.
    pub caret: Option<usize>,
}

impl Default for OptionsScreen {
    fn default() -> Self {
        OptionsScreen {
            model: Arc::default(),
            open: false,
            tab: 0,
            pick: 0,
            focus: Focus::Rows,
            sel: 0,
            top: 0,
            listening: None,
            pointer: None,
            pointer_active: false,
            hover: None,
            wheel: 0.0,
            caret: None,
        }
    }
}

impl OptionsScreen {
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn model(&self) -> &Model {
        &self.model
    }

    /// The settings as they are now.
    pub fn set_model(&mut self, m: Model) {
        if *self.model != m {
            self.model = Arc::new(m);
            self.tab = self.tab.min(self.model.tabs.len().saturating_sub(1));
            self.select(self.sel);
        }
    }

    /// [`OptionsScreen::set_model`] with a model somebody else keeps (a long one is not copied for each picture).
    pub fn set_shared(&mut self, m: &Arc<Model>) {
        if !Arc::ptr_eq(&self.model, m) {
            self.model = m.clone();
            self.tab = self.tab.min(self.model.tabs.len().saturating_sub(1));
            self.select(self.sel);
        }
    }

    /// The focus into the page (where it was left).
    pub fn open(&mut self) {
        self.open = true;
        self.focus = if self.picks().is_empty() { Focus::Rows } else { Focus::Picks };
        self.select(self.sel);
        crate::log(&format!("screen {} open", self.model.title));
    }

    /// The focus out of the page (to the side menu; the page stays shown).
    pub fn close(&mut self) {
        self.open = false;
        self.listening = None;
        self.hover = None;
    }

    pub fn rows(&self) -> &[Row] {
        let sheets = self.model.tabs.get(self.tab).map_or(&[][..], |t| &t.sheets);
        sheets.get(self.pick).or(sheets.first()).map_or(&[], |s| &s.rows)
    }

    /// The sheets to pick from (empty: the tab has one).
    fn picks(&self) -> &[Sheet] {
        self.model.tabs.get(self.tab).map(|t| &t.sheets[..]).filter(|s| s.len() > 1).unwrap_or(&[])
    }

    pub fn row(&self) -> Option<&Row> {
        self.rows().get(self.sel)
    }

    /// The row that waits for a button.
    pub fn listening(&self) -> Option<&'static str> {
        self.listening
    }

    pub fn listen(&mut self, key: Option<&'static str>) {
        self.listening = key;
    }

    /// Whether the focus is on a row that has a value (for the menus' sounds).
    pub fn on_value(&self) -> bool {
        self.focus == Focus::Rows && self.row().is_some_and(|r| r.kind.steps())
    }

    /// Where the page is, as text (the game's state dump). Without the values: the window's own are no part of the
    /// game's state, and the others have their own line.
    pub fn place(&self) -> String {
        format!(
            "open {} tab {}{} focus {:?} sel {} top {} listening {:?} pointer {:?} active {} hover {:?} wheel {}",
            self.open,
            self.tab,
            if self.pick > 0 { format!(" pick {}", self.pick) } else { String::new() },
            self.focus,
            self.sel,
            self.top,
            self.listening,
            self.pointer,
            self.pointer_active,
            self.hover,
            self.wheel
        ) + &self.caret.map(|c| format!(" caret {c}")).unwrap_or_default()
    }

    /// The page has tabs to choose from.
    fn tabbed(&self) -> bool {
        self.model.tabs.len() > 1
    }

    /// Where the rows start.
    fn rows_y(&self) -> f32 {
        if !self.tabbed() {
            return at::TAB_Y + 20.0;
        }
        at::TOP + if self.picks().is_empty() { 0.0 } else { at::PICK_STEP }
    }

    fn vis(&self) -> usize {
        ((at::BOTTOM - self.rows_y()) / at::ROW_STEP) as usize
    }

    /// The highlight to row `k` (the page shows another list).
    pub fn go_to(&mut self, k: usize) {
        self.focus = Focus::Rows;
        self.top = 0;
        self.select(k);
    }

    fn select(&mut self, k: usize) {
        self.sel = k.min(self.rows().len().saturating_sub(1));
        self.top = list::follow(self.top, self.sel, self.vis());
    }

    fn show_tab(&mut self, k: usize) {
        if k != self.tab && k < self.model.tabs.len() {
            self.tab = k;
            self.sel = 0;
            self.top = 0;
            self.focus = match (self.focus, self.picks().is_empty()) {
                (Focus::Rows, false) => Focus::Picks,
                (Focus::Picks, true) => Focus::Rows,
                (f, _) => f,
            };
        }
    }

    fn show_pick(&mut self, k: usize) {
        if k != self.pick && k < self.picks().len() {
            self.pick = k;
            self.sel = 0;
            self.top = 0;
        }
    }

    fn turn_tab(&mut self, by: i32) {
        let k = self.tab as i32 + by;
        if k >= 0 {
            self.show_tab(k as usize);
        }
    }

    fn tab_rect(&self, k: usize) -> [f32; 4] {
        let w = if self.model.tabs.len() > 4 { at::TAB_W_MANY } else { at::TAB_W };
        [at::X + k as f32 * (w + at::TAB_GAP), at::TAB_Y, w, at::TAB_H]
    }

    fn pick_rect(k: usize) -> [f32; 4] {
        [at::X + k as f32 * (at::TAB_W + at::TAB_GAP), at::TOP, at::TAB_W, at::PICK_H]
    }

    fn row_w(&self) -> f32 {
        if self.model.wide { at::ROW_W_WIDE } else { at::ROW_W }
    }

    fn row_rect(&self, i: usize) -> Option<[f32; 4]> {
        (self.top..self.top + self.vis())
            .contains(&i)
            .then(|| [at::X, self.rows_y() + (i - self.top) as f32 * at::ROW_STEP, self.row_w(), at::ROW_H])
    }

    /// A row's arrows, left then right.
    fn arrow_rects(r: [f32; 4]) -> [[f32; 4]; 2] {
        let right = r[0] + r[2];
        [[r[0] + at::VALUE_X, r[1], at::ARROW_W, r[3]], [right - at::ARROW_W, r[1], at::ARROW_W, r[3]]]
    }

    pub fn hit(&self, p: (f32, f32)) -> Option<Hit> {
        let inside = |r: [f32; 4]| list::inside(r, p);
        if let Some(k) = (0..self.model.tabs.len()).find(|&k| self.tabbed() && inside(self.tab_rect(k))) {
            return Some(Hit::Tab(k));
        }
        if let Some(k) = (0..self.picks().len()).find(|&k| inside(Self::pick_rect(k))) {
            return Some(Hit::Pick(k));
        }
        let (i, r) = (0..self.rows().len()).filter_map(|i| Some((i, self.row_rect(i)?))).find(|(_, r)| inside(*r))?;
        if self.rows()[i].kind.steps() {
            let [l, r] = Self::arrow_rects(r);
            if inside(l) {
                return Some(Hit::Arrow(i, -1));
            }
            if inside(r) {
                return Some(Hit::Arrow(i, 1));
            }
        }
        Some(Hit::Row(i))
    }

    fn choose(&self) -> Outcome {
        match self.row() {
            Some(r) => match r.kind {
                Kind::Choice => Outcome::Step { key: r.key, by: 1, round: true },
                Kind::Level(_) => Outcome::Step { key: r.key, by: 1, round: false },
                Kind::Bind | Kind::Key | Kind::Pick => Outcome::Listen(r.key),
                Kind::Show => Outcome::Stay,
                Kind::Act | Kind::ActOn | Kind::Text => Outcome::Act(r.key),
            },
            None => Outcome::Stay,
        }
    }

    fn step(&self, by: i32) -> Outcome {
        match self.row() {
            Some(r) if r.kind.steps() => Outcome::Step { key: r.key, by, round: false },
            _ => Outcome::Stay,
        }
    }

    pub fn apply(&mut self, a: MenuAction, source: Source) -> Outcome {
        match a {
            MenuAction::PointerMove { x, y } => {
                self.pointer = Some((x, y));
                self.pointer_active = true;
                self.hover = self.hit((x, y));
                if let Some(Hit::Row(i) | Hit::Arrow(i, _)) = self.hover
                    && self.listening.is_none()
                {
                    self.focus = Focus::Rows;
                    self.select(i);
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
        match (self.focus, a) {
            (_, MenuAction::Back | MenuAction::PointerPress(PointerButton::Secondary)) => return Outcome::Leave,
            (_, MenuAction::PagePrev) => self.turn_tab(-1),
            (_, MenuAction::PageNext) => self.turn_tab(1),
            (_, MenuAction::PointerPress(PointerButton::Primary)) => match self.pointer.and_then(|p| self.hit(p)) {
                Some(Hit::Tab(k)) => {
                    self.show_tab(k);
                    self.focus = Focus::Tabs;
                }
                Some(Hit::Pick(k)) => {
                    self.show_pick(k);
                    self.focus = Focus::Picks;
                }
                Some(Hit::Row(i)) => {
                    self.focus = Focus::Rows;
                    self.select(i);
                    return self.choose();
                }
                Some(Hit::Arrow(i, by)) => {
                    self.focus = Focus::Rows;
                    self.select(i);
                    return self.step(by);
                }
                None => {}
            },
            (_, MenuAction::PointerWheel(lines)) => {
                self.wheel += lines;
                let whole = self.wheel.trunc();
                self.wheel -= whole;
                self.top = list::wheel(self.top, whole as i32, self.rows().len(), self.vis());
                self.hover = self.pointer.and_then(|p| self.hit(p));
            }
            (Focus::Tabs, MenuAction::Move(Dir::Left)) if self.tab == 0 => return Outcome::Leave,
            (Focus::Tabs, MenuAction::Move(Dir::Left)) => self.turn_tab(-1),
            (Focus::Tabs, MenuAction::Move(Dir::Right)) => self.turn_tab(1),
            (Focus::Tabs, MenuAction::Move(Dir::Down) | MenuAction::Select | MenuAction::Start) => {
                self.focus = if self.picks().is_empty() { Focus::Rows } else { Focus::Picks }
            }
            (Focus::Picks, MenuAction::Move(Dir::Left)) if self.pick == 0 => return Outcome::Leave,
            (Focus::Picks, MenuAction::Move(Dir::Left)) => self.show_pick(self.pick - 1),
            (Focus::Picks, MenuAction::Move(Dir::Right)) => self.show_pick(self.pick + 1),
            (Focus::Picks, MenuAction::Move(Dir::Up)) => self.focus = Focus::Tabs,
            (Focus::Picks, MenuAction::Move(Dir::Down) | MenuAction::Select | MenuAction::Start) => {
                self.focus = Focus::Rows
            }
            (Focus::Rows, MenuAction::Move(Dir::Up)) if self.sel == 0 && !self.tabbed() => {}
            (Focus::Rows, MenuAction::Move(Dir::Up)) if self.sel == 0 => {
                self.focus = if self.picks().is_empty() { Focus::Tabs } else { Focus::Picks }
            }
            (Focus::Rows, MenuAction::Move(Dir::Up)) => self.select(self.sel - 1),
            (Focus::Rows, MenuAction::Move(Dir::Down)) => self.select(self.sel + 1),
            (Focus::Rows, MenuAction::Move(Dir::Left)) => return self.step(-1),
            (Focus::Rows, MenuAction::Move(Dir::Right)) => return self.step(1),
            (Focus::Rows, MenuAction::Select | MenuAction::Start) => return self.choose(),
            _ => {}
        }
        Outcome::Stay
    }

    fn cursor(&self) -> Option<((f32, f32), bool)> {
        list::cursor(self.pointer_active && self.open, self.pointer, self.hover.is_some())
    }

    /// The page's frame in target pixels: the menu at `now`, then the page in its content area.
    pub fn frame(&self, r: &mut dyn Renderer, a: &mut Assets, l: &Layout, m: &Menu, now: f64, view: &View) -> Res<Vec<Quad2d>> {
        view_frame(r, a, l, m, self.open, now, view, self.cursor(), |p| self.draw(p))
    }

    fn draw(&self, p: &mut Page<'_>) -> Res<()> {
        let c = Colors::of(p);
        p.text("page-title", &self.model.title, [at::X, at::TITLE_Y], Align::Left)?;
        let info = match (self.listening, self.row()) {
            (Some(_), Some(r)) => match r.kind {
                Kind::Pick => format!("Press a button on the controller to use. {PAUSE} leaves it as it is."),
                Kind::Key => format!("Press the key for {}. Esc leaves it as it is.", r.name.trim_start_matches("Key: ")),
                _ => format!("Press the button for {}. {PAUSE} leaves it as it is.", r.name),
            },
            (None, Some(r)) if self.focus == Focus::Rows => r.note.clone(),
            _ if self.focus == Focus::Picks => self.model.tabs.get(self.tab).map_or("", |t| t.note).to_string(),
            _ => String::new(),
        };
        if !info.is_empty() {
            let t = p.fit("sub", &info, at::W)?;
            p.text("sub", &t, [at::X, at::INFO_Y], Align::Left)?;
        }
        for (k, t) in self.model.tabs.iter().enumerate().filter(|_| self.tabbed()) {
            let r = self.tab_rect(k);
            let on = k == self.tab;
            let lit = on && self.open && self.focus == Focus::Tabs;
            if lit {
                p.rect(r, c.amber, Some(c.deep), false, None)?;
            } else {
                p.rect(r, c.bar, None, false, Some(0.9))?;
            }
            if on {
                p.rect([r[0], r[1] + r[3] - 6.0, r[2], 6.0], c.amber, None, false, None)?;
            }
            let over = self.cursor().is_some() && self.hover == Some(Hit::Tab(k));
            p.frame(r, if over { c.red } else { c.amber }, 2.0);
            let st = if lit { "sub-black" } else { "sub-ink" };
            let y = p.mid_line(st, r[1], r[3])?;
            p.text(st, t.name, [r[0] + r[2] * 0.5, y], Align::Center)?;
        }
        for (k, s) in self.picks().iter().enumerate() {
            self.draw_pick(p, &c, k, s)?;
        }
        for (i, row) in self.rows().iter().enumerate() {
            if let Some(r) = self.row_rect(i) {
                self.draw_row(p, &c, i, row, r)?;
            }
        }
        let y = self.rows_y();
        let under = y + self.rows().len().min(self.vis()) as f32 * at::ROW_STEP + 44.0;
        for (k, l) in self.model.about.iter().enumerate() {
            let at = under + 40.0 * k as f32;
            if at < at::BOTTOM {
                let t = p.fit("panel-body", l, at::W)?;
                p.text("panel-body", &t, [at::X, at], Align::Left)?;
            }
        }
        let len = at::BOTTOM - y - 20.0;
        scrollbar(p, at::X + self.row_w() + 8.0, y, len, self.top, self.vis(), self.rows().len())?;
        p.hint_bar(&self.hints(), at::HINTS_RIGHT, HINT_TOP, at::HINTS_MIN_W)
    }

    /// A sheet's box: its name over the word about it, the one shown filled.
    fn draw_pick(&self, p: &mut Page<'_>, c: &Colors, k: usize, s: &Sheet) -> Res<()> {
        let r = Self::pick_rect(k);
        let on = k == self.pick;
        let lit = on && self.open && self.focus == Focus::Picks;
        if lit {
            p.rect(r, c.amber, Some(c.deep), false, None)?;
        } else {
            p.rect(r, c.bar, None, false, Some(if on { 0.95 } else { 0.6 }))?;
        }
        if on {
            p.rect([r[0], r[1], 8.0, r[3]], if lit { c.black } else { c.amber }, None, false, None)?;
        }
        let over = self.cursor().is_some() && self.hover == Some(Hit::Pick(k));
        if on || over {
            p.frame(r, if over { c.red } else { c.amber }, 2.0);
        }
        let st = if lit { "sub-black" } else { "sub-ink" };
        let half = r[3] * 0.5;
        for (text, y) in [(s.name, r[1] + 4.0), (s.value.as_str(), r[1] + half - 4.0)] {
            let t = p.fit(st, text, r[2] - 44.0)?;
            let y = p.mid_line(st, y, half)?;
            p.text(st, &t, [r[0] + 26.0, y], Align::Left)?;
        }
        Ok(())
    }

    fn draw_row(&self, p: &mut Page<'_>, c: &Colors, i: usize, row: &Row, r: [f32; 4]) -> Res<()> {
        let on = i == self.sel;
        let lit = on && self.open && self.focus == Focus::Rows;
        if lit {
            p.rect(r, c.amber, Some(c.deep), false, None)?;
        } else {
            p.rect(r, c.bar, None, false, Some(if on { 0.95 } else { 0.85 }))?;
        }
        let st = if lit { "sub-black" } else { "sub-ink" };
        let y = p.mid_line(st, r[1], r[3])?;
        // (a button among rows with arrows has its value over theirs)
        let among = row.kind == Kind::Act && self.rows().iter().any(|r| r.kind.steps());
        let wide = self.model.wide && !row.kind.steps() && !among;
        let [la, ra] = Self::arrow_rects(r);
        let mid = if wide { [r[0] + at::VALUE_X_WIDE, r[0] + r[2] - 12.0] } else { [la[0] + la[2], ra[0]] };
        let waits = on && self.listening == Some(row.key);
        let value = if waits { "..." } else { row.value.as_str() };
        let mut room = if wide { at::VALUE_X_WIDE } else { at::VALUE_X } - 40.0;
        if wide && matches!(row.kind, Kind::Act | Kind::Show) {
            // (the value stands in the middle of its place: a long name, a song's, goes on up to it)
            room = room.max((mid[0] + mid[1] - p.width(st, value)?) * 0.5 - 30.0 - (r[0] + 24.0));
        }
        let name = p.fit(st, &row.name, room)?;
        p.text(st, &name, [r[0] + 24.0, y], Align::Left)?;
        match row.kind {
            Kind::Choice | Kind::Level(_) | Kind::Pick | Kind::ActOn => {
                p.text(st, "<", [la[0] + la[2] * 0.5, y], Align::Center)?;
                p.text(st, ">", [ra[0] + ra[2] * 0.5, y], Align::Center)?;
            }
            Kind::Bind | Kind::Key | Kind::Act | Kind::Show | Kind::Text => {}
        }
        if let Kind::Level(n) = row.kind {
            // the bar, then the number at its right
            let bar = [mid[0] + 8.0, r[1] + 20.0, mid[1] - mid[0] - 140.0, r[3] - 40.0];
            p.rect(bar, if lit { c.black } else { c.gray }, None, false, Some(if lit { 0.35 } else { 1.0 }))?;
            let w = bar[2] * f32::from(n.min(100)) / 100.0;
            if w > 0.0 {
                p.rect([bar[0], bar[1], w, bar[3]], if lit { c.black } else { c.amber }, None, false, None)?;
            }
            return p.text(st, value, [mid[1] - 8.0, y], Align::Right);
        }
        if let (Kind::Text, Some(at)) = (row.kind, self.caret) {
            // (from the left, so that the letters before the caret stay where they are)
            let x = mid[0] + 24.0;
            let before: String = value.chars().take(at).collect();
            let here: String = value.chars().skip(at).take(1).filter(|c| *c != ' ').collect();
            let left = x + p.width(st, &before)?;
            let w = p.width(st, if here.is_empty() { "n" } else { &here })?;
            p.rect([left - 2.0, r[1] + r[3] - 12.0, w + 4.0, 5.0], if lit { c.black } else { c.amber }, None, false, None)?;
            return p.text(st, value, [x, y], Align::Left);
        }
        let v = p.fit(st, value, mid[1] - mid[0] - 12.0)?;
        p.text(st, &v, [(mid[0] + mid[1]) * 0.5, y], Align::Center)
    }

    fn hints(&self) -> Vec<(&'static str, &'static str)> {
        if self.listening.is_some() {
            return vec![(PAUSE, "Cancel")];
        }
        if self.caret.is_some() {
            return vec![
                ("Up / Down", "Letter"),
                ("Left / Right", "Move"),
                (SQUARE, "Erase"),
                (CROSS, "Done"),
                (CIRCLE, "Cancel"),
            ];
        }
        let below = if self.model.title == "Music" { "Songs" } else { "Settings" };
        if self.focus == Focus::Tabs {
            return vec![("Left / Right", "Page"), ("Down", below), (CIRCLE, "Back")];
        }
        if self.focus == Focus::Picks {
            return vec![("Left / Right", "Choose"), ("Down", below), (L1_R1, "Page"), (CIRCLE, "Back")];
        }
        let mut v = match self.row().map(|r| r.kind) {
            Some(Kind::Bind | Kind::Key) => vec![(CROSS, "Set it")],
            Some(Kind::Pick) => vec![("Left / Right", "Change"), (CROSS, "Press a button on it")],
            Some(Kind::Show) => Vec::new(),
            Some(Kind::Act) => vec![(CROSS, "Choose")],
            Some(Kind::ActOn) => vec![("Left / Right", "Change"), (CROSS, "Choose")],
            Some(Kind::Text) => vec![(CROSS, "Change")],
            _ => vec![("Left / Right", "Change")],
        };
        if self.tabbed() {
            v.push((L1_R1, "Page"));
        }
        v.push((CIRCLE, "Back"));
        v
    }
}

#[cfg(test)]
mod tests;
