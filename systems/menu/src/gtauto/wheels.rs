//! GT Auto's wheels: the sheet the wheels' tile of the Shop and their slot on the Installed page open. The car's own wheels, then every
//! wheel the shops sell, as pictures in a grid; the car beside it wears the highlighted one. Cross on a wheel asks, then
//! buys and fits it; the car's own go back on for nothing. L1 / R1 go to the maker before or after.

use std::sync::Arc;

use input::{Dir, MenuAction, PointerButton};
use input::prompt::{CIRCLE, CROSS, L1_R1};
use draw::wheels::{HUB_SIZE, Hub};

use super::{GtAuto, Hint, Hit, Outcome, Sheet, State, at, draw::cr};
use crate::arcade::wrap;
use crate::draw::page::Page;
use crate::layout::Align;
use crate::list::look::{Colors, scrollbar};

type Res<T> = Result<T, String>;

/// The kind of the line that opens the sheet.
pub const KIND: &str = "wheels";

/// Pictures a line, and lines on screen.
const COLS: usize = 6;
const LINES: usize = 5;
/// From one picture to the next, a picture's box, and the picture in it (two units a texel), design units.
const STEP: f32 = 112.0;
const CELL: f32 = 104.0;
const PICTURE: f32 = 96.0;
const TOP: f32 = at::TOP + 76.0;

/// A wheel on the sheet.
#[derive(Clone, Debug, PartialEq)]
pub struct Wheel {
    /// The shop's number for it (0: the car's own wheels), and the name of its picture.
    pub id: u32,
    pub key: String,
    pub maker: String,
    pub name: String,
    pub sub: String,
    pub state: State,
    pub price: i64,
}

/// Where the sheet is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Place {
    pub sel: usize,
    /// The first line on screen.
    pub(super) top: usize,
    /// Buy it? (the answer lit: 0 buy and fit, 2 cancel).
    pub ask: Option<u8>,
}

impl Place {
    /// At wheel `sel` of `n`, its line on screen.
    fn at(self, sel: usize, n: usize) -> Place {
        let sel = sel.min(n.saturating_sub(1));
        let line = sel / COLS;
        let top = self.top.clamp((line + 1).saturating_sub(LINES), line);
        Place { sel, top, ..self }
    }
}

impl GtAuto {
    /// The sheet's place while it is open.
    pub fn wheels(&self) -> Option<Place> {
        match self.sheet {
            Some(Sheet::Wheels(p)) => Some(p),
            _ => None,
        }
    }

    /// The wheel highlighted on the open sheet.
    pub(super) fn wheel_shown(&self) -> Option<&Wheel> {
        self.model.wheels.get(self.wheels()?.sel)
    }

    /// The sheet open at the wheel on the car (none: this car has none to choose from).
    pub(super) fn open_wheels(&mut self) {
        let all = &self.model.wheels;
        if !all.is_empty() {
            let on = all.iter().position(|w| w.state == State::Fitted).unwrap_or(0);
            self.sheet = Some(Sheet::Wheels(Place::default().at(on, all.len())));
        }
    }

    /// The wheel under `p`.
    pub(super) fn wheel_at(&self, p: (f32, f32)) -> Option<usize> {
        let inside = |r: [f32; 4]| crate::list::inside(r, p);
        self.wheel_rects(self.wheels()?).find(|(_, r)| inside(*r)).map(|(i, _)| i)
    }

    /// The boxes on screen.
    fn wheel_rects(&self, w: Place) -> impl Iterator<Item = (usize, [f32; 4])> + use<> {
        let first = w.top * COLS;
        (first..self.model.wheels.len().min(first + COLS * LINES)).map(move |i| {
            let (x, y) = ((i % COLS) as f32, (i / COLS - w.top) as f32);
            (i, [at::X + x * STEP, TOP + y * STEP, CELL, CELL])
        })
    }

    /// The highlight on wheel `i`.
    pub(super) fn select_wheel(&mut self, i: usize) {
        if let Some(w) = self.wheels() {
            self.sheet = Some(Sheet::Wheels(w.at(i, self.model.wheels.len())));
        }
    }

    /// The first wheel of the maker `by` along from the highlighted one's.
    fn maker_by(&self, sel: usize, by: i32) -> usize {
        let all = &self.model.wheels;
        let starts: Vec<usize> = (0..all.len()).filter(|&i| i == 0 || all[i].maker != all[i - 1].maker).collect();
        let k = starts.iter().rposition(|&s| s <= sel).unwrap_or(0) as i32;
        starts.get((k + by).clamp(0, starts.len() as i32 - 1) as usize).copied().unwrap_or(0)
    }

    pub(super) fn wheels_action(&mut self, w: Place, a: MenuAction, over: Option<Hit>) -> Outcome {
        let n = self.model.wheels.len();
        let click = a == MenuAction::PointerPress(PointerButton::Primary);
        let back = a == MenuAction::Back;
        if let Some(lit) = w.ask {
            let lit = match (a, over) {
                (MenuAction::Move(Dir::Up), _) => 0,
                (MenuAction::Move(Dir::Down), _) => 2,
                (_, Some(Hit::Answer(k @ (0 | 2)))) if click => k,
                _ => lit,
            };
            let press = matches!(a, MenuAction::Select | MenuAction::Start)
                || (click && matches!(over, Some(Hit::Answer(0 | 2))));
            let ask = (!press && !back).then_some(lit);
            self.sheet = Some(Sheet::Wheels(Place { ask, ..w }));
            return match self.model.wheels.get(w.sel) {
                Some(x) if press && !back && lit == 0 => Outcome::Wheel(x.id),
                _ => Outcome::Stay,
            };
        }
        if back {
            self.sheet = None;
            return Outcome::Stay;
        }
        match a {
            MenuAction::Move(Dir::Left) if !w.sel.is_multiple_of(COLS) => self.select_wheel(w.sel - 1),
            MenuAction::Move(Dir::Right) if w.sel % COLS + 1 < COLS => self.select_wheel(w.sel + 1),
            MenuAction::Move(Dir::Up) if w.sel >= COLS => self.select_wheel(w.sel - COLS),
            // (the last line may be short)
            MenuAction::Move(Dir::Down) if w.sel / COLS < n.saturating_sub(1) / COLS => self.select_wheel(w.sel + COLS),
            MenuAction::PagePrev => self.select_wheel(self.maker_by(w.sel, -1)),
            MenuAction::PageNext => self.select_wheel(self.maker_by(w.sel, 1)),
            MenuAction::PointerWheel(lines) => {
                let whole = self.turned(lines);
                let most = n.div_ceil(COLS).saturating_sub(LINES) as i32;
                let top = (w.top as i32 - whole).clamp(0, most) as usize;
                // (the highlight stays on screen)
                let line = (w.sel / COLS).clamp(top, top + LINES - 1);
                let sel = (line * COLS + w.sel % COLS).min(n.saturating_sub(1));
                self.sheet = Some(Sheet::Wheels(Place { sel, top, ..w }));
            }
            MenuAction::PointerPress(PointerButton::Primary) => {
                if let Some(Hit::Wheel(i)) = over {
                    self.select_wheel(i);
                    return self.choose_wheel();
                }
            }
            MenuAction::Select | MenuAction::Start => return self.choose_wheel(),
            _ => {}
        }
        Outcome::Stay
    }

    /// Cross on the highlighted wheel: the car's own go on, one for sale asks.
    fn choose_wheel(&mut self) -> Outcome {
        let (Some(w), Some(x)) = (self.wheels(), self.wheel_shown()) else { return Outcome::Stay };
        match x.state {
            State::Owned => Outcome::Wheel(x.id),
            State::ForSale => {
                self.sheet = Some(Sheet::Wheels(Place { ask: Some(0), ..w }));
                Outcome::Stay
            }
            _ => Outcome::Stay,
        }
    }

    /// The grid, or the question about one wheel. `hubs`: the install's pictures by their names.
    pub(super) fn wheels_sheet(&self, p: &mut Page<'_>, c: &Colors, w: Place, hubs: &[(String, Hub)]) -> Res<()> {
        let Some(x) = self.model.wheels.get(w.sel) else { return Ok(()) };
        if let Some(lit) = w.ask {
            let after = self.model.credits.saturating_sub(x.price);
            let lines = [("Wheels", format!("{}, {}", x.name, x.sub)), ("Price", cr(x.price)), ("Credits after", cr(after))];
            return self.ask_sheet(p, c, "Buy these wheels?", &lines, ["Buy and fit", "Cancel"], lit);
        }
        self.heading(p, Some("tires"), "Wheels", "")?;
        p.rect([at::X, at::TOP, at::ROW_W, 60.0], c.bar, None, false, Some(0.9))?;
        let y = p.mid_line("sub-ink", at::TOP, 60.0)?;
        p.text("sub-ink", &x.maker, [at::X + 20.0, y], Align::Left)?;
        let many = format!("{} of {}", w.sel + 1, self.model.wheels.len());
        p.text("small-label", &many, [at::X + at::ROW_W - 20.0, y], Align::Right)?;
        for (i, r) in self.wheel_rects(w) {
            let x = &self.model.wheels[i];
            let on = i == w.sel;
            p.rect(r, if on { c.amber } else { c.bar }, on.then_some(c.deep), false, (!on).then_some(0.9))?;
            let gap = (CELL - PICTURE) * 0.5;
            let inner = [r[0] + gap, r[1] + gap, PICTURE, PICTURE];
            if let Some((name, hub)) = hubs.iter().find(|(k, _)| *k == x.key) {
                let rgba = Arc::clone(&hub.rgba);
                p.shape(format!("wheel:{name}"), inner, move || (HUB_SIZE, HUB_SIZE, rgba.to_vec()))?;
            } else {
                // the car's own wheels, or an install without the pictures: the words
                let st = if on { "badge" } else { "small-label" };
                let words: Vec<&str> = if x.id == 0 { vec!["Orig."] } else { x.name.split(' ').collect() };
                let mut y = p.mid_line(st, r[1], r[3])? - 14.0 * (words.len() as f32 - 1.0);
                for word in words {
                    let t = p.fit(st, word, CELL - 8.0)?;
                    p.text(st, &t, [r[0] + r[2] * 0.5, y], Align::Center)?;
                    y += 28.0;
                }
            }
            if x.state == State::Fitted {
                p.frame(r, c.white, 4.0);
            }
            if self.hover == Some(Hit::Wheel(i)) && self.pointer_active {
                p.frame(r, c.red, 2.0);
            }
        }
        let lines = self.model.wheels.len().div_ceil(COLS);
        scrollbar(p, at::X + at::ROW_W + 8.0, TOP, STEP * LINES as f32 - 8.0, w.top, LINES, lines)
    }

    /// Under the picture: the highlighted wheel.
    pub(super) fn wheel_text(&self, p: &mut Page<'_>) -> Res<()> {
        let Some(x) = self.wheel_shown() else { return Ok(()) };
        let (px, w) = (at::PANEL[0], at::PANEL[2]);
        let mut y = at::PANEL[1] + at::PANEL[3] + 46.0;
        p.text("panel-title", &p.fit("panel-title", &x.name, w)?, [px, y], Align::Left)?;
        y += 44.0;
        let mut lines = vec![x.sub.clone()];
        lines.push(match &x.state {
            State::Fitted => "On the car.".into(),
            State::Owned => "They go back on for free.".into(),
            State::Blocked(why) => why.clone(),
            _ => format!("{} Only the look changes.", cr(x.price)),
        });
        for line in &lines {
            for t in wrap(p, "panel-body", line, w)?.iter().take(2) {
                p.text("panel-body", t, [px, y], Align::Left)?;
                y += 38.0;
            }
        }
        Ok(())
    }

    pub(super) fn wheel_hints(&self, w: Place) -> Vec<Hint> {
        let close = |word| (CIRCLE, word, Some(MenuAction::Back));
        if w.ask.is_some() {
            return vec![("Up / Down", "Answer", None), (CROSS, "Choose", Some(MenuAction::Select)), close("Cancel")];
        }
        let a = match self.wheel_shown().map(|x| &x.state) {
            Some(State::Owned) => Some("Fit"),
            Some(State::ForSale) => Some("Buy"),
            _ => None,
        };
        let a = a.map(|word| (CROSS, word, Some(MenuAction::Select)));
        a.into_iter().chain([(L1_R1, "Maker", None), close("Close")]).collect()
    }
}

#[cfg(test)]
mod tests;
