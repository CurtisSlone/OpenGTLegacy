//! The Dealer Exclusives on a dealer's page: a car of a model line has a line under its facts
//! that says so, and X (or a click on it) opens the window in the list's place: the line's three parts with their
//! prices and licenses, and why one cannot be bought. Everyone sees them. A on one that can be bought asks first.
//!
//! The game works out what is shown ([`Shelf`]) and makes the purchase ([`Outcome::BuyExclusive`]), then tells the page
//! how it went ([`Dealers::exclusive_bought`]).

use input::prompt::{CIRCLE, CROSS, SQUARE};
use input::{Dir, MenuAction, PointerButton};

use super::buy::{Outcome, credits_text};
use super::{Dealers, Hit, Level, at};
use crate::draw::page::Page;
use crate::gtauto::Mod;
use crate::layout::Align;
use crate::list::look::{Colors, slashes};

type Res<T> = Result<T, String>;

/// One exclusive of the line, as the dealer has it today.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShelfRow {
    pub name: String,
    /// What it is on this car (`Turbo stage 3`).
    pub part: String,
    pub license: String,
    pub gives: Vec<Mod>,
    /// None: sold out, or not for this car.
    pub price: Option<i64>,
    /// How many the player has.
    pub owned: usize,
    /// Why it cannot be bought (None: it can).
    pub refused: Option<String>,
}

/// The exclusives of one car's model line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shelf {
    /// The car they are shown for.
    pub car: String,
    pub line: String,
    /// The days until the dealer gets others.
    pub days: u32,
    pub rows: Vec<ShelfRow>,
}

/// The window while it is open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Window {
    pub row: usize,
    /// The question is up: the highlighted answer (true: Buy).
    pub ask: Option<bool>,
    /// What the last purchase came to.
    pub note: Option<String>,
}

/// Where its parts are, design units.
mod place {
    use super::at;
    pub const PAD: f32 = 24.0;
    /// The rows.
    pub const TOP: f32 = at::TOP + 82.0;
    pub const H: f32 = 178.0;
    pub const STEP: f32 = 186.0;
    /// The line under the car's facts.
    pub const LINK: [f32; 4] = [at::PANEL[0], 918.0, at::PANEL[2], 44.0];
    pub const YES: [f32; 4] = [at::X + PAD, at::TOP + 352.0, 304.0, 64.0];
    pub const NO: [f32; 4] = [at::X + at::CAR_W - PAD - 304.0, at::TOP + 352.0, 304.0, 64.0];
    pub const NOTE_Y: f32 = at::BOTTOM - 20.0;
}

/// The exclusives' gold, as GT Auto marks the grade.
pub(crate) const GOLD: [u8; 3] = [200, 150, 60];

impl Dealers {
    /// The car whose exclusives the page needs: the one a dealer's page is on.
    pub fn shelf_car(&self) -> Option<&str> {
        let on = self.open && !self.used && self.level == Level::Dealer;
        let k = self.wanted.filter(|_| on)?;
        Some(self.lineup()?.cars.get(k)?.id.as_str())
    }

    /// What the dealer has for the car the page is on (None: nothing).
    pub fn set_shelf(&mut self, s: Option<Shelf>) {
        if s.is_none() {
            self.window = None;
        }
        self.shelf = s.map(std::sync::Arc::new);
    }

    /// The shelf of the car the page is on.
    fn shelf_here(&self) -> Option<&Shelf> {
        self.shelf.as_deref().filter(|s| !s.rows.is_empty() && Some(s.car.as_str()) == self.shelf_car())
    }

    pub(super) fn has_shelf(&self) -> bool {
        self.shelf_here().is_some()
    }

    pub(super) fn open_window(&mut self) {
        if self.has_shelf() && self.sheet.is_none() {
            self.window = Some(Window::default());
        }
    }

    /// How the purchase went: the part's name, or why it was refused.
    pub fn exclusive_bought(&mut self, done: Result<String, String>) {
        if let Some(w) = &mut self.window {
            w.ask = None;
            w.note = Some(match done {
                Ok(name) => format!("Bought {name}. GT Auto fits it."),
                Err(e) => e,
            });
        }
    }

    fn window_rects(&self) -> impl Iterator<Item = [f32; 4]> {
        let n = self.shelf_here().map_or(0, |s| s.rows.len());
        (0..n).map(|k| [at::X, place::TOP + place::STEP * k as f32, at::CAR_W, place::H])
    }

    /// What of the window (or of the line that opens it) is under design point `p`.
    pub(super) fn window_hit(&self, p: (f32, f32)) -> Option<Hit> {
        let inside = |r: &[f32; 4]| crate::list::inside(*r, p);
        match &self.window {
            None => (self.has_shelf() && inside(&place::LINK)).then_some(Hit::Exclusives),
            Some(w) if w.ask.is_some() => {
                let answers = [(true, place::YES), (false, place::NO)];
                answers.into_iter().find(|(_, r)| inside(r)).map(|(a, _)| Hit::Answer(a))
            }
            Some(_) => self.window_rects().position(|r| inside(&r)).map(Hit::Exclusive),
        }
    }

    /// One action while the window is up (the pointer is already moved).
    pub(super) fn window_action(&mut self, a: MenuAction) -> Outcome {
        let over = self.pointer.and_then(|p| self.hit(p));
        let Some(s) = self.shelf.clone().filter(|_| self.has_shelf()) else {
            self.window = None;
            return Outcome::Stay;
        };
        let Some(w) = &mut self.window else { return Outcome::Stay };
        let last = s.rows.len() - 1;
        match (a, w.ask) {
            (MenuAction::Back | MenuAction::PointerPress(PointerButton::Secondary), Some(_)) => w.ask = None,
            (MenuAction::Back | MenuAction::PointerPress(PointerButton::Secondary), None) => self.window = None,
            (MenuAction::Move(Dir::Left | Dir::Up), Some(_)) => w.ask = Some(true),
            (MenuAction::Move(Dir::Right | Dir::Down), Some(_)) => w.ask = Some(false),
            (MenuAction::Move(Dir::Up), None) => (w.row, w.note) = (w.row.saturating_sub(1), None),
            (MenuAction::Move(Dir::Down), None) => (w.row, w.note) = ((w.row + 1).min(last), None),
            (MenuAction::Select, _) => return self.window_choose(&s),
            (MenuAction::PointerPress(PointerButton::Primary), _) => match over {
                Some(Hit::Back) if w.ask.is_some() => w.ask = None,
                Some(Hit::Back) => self.window = None,
                Some(Hit::Exclusive(k)) => {
                    w.row = k;
                    return self.window_choose(&s);
                }
                Some(Hit::Answer(yes)) => {
                    w.ask = Some(yes);
                    return self.window_choose(&s);
                }
                _ => {}
            },
            _ => {}
        }
        Outcome::Stay
    }

    /// A on the highlighted part, or on the highlighted answer.
    fn window_choose(&mut self, s: &Shelf) -> Outcome {
        let Some(w) = &mut self.window else { return Outcome::Stay };
        match w.ask {
            None => {
                let refused = s.rows.get(w.row).and_then(|r| r.refused.clone());
                w.ask = refused.is_none().then_some(true);
                w.note = refused;
                Outcome::Stay
            }
            Some(true) => Outcome::BuyExclusive { car: s.car.clone(), part: w.row },
            Some(false) => {
                w.ask = None;
                Outcome::Stay
            }
        }
    }

    /// The hint bar's pairs while the window is up.
    pub(super) fn window_hints(&self, w: &Window) -> Vec<(&'static str, &'static str)> {
        if w.ask.is_some() {
            return vec![("Left / Right", "Answer"), (CROSS, "Choose"), (CIRCLE, "Cancel")];
        }
        let can = self.shelf_here().and_then(|s| s.rows.get(w.row)).is_some_and(|r| r.refused.is_none());
        let mut v = vec![("Up / Down", "Part")];
        if can {
            v.push((CROSS, "Buy"));
        }
        v.push((CIRCLE, "Back"));
        v
    }

    /// The line under the car's facts.
    pub(super) fn draw_link(&self, p: &mut Page<'_>, c: &Colors) -> Res<()> {
        let Some(s) = self.shelf_here().filter(|_| self.window.is_none()) else { return Ok(()) };
        let r = place::LINK;
        let over = self.cursor().is_some() && self.hover == Some(Hit::Exclusives);
        p.rect(r, c.bar, None, false, Some(0.9))?;
        p.rect([r[0], r[1], 10.0, r[3]], GOLD, None, false, None)?;
        p.frame(r, if over { c.red } else { c.amber }, 2.0);
        let y = p.mid_line("hint", r[1], r[3])?;
        p.text("hint-key", SQUARE, [r[0] + 34.0, y], Align::Center)?;
        let n = s.rows.iter().filter(|r| r.price.is_some()).count();
        let n = match n {
            0 => "sold out".to_string(),
            n => format!("{n} in stock"),
        };
        p.text("hint", "Dealer Exclusive", [r[0] + 64.0, y], Align::Left)?;
        p.text("hint", &n, [r[0] + r[2] - 14.0, y], Align::Right)
    }

    /// The window in the list's place.
    pub(super) fn draw_window(&self, p: &mut Page<'_>, w: &Window) -> Res<()> {
        let Some(s) = self.shelf_here() else { return Ok(()) };
        let c = Colors::of(p);
        let right = at::X + at::CAR_W;
        p.text("panel-title", "Dealer Exclusive", [at::X, at::TOP + 30.0], Align::Left)?;
        let when = format!("New parts in {} day{}", s.days, if s.days == 1 { "" } else { "s" });
        p.text("small-label", &when, [right, at::TOP + 66.0], Align::Right)?;
        let t = p.fit("panel-body", &s.line, at::CAR_W - 24.0 - p.width("small-label", &when)?)?;
        p.text("panel-body", &t, [at::X, at::TOP + 66.0], Align::Left)?;
        if let (Some(yes), Some(row)) = (w.ask, s.rows.get(w.row)) {
            return self.draw_question(p, &c, row, yes);
        }
        for (k, (row, r)) in s.rows.iter().zip(self.window_rects()).enumerate() {
            let on = k == w.row;
            let [x, y, width, h] = r;
            if on {
                p.rect(r, c.amber, Some(c.deep), false, None)?;
            } else {
                p.rect(r, c.bar, None, false, Some(0.88))?;
            }
            p.rect([x + width - 10.0, y, 10.0, h], GOLD, None, false, None)?;
            if self.cursor().is_some() && self.hover == Some(Hit::Exclusive(k)) {
                p.frame(r, c.red, 2.0);
            }
            let (big, small) = if on { ("sub-black", "badge") } else { ("sub-ink", "small-label") };
            let (left, end) = (x + place::PAD, x + width - place::PAD - 10.0);
            let price = row.price.map_or_else(|| "-".to_string(), credits_text);
            let room = end - left - p.width(big, &price)? - 20.0;
            let name = p.fit(big, &row.name, room)?;
            p.text(big, &name, [left, y + 36.0], Align::Left)?;
            p.text(big, &price, [end, y + 36.0], Align::Right)?;
            p.text(small, &row.part, [left, y + 74.0], Align::Left)?;
            p.text(small, &format!("{} license", row.license), [end, y + 74.0], Align::Right)?;
            for (k, m) in row.gives.iter().enumerate().take(2) {
                let at = [left, y + 106.0 + 28.0 * k as f32];
                let t = p.fit(small, &format!("{} {}", m.name, m.value), end - left)?;
                p.text(small, &t, at, Align::Left)?;
            }
            if row.owned > 0 {
                p.text(small, &format!("You have {}", row.owned), [end, y + 106.0], Align::Right)?;
            }
            let last = row.refused.as_deref().unwrap_or("One in stock.");
            let t = p.fit(small, last, end - left)?;
            p.text(small, &t, [left, y + 166.0], Align::Left)?;
        }
        let note = match &w.note {
            Some(n) => n.clone(),
            None => format!("Credits {}", credits_text(self.credits)),
        };
        let t = p.fit("note", &note, at::CAR_W)?;
        p.text("note", &t, [at::X, place::NOTE_Y], Align::Left)
    }

    /// Buy or not, with what it costs.
    fn draw_question(&self, p: &mut Page<'_>, c: &Colors, row: &ShelfRow, yes: bool) -> Res<()> {
        let b = [at::X, place::TOP, at::CAR_W, 376.0];
        p.rect(b, c.black, None, false, Some(0.85))?;
        p.frame(b, c.amber, 2.0);
        let (x, right) = (at::X + place::PAD, at::X + at::CAR_W - place::PAD);
        let price = row.price.unwrap_or(0);
        let lines = [
            ("Part", row.name.clone()),
            ("It is", row.part.clone()),
            ("Price", credits_text(price)),
            ("Credits now", credits_text(self.credits)),
            ("Credits after", credits_text(self.credits.saturating_sub(price))),
        ];
        for (k, (label, value)) in lines.iter().enumerate() {
            let y = place::TOP + 48.0 + 44.0 * k as f32;
            p.text("panel-body", label, [x, y], Align::Left)?;
            p.text("sub-ink", value, [right, y], Align::Right)?;
        }
        for (r, word, a) in [(place::YES, "Buy", true), (place::NO, "Cancel", false)] {
            let on = a == yes;
            if on {
                p.rect(r, c.amber, Some(c.deep), false, None)?;
                slashes(p, r[0] + 14.0, r[1] + 14.0, r[3] - 28.0, 10.0, c.black)?;
            } else {
                p.rect(r, c.bar, None, false, Some(0.9))?;
            }
            let over = self.cursor().is_some() && self.hover == Some(Hit::Answer(a));
            p.frame(r, if over { c.red } else { c.amber }, 2.0);
            let st = if on { "sub-black" } else { "sub-ink" };
            let y = p.mid_line(st, r[1], r[3])?;
            p.text(st, word, [r[0] + r[2] * 0.5, y], Align::Center)?;
        }
        Ok(())
    }

    /// The window's part of [`Dealers::place`] (nothing while it is shut).
    pub(super) fn window_place(&self) -> String {
        match (&self.window, &self.shelf) {
            (Some(w), Some(s)) => format!(" exclusives {} {w:?} {:?}", s.car, s.rows),
            _ => String::new(),
        }
    }
}
