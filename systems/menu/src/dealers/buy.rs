//! Buying a car at the Dealerships page: A on a car that is for sale opens the
//! purchase sheet in the list's place, the car turning in the picked paint beside it.
//!
//! * The sheet shows the car, the price, the paint (Left / Right, LB / RB), the credits now and after, and Buy and
//!   Cancel. Nothing is taken before Buy.
//! * Buy asks the game ([`Outcome::Buy`]); the game checks the credits, changes the garage and saves, then tells the
//!   page: [`Dealers::refused`] with the reason (the sheet stays, nothing changed) or [`Dealers::bought`].
//! * A first car becomes the current car. With a current car the page asks, as GT2 does, whether to get in now; Yes
//!   is [`Outcome::GetIn`].
//!
//! The page never changes the garage or the credits itself.

use catalog::sale::Sale;
use input::{Dir, MenuAction, PointerButton};
use input::prompt::{CIRCLE, CROSS, L1_R1};
use ovol::models::records::car::Paint;

use super::{Dealers, Hit, Level, at, chip};
use crate::draw::page::Page;
use crate::garage::thousands;
use crate::layout::Align;
use crate::list::look::{Colors, slashes};
use crate::paint::Paints;

type Res<T> = Result<T, String>;

/// What a Dealerships action asks the game for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Stay,
    /// Buy car `id` in paint `paint` (its place in the car's paints).
    Buy { id: String, paint: usize },
    /// Buy the used car at row `row` of the day's lot ([`super::used`]).
    BuyUsed { row: usize },
    /// Make the car just bought the current car.
    GetIn,
    /// Buy exclusive `part` (0 to 2) of car `car`'s model line ([`super::exclusive`]).
    BuyExclusive { car: String, part: usize },
}

/// The sheet's rows and buttons that take the focus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Paint,
    /// Buy, or Yes ("get in now?"), or OK.
    Yes,
    /// Cancel, or No.
    No,
}

/// Where a purchase is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// The question, and why the last Buy was refused.
    Ask { refused: Option<String> },
    /// Bought. `stay_in`: the current car's name, when there was one (the page asks "get in now?"); None: the new
    /// car is the current car.
    Done { stay_in: Option<String> },
}

/// The purchase sheet.
#[derive(Clone, Debug)]
pub struct Sheet {
    /// The car (an index into the lineup's cars) and its price.
    pub car: usize,
    pub price: u32,
    pub paints: std::sync::Arc<Vec<Paint>>,
    /// The paints' color chips, one each (empty: the install has none; only the names show).
    pub chips: std::sync::Arc<Vec<[u8; 3]>>,
    pub paint: usize,
    pub focus: Focus,
    pub step: Step,
}

/// Where the sheet's parts are, design units.
mod place {
    use super::at;
    pub const X: f32 = at::X;
    pub const W: f32 = at::CAR_W;
    pub const PAD: f32 = 28.0;
    /// The sheet's box.
    pub const BOX: [f32; 4] = [X, at::TOP, W, 560.0];
    pub const HEAD_Y: f32 = at::TOP + 58.0;
    /// The figures' first baseline and step.
    pub const LINE_Y: f32 = at::TOP + 124.0;
    pub const LINE_STEP: f32 = 46.0;
    /// The paint row.
    pub const PAINT: [f32; 4] = [X + PAD, at::TOP + 296.0, W - 2.0 * PAD, 64.0];
    /// The color chips under the paint row (16 at most on a GT2 car), and how far the parts below move down for them.
    pub const CHIP: f32 = 34.0;
    pub const CHIP_STEP: f32 = 39.0;
    pub const CHIP_Y: f32 = at::TOP + 376.0;
    pub const CHIPS_H: f32 = 56.0;
    /// The two buttons.
    pub const YES: [f32; 4] = [X + PAD, at::TOP + 384.0, 304.0, 64.0];
    pub const NO: [f32; 4] = [X + W - PAD - 304.0, at::TOP + 384.0, 304.0, 64.0];
    /// The note's first baseline (why it was refused) and step.
    pub const NOTE_Y: f32 = at::TOP + 490.0;
    pub const NOTE_STEP: f32 = 38.0;
}

/// `r`, `dy` further down.
fn down(r: [f32; 4], dy: f32) -> [f32; 4] {
    [r[0], r[1] + dy, r[2], r[3]]
}

/// `22,800 Cr.`
pub fn credits_text(n: i64) -> String {
    format!("{} Cr.", thousands(n))
}

/// `s` in lines at most `w` wide in style `style`, broken between words.
fn wrap(p: &Page<'_>, style: &str, s: &str, w: f32) -> Res<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for word in s.split_whitespace() {
        let joined = out.last().map(|l| format!("{l} {word}"));
        match (joined, out.last_mut()) {
            (Some(j), Some(last)) if p.width(style, &j)? <= w => *last = j,
            _ => out.push(p.fit(style, word, w)?),
        }
    }
    Ok(out)
}

impl Dealers {
    /// Whether installed car `id` is for sale, and its paints (read from its record).
    pub fn offer(&self, id: &str) -> Result<(Sale, Vec<Paint>), String> {
        let data = self.data.as_ref().ok_or("The dealers are not read.")?;
        // (the cars sold new, also while the page is Used Cars)
        let car = data.lineup.cars.iter().find(|c| c.id == id);
        let car = car.ok_or_else(|| format!("No car {id} is installed."))?;
        Ok((car.sale, self.paints_of(car)?.list))
    }

    /// The paints of `car` and their chips, from its record.
    fn paints_of(&self, car: &super::data::Car) -> Result<Paints, String> {
        let data = self.data.as_ref().ok_or("The dealers are not read.")?;
        let root = data.roots.get(car.root).ok_or("Its install is not open.")?;
        crate::paint::read_all(&root.ovol, &car.id)
    }

    /// Where the color chips are (none for a car with one paint: the paint row says it).
    pub(super) fn chip_rects(s: &Sheet) -> Vec<[f32; 4]> {
        if !matches!(s.step, Step::Ask { .. }) || s.paints.len() < 2 {
            return Vec::new();
        }
        (0..s.chips.len())
            .map(|k| [place::PAINT[0] + place::CHIP_STEP * k as f32, place::CHIP_Y, place::CHIP, place::CHIP])
            .collect()
    }

    /// How far the buttons and the note move down for the chips.
    fn chips_h(s: &Sheet) -> f32 {
        if Self::chip_rects(s).is_empty() { 0.0 } else { place::CHIPS_H }
    }

    /// Opens the purchase sheet for the selected car, when it is for sale (its paints are read here).
    pub(super) fn open_sheet(&mut self) {
        let Some((k, car)) = self.selected_car().and_then(|k| Some((k, self.lineup()?.cars.get(k)?))) else {
            return;
        };
        let Some(price) = car.sale.price() else { return };
        // (a used car comes in the paint it has)
        let paints = match car.used {
            Some(_) => Paints::default(),
            None => self.paints_of(car).unwrap_or_else(|e| {
                crate::log(&format!("dealers: {e}"));
                Paints::default()
            }),
        };
        self.sheet = Some(Sheet {
            car: k,
            price,
            focus: if paints.list.len() > 1 { Focus::Paint } else { Focus::Yes },
            paints: std::sync::Arc::new(paints.list),
            chips: std::sync::Arc::new(paints.chips),
            paint: 0,
            step: Step::Ask { refused: None },
        });
    }

    /// The game refused the purchase: the sheet stays and says why.
    pub fn refused(&mut self, why: String) {
        if let Some(s) = &mut self.sheet {
            s.step = Step::Ask { refused: Some(why) };
        }
    }

    /// The game made the purchase: `stay_in` is the current car's name when there was one already.
    pub fn bought(&mut self, stay_in: Option<String>) {
        if let Some(s) = &mut self.sheet {
            s.focus = Focus::Yes;
            s.step = Step::Done { stay_in };
        }
    }

    /// The color the panel shows the wanted car in (the garage's number): a used car's paint, the sheet's paint, else
    /// the car's own.
    pub(super) fn shown_color(&self) -> Option<u32> {
        if self.used {
            return self.lineup()?.cars.get(self.wanted?)?.used.as_ref()?.color;
        }
        let s = self.sheet.as_ref()?;
        let car = self.lineup()?.cars.get(s.car)?;
        crate::paint::key(&car.id, &s.paints, s.paint)
    }

    /// The sheet's focus stops, in order.
    fn stops(s: &Sheet) -> &'static [Focus] {
        match (&s.step, s.paints.len() > 1) {
            (Step::Ask { .. }, true) => &[Focus::Paint, Focus::Yes, Focus::No],
            (Step::Ask { .. }, false) | (Step::Done { stay_in: Some(_) }, _) => &[Focus::Yes, Focus::No],
            (Step::Done { stay_in: None }, _) => &[Focus::Yes],
        }
    }

    /// What of the sheet is under design point `p`.
    pub(super) fn sheet_hit(s: &Sheet, p: (f32, f32)) -> Option<Hit> {
        let inside = |r: [f32; 4]| crate::list::inside(r, p);
        if let Some(k) = Self::chip_rects(s).into_iter().position(inside) {
            return Some(Hit::Chip(k));
        }
        let dy = Self::chips_h(s);
        let rect = |f: &Focus| match f {
            Focus::Paint => place::PAINT,
            Focus::Yes => down(place::YES, dy),
            Focus::No => down(place::NO, dy),
        };
        Self::stops(s).iter().find(|f| inside(rect(f))).map(|f| Hit::Sheet(*f))
    }

    /// One action while the sheet is up (the pointer is already moved).
    pub(super) fn sheet_action(&mut self, a: MenuAction) -> Outcome {
        let over = self.pointer.and_then(|p| self.hit(p));
        let Some(s) = &mut self.sheet else { return Outcome::Stay };
        let stops = Self::stops(s);
        let at = stops.iter().position(|f| *f == s.focus).unwrap_or(0);
        let asking = matches!(s.step, Step::Ask { .. });
        let turn = |s: &mut Sheet, step: i32| {
            let n = s.paints.len() as i32;
            if asking && n > 1 {
                s.paint = (s.paint as i32 + step).rem_euclid(n) as usize;
            }
        };
        match a {
            MenuAction::Back | MenuAction::PointerPress(PointerButton::Secondary) => self.sheet = None,
            MenuAction::PagePrev => turn(s, -1),
            MenuAction::PageNext => turn(s, 1),
            MenuAction::Move(Dir::Left) if s.focus == Focus::Paint => turn(s, -1),
            MenuAction::Move(Dir::Right) if s.focus == Focus::Paint => turn(s, 1),
            // the two buttons are side by side, the paint row over them
            MenuAction::Move(Dir::Left) => s.focus = Focus::Yes,
            MenuAction::Move(Dir::Right) => s.focus = stops[stops.len() - 1],
            MenuAction::Move(Dir::Up) => s.focus = stops[0],
            MenuAction::Move(Dir::Down) if s.focus == Focus::Paint => s.focus = stops[at + 1],
            MenuAction::Select if s.focus == Focus::Paint => s.focus = Focus::Yes,
            MenuAction::Select => return self.sheet_choose(),
            MenuAction::PointerPress(PointerButton::Primary) => match over {
                Some(Hit::Back) => self.sheet = None,
                Some(Hit::Chip(k)) => s.paint = k,
                Some(Hit::Sheet(Focus::Paint)) => {
                    // the row's left half: the paint before, its right half: the next
                    let mid = place::PAINT[0] + place::PAINT[2] * 0.5;
                    let left = self.pointer.is_some_and(|p| p.0 < mid);
                    turn(s, if left { -1 } else { 1 });
                }
                Some(Hit::Sheet(f)) => {
                    s.focus = f;
                    return self.sheet_choose();
                }
                _ => {}
            },
            _ => {}
        }
        Outcome::Stay
    }

    /// A on the focused button.
    fn sheet_choose(&mut self) -> Outcome {
        let Some(s) = &self.sheet else { return Outcome::Stay };
        match (&s.step, s.focus) {
            (Step::Ask { .. }, Focus::Yes) => {
                let (car, paint) = (s.car, s.paint);
                match self.lineup().and_then(|l| l.cars.get(car)) {
                    Some(c) => match &c.used {
                        Some(u) => Outcome::BuyUsed { row: u.row },
                        None => Outcome::Buy { id: c.id.clone(), paint },
                    },
                    None => Outcome::Stay,
                }
            }
            (Step::Done { stay_in: Some(_) }, Focus::Yes) => {
                self.sheet = None;
                Outcome::GetIn
            }
            _ => {
                self.sheet = None;
                Outcome::Stay
            }
        }
    }

    /// The hint bar's pairs while the sheet is up.
    pub(super) fn sheet_hints(s: &Sheet) -> Vec<(&'static str, &'static str)> {
        let mut v = Vec::new();
        if matches!(s.step, Step::Ask { .. }) && s.paints.len() > 1 {
            v.push((L1_R1, "Paint"));
        }
        v.push((CROSS, "Choose"));
        v.push((CIRCLE, if matches!(s.step, Step::Ask { .. }) { "Cancel" } else { "Back" }));
        v
    }

    pub(super) fn draw_sheet(&self, p: &mut Page<'_>, s: &Sheet) -> Res<()> {
        let Some(car) = self.lineup().and_then(|l| l.cars.get(s.car)) else {
            return Ok(());
        };
        let c = Colors::of(p);
        let dy = Self::chips_h(s);
        let [bx, by, bw, bh] = place::BOX;
        p.rect([bx, by, bw, bh + dy], c.black, None, false, Some(0.85))?;
        p.frame([bx, by, bw, bh + dy], c.amber, 2.0);
        let (x, right) = (place::X + place::PAD, place::X + place::W - place::PAD);
        let head = match &s.step {
            Step::Ask { .. } if car.used.is_some() => "Buy this used car?",
            Step::Ask { .. } => "Buy this car?",
            Step::Done { .. } => "Car bought",
        };
        p.text("panel-title", head, [x, place::HEAD_Y], Align::Left)?;
        let credits = self.credits;
        let after = credits.saturating_sub(i64::from(s.price));
        let paint = match &car.used {
            Some(u) => u.paint.clone(),
            None => crate::paint::name(&s.paints, s.paint),
        };
        let lines: Vec<(&str, String)> = match &s.step {
            Step::Ask { .. } => vec![
                ("Car", car.name.clone()),
                ("Price", credits_text(i64::from(s.price))),
                ("Credits now", credits_text(credits)),
                if after >= 0 {
                    ("Credits after", credits_text(after))
                } else {
                    ("Short by", credits_text(-after))
                },
            ],
            Step::Done { .. } => vec![
                ("Car", car.name.clone()),
                ("Paint", paint.clone()),
                ("Paid", credits_text(i64::from(s.price))),
                ("Credits", credits_text(credits)),
            ],
        };
        for (k, (label, value)) in lines.iter().enumerate() {
            let y = place::LINE_Y + place::LINE_STEP * k as f32;
            p.text("panel-body", label, [x, y], Align::Left)?;
            let value = p.fit("sub-ink", value, right - x - p.width("panel-body", label)? - 24.0)?;
            p.text("sub-ink", &value, [right, y], Align::Right)?;
        }
        let button = |p: &mut Page<'_>, r: [f32; 4], f: Focus, label: &str| -> Res<()> {
            let on = s.focus == f;
            if on {
                p.rect(r, c.amber, Some(c.deep), false, None)?;
                if f != Focus::Paint {
                    slashes(p, r[0] + 14.0, r[1] + 14.0, r[3] - 28.0, 10.0, c.black)?;
                }
            } else {
                p.rect(r, c.bar, None, false, Some(0.9))?;
            }
            let over = self.cursor().is_some() && self.hover == Some(Hit::Sheet(f));
            p.frame(r, if over { c.red } else { c.amber }, 2.0);
            let st = if on { "sub-black" } else { "sub-ink" };
            let y = p.mid_line(st, r[1], r[3])?;
            p.text(st, label, [r[0] + r[2] * 0.5, y], Align::Center)
        };
        let mut note = Vec::new();
        match &s.step {
            Step::Ask { refused } => {
                let r = place::PAINT;
                let many = s.paints.len() > 1;
                if many {
                    button(p, r, Focus::Paint, "")?;
                }
                let on = many && s.focus == Focus::Paint;
                let (st, num) = if on { ("sub-black", "badge") } else { ("sub-ink", "accent-small") };
                let y = p.mid_line(st, r[1], r[3])?;
                let count = match &car.used {
                    Some(_) => String::new(),
                    None => format!("{} / {}", s.paint + 1, s.paints.len().max(1)),
                };
                let count_w = p.width(num, &count)?;
                let name = p.fit(st, &paint, r[2] - count_w - 130.0)?;
                p.text(st, &name, [r[0] + 56.0, y], Align::Left)?;
                let y = p.mid_line(num, r[1], r[3])?;
                p.text(num, &count, [r[0] + r[2] - 56.0, y], Align::Right)?;
                if many {
                    p.text(num, "<", [r[0] + 18.0, y], Align::Left)?;
                    p.text(num, ">", [r[0] + r[2] - 18.0, y], Align::Right)?;
                }
                if let Some(rgb) = car.used.as_ref().and_then(|u| u.chip) {
                    chip(p, &c, [r[0] + 10.0, r[1] + 15.0, place::CHIP, place::CHIP], rgb)?;
                }
                for (k, (r, rgb)) in Self::chip_rects(s).into_iter().zip(s.chips.iter()).enumerate() {
                    chip(p, &c, r, *rgb)?;
                    let over = self.cursor().is_some() && self.hover == Some(Hit::Chip(k));
                    let edge = [r[0] - 2.0, r[1] - 2.0, r[2] + 4.0, r[3] + 4.0];
                    if k == s.paint {
                        p.frame(edge, c.amber, 4.0);
                    } else if over {
                        p.frame(edge, c.red, 2.0);
                    } else {
                        p.frame(r, c.gray, 2.0);
                    }
                }
                button(p, down(place::YES, dy), Focus::Yes, "Buy")?;
                button(p, down(place::NO, dy), Focus::No, "Cancel")?;
                if let Some(why) = refused {
                    note = wrap(p, "note", why, right - x)?;
                }
            }
            Step::Done { stay_in: Some(cur) } => {
                let y = place::PAINT[1] + 40.0;
                p.text("panel-body", "Get in this car now?", [x, y], Align::Left)?;
                button(p, place::YES, Focus::Yes, "Yes")?;
                button(p, place::NO, Focus::No, "No")?;
                note = wrap(p, "note", &format!("With No you stay in the {cur}."), right - x)?;
            }
            Step::Done { stay_in: None } => {
                let y = place::PAINT[1] + 40.0;
                p.text("panel-body", "It is your current car.", [x, y], Align::Left)?;
                button(p, place::YES, Focus::Yes, "OK")?;
            }
        }
        for (k, t) in note.iter().take(2).enumerate() {
            p.text("note", t, [x, place::NOTE_Y + dy + place::NOTE_STEP * k as f32], Align::Left)?;
        }
        Ok(())
    }

    /// The sheet's part of [`Dealers::place`] (nothing without one).
    pub(super) fn sheet_place(&self) -> String {
        self.sheet.as_ref().map_or(String::new(), |s| {
            format!(
                " sheet car {} price {} paint {}/{} focus {:?} step {:?}",
                s.car,
                s.price,
                s.paint,
                s.paints.len(),
                s.focus,
                s.step
            )
        })
    }

    /// The level the page is at without its sheet.
    pub(super) fn on_dealer(&self) -> bool {
        self.level == Level::Dealer && self.sheet.is_none() && self.window.is_none()
    }
}
