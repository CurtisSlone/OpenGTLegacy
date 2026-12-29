//! Split screen's lobby on the Arcade page (the idea of the arcade-v1 designs' option C in the Race Card's look): the
//! course on top, a card for each of the four players (who, with what device, the car, READY), the rules' chips and
//! START RACE. The game owns it (`game::lobby`) and hands a [`LobbyShot`]; this module only draws.

use input::prompt::{CROSS, TRIANGLE, say};

use crate::Res;
use crate::arcade::{CardItem, Chip, Outlines, at, chip, focus_ring, outline, start_button, tag};
use crate::draw::page::Page;
use crate::layout::Align;
use crate::list::look::Colors;

/// Where Player 1 is in the lobby.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LobbySpot {
    Course,
    /// Player 1's own card.
    #[default]
    Car,
    Chip(usize),
    Start,
}

/// A player's card.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SeatShot {
    /// From 0.
    pub player: usize,
    pub joined: bool,
    /// `Controller 2`, `Keyboard`.
    pub device: String,
    /// The keyboard: the card names its keys.
    pub keys: bool,
    pub car: Option<CardItem>,
    pub ready: bool,
}

/// What the lobby shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LobbyShot {
    /// The four cards.
    pub seats: Vec<SeatShot>,
    pub course: Option<CardItem>,
    pub chips: Vec<Chip>,
    pub spot: LobbySpot,
    /// Everyone is ready.
    pub ready: bool,
}

const COURSE: [f32; 4] = [at::X, 232.0, at::W, 150.0];
const SEAT_Y: f32 = 402.0;
const SEAT: [f32; 2] = [(at::W - at::GAP) / 2.0, 192.0];
const CHIP_Y: f32 = 816.0;
/// The line that says who is waited for.
pub(crate) const NOTE_Y: f32 = 928.0;
const START: [f32; 4] = [at::START[0], 896.0, at::START[2], at::START[3]];

/// The page under the title.
pub(crate) fn draw(p: &mut Page<'_>, c: &Colors, l: &LobbyShot, outlines: &Outlines, focused: bool) -> Res<()> {
    let focus = |s: LobbySpot| focused && l.spot == s;
    // the course: its outline at the left, its name and facts beside it
    let r = COURSE;
    p.rect(r, c.black, None, false, Some(0.8))?;
    p.frame(r, if focus(LobbySpot::Course) { c.amber } else { c.gray }, 2.0);
    p.text("small-label", "COURSE", [r[0] + 260.0, r[1] + 42.0], Align::Left)?;
    match &l.course {
        Some(i) => {
            outline(p, c, &i.id, [r[0] + 20.0, r[1] + 12.0, 210.0, r[3] - 24.0], outlines, c.amber, 2)?;
            let name = p.fit("tile-title-big", &i.name, r[2] - 400.0)?;
            p.text("tile-title-big", &name, [r[0] + 260.0, r[1] + 88.0], Align::Left)?;
            let facts: Vec<&str> = i.facts.iter().map(|f| f.1.as_str()).collect();
            p.text("sub", &facts.join("  /  "), [r[0] + 260.0, r[1] + 128.0], Align::Left)?;
            tag(p, c, &i.title, r[0] + r[2] - 16.0, r[1] + 16.0, false)?;
        }
        None => {
            p.text("sub", "No course yet", [r[0] + 260.0, r[1] + 92.0], Align::Left)?;
        }
    }
    if focus(LobbySpot::Course) {
        focus_ring(p, c, r);
    }
    for (k, s) in l.seats.iter().enumerate().take(4) {
        let (x, y) = ((k % 2) as f32, (k / 2) as f32);
        let r = [at::X + x * (SEAT[0] + at::GAP), SEAT_Y + y * (SEAT[1] + at::GAP), SEAT[0], SEAT[1]];
        seat(p, c, r, s)?;
        if k == 0 && focus(LobbySpot::Car) {
            focus_ring(p, c, r);
        }
    }
    let mut x = at::X;
    for (k, ch) in l.chips.iter().enumerate() {
        x += chip(p, c, ch, x, CHIP_Y, None, focus(LobbySpot::Chip(k)))? + 10.0;
    }
    start_button(p, c, START, l.ready, focus(LobbySpot::Start))
}

fn seat(p: &mut Page<'_>, c: &Colors, r: [f32; 4], s: &SeatShot) -> Res<()> {
    p.rect(r, c.black, None, false, Some(if s.joined { 0.8 } else { 0.5 }))?;
    p.frame(r, if s.joined { c.amber } else { c.gray }, 2.0);
    // the player's number in the corner
    let n = [r[0], r[1], 84.0, 56.0];
    if s.joined {
        p.rect(n, c.amber, Some(c.deep), false, None)?;
    } else {
        p.rect(n, c.bar, None, false, None)?;
    }
    let word = format!("P{}", s.player + 1);
    let style = if s.joined { "sub-black" } else { "sub" };
    let y = p.mid_line(style, n[1], n[3])?;
    p.text(style, &word, [n[0] + 42.0, y], Align::Center)?;
    let (x, right) = (r[0] + 28.0, r[0] + r[2] - 16.0);
    if !s.joined {
        let mid = r[0] + r[2] * 0.5;
        p.text("sub", &say(&format!("Press {CROSS} on a free controller,"), false), [mid, r[1] + 100.0], Align::Center)?;
        p.text("sub", "or Enter on the keyboard, to join", [mid, r[1] + 140.0], Align::Center)?;
        return Ok(());
    }
    p.text("small-label", &s.device, [r[0] + 104.0, p.mid_line("small-label", r[1], 56.0)?], Align::Left)?;
    if s.ready {
        tag(p, c, "READY", right, r[1] + 10.0, true)?;
    }
    let Some(i) = &s.car else {
        p.text("sub-ink", "No car yet", [x, r[1] + 98.0], Align::Left)?;
        p.text("sub", &say(&format!("{CROSS} choose a car"), s.keys), [x, r[1] + 174.0], Align::Left)?;
        return Ok(());
    };
    let name = p.fit("tile-title-big", &i.name, r[2] - 56.0)?;
    p.text("tile-title-big", &name, [x, r[1] + 96.0], Align::Left)?;
    let mut facts: Vec<&str> = vec![i.title.as_str()];
    facts.extend(i.facts.iter().skip(1).map(|f| f.1.as_str()));
    if let Some(b) = &i.badge {
        facts.push(b);
    }
    let facts = p.fit("small-label", &facts.join("  /  "), r[2] - 56.0)?;
    p.text("small-label", &facts, [x, r[1] + 134.0], Align::Left)?;
    let what = if s.ready { format!("{TRIANGLE} not ready") } else { format!("{TRIANGLE} ready     {CROSS} another car") };
    p.text("sub", &say(&what, s.keys), [x, r[1] + 176.0], Align::Left)
}
