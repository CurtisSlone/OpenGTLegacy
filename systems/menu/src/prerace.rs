//! The page before a race: Start Race, the car's settings, the transmission, the driving aids the car has, and the way
//! back; beside them the course, the laps or the time, the physics and the cars on the grid. The car's settings open in GT
//! Auto's own page ([`crate::gtauto::Only`]).
//!
//! The page holds no rules: the game works everything out and hands it over as a [`Model`], and gets back an [`Outcome`].

use std::sync::Arc;

use engine_render::{Quad2d, Renderer};
use input::prompt::{CIRCLE, CROSS, TRIANGLE};
use input::{Dir, MenuAction, PointerButton, Source};

use crate::arcade::{Outlines, outline};
use crate::draw::page::{HINT_TOP, Page};
use crate::draw::{Assets, View};
use crate::layout::{Align, Layout};
use crate::list::look::Colors;
use crate::list::{self, inside};
use crate::state::Menu;

type Res<T> = Result<T, String>;

/// Where things are, design units.
mod at {
    pub use crate::dealers::at::{BACK, HINTS_MIN_W};
    pub use crate::list::at::{BOTTOM, HINTS_RIGHT, ROW_W, TITLE_Y, X};
    pub const INFO_Y: f32 = 244.0;
    /// Why the car cannot start.
    pub const WHY_Y: f32 = 296.0;
    pub const TOP: f32 = 336.0;
    /// The most height a row takes, and the gap after it.
    pub const ROW_MOST: f32 = 84.0;
    pub const ROW_GAP: f32 = 8.0;
    /// The race's box.
    pub const PANEL: [f32; 4] = [1150.0, 336.0, 730.0, 644.0];
    pub const COURSE: [f32; 4] = [1166.0, 352.0, 270.0, 200.0];
    pub const FACT_X: f32 = 1460.0;
    pub const FACT_W: f32 = 124.0;
    pub const FACT_Y: f32 = 388.0;
    pub const FACT_STEP: f32 = 42.0;
    /// The grid's title, its first line and the lines' step; a column's lines.
    pub const GRID_Y: f32 = 594.0;
    pub const LINE_Y: f32 = 634.0;
    pub const LINE_STEP: f32 = 33.0;
    pub const LINES: usize = 11;
}

/// What a row is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Start,
    /// Player `0`'s car settings, and his transmission.
    Settings(usize),
    Transmission(usize),
    /// The driving aids' levels.
    Traction,
    Stability,
    Exit,
}

impl Key {
    /// Left and Right change it.
    fn changes(self) -> bool {
        matches!(self, Key::Transmission(_) | Key::Traction | Key::Stability)
    }
}

/// One row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub key: Key,
    pub label: String,
    pub value: String,
    /// It does nothing now (its value says why, or the page's line does).
    pub dim: bool,
}

/// A car on the grid.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Car {
    pub name: String,
    /// A player's.
    pub player: bool,
}

/// Everything the page shows, worked out by the game.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Model {
    /// The event, or the kind of race.
    pub title: String,
    /// The car (one player's).
    pub info: String,
    pub rows: Vec<Row>,
    /// The course's content ID, for its outline.
    pub course: Option<String>,
    pub facts: Vec<(String, String)>,
    /// The grid's front first (one car: there is none to show).
    pub grid: Vec<Car>,
    /// Why the race cannot start with this car.
    pub refused: Option<String>,
    /// Triangle draws other rivals.
    pub rivals: bool,
    /// Circle goes to the Exit row first: more is left than this race (a championship under way).
    pub ask_exit: bool,
}

/// What an action asks the game for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Stay,
    Start,
    /// Open player `0`'s car settings.
    Settings(usize),
    /// Change a row's value by so many steps.
    Step(Key, i32),
    Rivals,
    Exit,
}

/// What the pointer is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Back,
    Row(usize),
}

/// The page's state.
#[derive(Clone, Default)]
pub struct PreRacePage {
    pub model: Arc<Model>,
    pub sel: usize,
    pointer: Option<(f32, f32)>,
    pointer_active: bool,
    hover: Option<Hit>,
}

impl PreRacePage {
    /// The page shows `model`; the highlight stays on its row.
    pub fn set_model(&mut self, model: Model) {
        let key = self.row().map(|r| r.key);
        self.model = Arc::new(model);
        self.sel = key.and_then(|k| self.model.rows.iter().position(|r| r.key == k)).unwrap_or(0);
        self.hover = self.pointer.and_then(|p| self.hit(p));
    }

    pub fn row(&self) -> Option<&Row> {
        self.model.rows.get(self.sel)
    }

    /// Left and Right change a value here.
    pub fn on_value(&self) -> bool {
        self.row().is_some_and(|r| r.key.changes())
    }

    pub fn outline_ids(&self) -> Vec<String> {
        self.model.course.clone().into_iter().collect()
    }

    fn row_rects(&self) -> Vec<[f32; 4]> {
        let n = self.model.rows.len();
        let step = ((at::BOTTOM - at::TOP) / n.max(1) as f32).min(at::ROW_MOST + at::ROW_GAP).floor();
        (0..n).map(|i| [at::X, at::TOP + i as f32 * step, at::ROW_W, step - at::ROW_GAP]).collect()
    }

    pub fn hit(&self, p: (f32, f32)) -> Option<Hit> {
        if inside(at::BACK, p) {
            return Some(Hit::Back);
        }
        self.row_rects().iter().position(|r| inside(*r, p)).map(Hit::Row)
    }

    /// One action from `source` (pointer positions in design units).
    pub fn apply(&mut self, a: MenuAction, source: Source) -> Outcome {
        match a {
            MenuAction::PointerMove { x, y } => {
                self.pointer = Some((x, y));
                self.pointer_active = true;
                self.hover = self.hit((x, y));
                if let Some(Hit::Row(i)) = self.hover {
                    self.sel = i;
                }
                return Outcome::Stay;
            }
            MenuAction::PointerLeft => {
                (self.pointer, self.hover) = (None, None);
                return Outcome::Stay;
            }
            _ => {}
        }
        self.pointer_active = source.is_pointer();
        match a {
            MenuAction::Move(Dir::Up) => self.sel = self.sel.saturating_sub(1),
            MenuAction::Move(Dir::Down) => self.sel = (self.sel + 1).min(self.model.rows.len().saturating_sub(1)),
            MenuAction::Move(Dir::Left) => return self.step(-1),
            MenuAction::Move(Dir::Right) => return self.step(1),
            MenuAction::Select => return self.choose(),
            MenuAction::Start => return self.start(),
            MenuAction::ButtonY if self.model.rivals => return Outcome::Rivals,
            MenuAction::Back | MenuAction::PointerPress(PointerButton::Secondary) => return self.back(),
            MenuAction::PointerPress(PointerButton::Primary) => match self.pointer.and_then(|p| self.hit(p)) {
                Some(Hit::Back) => return self.back(),
                Some(Hit::Row(i)) => {
                    self.sel = i;
                    return self.choose();
                }
                None => {}
            },
            _ => {}
        }
        Outcome::Stay
    }

    fn start(&self) -> Outcome {
        let closed = self.model.refused.is_some() || self.model.rows.iter().any(|r| r.key == Key::Start && r.dim);
        if closed { Outcome::Stay } else { Outcome::Start }
    }

    fn back(&mut self) -> Outcome {
        let exit = self.model.rows.iter().position(|r| r.key == Key::Exit);
        match exit.filter(|i| self.model.ask_exit && *i != self.sel) {
            Some(i) => {
                self.sel = i;
                Outcome::Stay
            }
            // (from the Exit row of a championship Circle goes up again: only Cross there leaves it)
            None if self.model.ask_exit => {
                self.sel = 0;
                Outcome::Stay
            }
            None => Outcome::Exit,
        }
    }

    fn step(&self, by: i32) -> Outcome {
        match self.row().filter(|r| !r.dim && r.key.changes()) {
            Some(r) => Outcome::Step(r.key, by),
            None => Outcome::Stay,
        }
    }

    fn choose(&mut self) -> Outcome {
        let Some(r) = self.row().filter(|r| !r.dim) else { return Outcome::Stay };
        match r.key {
            Key::Start => self.start(),
            Key::Settings(p) => Outcome::Settings(p),
            Key::Transmission(_) => Outcome::Step(r.key, 1),
            // (a level: Left and Right)
            Key::Traction | Key::Stability => Outcome::Stay,
            Key::Exit => Outcome::Exit,
        }
    }

    /// The page's place as text (the game's state dump, while the page is open).
    pub fn place(&self) -> String {
        let rows: Vec<String> = self.model.rows.iter().map(|r| format!("{:?} {:?}{}", r.key, r.value, if r.dim { " dim" } else { "" })).collect();
        format!("{:?} sel {} rows {rows:?} refused {:?}", self.model.title, self.sel, self.model.refused)
    }

    fn cursor(&self) -> Option<((f32, f32), bool)> {
        list::cursor(self.pointer_active, self.pointer, self.hover.is_some())
    }

    /// The page's frame in target pixels: the menu's background, side menu and top bar around the page.
    #[allow(clippy::too_many_arguments)]
    pub fn frame(&self, outlines: &Outlines, r: &mut dyn Renderer, a: &mut Assets, l: &Layout, m: &Menu, now: f64, view: &View) -> Res<Vec<Quad2d>> {
        let mut p = Page::new(r, a, l, view);
        p.background(m.scroll(now));
        p.ghost("PRE-RACE", at::X)?;
        let c = Colors::of(&p);
        let title = p.fit("page-title", &self.model.title, at::BACK[0] - at::X - 30.0)?;
        p.text("page-title", &title, [at::X, at::TITLE_Y], Align::Left)?;
        let info = p.fit("sub", &self.model.info, 1420.0)?;
        p.text("sub", &info, [at::X, at::INFO_Y], Align::Left)?;
        p.rect(at::BACK, c.bar, None, false, Some(0.9))?;
        let over = self.pointer_active && self.hover == Some(Hit::Back);
        p.frame(at::BACK, if over { c.red } else { c.amber }, 2.0);
        let y = p.mid_line("sub-ink", at::BACK[1], at::BACK[3])?;
        p.text("sub-ink", "Back", [at::BACK[0] + at::BACK[2] * 0.5, y], Align::Center)?;
        if let Some(why) = &self.model.refused {
            p.rect([at::X, at::WHY_Y - 32.0, 1440.0, 48.0], c.black, None, false, Some(0.75))?;
            let t = p.fit("accent-small", why, 1410.0)?;
            p.text("accent-small", &t, [at::X + 14.0, at::WHY_Y], Align::Left)?;
        }
        for (i, r) in self.row_rects().into_iter().enumerate() {
            self.draw_row(&mut p, &c, r, &self.model.rows[i], i == self.sel)?;
        }
        self.race(&mut p, &c, outlines)?;
        let mut hints = Vec::new();
        match self.row() {
            Some(r) if r.key.changes() => hints.push(("Left / Right", "Change")),
            Some(r) if !r.dim => hints.push((CROSS, if r.key == Key::Start { "Race" } else { "Choose" })),
            _ => {}
        }
        if self.model.rivals {
            hints.push((TRIANGLE, "Other rivals"));
        }
        hints.push((CIRCLE, "Back"));
        p.hint_bar(&hints, at::HINTS_RIGHT, HINT_TOP, at::HINTS_MIN_W)?;
        p.chrome(l.mode_of(m.page))?;
        Ok(p.finish(self.cursor()))
    }

    fn draw_row(&self, p: &mut Page<'_>, c: &Colors, r: [f32; 4], row: &Row, lit: bool) -> Res<()> {
        let [x, _, w, _] = r;
        let gray = [110; 3];
        if lit && !row.dim {
            p.rect(r, c.amber, Some(c.deep), false, None)?;
        } else {
            p.rect(r, c.bar, None, false, Some(0.9))?;
            if lit {
                p.frame(r, c.amber, 2.0);
            }
        }
        let (st, num) = if lit && !row.dim { ("sub-black", "badge") } else { ("sub-ink", "accent-small") };
        let y = p.mid_line(st, r[1], r[3])?;
        let lw = p.width(st, &row.label)?;
        let dim = |p: &mut Page<'_>, st: &str, s: &str, at: [f32; 2], align| if row.dim { p.text_in(st, s, at, align, gray) } else { p.text(st, s, at, align) };
        dim(p, st, &row.label, [x + 24.0, y], Align::Left)?;
        let mut word = p.fit(num, &row.value, w - lw - 80.0)?;
        if lit && !row.dim && row.key.changes() {
            word = format!("<  {word}  >");
        }
        let y = p.mid_line(num, r[1], r[3])?;
        dim(p, num, &word, [x + w - 24.0, y], Align::Right)
    }

    /// The race: its course, its facts and the grid.
    fn race(&self, p: &mut Page<'_>, c: &Colors, outlines: &Outlines) -> Res<()> {
        let g = &*self.model;
        p.rect(at::PANEL, c.black, None, false, Some(0.8))?;
        p.frame(at::PANEL, c.amber, 2.0);
        if let Some(id) = &g.course {
            outline(p, c, id, at::COURSE, outlines, c.white, 3)?;
        }
        let right = at::PANEL[0] + at::PANEL[2] - 18.0;
        for (k, (label, text)) in g.facts.iter().enumerate() {
            let y = at::FACT_Y + k as f32 * at::FACT_STEP;
            // (a fact without a label, the course's name, has the whole line)
            let x = at::FACT_X + if label.is_empty() { 0.0 } else { at::FACT_W };
            p.text("small-label", label, [at::FACT_X, y], Align::Left)?;
            let t = p.fit("panel-body", text, right - x)?;
            p.text("panel-body", &t, [x, y], Align::Left)?;
        }
        if g.grid.len() < 2 {
            return Ok(());
        }
        p.text("small-label", "Grid", [at::PANEL[0] + 18.0, at::GRID_Y], Align::Left)?;
        let columns = g.grid.len().div_ceil(at::LINES).max(1);
        let w = (at::PANEL[2] - 36.0) / columns as f32;
        for (k, car) in g.grid.iter().enumerate() {
            let x = at::PANEL[0] + 18.0 + (k / at::LINES) as f32 * w;
            let y = at::LINE_Y + (k % at::LINES) as f32 * at::LINE_STEP;
            p.text("small-label", &(k + 1).to_string(), [x + 30.0, y], Align::Right)?;
            let st = if car.player { "accent-small" } else { "small-label" };
            let t = p.fit(st, &car.name, w - 56.0)?;
            p.text_in(st, &t, [x + 44.0, y], Align::Left, if car.player { c.amber } else { c.white })?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
