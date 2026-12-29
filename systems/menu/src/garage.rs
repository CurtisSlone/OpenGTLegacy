//! The Garage page: the player's cars, drawn in the content area of the
//! side menu's Garage item (a view page, `"view": "garage"`), the side menu and the top bar lit around it. The
//! Drive page's Garage tile and the side menu's Garage item open it.
//!
//! * **The list**: one row per owned car: its name, maker, year and title of origin, power and weight (the
//!   catalog's facts, in the units the Controls setting names), the current car marked. Up / Down move, LB / RB a
//!   page, A makes the highlighted car the current car (the top bar shows it; free drives and the Arcade's Home
//!   Garage take it), Left or B go to the side menu (the page stays shown).
//! * **Sort and filter** (three buttons above the list): the order (as they came, by name, maker, title, power,
//!   weight), one maker or all, one title or all. Up from the first row reaches them; Left / Right move between
//!   them, A or RB the next value, LB the one before.
//! * **The car panel** on the right shows the highlighted car turning (only that car is loaded, once the highlight
//!   rests on it: the Dealerships' panel), and its facts under it.
//! * **Import cars** (the fourth button) lists the GT2 saves found for import (card or slot files, read only) at any
//!   time: A adds that save's cars to the garage, B goes back to the cars. An empty garage shows that list at once.
//! * **Selling**: X on a car, or the Sell button on its picture, opens the sell sheet ([`Sheet`]): what the car
//!   brings, Sell and Cancel.
//! * The mouse: the row or button under the pointer is highlighted, a click chooses it, the wheel scrolls, a right
//!   click goes back.
//!
//! The state ([`GarageScreen`]) is plain data the game owns and the snapshot copies; the rows are made by the game
//! from its garage and the catalog ([`rows_of`]). Drawing reads the state and never changes it.

use std::path::PathBuf;
use std::sync::Arc;

use engine_core::units::whole_hp;
use engine_render::{Quad2d, Renderer};
use input::{Dir, MenuAction, PointerButton, Source};
use input::prompt::{CIRCLE, CROSS, L1, SQUARE};
use ovol::models::records::spec::Layout as DriveLayout;

use crate::dealers::CarPanel;
use crate::draw::page::{HINT_TOP, Page, view_frame};
use crate::draw::{Assets, View};
use crate::layout::{Align, Layout};
use crate::list::look::{Colors, ROW_LINE_1, ROW_LINE_2, RowText, two_line_row};
use crate::list::{self, Rows, cars_word, inside};
use crate::paint::Trim;
use crate::state::Menu;

mod sell;
pub use sell::{Quote, Sheet};

type Res<T> = Result<T, String>;

/// The view name of the Garage page (and the screen name its tile and side menu item ask for).
pub const SCREEN: &str = "garage";

/// The Import cars button's place in the row of buttons.
const IMPORT_CHIP: usize = 3;

/// Where things are, design units (1920 x 1080). The text is GT2's fonts at 2 units per
/// texel, so the rows, buttons, panel and hint bar are sized for it.
mod at {
    pub use crate::list::at::{BOTTOM, HINTS_RIGHT, ROW_H, ROW_STEP, ROW_W, TITLE_Y, X};
    pub const INFO_Y: f32 = 248.0;
    /// The sort and filter buttons and Import cars (a row of their own over the list and the panel).
    pub const CHIP_Y: f32 = 270.0;
    pub const CHIP_H: f32 = 56.0;
    pub const CHIP_W: [f32; 4] = [330.0, 430.0, 230.0, 260.0];
    pub const CHIP_GAP: f32 = 8.0;
    /// The list: two lines a row (the name; maker, year, title and the figures).
    pub const TOP: f32 = 344.0;
    /// The import offers' rows (no car panel beside them).
    pub const OFFER_W: f32 = 1100.0;
    /// The car panel, level with the list.
    pub const PANEL: [f32; 4] = crate::list::at::panel(TOP);
    /// The hint bar's least width.
    pub const HINTS_MIN_W: f32 = 730.0;
}

/// The list's rows: the owned cars beside the car panel.
const ROWS: Rows = Rows {
    x: at::X,
    top: at::TOP,
    bottom: at::BOTTOM,
    w: at::ROW_W,
    h: at::ROW_H,
    step: at::ROW_STEP,
};

/// One owned car as the page shows it (the game's garage order).
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: String,
    /// The OVol root the car is in (None: not installed).
    pub root: Option<PathBuf>,
    /// `gt1` .. `gt4`, `gtl`; the id's prefix when not installed.
    pub title: String,
    pub name: String,
    /// The maker id and its name.
    pub maker: Option<String>,
    pub maker_name: String,
    pub year: Option<u16>,
    /// Its power with its parts on (the game works it out, as GT Auto); the rated power when it cannot be.
    pub power_w: Option<f64>,
    pub mass_kg: Option<f64>,
    pub layout: Option<DriveLayout>,
    /// The body it runs when not its own (a name).
    pub body: Option<String>,
    /// That body's content ID, when it is installed: the car's picture is the body's, and its color is one of the
    /// body's paints.
    pub body_id: Option<String>,
    /// Tuned: a set-up of its own (GT2's) or parts owned.
    pub parts_owned: u32,
    pub tuned: bool,
    /// Its color, the garage's number ([`crate::paint`]; None: as installed).
    pub color: Option<u32>,
    /// Its wheels, the first word of its set-up (None: a car with none of its own).
    pub wheel: Option<u32>,
    /// Its price new (`catalog::sale::worth`), and the meters driven when known (the game's, as the color).
    pub price: Option<u32>,
    pub mileage_m: Option<u64>,
}

impl Row {
    /// Its color and its wheels.
    pub fn trim(&self) -> Trim {
        Trim { color: self.color, wheel: self.wheel }
    }

    /// The car model that shows it: the body it runs (a racing modification's), else its own.
    pub fn shown_id(&self) -> &str {
        self.body_id.as_deref().unwrap_or(&self.id)
    }
}

/// One GT2 save offered for import, or a file that cannot be (`refused`: why).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportRow {
    pub name: String,
    pub cars: usize,
    pub credits: Option<i64>,
    pub refused: Option<String>,
}

/// The order of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    /// As they came into the garage.
    Order,
    Name,
    Maker,
    Title,
    Power,
    Weight,
}

const SORTS: [Sort; 6] = [Sort::Order, Sort::Name, Sort::Maker, Sort::Title, Sort::Power, Sort::Weight];

impl Sort {
    fn label(self) -> &'static str {
        match self {
            Sort::Order => "As bought",
            Sort::Name => "Name",
            Sort::Maker => "Maker",
            Sort::Title => "Title",
            Sort::Power => "Power",
            Sort::Weight => "Weight",
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Sort::Order => "order",
            Sort::Name => "name",
            Sort::Maker => "maker",
            Sort::Title => "title",
            Sort::Power => "power",
            Sort::Weight => "weight",
        }
    }
}

/// Where the focus is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    /// A button (0 sort, 1 maker, 2 title, 3 Import cars).
    Chip(usize),
    /// The list (its rows, or the import offers).
    List,
}

/// What the pointer is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Chip(usize),
    /// A list row on screen (a position in the shown list).
    Row(usize),
    /// The Sell button on the car's picture; the sell sheet's Sell (true) and Cancel.
    Sell,
    Answer(bool),
}

/// What an action did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Stay,
    /// Out of the page to the side menu (Left, B; the page stays shown).
    Leave,
    /// Make garage car `k` the current car.
    Current(usize),
    /// Import offer `k`.
    Import(usize),
    /// What does garage car `k` bring? The game answers with [`GarageScreen::ask_sell`], or a note why it cannot.
    AskSell(usize),
    /// Sell garage car `k`.
    Sell(usize),
}

/// Units the numbers are shown in. Power is in hp in both.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Units {
    /// lbs. and miles (the US game's).
    #[default]
    Us,
    /// kg and km.
    Metric,
}

/// The page's state.
#[derive(Clone)]
pub struct GarageScreen {
    rows: Arc<Vec<Row>>,
    current: Option<usize>,
    imports: Arc<Vec<ImportRow>>,
    /// The import offers are shown over the garage's cars (the Import cars button).
    importing: bool,
    /// The sell sheet, when it is up.
    sheet: Option<Sheet>,
    /// Where the player puts GT2 saves to import (shown when there are no offers).
    pub import_hint: String,
    pub units: Units,
    /// The focus is in the page (else it is shown with the focus on the side menu).
    open: bool,
    pub sort: Sort,
    /// Only this maker's cars (a maker id; "" the cars with none).
    pub maker: Option<String>,
    /// Only this title's cars.
    pub title: Option<String>,
    pub focus: Focus,
    /// The selected position in the shown list (or the import offers), and the first one on screen.
    pub sel: usize,
    top: usize,
    /// The car the panel shows (a garage index): the highlighted one, loaded once the highlight rests on it.
    pub wanted: Option<usize>,
    pub wanted_since: f64,
    pointer: Option<(f32, f32)>,
    pointer_active: bool,
    hover: Option<Hit>,
    wheel: f32,
}

impl Default for GarageScreen {
    fn default() -> Self {
        GarageScreen::new()
    }
}

impl GarageScreen {
    pub fn new() -> GarageScreen {
        GarageScreen {
            rows: Arc::new(Vec::new()),
            current: None,
            imports: Arc::new(Vec::new()),
            importing: false,
            sheet: None,
            import_hint: String::new(),
            units: Units::Us,
            open: false,
            sort: Sort::Order,
            maker: None,
            title: None,
            focus: Focus::List,
            sel: 0,
            top: 0,
            wanted: None,
            wanted_since: 0.0,
            pointer: None,
            pointer_active: false,
            hover: None,
            wheel: 0.0,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub fn current(&self) -> Option<usize> {
        self.current
    }

    /// The garage changed (its rows, in garage order, and the current car): the filters kept where they still
    /// show a car, the highlight on the current car.
    pub fn set_rows(&mut self, rows: Vec<Row>, current: Option<usize>) {
        self.rows = Arc::new(rows);
        self.current = current;
        self.importing = false;
        self.sheet = None;
        if self.maker.as_ref().is_some_and(|m| !self.makers().contains(m)) {
            self.maker = None;
        }
        if self.title.as_ref().is_some_and(|t| !self.titles().contains(t)) {
            self.title = None;
        }
        self.highlight_current();
    }

    /// The current car changed.
    pub fn set_current(&mut self, current: Option<usize>) {
        self.current = current;
    }

    /// The import offers; the highlight stays on its file when that is still there.
    pub fn set_imports(&mut self, imports: Vec<ImportRow>) {
        let on = self.imports.get(self.sel).filter(|_| self.offers()).map(|i| i.name.clone());
        self.imports = Arc::new(imports);
        if self.offers() {
            let k = on.and_then(|n| self.imports.iter().position(|i| i.name == n));
            self.select(k.unwrap_or(self.sel));
        }
    }

    pub fn imports(&self) -> &[ImportRow] {
        &self.imports
    }

    /// The focus into the page (at the list, on the current car).
    pub fn open(&mut self, now: f64) {
        self.open = true;
        self.importing = false;
        self.focus = Focus::List;
        self.highlight_current();
        self.wanted_since = now;
        crate::log(&format!("screen Garage open: {} cars", self.rows.len()));
    }

    /// The focus out of the page (to the side menu; the page stays shown).
    pub fn close(&mut self) {
        self.open = false;
        self.sheet = None;
        if self.importing {
            self.back_to_cars();
        }
        self.hover = None;
    }

    /// The player looks at the import offers.
    pub fn shows_offers(&self) -> bool {
        self.open && self.offers()
    }

    /// The import offers are the list: the garage is empty, or the Import cars button was chosen.
    fn offers(&self) -> bool {
        self.rows.is_empty() || self.importing
    }

    /// The import offers instead of the cars (the Import cars button).
    fn show_imports(&mut self) {
        self.importing = true;
        self.focus = Focus::List;
        self.top = 0;
        self.select(0);
    }

    /// The cars again, the focus on the button that left them.
    fn back_to_cars(&mut self) {
        self.importing = false;
        self.focus = Focus::Chip(IMPORT_CHIP);
        self.top = 0;
        self.highlight_current();
    }

    fn highlight_current(&mut self) {
        let shown = self.shown();
        let k = self
            .current
            .and_then(|c| shown.iter().position(|&i| i == c))
            .unwrap_or(0);
        self.select(k);
        self.follow();
    }

    /// Where the page is, as text (the game's state dump).
    pub fn place(&self) -> String {
        format!(
            "open {} rows {} imports {} current {:?} sort {} maker {:?} title {:?} focus {:?} sel {} top {} wanted {:?} \
             pointer {:?} active {} hover {:?} wheel {}",
            self.open,
            self.rows.len(),
            self.imports.len(),
            self.current,
            self.sort.word(),
            self.maker,
            self.title,
            self.focus,
            self.sel,
            self.top,
            self.wanted,
            self.pointer,
            self.pointer_active,
            self.hover,
            self.wheel
        ) + if self.importing { " importing" } else { "" }
            + &self.sheet.as_ref().map_or(String::new(), |s| format!(" sell {:?}", s))
    }

    /// The makers of the garage's cars (ids; "" for none), by name.
    pub fn makers(&self) -> Vec<String> {
        let mut v: Vec<(String, String)> = self
            .rows
            .iter()
            .map(|r| (r.maker_name.to_lowercase(), r.maker.clone().unwrap_or_default()))
            .collect();
        v.sort();
        v.dedup_by(|a, b| a.1 == b.1);
        v.into_iter().map(|(_, id)| id).collect()
    }

    /// The titles of the garage's cars, GT1 to GT4 first.
    pub fn titles(&self) -> Vec<String> {
        let mut v: Vec<String> = self.rows.iter().map(|r| r.title.clone()).collect();
        v.sort_by(|a, b| crate::dealers::data::title_rank(a).cmp(&crate::dealers::data::title_rank(b)));
        v.dedup();
        v
    }

    fn maker_label(&self, id: &str) -> String {
        if id.is_empty() {
            return "No maker".into();
        }
        self.rows
            .iter()
            .find(|r| r.maker.as_deref() == Some(id))
            .map_or_else(|| id.to_string(), |r| r.maker_name.clone())
    }

    /// The garage indices shown: the filters, then the order.
    pub fn shown(&self) -> Vec<usize> {
        let rows = &self.rows;
        let mut v: Vec<usize> = (0..rows.len())
            .filter(|&i| {
                let r = &rows[i];
                self.maker.as_ref().is_none_or(|m| r.maker.clone().unwrap_or_default() == *m)
                    && self.title.as_ref().is_none_or(|t| r.title == *t)
            })
            .collect();
        let name = |i: usize| rows[i].name.to_lowercase();
        match self.sort {
            Sort::Order => {}
            Sort::Name => v.sort_by_key(|&i| (name(i), i)),
            Sort::Maker => v.sort_by_key(|&i| (rows[i].maker_name.to_lowercase(), name(i), i)),
            Sort::Title => v.sort_by_key(|&i| (crate::dealers::data::title_rank(&rows[i].title).0, name(i), i)),
            // most first; unknown last
            Sort::Power => v.sort_by(|&a, &b| {
                let k = |i: usize| rows[i].power_w.unwrap_or(-1.0);
                k(b).total_cmp(&k(a)).then(a.cmp(&b))
            }),
            Sort::Weight => v.sort_by(|&a, &b| {
                let k = |i: usize| rows[i].mass_kg.unwrap_or(f64::MAX);
                k(a).total_cmp(&k(b)).then(a.cmp(&b))
            }),
        }
        v
    }

    /// The list's length: the cars shown, or the import offers.
    fn len(&self) -> usize {
        if self.offers() {
            self.imports.len()
        } else {
            self.shown().len()
        }
    }

    fn select(&mut self, k: usize) {
        let n = self.len();
        self.sel = k.min(n.saturating_sub(1));
        self.top = list::keep(self.top, self.sel, n, ROWS.vis());
    }

    /// The highlighted car (a garage index).
    pub fn selected_car(&self) -> Option<usize> {
        if self.offers() {
            return None;
        }
        self.shown().get(self.sel).copied()
    }

    /// The panel follows the highlight.
    fn follow(&mut self) {
        self.wanted = self.selected_car();
    }

    fn chip_rects() -> [[f32; 4]; 4] {
        let mut x = at::X;
        let mut out = [[0.0; 4]; 4];
        for (k, w) in at::CHIP_W.iter().enumerate() {
            out[k] = [x, at::CHIP_Y, *w, at::CHIP_H];
            x += w + at::CHIP_GAP;
        }
        out
    }

    fn row_rects(&self) -> Vec<(usize, [f32; 4])> {
        let w = if self.offers() { at::OFFER_W } else { at::ROW_W };
        Rows { w, ..ROWS }.rects(self.top, self.len())
    }

    pub fn hit(&self, p: (f32, f32)) -> Option<Hit> {
        let sell = self.sell_hit(p);
        if sell.is_some() || self.sheet.is_some() {
            return sell;
        }
        if !self.offers()
            && let Some(k) = Self::chip_rects().iter().position(|r| inside(*r, p))
        {
            return Some(Hit::Chip(k));
        }
        self.row_rects().into_iter().find(|(_, r)| inside(*r, p)).map(|(i, _)| Hit::Row(i))
    }

    /// Button `k` chosen: Import cars opens its list, the others turn to their next value.
    fn press_chip(&mut self, k: usize) {
        if k == IMPORT_CHIP {
            self.show_imports();
        } else {
            self.turn_chip(k, 1);
        }
    }

    /// Chip `k`'s value one step on (`step` 1) or back (-1): the sort, the maker filter, the title filter.
    fn turn_chip(&mut self, k: usize, step: i32) {
        let car = self.selected_car();
        fn next<T: Clone + PartialEq>(all: &[Option<T>], cur: &Option<T>, step: i32) -> Option<T> {
            let at = all.iter().position(|x| x == cur).unwrap_or(0) as i32;
            all[(at + step).rem_euclid(all.len() as i32) as usize].clone()
        }
        match k {
            0 => {
                let at = SORTS.iter().position(|s| *s == self.sort).unwrap_or(0) as i32;
                self.sort = SORTS[(at + step).rem_euclid(SORTS.len() as i32) as usize];
            }
            1 => {
                let all: Vec<Option<String>> = std::iter::once(None).chain(self.makers().into_iter().map(Some)).collect();
                self.maker = next(&all, &self.maker, step);
            }
            2 => {
                let all: Vec<Option<String>> = std::iter::once(None).chain(self.titles().into_iter().map(Some)).collect();
                self.title = next(&all, &self.title, step);
            }
            // Import cars has no values
            _ => return,
        }
        // the highlight stays on its car while it is shown
        let shown = self.shown();
        let k = car.and_then(|c| shown.iter().position(|&i| i == c)).unwrap_or(0);
        self.top = 0;
        self.select(k);
    }

    /// A choice on the list's row `i`.
    fn choose_row(&mut self, i: usize) -> Outcome {
        self.select(i);
        if self.offers() {
            return if i < self.imports.len() {
                Outcome::Import(i)
            } else {
                Outcome::Stay
            };
        }
        match self.selected_car() {
            Some(c) => Outcome::Current(c),
            None => Outcome::Stay,
        }
    }

    /// One action from `source` at `now` (pointer positions in design units).
    pub fn apply(&mut self, a: MenuAction, source: Source, now: f64) -> Outcome {
        let before = self.wanted;
        let out = self.apply_inner(a, source);
        self.follow();
        if self.wanted != before {
            self.wanted_since = now;
        }
        out
    }

    fn apply_inner(&mut self, a: MenuAction, source: Source) -> Outcome {
        match a {
            MenuAction::PointerMove { x, y } => {
                self.pointer = Some((x, y));
                self.pointer_active = true;
                self.hover = self.hit((x, y));
                if let Some(Hit::Row(i)) = self.hover {
                    self.focus = Focus::List;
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
        if self.sheet.is_some() {
            return self.sheet_action(a);
        }
        let vis = ROWS.vis();
        let has_chips = !self.offers();
        match (self.focus, a) {
            (_, MenuAction::Back | MenuAction::PointerPress(PointerButton::Secondary)) | (Focus::List, MenuAction::Move(Dir::Left))
                if self.importing =>
            {
                self.back_to_cars();
                self.hover = self.pointer.and_then(|p| self.hit(p));
            }
            (_, MenuAction::Back | MenuAction::PointerPress(PointerButton::Secondary)) => return Outcome::Leave,
            (_, MenuAction::PointerPress(PointerButton::Primary)) => match self.pointer.and_then(|p| self.hit(p)) {
                Some(Hit::Chip(k)) => {
                    self.focus = Focus::Chip(k);
                    self.press_chip(k);
                }
                Some(Hit::Row(i)) => {
                    self.focus = Focus::List;
                    return self.choose_row(i);
                }
                Some(Hit::Sell) => return self.sellable().map_or(Outcome::Stay, Outcome::AskSell),
                Some(Hit::Answer(_)) | None => {}
            },
            (_, MenuAction::PointerWheel(lines)) => {
                self.wheel += lines;
                let whole = self.wheel.trunc();
                self.wheel -= whole;
                self.top = list::wheel(self.top, whole as i32 * 3, self.len(), vis);
                self.hover = self.pointer.and_then(|p| self.hit(p));
            }
            (Focus::List, MenuAction::Move(Dir::Up)) => {
                if self.sel == 0 {
                    if has_chips {
                        self.focus = Focus::Chip(0);
                    }
                } else {
                    self.select(self.sel - 1);
                }
            }
            (Focus::List, MenuAction::Move(Dir::Down)) => self.select(self.sel + 1),
            (Focus::List, MenuAction::Move(Dir::Left)) => return Outcome::Leave,
            (Focus::List, MenuAction::Move(Dir::Right)) => {}
            (Focus::List, MenuAction::PagePrev) => self.select(self.sel.saturating_sub(vis)),
            (Focus::List, MenuAction::PageNext) => self.select(self.sel + vis),
            (Focus::List, MenuAction::Select | MenuAction::Start) => return self.choose_row(self.sel),
            (Focus::Chip(_), MenuAction::Move(Dir::Down)) => self.focus = Focus::List,
            (Focus::Chip(_), MenuAction::Move(Dir::Up)) => {}
            (Focus::Chip(0), MenuAction::Move(Dir::Left)) => return Outcome::Leave,
            (Focus::Chip(k), MenuAction::Move(Dir::Left)) => self.focus = Focus::Chip(k - 1),
            (Focus::Chip(k), MenuAction::Move(Dir::Right)) => self.focus = Focus::Chip((k + 1).min(IMPORT_CHIP)),
            (Focus::Chip(k), MenuAction::Select | MenuAction::Start) => self.press_chip(k),
            (Focus::Chip(k), MenuAction::PageNext) => self.turn_chip(k, 1),
            (Focus::Chip(k), MenuAction::PagePrev) => self.turn_chip(k, -1),
            (_, MenuAction::PointerMove { .. } | MenuAction::PointerLeft | MenuAction::PointerRelease) => {}
            (Focus::List, MenuAction::ButtonX) => return self.sellable().map_or(Outcome::Stay, Outcome::AskSell),
            (_, MenuAction::ButtonX | MenuAction::ButtonY) => {}
        }
        Outcome::Stay
    }

    /// A headless script step: `car ID` highlights that car (the filters cleared when they hide it), `current ID`
    /// makes it the current car, `sort WORD` (order, name, maker, title, power, weight), `maker ID|all`, `title
    /// T|all`, `import K` (offer K), `sell ID` (asks, then sells: the sheet is not shown).
    pub fn script(&mut self, step: &str, now: f64) -> Res<Outcome> {
        let (verb, arg) = step.trim().split_once(' ').ok_or("garage: car ID | current ID | sort W | maker M | title T | import K | sell ID")?;
        let before = self.wanted;
        // the other steps are about the cars
        self.importing &= verb == "import";
        self.sheet = None;
        let car = |s: &Self| {
            s.rows
                .iter()
                .position(|r| r.id == arg)
                .ok_or_else(|| format!("garage: no car {arg} in the garage"))
        };
        let out = match verb {
            "car" | "current" | "sell" => {
                let c = car(self)?;
                if !self.shown().contains(&c) {
                    self.maker = None;
                    self.title = None;
                }
                let k = self.shown().iter().position(|&i| i == c).unwrap_or(0);
                self.focus = Focus::List;
                self.select(k);
                match verb {
                    "current" => Outcome::Current(c),
                    "sell" => Outcome::Sell(c),
                    _ => Outcome::Stay,
                }
            }
            "sort" => {
                self.sort = *SORTS
                    .iter()
                    .find(|s| s.word() == arg)
                    .ok_or_else(|| format!("garage: sort {arg:?}"))?;
                self.select(0);
                Outcome::Stay
            }
            "maker" => {
                self.maker = (arg != "all").then(|| arg.to_string());
                self.top = 0;
                self.select(0);
                Outcome::Stay
            }
            "title" => {
                self.title = (arg != "all").then(|| arg.to_string());
                self.top = 0;
                self.select(0);
                Outcome::Stay
            }
            "import" => {
                let k: usize = arg.parse().map_err(|_| format!("garage: import {arg:?}"))?;
                if k >= self.imports.len() {
                    return Err(format!("garage: no import offer {k}"));
                }
                Outcome::Import(k)
            }
            o => return Err(format!("garage: no step {o:?}")),
        };
        self.follow();
        if self.wanted != before {
            self.wanted_since = now;
        }
        Ok(out)
    }

    fn cursor(&self) -> Option<((f32, f32), bool)> {
        list::cursor(self.pointer_active && self.open, self.pointer, self.hover.is_some())
    }

    /// The page's frame in target pixels: the menu (side menu, top bar) at `now`, then the page in its content
    /// area. `roots`: the installed content opened by the draw side (the panel's car is read from its root).
    #[allow(clippy::too_many_arguments)]
    pub fn frame(
        &self,
        panel: &mut CarPanel,
        roots: &[(PathBuf, Arc<ovol::io::Ovol>)],
        r: &mut dyn Renderer,
        a: &mut Assets,
        l: &Layout,
        m: &Menu,
        now: f64,
        view: &View,
    ) -> Res<Vec<Quad2d>> {
        if let Some(k) = self.wanted
            && let Some(row) = self.rows.get(k)
        {
            let ovol = row
                .root
                .as_ref()
                .and_then(|p| roots.iter().find(|(q, _)| q == p))
                .map(|(_, o)| &**o);
            panel.load_car(row.shown_id(), &row.title, row.trim(), ovol, self.wanted_since, r, a, l, now)?;
        }
        panel.render(r, l, now)?;
        view_frame(r, a, l, m, self.open, now, view, self.cursor(), |p| self.draw(p, panel))
    }

    fn draw(&self, p: &mut Page<'_>, panel: &CarPanel) -> Res<()> {
        let c = Colors::of(p);
        p.text("page-title", "Garage", [at::X, at::TITLE_Y], Align::Left)?;
        if self.offers() {
            return self.draw_offers(p, &c);
        }
        let shown = self.shown();
        let cur = self
            .current
            .and_then(|k| self.rows.get(k))
            .map_or("no current car".to_string(), |r| format!("current car: {}", r.name));
        let info = if shown.len() == self.rows.len() {
            format!("{}, {cur}", cars_word(self.rows.len()))
        } else {
            format!("{} of {}, {cur}", shown.len(), cars_word(self.rows.len()))
        };
        let info = p.fit("sub", &info, 1380.0)?;
        p.text("sub", &info, [at::X, at::INFO_Y], Align::Left)?;
        // the sort and filter buttons
        let values = [
            format!("Sort: {}", self.sort.label()),
            format!(
                "Maker: {}",
                self.maker.as_deref().map_or("All".to_string(), |m| self.maker_label(m))
            ),
            format!(
                "Title: {}",
                self.title.as_deref().map_or("All".to_string(), |t| t.to_ascii_uppercase())
            ),
            "Import cars".to_string(),
        ];
        for (k, rect) in Self::chip_rects().iter().enumerate() {
            let on = self.open && self.focus == Focus::Chip(k);
            let over = self.cursor().is_some() && self.hover == Some(Hit::Chip(k));
            if on {
                p.rect(*rect, c.amber, Some(c.deep), false, None)?;
            } else {
                p.rect(*rect, c.bar, None, false, Some(0.9))?;
            }
            p.frame(*rect, if over { c.red } else { c.amber }, 2.0);
            let st = if on { "sub-black" } else { "sub-ink" };
            let t = p.fit(st, &values[k], rect[2] - 32.0)?;
            let y = p.mid_line(st, rect[1], rect[3])?;
            p.text(st, &t, [rect[0] + 16.0, y], Align::Left)?;
        }
        if let Some(s) = &self.sheet {
            self.draw_sheet(p, &c, s)?;
            self.draw_panel(p, &c, panel)?;
            let hints = [("Left / Right", "Button"), (CROSS, "Choose"), (CIRCLE, "Cancel")];
            return p.hint_bar(&hints, at::HINTS_RIGHT, HINT_TOP, at::HINTS_MIN_W);
        }
        // the rows
        let sel_row = self.open && self.focus == Focus::List;
        for (i, rect) in self.row_rects() {
            let k = shown[i];
            let row = &self.rows[k];
            let on = i == self.sel;
            let mut sub = vec![row.maker_name.clone()];
            if let Some(yr) = row.year {
                sub.push(yr.to_string());
            }
            sub.push(row.title.to_ascii_uppercase());
            if row.root.is_none() {
                sub.push("not installed".into());
            }
            let current = Some(k) == self.current;
            let text = RowText {
                name: &row.name,
                top_right: if current { "CURRENT" } else { "" },
                sub: &sub.join(" / "),
                bottom_right: &self.figures(row),
            };
            two_line_row(p, rect, &text, on, on && sel_row, current)?;
        }
        if shown.is_empty() {
            p.text(
                "panel-body",
                "No car matches the filters.",
                [at::X, at::TOP + 40.0],
                Align::Left,
            )?;
        }
        ROWS.scrollbar(p, at::X + at::ROW_W + 8.0, self.top, shown.len())?;
        self.draw_panel(p, &c, panel)?;
        self.draw_sell_button(p, &c)?;
        p.hint_bar(&self.hints(), at::HINTS_RIGHT, HINT_TOP, at::HINTS_MIN_W)
    }

    /// The hint bar's buttons for where the focus is. Up on the list moves the highlight, except on the first row,
    /// where it goes up to the sort and filter buttons: the bar names that only there.
    fn hints(&self) -> Vec<(&'static str, &'static str)> {
        match self.focus {
            Focus::Chip(IMPORT_CHIP) => vec![
                ("Left / Right", "Button"),
                (CROSS, "Import cars"),
                ("Down", "Cars"),
                (CIRCLE, "Back"),
            ],
            Focus::Chip(_) => vec![
                ("Left / Right", "Button"),
                ("[cross] / [r1]", "Next"),
                (L1, "Previous"),
                ("Down", "Cars"),
                (CIRCLE, "Back"),
            ],
            Focus::List if self.sel == 0 && self.shown().len() > 1 => vec![
                ("Down", "Car"),
                ("Up", "Sort and filter"),
                (CROSS, "Make current"),
                (SQUARE, "Sell"),
                (CIRCLE, "Back"),
            ],
            Focus::List if self.sel == 0 => {
                vec![
                    ("Up", "Sort and filter"),
                    (CROSS, "Make current"),
                    (SQUARE, "Sell"),
                    (CIRCLE, "Back"),
                ]
            }
            Focus::List => vec![("Up / Down", "Car"), (CROSS, "Make current"), (SQUARE, "Sell"), (CIRCLE, "Back")],
        }
    }

    /// `276 hp  3,395 lbs.` (or kg).
    fn figures(&self, row: &Row) -> String {
        let mut v = Vec::new();
        if let Some(w) = row.power_w {
            v.push(power_text(w));
        }
        if let Some(m) = row.mass_kg {
            v.push(mass_text(m, self.units));
        }
        v.join("  ")
    }

    /// The import offers (an empty garage, or the Import cars button).
    fn draw_offers(&self, p: &mut Page<'_>, c: &Colors) -> Res<()> {
        let info = if self.rows.is_empty() {
            "Your garage is empty."
        } else {
            "A save's cars are added to your garage."
        };
        p.text("sub", info, [at::X, at::INFO_Y], Align::Left)?;
        if self.imports.is_empty() {
            let lines = [
                "No Gran Turismo 2 save was found to import.".to_string(),
                format!("Put a copy of your memory card into {}.", self.import_hint),
                "It shows here a moment later: .mcr, .mcd, .gme, .vmp, .mcs and others.".to_string(),
                "The file is only read, never changed.".to_string(),
            ];
            for (k, l) in lines.iter().enumerate() {
                let t = p.fit("panel-body", l, 1380.0)?;
                p.text("panel-body", &t, [at::X, at::TOP + 40.0 + 44.0 * k as f32], Align::Left)?;
            }
            if self.importing {
                return p.hint_bar(&[(CIRCLE, "Cars")], at::HINTS_RIGHT, HINT_TOP, at::HINTS_MIN_W);
            }
            return Ok(());
        }
        p.text(
            "panel-body",
            &match self.import_hint.as_str() {
                "" => "Gran Turismo 2 saves. They are only read, never changed.".to_string(),
                h => format!("Gran Turismo 2 saves in {h}. They are only read, never changed."),
            },
            [at::X, at::TOP - 30.0],
            Align::Left,
        )?;
        let sel_row = self.open && self.focus == Focus::List;
        for (i, rect) in self.row_rects() {
            let im = &self.imports[i];
            let on = i == self.sel && sel_row;
            let [x, y, w, _] = rect;
            if on {
                p.rect(rect, c.amber, Some(c.deep), false, None)?;
            } else {
                p.rect(rect, c.bar, None, false, Some(0.85))?;
            }
            let st = if on { "sub-black" } else { "sub-ink" };
            let t = p.fit(st, &im.name, w - 48.0)?;
            p.text(st, &t, [x + 24.0, y + ROW_LINE_1], Align::Left)?;
            let mut sub = match &im.refused {
                Some(why) => format!("Cannot be used: {why}"),
                None => cars_word(im.cars),
            };
            if let Some(cr) = im.credits {
                sub.push_str(&format!("  /  {} Cr. in GT2 (cars only are imported)", thousands(cr)));
            }
            let st = if on { "badge" } else { "small-label" };
            let sub = p.fit(st, &sub, w - 48.0)?;
            p.text(st, &sub, [x + 24.0, y + ROW_LINE_2], Align::Left)?;
        }
        p.hint_bar(
            &[("Up / Down", "Save"), (CROSS, "Import"), (CIRCLE, if self.importing { "Cars" } else { "Back" })],
            at::HINTS_RIGHT,
            HINT_TOP,
            at::HINTS_MIN_W,
        )
    }

    /// The car panel: the highlighted car turning, its facts under it.
    fn draw_panel(&self, p: &mut Page<'_>, c: &Colors, panel: &CarPanel) -> Res<()> {
        let r = at::PANEL;
        p.rect(r, c.black, None, false, Some(0.85))?;
        let want = self.wanted.and_then(|k| self.rows.get(k));
        let idle = if want.is_some_and(|w| w.root.is_none()) {
            "This car is not installed"
        } else if want.is_some() {
            "Loading..."
        } else {
            ""
        };
        panel.draw(p, r, want.map(|w| w.id.as_str()), idle)?;
        p.frame(r, c.amber, 2.0);
        let Some(row) = want else {
            return Ok(());
        };
        let x = r[0];
        let mut y = r[1] + r[3] + 46.0;
        let name = p.fit_car("panel-title", &row.name, &row.maker_name, r[2])?;
        p.text("panel-title", &name, [x, y], Align::Left)?;
        y += 46.0;
        let mut facts = vec![row.maker_name.clone()];
        if let Some(yr) = row.year {
            facts.push(yr.to_string());
        }
        facts.push(format!("From {}", row.title.to_ascii_uppercase()));
        let t = p.fit("panel-body", &facts.join("    "), r[2])?;
        p.text("panel-body", &t, [x, y], Align::Left)?;
        y += 42.0;
        let mut spec = Vec::new();
        if let Some(w) = row.power_w {
            spec.push(power_text(w));
        }
        if let Some(m) = row.mass_kg {
            spec.push(mass_text(m, self.units));
        }
        if let Some(l) = row.layout {
            spec.push(layout_word(l).to_string());
        }
        if !spec.is_empty() {
            let t = p.fit("panel-body", &spec.join("    "), r[2])?;
            p.text("panel-body", &t, [x, y], Align::Left)?;
            y += 38.0;
        }
        let mut tune = vec![if row.tuned { "Own set-up".to_string() } else { "Stock set-up".to_string() }];
        if let Some(m) = row.mileage_m {
            tune.push(distance_text(m, self.units));
        }
        if row.parts_owned > 0 {
            tune.push(format!("{} parts owned", row.parts_owned));
        }
        if let Some(b) = &row.body {
            tune.push(format!("Body: {b}"));
        }
        // (the content ID is not shown: it is the dump's and the log's, not the player's)
        let t = p.fit("small-label", &tune.join("    "), r[2])?;
        p.text("small-label", &t, [x, y], Align::Left)?;
        Ok(())
    }
}

/// Power as shown: `w` watts in whole hp.
pub fn power_text(w: f64) -> String {
    format!("{} hp", thousands(whole_hp(w)))
}

/// Weight as shown: lbs. (US) or kg.
pub fn mass_text(kg: f64, u: Units) -> String {
    match u {
        Units::Us => format!("{} lbs.", thousands_f(kg * 2.204_62)),
        Units::Metric => format!("{} kg", thousands_f(kg)),
    }
}

/// A distance driven as shown: whole miles (US) or km.
pub fn distance_text(m: u64, u: Units) -> String {
    let n = |x: u64| thousands(i64::try_from(x).unwrap_or(i64::MAX));
    match u {
        Units::Us => format!("{} mi", n((u128::from(m) * 1000 / 1_609_344) as u64)),
        Units::Metric => format!("{} km", n(m / 1000)),
    }
}

/// The drive layout's word.
pub fn layout_word(l: DriveLayout) -> &'static str {
    match l {
        DriveLayout::Ff => "FF",
        DriveLayout::Fr => "FR",
        DriveLayout::Mr => "MR",
        DriveLayout::Rr => "RR",
        DriveLayout::Awd => "4WD",
    }
}

fn thousands_f(n: f64) -> String {
    thousands(n.round().max(0.0) as i64)
}

/// `1234567` -> `1,234,567`.
pub fn thousands(n: i64) -> String {
    let s = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    if n < 0 { format!("-{out}") } else { out }
}

/// The rows of the owned cars `cars` (content ID, its body's ID when another, set-up held, parts owned), read from
/// the catalogs of `roots` (only those cars' lines; each car's name, maker, year, title, power, weight, layout).
/// A car not installed gets a row named by its ID.
pub fn rows_of(roots: &[PathBuf], cars: &[(String, Option<String>, bool, u64)]) -> Vec<Row> {
    if cars.is_empty() {
        return Vec::new();
    }
    let opened = content_library::open_roots(roots, engine_ui::log);
    let want: std::collections::HashSet<&str> = cars
        .iter()
        .flat_map(|(id, body, _, _)| std::iter::once(id.as_str()).chain(body.as_deref()))
        .collect();
    let r: Vec<catalog::Root<'_>> = opened
        .iter()
        .map(|r| catalog::Root {
            path: &r.path,
            ovol: &r.ovol,
        })
        .collect();
    let inst = catalog::cars::Installed::read_where(&r, |id| want.contains(id));
    let entry = |id: &str| inst.cars.iter().find(|e| e.id == id);
    cars.iter()
        .map(|(id, body, tuned, parts)| {
            let e = entry(id);
            let maker = e.and_then(|e| e.description.maker.clone()).filter(|m| !m.trim().is_empty());
            Row {
                id: id.clone(),
                root: e.and_then(|e| opened.get(e.root)).map(|r| r.path.clone()),
                title: e.map_or_else(
                    || id.split('-').next().unwrap_or("").to_string(),
                    |e| e.title.clone(),
                ),
                name: e.map_or_else(|| id.clone(), catalog::cars::Installed::car_label),
                maker_name: maker.as_deref().map_or_else(|| "No maker".to_string(), |m| inst.maker_name(m)),
                maker,
                year: e.and_then(|e| e.description.year),
                power_w: e.and_then(|e| e.power_w),
                mass_kg: e.and_then(|e| e.mass_kg),
                layout: e.and_then(|e| e.layout),
                body: body
                    .as_deref()
                    .map(|b| entry(b).map_or_else(|| b.to_string(), catalog::cars::Installed::car_label)),
                body_id: body.clone().filter(|b| entry(b).is_some()),
                parts_owned: parts.count_ones(),
                tuned: *tuned,
                color: None,
                wheel: None,
                price: e.and_then(|e| catalog::sale::worth(&e.title, &e.description)),
                mileage_m: None,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests;
