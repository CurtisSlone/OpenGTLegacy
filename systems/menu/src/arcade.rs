//! Arcade Mode's page: the Race Card.
//! One card holds the whole race: a mode row (Single Race, Time Trial, Rally,
//! Split Screen), a COURSE card, a CAR card, setting chips and START RACE. The course and car pickers open over the
//! card as the Garage page looks: two-line rows on the left, the highlighted item large on the
//! right (the car turning with its power graph over it, or the course outline), with title tabs (ALL, GT1 to GT4,
//! and GARAGE for cars) and a sort. START RACE shows the starting grid; GO drives.
//!
//! The page is drawn in the menu's own look (the shared text styles, [`Page::hint_bar`], the top bar and the side
//! menu around it), not as a GT2 window and with no GT2 Arcade art. The pictures are the installed content: a
//! course's outline drawn from its route ([`Outline`], made by the game's draw side) and the car turning (the
//! Dealerships' [`CarPanel`]) with its engine's power curve ([`PowerCurve`], read by the game's draw side from the
//! title's own engine data). A course with no route says so; a car with no curve shows its rated power only.
//!
//! The game owns the flow (`game::arcade`) and hands a [`Shot`] of what to show each tick; this module only draws.

use input::prompt::{CROSS, L1, R1, SQUARE};
use std::collections::HashMap;
use std::path::PathBuf;

use engine_render::{Quad2d, Renderer};
use ovol::io::Ovol;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;

use crate::dealers::CarPanel;
use crate::draw::page::{HINT_TOP, Page, view_frame};
use crate::draw::{Assets, View};
use crate::garage::{Units, power_text, thousands};
use crate::layout::{Align, Layout, Rgb};
use crate::list::look::{Colors, RowText, scrollbar, slashes, two_line_row};
use crate::lobby::LobbyShot;
use crate::paint::Trim;
use crate::{Menu, Res};

/// The picker's rows on screen (the game moves by these).
pub const LIST_ROWS: usize = 6;

/// Where the focus is on the card.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Spot {
    /// A mode tile (0 Single Race, 1 Time Trial, 2 Rally, 3 Split Screen).
    Mode(usize),
    Course,
    Car,
    /// A setting chip.
    Chip(usize),
    #[default]
    Start,
}

/// A mode tile's picture (drawn shapes, no art).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Icon {
    #[default]
    Flag,
    Watch,
    Road,
    Players,
}

/// One mode tile.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModeTile {
    pub label: String,
    /// Two short lines under the label.
    pub sub: [String; 2],
    pub icon: Icon,
    /// Can be chosen (built).
    pub on: bool,
    /// The mode on the card.
    pub chosen: bool,
}

/// A course or car as a card, a preview pane or the grid panel shows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CardItem {
    /// The content ID (the outline's or the turning car's key).
    pub id: String,
    /// `GT1` .. `GT4`.
    pub title: String,
    pub name: String,
    /// (label, value) lines.
    pub facts: Vec<(String, String)>,
    /// A mark at the top right beside the title (`GARAGE`).
    pub badge: Option<String>,
}

/// A garage car as it is owned: the model that draws it (its body's when a racing modification runs), its color (the
/// garage's number, [`crate::paint`]), and its figures with its parts on (None: the rated ones are shown).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    pub id: String,
    pub color: Option<u32>,
    /// The shop's wheel on it (None: its own).
    pub wheel: Option<u32>,
    pub power_w: Option<f64>,
    pub mass_kg: Option<f64>,
    pub curve: Option<PowerCurve>,
}

/// A setting chip: `label  value`; off: shown dim (not built yet).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chip {
    pub label: String,
    pub value: String,
    pub on: bool,
}

/// A title tab: its word, how many items it holds, whether it is the one shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tab {
    pub label: String,
    pub count: usize,
    pub on: bool,
}

/// One item of a picker: a two-line row (the Garage's look).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub id: String,
    /// `GT1` .. `GT4`.
    pub title: String,
    pub name: String,
    /// The first line's right end ("276 hp", "2.38 mi").
    pub right: String,
    /// The second line ("Nissan / 1997 / GT2", "GT2 / Circuit / Tarmac").
    pub sub: String,
    /// A garage car (marked GARAGE).
    pub garage: bool,
    /// The one on the card now (a bar at the row's left).
    pub chosen: bool,
}

/// The picker over the card.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PickerShot {
    /// Cars (else courses).
    pub cars: bool,
    pub title: String,
    /// "151 of 214 courses".
    pub info: String,
    pub tabs: Vec<Tab>,
    /// The sort chip.
    pub sort: Chip,
    /// The sort chip has the focus (else the rows).
    pub sort_focus: bool,
    /// The rows on screen, from `first` (an index into the whole list of `total`).
    pub items: Vec<Item>,
    pub first: usize,
    pub total: usize,
    /// The highlighted row (an index into `items`).
    pub sel: Option<usize>,
    /// The highlighted item large on the right (the car or the course, and its facts).
    pub preview: Option<CardItem>,
    /// The highlighted car's rated power as shown ("276 hp"; the graph's stand-in when the record has no curve).
    pub power: Option<String>,
    /// Power and torque units for the graph.
    pub units: Units,
}

/// A car's engine as the picker's graph draws it: points along the curve (rpm, power W, torque N.m), rising rpm,
/// and the peaks (value, rpm) found on them. Made by the game's draw side from the title's engine data.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PowerCurve {
    pub points: Vec<[f32; 3]>,
    pub peak_w: [f32; 2],
    pub peak_nm: [f32; 2],
}

/// The power curves the draw side has made, by car content ID (None: the car's record has no curve).
pub type Curves = HashMap<String, Option<PowerCurve>>;

/// One row of the starting grid.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GridRow {
    pub place: String,
    pub name: String,
    pub title: String,
    pub value: String,
    /// The player's row.
    pub you: bool,
}

/// The starting grid panel (START RACE).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GridShot {
    /// "Rally / Classic physics".
    pub info: String,
    pub rows: Vec<GridRow>,
    pub course: Option<CardItem>,
    /// Lines under the rows (who the rivals are; why there are none).
    pub lines: Vec<String>,
}

/// What the page shows (built by the game each tick).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shot {
    /// The focus is in the page (its highlight shows); false while the side menu has it.
    pub focus: bool,
    pub title: String,
    /// The right end of the title line ("Last time: ...").
    pub info: Option<String>,
    pub modes: Vec<ModeTile>,
    pub course: Option<CardItem>,
    pub car: Option<CardItem>,
    /// When the card's or the picker's car last changed (game seconds; the car view loads once it rests).
    pub car_since: f64,
    /// How that car looks when it is a garage car (None: as its model is installed).
    pub look: Option<Look>,
    pub chips: Vec<Chip>,
    /// START RACE can go (a course and a car on the card, a mode that is built).
    pub ready: bool,
    pub spot: Spot,
    pub note: Option<String>,
    pub picker: Option<PickerShot>,
    pub grid: Option<GridShot>,
    /// Split screen's lobby, in place of the card.
    pub lobby: Option<LobbyShot>,
    /// The hint bar's (button, word) pairs for where the focus is.
    pub hints: Vec<(String, String)>,
}

impl Shot {
    /// The car the car view shows: the picker's highlighted car, else the card's.
    pub fn shown_car(&self) -> Option<(&str, &str)> {
        if let Some(p) = &self.picker {
            if !p.cars {
                return None;
            }
            return p
                .sel
                .and_then(|k| p.items.get(k))
                .map(|i| (i.id.as_str(), i.title.as_str()));
        }
        if self.grid.is_some() {
            return None;
        }
        self.car.as_ref().map(|c| (c.id.as_str(), c.title.as_str()))
    }

    /// The course outlines this shot draws (content IDs).
    pub fn outline_ids(&self) -> Vec<String> {
        let mut v = Vec::new();
        if let Some(c) = &self.course {
            v.push(c.id.clone());
        }
        if let Some(p) = &self.picker
            && !p.cars
            && let Some(i) = p.sel.and_then(|k| p.items.get(k))
        {
            v.push(i.id.clone());
        }
        v
    }

    /// The car whose power curve this shot draws (the car picker's highlighted car).
    pub fn curve_id(&self) -> Option<&str> {
        let p = self.picker.as_ref().filter(|p| p.cars)?;
        p.sel.and_then(|k| p.items.get(k)).map(|i| i.id.as_str())
    }
}

/// A course's route seen from above: the sections' points (meters, x and z), closed for a circuit.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outline {
    pub points: Vec<[f32; 2]>,
    pub closed: bool,
}

/// The outlines the draw side has made, by content ID (None: the course has none).
pub type Outlines = HashMap<String, Option<Outline>>;

/// The page's draw side: the car turning (the Dealerships' panel) and what it needs in the renderer. Kept by the
/// driver next to the menu's [`Assets`].
#[derive(Default)]
pub struct ArcadeView {
    pub panel: CarPanel,
}

impl ArcadeView {
    /// Drops the car and clears the renderer back to the mark (leaving the page).
    pub fn release(&mut self, r: &mut dyn Renderer, a: &mut Assets) {
        self.panel.release(r, a);
    }

    /// A tool screen cleared the renderer.
    pub fn forget(&mut self) {
        self.panel.forget();
    }
}

fn key(kind: Kind, id: &str) -> Key {
    Key {
        id: id.to_string(),
        kind: kind.tag(),
        sub: 0,
    }
}

/// Where things are, design units (1920 x 1080), sized for the menu's text styles.
pub(crate) mod at {
    pub use crate::list::at::{ROW_H, ROW_STEP, ROW_W, TITLE_Y, X};
    pub const RIGHT: f32 = crate::list::at::HINTS_RIGHT;
    pub const W: f32 = RIGHT - X;
    /// The mode row.
    pub const MODE_Y: f32 = 232.0;
    pub const MODE_H: f32 = 124.0;
    pub const GAP: f32 = 16.0;
    /// The course and car cards.
    pub const CARD_Y: f32 = 376.0;
    pub const CARD_H: f32 = 468.0;
    pub const COURSE_W: f32 = 708.0;
    /// The car view's size (the Dealerships' panel shape, 5:3).
    pub const VIEW: [f32; 2] = [400.0, 240.0];
    /// The chips and START RACE.
    pub const CHIP_Y: f32 = 868.0;
    pub const CHIP_H: f32 = 64.0;
    pub const START: [f32; 4] = [1540.0, 860.0, 340.0, 80.0];
    pub const NOTE_Y: f32 = 972.0;
    /// The pickers: the sort chip at the title line's right end, the tabs, then the Garage's two-line rows on the left
    /// and the picture (the Dealerships' panel size: the car view's target) with the facts under it on the right.
    pub const TAB_Y: f32 = 228.0;
    pub const TAB_H: f32 = 56.0;
    pub const SORT_W: f32 = 380.0;
    pub const ROWS_Y: f32 = 304.0;
    pub const PIC: [f32; 4] = crate::list::at::panel(ROWS_Y);
    pub const HINTS_MIN_W: f32 = 600.0;
}

/// The page over menu `m` (the side menu and top bar lit around it), for shot `s`. `roots`: the installed content
/// (the car view's car); `outlines`: the course outlines made so far.
#[allow(clippy::too_many_arguments)]
pub fn frame(
    v: &mut ArcadeView,
    r: &mut dyn Renderer,
    a: &mut Assets,
    l: &Layout,
    m: &Menu,
    s: &Shot,
    roots: &[(PathBuf, std::sync::Arc<Ovol>)],
    outlines: &Outlines,
    curves: &Curves,
    now: f64,
    view: &View,
) -> Res<Vec<Quad2d>> {
    if let Some((id, title)) = s.shown_car() {
        let root = |id: &str| {
            roots
                .iter()
                .find(|(_, o)| o.which(&key(Kind::Car, id)).is_some())
                .map(|(_, o)| &**o)
        };
        // a garage car in its own body and color (a body that is not installed: the car's own model)
        let (id, ovol) = match s.look.as_ref().and_then(|k| Some((k.id.as_str(), root(&k.id)?))) {
            Some((body, o)) => (body, Some(o)),
            None => (id, root(id)),
        };
        let trim = s.look.as_ref().map_or_else(Trim::default, |k| Trim { color: k.color, wheel: k.wheel });
        v.panel.load_car(id, title, trim, ovol, s.car_since, r, a, l, now)?;
    }
    v.panel.render(r, l, now)?;
    view_frame(r, a, l, m, false, now, view, None, |p| draw(p, &v.panel, s, outlines, curves))
}

fn draw(p: &mut Page<'_>, panel: &CarPanel, s: &Shot, outlines: &Outlines, curves: &Curves) -> Res<()> {
    let c = Colors::of(p);
    match (&s.picker, &s.lobby) {
        (Some(pk), _) => picker(p, &c, panel, s, pk, outlines, curves)?,
        (None, Some(x)) => {
            title(p, &c, &s.title, s.info.as_deref())?;
            crate::lobby::draw(p, &c, x, outlines, s.focus)?;
        }
        (None, None) => {
            card(p, &c, panel, s, outlines)?;
            if let Some(g) = &s.grid {
                grid_panel(p, &c, s, g, outlines)?;
            }
        }
    }
    if let Some(n) = &s.note {
        if s.lobby.is_some() && s.picker.is_none() {
            // beside the lobby's START RACE: controllers that come and go have the left side
            let n = p.fit("note", n, at::START[0] - at::X - 20.0)?;
            p.text("note", &n, [at::START[0] - 20.0, crate::lobby::NOTE_Y], Align::Right)?;
        } else {
            let n = p.fit("note", n, at::W)?;
            p.text("note", &n, [at::X, at::NOTE_Y], Align::Left)?;
        }
    }
    if s.focus && !s.hints.is_empty() {
        let pairs: Vec<(&str, &str)> = s.hints.iter().map(|(k, w)| (k.as_str(), w.as_str())).collect();
        p.hint_bar(&pairs, at::RIGHT, HINT_TOP, at::HINTS_MIN_W)?;
    }
    Ok(())
}

/// The "//" marker `h` tall from (x, y), its bars 0.28 of `h` wide (at least 8).
fn mark(p: &mut Page<'_>, x: f32, y: f32, h: f32, color: Rgb) -> Res<()> {
    slashes(p, x, y, h, (h * 0.28).max(8.0), color)
}

/// The page title with its marker, and `info` at the right end of the line.
pub(crate) fn title(p: &mut Page<'_>, c: &Colors, text: &str, info: Option<&str>) -> Res<()> {
    mark(p, at::X, at::TITLE_Y - 40.0, 44.0, c.amber)?;
    p.text("page-title", text, [at::X + 56.0, at::TITLE_Y], Align::Left)?;
    if let Some(i) = info {
        let tw = p.width("page-title", text)?;
        let i = p.fit("small-label", i, at::W - 120.0 - tw)?;
        p.text("small-label", &i, [at::RIGHT, at::TITLE_Y], Align::Right)?;
    }
    Ok(())
}

/// A box: lit (amber to deep orange), or the dark bar; a frame on it.
fn tile(p: &mut Page<'_>, c: &Colors, r: [f32; 4], lit: bool, frame: Rgb) -> Res<()> {
    if lit {
        p.rect(r, c.amber, Some(c.deep), false, None)?;
    } else {
        p.rect(r, c.bar, None, false, Some(0.9))?;
    }
    p.frame(r, frame, 2.0);
    Ok(())
}

/// The focus mark: a white frame just outside `r` (the menu's focus outline).
pub(crate) fn focus_ring(p: &mut Page<'_>, c: &Colors, r: [f32; 4]) {
    p.frame([r[0] - 6.0, r[1] - 6.0, r[2] + 12.0, r[3] + 12.0], c.white, 4.0);
}

/// A small boxed word (a title tag `GT2`, `GARAGE`, `NOT YET`) with its right end at `right`; returns its width.
pub(crate) fn tag(p: &mut Page<'_>, c: &Colors, word: &str, right: f32, top: f32, filled: bool) -> Res<f32> {
    let h = 40.0;
    let w = p.width("badge", word)? + 24.0;
    let r = [right - w, top, w, h];
    if filled {
        p.rect(r, c.amber, None, false, None)?;
        let y = p.mid_line("badge", top, h)?;
        p.text("badge", word, [right - 12.0, y], Align::Right)?;
    } else {
        p.rect(r, c.black, None, false, None)?;
        p.frame(r, c.amber, 2.0);
        let y = p.mid_line("badge-off", top, h)?;
        p.text("badge-off", word, [right - 12.0, y], Align::Right)?;
    }
    Ok(w)
}

fn card(p: &mut Page<'_>, c: &Colors, panel: &CarPanel, s: &Shot, outlines: &Outlines) -> Res<()> {
    title(p, c, &s.title, s.info.as_deref())?;
    let focus = |spot: Spot| s.focus && s.grid.is_none() && s.spot == spot;
    // the mode row
    let n = s.modes.len().max(1) as f32;
    let mw = (at::W - (n - 1.0) * at::GAP) / n;
    for (k, m) in s.modes.iter().enumerate() {
        let r = [at::X + k as f32 * (mw + at::GAP), at::MODE_Y, mw, at::MODE_H];
        mode_tile(p, c, r, m, focus(Spot::Mode(k)))?;
    }
    // the course card
    let cr = [at::X, at::CARD_Y, at::COURSE_W, at::CARD_H];
    course_card(p, c, cr, s.course.as_ref(), outlines, focus(Spot::Course))?;
    let kr = [
        at::X + at::COURSE_W + at::GAP + 8.0,
        at::CARD_Y,
        at::RIGHT - (at::X + at::COURSE_W + at::GAP + 8.0),
        at::CARD_H,
    ];
    car_card(p, c, kr, s.car.as_ref(), panel, focus(Spot::Car))?;
    // the chips
    let mut x = at::X;
    for (k, ch) in s.chips.iter().enumerate() {
        let w = chip(p, c, ch, x, at::CHIP_Y, None, focus(Spot::Chip(k)))?;
        x += w + 12.0;
    }
    start_button(p, c, at::START, s.ready, focus(Spot::Start))
}

/// START RACE in `sr`, lit when the race can start.
pub(crate) fn start_button(p: &mut Page<'_>, c: &Colors, sr: [f32; 4], ready: bool, focused: bool) -> Res<()> {
    if ready {
        p.rect(sr, c.amber, Some(c.red), false, None)?;
    } else {
        p.rect(sr, c.gray, None, false, Some(0.9))?;
    }
    mark(p, sr[0] + 28.0, sr[1] + 20.0, 40.0, if ready { c.black } else { c.ink })?;
    let y = p.mid_line("tile-title-big", sr[1], sr[3])?;
    p.text("tile-title-big", "START RACE", [sr[0] + 96.0, y], Align::Left)?;
    if focused {
        focus_ring(p, c, sr);
    }
    Ok(())
}

fn mode_tile(p: &mut Page<'_>, c: &Colors, r: [f32; 4], m: &ModeTile, focused: bool) -> Res<()> {
    tile(p, c, r, m.chosen, if m.chosen { c.amber } else { c.gray })?;
    let ink = if m.chosen { c.black } else if m.on { c.white } else { c.ink };
    // the picture small at the left of the name, the two lines under both (the full width: no line cut short)
    icon(p, m.icon, [r[0] + 18.0, r[1] + 14.0, 44.0, 44.0], ink)?;
    let tx = r[0] + 76.0;
    let (st, sub) = if m.chosen {
        ("sub-black", "badge")
    } else if m.on {
        ("sub-ink", "small-label")
    } else {
        ("sub", "small-label")
    };
    let label = p.fit(st, &m.label.to_uppercase(), r[0] + r[2] - tx - 12.0)?;
    p.text(st, &label, [tx, r[1] + 48.0], Align::Left)?;
    for (k, line) in m.sub.iter().enumerate() {
        let t = p.fit(sub, line, r[2] - 34.0)?;
        p.text(sub, &t, [r[0] + 20.0, r[1] + 84.0 + 28.0 * k as f32], Align::Left)?;
    }
    if focused {
        focus_ring(p, c, r);
    }
    // over the ring, so the ring never crosses it
    if !m.on {
        tag(p, c, "NOT YET", r[0] + r[2] - 10.0, r[1] - 18.0, false)?;
    }
    Ok(())
}

/// A mode's picture in `r`, drawn with boxes and slants (no art).
fn icon(p: &mut Page<'_>, i: Icon, r: [f32; 4], ink: Rgb) -> Res<()> {
    let [x, y, w, h] = r;
    match i {
        Icon::Flag => {
            // a checkered flag on a pole
            p.rect([x + 4.0, y, 6.0, h], ink, None, false, None)?;
            let (cw, ch) = ((w - 14.0) / 4.0, (h * 0.6) / 3.0);
            for row in 0..3 {
                for col in 0..4 {
                    if (row + col) % 2 == 0 {
                        p.rect(
                            [x + 10.0 + col as f32 * cw, y + row as f32 * ch, cw, ch],
                            ink,
                            None,
                            false,
                            None,
                        )?;
                    }
                }
            }
            p.frame([x + 10.0, y, w - 14.0, h * 0.6], ink, 2.0);
        }
        Icon::Watch => {
            // a stopwatch: a box face, a stem and a hand
            p.frame([x + 6.0, y + 12.0, w - 12.0, h - 12.0], ink, 5.0);
            p.rect([x + w * 0.5 - 8.0, y, 16.0, 10.0], ink, None, false, None)?;
            let cx = x + w * 0.5;
            let cy = y + 12.0 + (h - 12.0) * 0.5;
            p.poly([[cx - 3.0, cy], [cx + 3.0, cy], [cx + 16.0, cy - 18.0], [cx + 10.0, cy - 18.0]], ink)?;
        }
        Icon::Road => {
            // a road going away: two slanted edges and a dashed middle
            p.poly([[x + w * 0.38, y], [x + w * 0.44, y], [x + 8.0, y + h], [x, y + h]], ink)?;
            p.poly([[x + w * 0.56, y], [x + w * 0.62, y], [x + w, y + h], [x + w - 8.0, y + h]], ink)?;
            for k in 0..3 {
                let yy = y + 6.0 + k as f32 * h / 3.0;
                p.rect([x + w * 0.5 - 3.0, yy, 6.0, h / 6.0], ink, None, false, None)?;
            }
        }
        Icon::Players => {
            // four screens
            let (cw, ch) = ((w - 8.0) / 2.0, (h - 8.0) / 2.0);
            for k in 0..4 {
                let (col, row) = ((k % 2) as f32, (k / 2) as f32);
                p.frame([x + col * (cw + 8.0), y + row * (ch + 8.0), cw, ch], ink, 4.0);
            }
        }
    }
    Ok(())
}

/// The card's caption line: the word and the title tag (and a badge beside it).
fn caption(p: &mut Page<'_>, c: &Colors, r: [f32; 4], word: &str, item: Option<&CardItem>) -> Res<()> {
    p.text("accent-small", word, [r[0] + 28.0, r[1] + 52.0], Align::Left)?;
    if let Some(i) = item {
        let mut right = r[0] + r[2] - 24.0;
        if !i.title.is_empty() {
            right -= tag(p, c, &i.title, right, r[1] + 22.0, false)? + 10.0;
        }
        if let Some(b) = &i.badge {
            tag(p, c, b, right, r[1] + 22.0, true)?;
        }
    }
    Ok(())
}

/// (label, value) rows from `y`, the labels at `x`, the values at `vx`, `step` apart; each value fit to `max_w`.
fn facts(p: &mut Page<'_>, f: &[(String, String)], x: f32, vx: f32, y: f32, step: f32, max_w: f32) -> Res<()> {
    for (k, (label, value)) in f.iter().enumerate() {
        let yy = y + step * k as f32;
        p.text("small-label", label, [x, yy], Align::Left)?;
        let v = p.fit("sub-ink", value, max_w)?;
        p.text("sub-ink", &v, [vx, yy], Align::Left)?;
    }
    Ok(())
}

/// The bottom line of a card: a rule, then button and word pairs.
fn card_hints(p: &mut Page<'_>, c: &Colors, r: [f32; 4], pairs: &[(&str, &str)]) -> Res<()> {
    let y = r[1] + r[3] - 64.0;
    p.rect([r[0] + 24.0, y, r[2] - 48.0, 2.0], c.gray, None, false, None)?;
    let base = p.mid_line("hint", y, 64.0)?;
    let mut x = r[0] + 28.0;
    for (k, w) in pairs {
        p.text("hint-key", k, [x, base], Align::Left)?;
        x += p.width("hint-key", k)? + 12.0;
        p.text("hint", w, [x, base], Align::Left)?;
        x += p.width("hint", w)? + 40.0;
    }
    Ok(())
}

fn course_card(
    p: &mut Page<'_>,
    c: &Colors,
    r: [f32; 4],
    item: Option<&CardItem>,
    outlines: &Outlines,
    focused: bool,
) -> Res<()> {
    p.rect(r, c.black, None, false, Some(0.8))?;
    p.frame(r, if focused { c.amber } else { c.gray }, 2.0);
    caption(p, c, r, "COURSE", item)?;
    match item {
        Some(i) => {
            let name = p.fit("page-title", &i.name, r[2] - 56.0)?;
            p.text("page-title", &name, [r[0] + 28.0, r[1] + 112.0], Align::Left)?;
            let or = [r[0] + 28.0, r[1] + 140.0, 300.0, 250.0];
            outline(p, c, &i.id, or, outlines, c.white, 3)?;
            facts(p, &i.facts, r[0] + 356.0, r[0] + 510.0, r[1] + 186.0, 46.0, r[2] - 534.0)?;
        }
        None => {
            p.text("panel-body", "No course yet", [r[0] + 28.0, r[1] + 112.0], Align::Left)?;
        }
    }
    card_hints(p, c, r, &[(CROSS, "Change course")])?;
    if focused {
        focus_ring(p, c, r);
    }
    Ok(())
}

fn car_card(
    p: &mut Page<'_>,
    c: &Colors,
    r: [f32; 4],
    item: Option<&CardItem>,
    panel: &CarPanel,
    focused: bool,
) -> Res<()> {
    p.rect(r, c.black, None, false, Some(0.8))?;
    p.frame(r, if focused { c.amber } else { c.gray }, 2.0);
    caption(p, c, r, "CAR", item)?;
    match item {
        Some(i) => {
            let name = p.fit("page-title", &i.name, r[2] - 56.0)?;
            p.text("page-title", &name, [r[0] + 28.0, r[1] + 112.0], Align::Left)?;
            let vr = [r[0] + 20.0, r[1] + 136.0, at::VIEW[0], at::VIEW[1]];
            panel.draw(p, vr, Some(i.id.as_str()), "Loading...")?;
            let fx = vr[0] + vr[2] + 20.0;
            // the facts as two lines each (label over value: the column is narrow)
            for (k, (label, value)) in i.facts.iter().enumerate() {
                let y = r[1] + 160.0 + 66.0 * k as f32;
                p.text("small-label", label, [fx, y], Align::Left)?;
                let v = p.fit("sub-ink", value, r[0] + r[2] - fx - 20.0)?;
                p.text("sub-ink", &v, [fx, y + 28.0], Align::Left)?;
            }
        }
        None => {
            p.text("panel-body", "No car yet", [r[0] + 28.0, r[1] + 112.0], Align::Left)?;
        }
    }
    card_hints(p, c, r, &[(CROSS, "Change car"), (SQUARE, "Current car")])?;
    if focused {
        focus_ring(p, c, r);
    }
    Ok(())
}

/// A chip `label value` at (x, y) (`w` its width, else as wide as its text); returns its width.
pub(crate) fn chip(p: &mut Page<'_>, c: &Colors, ch: &Chip, x: f32, y: f32, w: Option<f32>, focused: bool) -> Res<f32> {
    let lw = p.width("small-label", &ch.label)?;
    let vw = p.width("sub-ink", &ch.value)?;
    let w = w.unwrap_or(lw + vw + 64.0);
    let r = [x, y, w, at::CHIP_H];
    if focused {
        p.rect(r, c.amber, Some(c.deep), false, None)?;
    } else {
        p.rect(r, c.bar, None, false, Some(0.9))?;
    }
    p.frame(r, if ch.on { c.amber } else { c.gray }, 2.0);
    let (ls, vs) = if focused {
        ("badge", "sub-black")
    } else if ch.on {
        ("small-label", "sub-ink")
    } else {
        ("small-label", "sub")
    };
    let y1 = p.mid_line(vs, y, at::CHIP_H)?;
    p.text(ls, &ch.label, [x + 20.0, y1], Align::Left)?;
    let v = p.fit(vs, &ch.value, w - lw - 56.0)?;
    p.text(vs, &v, [x + 20.0 + lw + 20.0, y1], Align::Left)?;
    Ok(w)
}

/// Course `id`'s outline fit into `r` (its route from above, the start marked), in `color`; the name's first
/// letters when it has none.
pub(crate) fn outline(p: &mut Page<'_>, c: &Colors, id: &str, r: [f32; 4], outlines: &Outlines, color: Rgb, thick: u32) -> Res<()> {
    let g = p.layout().pixel_grid.max(1.0);
    let (w, h) = (((r[2] / g).round() as u32).max(4), ((r[3] / g).round() as u32).max(4));
    match outlines.get(id) {
        Some(Some(o)) if o.points.len() >= 2 => {
            let key = format!("outline {id} {w}x{h} {color:?} {thick}");
            let mark = c.amber;
            let o = o.clone();
            p.shape(key, [r[0], r[1], w as f32 * g, h as f32 * g], move || {
                (w, h, outline_image(&o, w, h, color, mark, thick))
            })?;
        }
        Some(_) => {
            p.text(
                "small-label",
                "No route drawn",
                [r[0] + r[2] * 0.5, r[1] + r[3] * 0.5],
                Align::Center,
            )?;
        }
        None => {}
    }
    Ok(())
}

/// The outline drawn into a `w` x `h` RGBA image (clear around it): the route as a line `thick` texels wide in
/// `color`, kept in shape and centered, and a short bar across the start in `mark`.
pub fn outline_image(o: &Outline, w: u32, h: u32, color: Rgb, mark: Rgb, thick: u32) -> Vec<u8> {
    let mut img = vec![0u8; (w * h * 4) as usize];
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for [x, y] in &o.points {
        x0 = x0.min(*x);
        y0 = y0.min(*y);
        x1 = x1.max(*x);
        y1 = y1.max(*y);
    }
    let pad = thick as f32 + 3.0;
    let span = (x1 - x0).max(y1 - y0).max(1e-3);
    let k = ((w as f32 - 2.0 * pad) / (x1 - x0).max(1e-3)).min((h as f32 - 2.0 * pad) / (y1 - y0).max(1e-3));
    let k = if k.is_finite() { k } else { (w.min(h) as f32 - 2.0 * pad) / span };
    let ox = (w as f32 - (x1 - x0) * k) * 0.5;
    let oy = (h as f32 - (y1 - y0) * k) * 0.5;
    let px: Vec<[f32; 2]> = o
        .points
        .iter()
        .map(|[x, y]| [ox + (x - x0) * k, oy + (y - y0) * k])
        .collect();
    let mut dot = |x: i32, y: i32, rgb: Rgb| {
        if x >= 0 && y >= 0 && (x as u32) < w && (y as u32) < h {
            let i = ((y as u32 * w + x as u32) * 4) as usize;
            img[i..i + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
        }
    };
    let half = (thick as f32 * 0.5).max(0.5);
    let mut stroke = |a: [f32; 2], b: [f32; 2], rgb: Rgb, half: f32| {
        let len = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
        let steps = (len * 2.0).ceil().max(1.0) as usize;
        for s in 0..=steps {
            let t = s as f32 / steps as f32;
            let (cx, cy) = (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t);
            let r = half.ceil() as i32;
            for dy in -r..=r {
                for dx in -r..=r {
                    if (dx * dx + dy * dy) as f32 <= half * half + 0.25 {
                        dot(cx.round() as i32 + dx, cy.round() as i32 + dy, rgb);
                    }
                }
            }
        }
    };
    let n = px.len();
    let segs = if o.closed { n } else { n.saturating_sub(1) };
    for i in 0..segs {
        stroke(px[i], px[(i + 1) % n], color, half);
    }
    // the start: a bar across the route at the first point
    if n >= 2 {
        let (a, b) = (px[0], px[1]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l = (dx * dx + dy * dy).sqrt().max(1e-3);
        let (nx, ny) = (-dy / l, dx / l);
        let e = half + 4.0;
        stroke(
            [a[0] - nx * e, a[1] - ny * e],
            [a[0] + nx * e, a[1] + ny * e],
            mark,
            half + 0.5,
        );
    }
    img
}

fn picker(
    p: &mut Page<'_>,
    c: &Colors,
    panel: &CarPanel,
    s: &Shot,
    pk: &PickerShot,
    outlines: &Outlines,
    curves: &Curves,
) -> Res<()> {
    // the title, the count and the sort chip at the title line's right end (the tab row is full with GARAGE)
    title(p, c, &pk.title, None)?;
    let sort_x = at::RIGHT - at::SORT_W;
    let tw = p.width("page-title", &pk.title)?;
    let info = p.fit("small-label", &pk.info, sort_x - 24.0 - (at::X + 120.0 + tw))?;
    p.text("small-label", &info, [sort_x - 24.0, at::TITLE_Y], Align::Right)?;
    chip(p, c, &pk.sort, sort_x, at::TITLE_Y - 48.0, Some(at::SORT_W), s.focus && pk.sort_focus)?;
    // the title tabs, LB and RB at their ends
    let mut x = at::X;
    x += key_box(p, c, L1, x, at::TAB_Y)? + 12.0;
    for t in &pk.tabs {
        let lw = p.width("sub-ink", &t.label)?;
        let cw = p.width("small-label", &t.count.to_string())?;
        let w = lw + cw + 52.0;
        let r = [x, at::TAB_Y, w, at::TAB_H];
        if t.on {
            p.rect(r, c.amber, Some(c.deep), false, None)?;
        }
        let (ls, cs) = if t.on {
            ("sub-black", "badge")
        } else if t.count > 0 {
            ("sub-ink", "small-label")
        } else {
            ("sub", "small-label")
        };
        let y = p.mid_line(ls, at::TAB_Y, at::TAB_H)?;
        p.text(ls, &t.label, [x + 20.0, y], Align::Left)?;
        p.text(cs, &t.count.to_string(), [x + 32.0 + lw, y], Align::Left)?;
        x += w + 8.0;
    }
    key_box(p, c, R1, x + 4.0, at::TAB_Y)?;
    // the rows
    let focus = s.focus && !pk.sort_focus;
    if pk.items.is_empty() {
        p.text("panel-body", "Nothing installed here.", [at::X, at::ROWS_Y + 60.0], Align::Left)?;
    }
    for (k, it) in pk.items.iter().enumerate() {
        let r = [at::X, at::ROWS_Y + k as f32 * at::ROW_STEP, at::ROW_W, at::ROW_H];
        let on = pk.sel == Some(k);
        let t = RowText {
            name: &it.name,
            top_right: &it.right,
            sub: &it.sub,
            bottom_right: "",
        };
        two_line_row(p, r, &t, on, on && focus, it.chosen)?;
    }
    let len = (LIST_ROWS - 1) as f32 * at::ROW_STEP + at::ROW_H;
    scrollbar(p, at::X + at::ROW_W + 8.0, at::ROWS_Y, len, pk.first, LIST_ROWS, pk.total)?;
    // the highlighted item large on the right, its facts under it
    let pr = at::PIC;
    p.rect(pr, c.black, None, false, Some(0.85))?;
    if let Some(pv) = &pk.preview {
        if pk.cars {
            panel.draw(p, pr, Some(pv.id.as_str()), "Loading...")?;
            // (a garage car's own curve, with its parts on)
            let own = s.look.as_ref().map(|l| &l.curve).filter(|w| w.is_some());
            power_graph(p, c, pr, own.or_else(|| curves.get(&pv.id)), pk.power.as_deref(), pk.units)?;
        } else {
            outline(p, c, &pv.id, [pr[0] + 30.0, pr[1] + 24.0, pr[2] - 60.0, pr[3] - 48.0], outlines, c.amber, 4)?;
        }
        let mut right = pr[0] + pr[2] - 16.0;
        right -= tag(p, c, &pv.title, right, pr[1] + 16.0, false)? + 8.0;
        if let Some(b) = &pv.badge {
            tag(p, c, b, right, pr[1] + 16.0, true)?;
        }
        let y = pr[1] + pr[3] + 46.0;
        let maker = pv.facts.iter().find(|f| f.0 == "Maker").map_or("", |f| f.1.as_str());
        let name = p.fit_car("panel-title", &pv.name, maker, pr[2])?;
        p.text("panel-title", &name, [pr[0], y], Align::Left)?;
        // the facts in two columns, label over value
        let cw = pr[2] * 0.5;
        for (k, (label, value)) in pv.facts.iter().enumerate() {
            let fx = pr[0] + cw * (k % 2) as f32;
            let fy = y + 40.0 + 40.0 * (k / 2) as f32;
            p.text("small-label", label, [fx, fy], Align::Left)?;
            let lw = p.width("small-label", label)? + 16.0;
            let v = p.fit("sub-ink", value, cw - lw - 16.0)?;
            p.text("sub-ink", &v, [fx + lw, fy], Align::Left)?;
        }
    }
    p.frame(pr, c.amber, 2.0);
    Ok(())
}

/// A pad button's name in a small box (the tabs' LB and RB); returns its width.
fn key_box(p: &mut Page<'_>, c: &Colors, word: &str, x: f32, y: f32) -> Res<f32> {
    let w = p.width("small-label", word)? + 24.0;
    let r = [x, y + 6.0, w, at::TAB_H - 12.0];
    p.frame(r, c.ink, 2.0);
    let b = p.mid_line("small-label", r[1], r[3])?;
    p.text("small-label", word, [x + 12.0, b], Align::Left)?;
    Ok(w)
}

/// Torque as shown: lb-ft (US) or kgf.m (the metric figure GT's own spec sheets give).
pub fn torque_text(nm: f64, u: Units) -> String {
    match u {
        Units::Us => format!("{} lb-ft", thousands((nm * 0.737_562).round() as i64)),
        Units::Metric => format!("{:.1} kgf.m", nm / 9.806_65),
    }
}

/// A line from `a` to `b`, `w` design units wide.
pub(crate) fn segment(p: &mut Page<'_>, a: [f32; 2], b: [f32; 2], w: f32, color: Rgb) -> Res<()> {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l = (dx * dx + dy * dy).sqrt();
    if l < 1e-3 {
        return Ok(());
    }
    let (nx, ny) = (-dy / l * w * 0.5, dx / l * w * 0.5);
    p.poly(
        [
            [a[0] + nx, a[1] + ny],
            [b[0] + nx, b[1] + ny],
            [b[0] - nx, b[1] - ny],
            [a[0] - nx, a[1] - ny],
        ],
        color,
    )
}

/// The graph's rpm range: the curve's first to last point, out to whole thousands.
pub fn rpm_span(c: &PowerCurve) -> (f32, f32) {
    let lo = c.points.first().map_or(0.0, |q| q[0]);
    let hi = c.points.last().map_or(1000.0, |q| q[0]);
    let lo = (lo / 1000.0).floor() * 1000.0;
    let hi = ((hi / 1000.0).ceil() * 1000.0).max(lo + 1000.0);
    (lo, hi)
}

/// The power graph over the lower part of the picture `r`: a dark band, the peak power and torque with their rpm,
/// the power curve (amber) and the torque curve (gray) against rpm, each up to 1.1 x its peak (GT2's tune sheet
/// scale). `curve`: None while it is being read; `Some(None)` when the record holds no curve (then the rated
/// `power` alone and a note).
fn power_graph(
    p: &mut Page<'_>,
    c: &Colors,
    r: [f32; 4],
    curve: Option<&Option<PowerCurve>>,
    power: Option<&str>,
    units: Units,
) -> Res<()> {
    let Some(curve) = curve else {
        return Ok(());
    };
    let band = [r[0] + 2.0, r[1] + r[3] * 0.44, r[2] - 4.0, r[3] * 0.56 - 2.0];
    p.rect(band, c.black, None, false, Some(0.6))?;
    let base = band[1] + 34.0;
    let Some(cv) = curve.as_ref().filter(|cv| cv.points.len() >= 2) else {
        if let Some(pw) = power {
            p.text("accent-small", pw, [band[0] + 20.0, base], Align::Left)?;
        }
        p.text(
            "small-label",
            "No power curve in the record",
            [band[0] + 20.0, base + 40.0],
            Align::Left,
        )?;
        return Ok(());
    };
    let peak = format!(
        "{} @ {} rpm",
        power_text(f64::from(cv.peak_w[0])),
        thousands(cv.peak_w[1].round() as i64)
    );
    p.text("accent-small", &peak, [band[0] + 20.0, base], Align::Left)?;
    let tq = format!(
        "{} @ {} rpm",
        torque_text(f64::from(cv.peak_nm[0]), units),
        thousands(cv.peak_nm[1].round() as i64)
    );
    let tq = p.fit("small-label", &tq, band[2] * 0.5 - 20.0)?;
    p.text("small-label", &tq, [band[0] + band[2] - 20.0, base], Align::Right)?;
    // the plot
    let plot = [band[0] + 24.0, base + 24.0, band[2] - 48.0, band[3] - 34.0 - 24.0 - 40.0];
    let (lo, hi) = rpm_span(cv);
    let xs = |rpm: f32| plot[0] + (rpm - lo) / (hi - lo) * plot[2];
    let bottom = plot[1] + plot[3];
    p.rect([plot[0], bottom, plot[2], 2.0], c.gray, None, false, None)?;
    rpm_axis(p, c, plot, (lo, hi))?;
    let top_w = (cv.peak_w[0] * 1.1).max(1.0);
    let top_nm = (cv.peak_nm[0] * 1.1).max(1.0);
    let ys = |v: f32, top: f32| bottom - (v / top).clamp(0.0, 1.0) * plot[3];
    for w in cv.points.windows(2) {
        let (a, b) = (w[0], w[1]);
        segment(p, [xs(a[0]), ys(a[2], top_nm)], [xs(b[0]), ys(b[2], top_nm)], 3.0, c.ink)?;
    }
    for w in cv.points.windows(2) {
        let (a, b) = (w[0], w[1]);
        segment(p, [xs(a[0]), ys(a[1], top_w)], [xs(b[0]), ys(b[1], top_w)], 5.0, c.amber)?;
    }
    // the peak marked on the power line
    let (px, py) = (xs(cv.peak_w[1]), ys(cv.peak_w[0], top_w));
    p.rect([px - 6.0, py - 6.0, 12.0, 12.0], c.white, None, false, None)?;
    Ok(())
}

/// A tick every thousand rpm from `lo` to `hi` along `plot`'s bottom, the number under every other one (every one on
/// a short span).
pub(crate) fn rpm_axis(p: &mut Page<'_>, c: &Colors, plot: [f32; 4], (lo, hi): (f32, f32)) -> Res<()> {
    let every = if hi - lo > 6000.0 { 2 } else { 1 };
    let mut ticks = Vec::new();
    let mut k = (lo / 1000.0) as i32;
    while (k as f32) * 1000.0 <= hi + 0.5 {
        let x = plot[0] + (k as f32 * 1000.0 - lo) / (hi - lo) * plot[2];
        ticks.push((x, (k % every == 0).then(|| thousands(i64::from(k) * 1000))));
        k += 1;
    }
    axis(p, c, plot, &ticks, "rpm")
}

/// The ticks of a graph's bottom axis (x, the number under it if any). The last number carries the unit; every number
/// stays inside the plot, and one that would run into the last is left out.
pub(crate) fn axis(
    p: &mut Page<'_>,
    c: &Colors,
    plot: [f32; 4],
    ticks: &[(f32, Option<String>)],
    unit: &str,
) -> Res<()> {
    const ST: &str = "small-label";
    let (top, y) = (plot[1] + plot[3], plot[1] + plot[3] + 36.0);
    for (x, _) in ticks {
        p.rect([x - 1.0, top, 2.0, 10.0], c.ink, None, false, None)?;
    }
    let mut words: Vec<(f32, String)> = ticks.iter().filter_map(|(x, w)| Some((*x, w.clone()?))).collect();
    if let Some((_, w)) = words.last_mut() {
        *w = format!("{w} {unit}");
    }
    let mut room = f32::INFINITY;
    for (x, word) in words.iter().rev() {
        let w = p.width(ST, word)?;
        let left = word_left(plot, *x, w);
        if left + w <= room {
            p.text(ST, word, [left, y], Align::Left)?;
            // (only the last word is longer than the step)
            room = room.min(left - 12.0);
        }
    }
    Ok(())
}

/// The left edge of a word `w` wide centered at `x`, moved to stay inside the plot.
fn word_left(plot: [f32; 4], x: f32, w: f32) -> f32 {
    (x - w * 0.5).min(plot[0] + plot[2] - w).max(plot[0])
}

/// Whether the starting grid's `n` rows are more than GT2's six (smaller letters, no lines under them), and how far apart they are.
fn grid_rows(n: usize) -> (bool, f32) {
    (n > 6, (600.0 / n.max(1) as f32).min(76.0))
}

fn grid_panel(p: &mut Page<'_>, c: &Colors, s: &Shot, g: &GridShot, outlines: &Outlines) -> Res<()> {
    // the card dimmed under the panel
    p.rect([400.0, 120.0, 1520.0, 960.0], c.black, None, false, Some(0.6))?;
    let r = [520.0, 196.0, 1300.0, 740.0];
    p.rect(r, c.black, None, false, None)?;
    p.rect([r[0], r[1], r[2], 8.0], c.amber, Some(c.red), false, None)?;
    p.frame(r, c.amber, 2.0);
    mark(p, r[0] + 40.0, r[1] + 44.0, 44.0, c.amber)?;
    p.text("page-title", "Starting Grid", [r[0] + 100.0, r[1] + 84.0], Align::Left)?;
    let info = p.fit("small-label", &g.info, 560.0)?;
    p.text("small-label", &info, [r[0] + r[2] - 40.0, r[1] + 84.0], Align::Right)?;
    // the rows
    let lx = r[0] + 40.0;
    let lw = 760.0;
    let (many, step) = grid_rows(g.rows.len());
    let high = step * 64.0 / 76.0;
    for (k, row) in g.rows.iter().enumerate() {
        let y = r[1] + 120.0 + step * k as f32;
        let rr = [lx, y, lw, high];
        if row.you {
            p.rect(rr, c.amber, Some(c.red), false, None)?;
        } else {
            p.rect(rr, c.bar, None, false, Some(0.9))?;
        }
        let st = match (row.you, many) {
            (true, false) => "sub-black",
            (true, true) => "badge",
            (false, false) => "sub-ink",
            (false, true) => "small-label",
        };
        let b = p.mid_line(st, y, high)?;
        p.text(st, &row.place, [lx + 24.0, b], Align::Left)?;
        let name = p.fit(st, &row.name, lw - 350.0)?;
        p.text(st, &name, [lx + 80.0, b], Align::Left)?;
        let ts = if row.you { "badge" } else { "badge-off" };
        p.text(ts, &row.title, [lx + lw - 170.0, b], Align::Right)?;
        p.text(st, &row.value, [lx + lw - 20.0, b], Align::Right)?;
    }
    let mut y = r[1] + 120.0 + step * g.rows.len().max(1) as f32 + 40.0;
    for line in g.lines.iter().filter(|_| !many) {
        for t in wrap(p, "panel-body", line, lw)? {
            p.text("panel-body", &t, [lx, y], Align::Left)?;
            y += 38.0;
        }
        y += 10.0;
    }
    // the course
    let cr = [r[0] + 840.0, r[1] + 120.0, 420.0, 420.0];
    p.rect(cr, c.bar, None, false, Some(0.9))?;
    if let Some(co) = &g.course {
        outline(p, c, &co.id, [cr[0] + 30.0, cr[1] + 20.0, 360.0, 250.0], outlines, c.amber, 3)?;
        let name = p.fit("sub-ink", &co.name, cr[2] - 40.0)?;
        p.text("sub-ink", &name, [cr[0] + cr[2] * 0.5, cr[1] + 318.0], Align::Center)?;
        let line: Vec<&str> = co.facts.iter().take(2).map(|(_, v)| v.as_str()).collect();
        let line = p.fit("small-label", &line.join(" / "), cr[2] - 40.0)?;
        p.text("small-label", &line, [cr[0] + cr[2] * 0.5, cr[1] + 360.0], Align::Center)?;
    }
    // GO
    let gr = [r[0] + 840.0, r[1] + 576.0, 420.0, 112.0];
    p.rect(gr, c.amber, Some(c.red), false, None)?;
    mark(p, gr[0] + 40.0, gr[1] + 30.0, 52.0, c.black)?;
    let b = p.mid_line("page-title", gr[1], gr[3])?;
    p.text("page-title", "GO", [gr[0] + 130.0, b], Align::Left)?;
    if s.focus {
        focus_ring(p, c, gr);
    }
    Ok(())
}

/// `text` in lines of at most `w` design units in style `st`, broken between words (a word wider than `w` cut to fit).
pub(crate) fn wrap(p: &mut Page<'_>, st: &str, text: &str, w: f32) -> Res<Vec<String>> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let next = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
        if cur.is_empty() || p.width(st, &next)? <= w {
            cur = next;
        } else {
            out.push(p.fit(st, &cur, w)?);
            cur = word.to_string();
        }
    }
    if !cur.is_empty() {
        out.push(p.fit(st, &cur, w)?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
