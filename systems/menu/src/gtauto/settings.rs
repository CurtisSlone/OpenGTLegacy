//! GT Auto's Settings: the groups, a line for each value with its slider, and the mouse on them. Every change is whole GT2
//! steps; the game keeps the value in its range.

use input::prompt::{CIRCLE, CROSS, L1_R1, SQUARE, START, TRIANGLE};
use input::{Dir, MenuAction, PointerButton};

use super::{Cell, GtAuto, Hint, Hit, Only, Outcome, SetRow, SetTab, Sheet, Space, at};
use crate::list::inside;

/// The groups' tabs.
const TAB_Y: f32 = 268.0;
const TAB_H: f32 = 46.0;
/// The lines: their width, the first one's top, the most height a line takes.
pub(crate) const LINE_W: f32 = 1010.0;
const LINES_Y: f32 = 326.0;
const LINE_MOST: f32 = 104.0;
const LINE_GAP: f32 = 5.0;
/// A value's part of the line, and its bar in it (the range's ends stand left and right of the bar).
pub(crate) const VALUE_X: f32 = at::X + 262.0;
pub(crate) const BAR: [f32; 2] = [at::X + 448.0, 302.0];
/// The box beside the lines.
pub(crate) const HELP: [f32; 4] = [at::X + LINE_W + 14.0, 268.0, at::W - LINE_W - 14.0, 716.0];

impl GtAuto {
    pub fn set_tab(&self) -> Option<&SetTab> {
        self.model.sets.get(self.tab)
    }

    /// The settings line highlighted.
    pub fn setting(&self) -> Option<&SetRow> {
        self.set_tab()?.rows.get(self.line)
    }

    /// The value highlighted.
    pub(crate) fn value(&self) -> Option<&Cell> {
        self.setting()?.cells.get(self.cell)
    }

    pub(super) fn clamp_settings(&mut self) {
        self.tab = self.tab.min(self.model.sets.len().saturating_sub(1));
        self.line = self.line.min(self.set_tab().map_or(0, |t| t.rows.len().saturating_sub(1)));
        self.cell = self.cell.min(self.setting().map_or(0, |r| r.cells.len().saturating_sub(1)));
        self.on_tabs |= self.setting().is_none();
    }

    pub(crate) fn tab_rects(&self) -> Vec<[f32; 4]> {
        let w = LINE_W / self.model.sets.len().max(1) as f32;
        (0..self.model.sets.len()).map(|i| [at::X + i as f32 * w, TAB_Y, w - 6.0, TAB_H]).collect()
    }

    /// The lines' boxes.
    pub(crate) fn line_rects(&self) -> Vec<[f32; 4]> {
        let n = self.set_tab().map_or(0, |t| t.rows.len());
        let h = ((at::BOTTOM - LINES_Y) / n.max(1) as f32 - LINE_GAP).min(LINE_MOST).floor();
        (0..n).map(|i| [at::X, LINES_Y + i as f32 * (h + LINE_GAP), LINE_W, h]).collect()
    }

    /// Value `c` of `n` in the line `r`: front over rear.
    pub(crate) fn value_rect(r: [f32; 4], c: usize, n: usize) -> [f32; 4] {
        let h = r[3] / n.max(1) as f32;
        [VALUE_X, r[1] + c as f32 * h, r[0] + r[2] - VALUE_X, h]
    }

    pub(super) fn settings_hit(&self, p: (f32, f32)) -> Option<Hit> {
        if let Some(t) = self.tab_rects().iter().position(|r| inside(*r, p)) {
            return Some(Hit::Tab(t));
        }
        let i = self.line_rects().iter().position(|r| inside(*r, p))?;
        let r = self.line_rects()[i];
        let n = self.set_tab()?.rows.get(i)?.cells.len();
        let c = (0..n).find(|&c| inside(Self::value_rect(r, c, n), p)).unwrap_or(0);
        Some(Hit::Bar(i, c))
    }

    fn select_tab(&mut self, t: usize) {
        if t < self.model.sets.len() && t != self.tab {
            (self.tab, self.line, self.cell) = (t, 0, 0);
        }
    }

    fn step(&self, by: i32) -> Outcome {
        match (self.setting(), self.value()) {
            (Some(r), Some(c)) if by != 0 => Outcome::Step { setting: r.setting, at: c.at, by },
            _ => Outcome::Stay,
        }
    }

    /// The mouse holds the slider at `x`: the steps to the value there.
    pub(super) fn drag_to(&mut self, x: f32) -> Outcome {
        let Some((setting, at)) = self.drag else { return Outcome::Stay };
        let row = self.set_tab().and_then(|t| t.rows.iter().find(|r| r.setting == setting && r.cells.iter().any(|c| c.at == at)));
        let Some(c) = row.and_then(|r| r.cells.iter().find(|c| c.at == at)) else { return Outcome::Stay };
        let t = ((x - BAR[0]) / BAR[1]).clamp(0.0, 1.0);
        let to = c.min + (t * (c.max - c.min) as f32).round() as i32;
        match to - c.value {
            0 => Outcome::Stay,
            by => Outcome::Step { setting, at, by },
        }
    }

    /// Cross on a group with nothing to set: the part that opens it, in the Shop.
    fn open_part_of(&mut self) -> Outcome {
        if self.only != Only::No {
            return Outcome::Stay;
        }
        let opens = self.set_tab().filter(|t| t.rows.is_empty()).and_then(|t| self.model.kind(&t.opened_by));
        let Some((k, _)) = opens.filter(|(_, k)| k.offered) else { return Outcome::Stay };
        let out = self.go_space(Space::Shop);
        self.open_kind(k);
        out
    }

    pub(super) fn settings_action(&mut self, a: MenuAction) -> Outcome {
        let n = self.set_tab().map_or(0, |t| t.rows.len());
        match a {
            MenuAction::Back => return Outcome::Leave,
            MenuAction::PointerPress(PointerButton::Primary) => match self.pointer.and_then(|p| Some((p.0, self.hit(p)?))) {
                Some((_, Hit::Tab(t))) => {
                    self.select_tab(t);
                    self.on_tabs = self.setting().is_none();
                }
                Some((x, Hit::Bar(i, c))) => {
                    (self.on_tabs, self.line, self.cell) = (false, i, c);
                    // (on the bar or close to its ends; a click on the name or the value only lights the line)
                    if (BAR[0] - 14.0..=BAR[0] + BAR[1] + 14.0).contains(&x) {
                        self.drag = self.setting().zip(self.value()).map(|(r, c)| (r.setting, c.at));
                        return self.drag_to(x);
                    }
                }
                _ => {}
            },
            MenuAction::ButtonY if self.only != Only::Loaned => self.sheet = Some(Sheet::Presets { line: 0, button: 0 }),
            MenuAction::ButtonX => {
                // (the gears are a line each of one setting)
                let mut all: Vec<u8> = self.set_tab().map_or(Vec::new(), |t| t.rows.iter().map(|r| r.setting).collect());
                all.dedup();
                if !all.is_empty() {
                    return Outcome::Reset(all);
                }
            }
            MenuAction::Start => {
                if let Some(r) = self.setting().filter(|_| !self.on_tabs) {
                    return Outcome::Reset(vec![r.setting]);
                }
            }
            MenuAction::Move(d) if self.on_tabs => match d {
                Dir::Left => self.select_tab(self.tab.saturating_sub(1)),
                Dir::Right => self.select_tab(self.tab + 1),
                Dir::Down if n > 0 => (self.on_tabs, self.line, self.cell) = (false, 0, 0),
                Dir::Down | Dir::Up => {}
            },
            MenuAction::Select if self.on_tabs && n > 0 => self.on_tabs = false,
            MenuAction::Select if self.on_tabs => return self.open_part_of(),
            MenuAction::Move(Dir::Left) => return self.step(-1),
            MenuAction::Move(Dir::Right) => return self.step(1),
            // front, then rear, then the next line's front
            MenuAction::Move(Dir::Up) if self.cell > 0 => self.cell -= 1,
            MenuAction::Move(Dir::Up) if self.line == 0 => self.on_tabs = true,
            MenuAction::Move(Dir::Up) => {
                self.line -= 1;
                self.cell = self.setting().map_or(0, |r| r.cells.len().saturating_sub(1));
            }
            MenuAction::Move(Dir::Down) if self.setting().is_some_and(|r| self.cell + 1 < r.cells.len()) => self.cell += 1,
            MenuAction::Move(Dir::Down) if self.line + 1 < n => (self.line, self.cell) = (self.line + 1, 0),
            _ => {}
        }
        Outcome::Stay
    }

    pub(super) fn settings_hints(&self) -> Vec<Hint> {
        let presets = (self.only != Only::Loaned).then_some((TRIANGLE, "Presets", Some(MenuAction::ButtonY)));
        let page = (self.only == Only::No).then_some((L1_R1, "Page", None));
        let back = (CIRCLE, "Back", Some(MenuAction::Back));
        if self.on_tabs {
            let opens = self.only == Only::No && self.set_tab().and_then(|t| self.model.kind(&t.opened_by)).is_some_and(|(_, k)| k.offered);
            let mut v = vec![("Left / Right", "Group", None)];
            match self.setting() {
                Some(_) => v.push(("Down", "Settings", None)),
                None if opens => v.push((CROSS, "Its part", Some(MenuAction::Select))),
                None => {}
            }
            v.extend(presets);
            v.extend(page);
            v.push(back);
            return v;
        }
        let mut v = vec![
            ("Left / Right", "Change", None),
            (START, "Reset", Some(MenuAction::Start)),
            (SQUARE, "Reset all", Some(MenuAction::ButtonX)),
        ];
        v.extend(presets);
        v.extend(page);
        v.push(back);
        v
    }
}
