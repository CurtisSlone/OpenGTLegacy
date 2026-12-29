//! Selling a car at the Garage page: X on a car, or the Sell button on its
//! picture, asks the game what it brings ([`super::Outcome::AskSell`]); the game answers with a [`Quote`] and the
//! sheet opens in the list's place, the car turning beside it. Sell is [`super::Outcome::Sell`]; the focus starts on
//! Cancel. The page never changes the garage or the credits itself.

use input::{Dir, MenuAction, PointerButton};

use super::{GarageScreen, Hit, Outcome, at, distance_text, thousands};
use crate::draw::page::Page;
use crate::layout::Align;
use crate::list::inside;
use crate::list::look::Colors;

/// What a car brings, as the game works it out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quote {
    /// The car's price new.
    pub price: u32,
    /// The distance driven, when known.
    pub mileage_m: Option<u64>,
    /// Parts owned with the car (they are sold with it).
    pub parts: usize,
    /// What the sale pays, and the credits before it.
    pub get: i64,
    pub credits: i64,
}

/// The sell sheet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sheet {
    /// The car (a garage index).
    pub car: usize,
    pub quote: Quote,
    /// The focus is on Sell (else on Cancel).
    pub yes: bool,
}

/// Where the sheet's parts are, design units.
mod place {
    use super::at;
    pub const PAD: f32 = 28.0;
    pub const BOX: [f32; 4] = [at::X, at::TOP, at::ROW_W, 540.0];
    pub const HEAD_Y: f32 = at::TOP + 58.0;
    pub const LINE_Y: f32 = at::TOP + 124.0;
    pub const LINE_STEP: f32 = 46.0;
    pub const YES: [f32; 4] = [at::X + PAD, at::TOP + 368.0, 304.0, 64.0];
    pub const NO: [f32; 4] = [at::X + at::ROW_W - PAD - 304.0, at::TOP + 368.0, 304.0, 64.0];
    pub const NOTE_Y: f32 = at::TOP + 480.0;
    pub const NOTE_STEP: f32 = 38.0;
    /// The Sell button on the car's picture (its bottom right corner).
    pub const BUTTON: [f32; 4] = [
        at::PANEL[0] + at::PANEL[2] - 142.0,
        at::PANEL[1] + at::PANEL[3] - 68.0,
        130.0,
        56.0,
    ];
}

impl GarageScreen {
    /// The sell sheet, when it is up.
    pub fn sheet(&self) -> Option<&Sheet> {
        self.sheet.as_ref()
    }

    /// The game's answer to [`Outcome::AskSell`]: the sheet opens.
    pub fn ask_sell(&mut self, car: usize, quote: Quote) {
        self.sheet = Some(Sheet { car, quote, yes: false });
        self.hover = self.pointer.and_then(|p| self.hit(p));
    }

    /// The highlight on the list's row `sel` again (after a sale: the car that took the sold one's place).
    pub fn stay_at(&mut self, sel: usize, now: f64) {
        self.focus = super::Focus::List;
        self.select(sel);
        self.follow();
        self.wanted_since = now;
    }

    /// The highlighted car, when it can be asked about: the Sell button is shown for it.
    pub(super) fn sellable(&self) -> Option<usize> {
        self.selected_car().filter(|_| self.sheet.is_none())
    }

    /// What of the sheet, or the Sell button, is under `p`.
    pub(super) fn sell_hit(&self, p: (f32, f32)) -> Option<Hit> {
        if self.sheet.is_some() {
            return [(place::YES, true), (place::NO, false)]
                .into_iter()
                .find(|(r, _)| inside(*r, p))
                .map(|(_, yes)| Hit::Answer(yes));
        }
        (self.sellable().is_some() && inside(place::BUTTON, p)).then_some(Hit::Sell)
    }

    /// One action while the sheet is up (the pointer is already moved).
    pub(super) fn sheet_action(&mut self, a: MenuAction) -> Outcome {
        let over = self.pointer.and_then(|p| self.hit(p));
        let Some(s) = &mut self.sheet else {
            return Outcome::Stay;
        };
        let answer = match a {
            MenuAction::Back | MenuAction::PointerPress(PointerButton::Secondary) => Some(false),
            MenuAction::Move(Dir::Left) => {
                s.yes = true;
                None
            }
            MenuAction::Move(Dir::Right) => {
                s.yes = false;
                None
            }
            MenuAction::Select | MenuAction::Start => Some(s.yes),
            MenuAction::PointerPress(PointerButton::Primary) => match over {
                Some(Hit::Answer(yes)) => Some(yes),
                _ => None,
            },
            _ => None,
        };
        let car = s.car;
        match answer {
            Some(yes) => {
                self.sheet = None;
                self.hover = self.pointer.and_then(|p| self.hit(p));
                if yes { Outcome::Sell(car) } else { Outcome::Stay }
            }
            None => Outcome::Stay,
        }
    }

    /// The Sell button on the car's picture.
    pub(super) fn draw_sell_button(&self, p: &mut Page<'_>, c: &Colors) -> Result<(), String> {
        if self.sellable().is_none() {
            return Ok(());
        }
        let r = place::BUTTON;
        let over = self.cursor().is_some() && self.hover == Some(Hit::Sell);
        p.rect(r, c.bar, None, false, Some(0.9))?;
        p.frame(r, if over { c.red } else { c.amber }, 2.0);
        let y = p.mid_line("sub-ink", r[1], r[3])?;
        p.text("sub-ink", "Sell", [r[0] + r[2] * 0.5, y], Align::Center)
    }

    pub(super) fn draw_sheet(&self, p: &mut Page<'_>, c: &Colors, s: &Sheet) -> Result<(), String> {
        let Some(row) = self.rows.get(s.car) else {
            return Ok(());
        };
        p.rect(place::BOX, c.black, None, false, Some(0.85))?;
        p.frame(place::BOX, c.amber, 2.0);
        let (x, right) = (at::X + place::PAD, at::X + at::ROW_W - place::PAD);
        p.text("panel-title", "Sell this car?", [x, place::HEAD_Y], Align::Left)?;
        let q = &s.quote;
        let cr = |n: i64| format!("{} Cr.", thousands(n));
        let lines = [
            ("Car", row.name.clone()),
            ("Price new", cr(i64::from(q.price))),
            ("Driven", q.mileage_m.map_or("not known".into(), |m| distance_text(m, self.units))),
            ("You get", cr(q.get)),
            ("Credits after", cr(q.credits.saturating_add(q.get))),
        ];
        for (k, (label, value)) in lines.iter().enumerate() {
            let y = place::LINE_Y + place::LINE_STEP * k as f32;
            p.text("panel-body", label, [x, y], Align::Left)?;
            let value = p.fit("sub-ink", value, right - x - p.width("panel-body", label)? - 24.0)?;
            p.text("sub-ink", &value, [right, y], Align::Right)?;
        }
        for (r, yes, label) in [(place::YES, true, "Sell"), (place::NO, false, "Cancel")] {
            let on = s.yes == yes;
            if on {
                p.rect(r, c.amber, Some(c.deep), false, None)?;
            } else {
                p.rect(r, c.bar, None, false, Some(0.9))?;
            }
            let over = self.cursor().is_some() && self.hover == Some(Hit::Answer(yes));
            p.frame(r, if over { c.red } else { c.amber }, 2.0);
            let st = if on { "sub-black" } else { "sub-ink" };
            let y = p.mid_line(st, r[1], r[3])?;
            p.text(st, label, [r[0] + r[2] * 0.5, y], Align::Center)?;
        }
        let mut notes = Vec::new();
        match q.parts {
            0 => {}
            1 => notes.push("Its part is sold with it.".to_string()),
            n => notes.push(format!("Its {n} parts are sold with it.")),
        }
        if self.current == Some(s.car) {
            notes.push("It is your current car.".into());
        }
        for (k, t) in notes.iter().enumerate() {
            let t = p.fit("note", t, right - x)?;
            p.text("note", &t, [x, place::NOTE_Y + place::NOTE_STEP * k as f32], Align::Left)?;
        }
        Ok(())
    }
}
