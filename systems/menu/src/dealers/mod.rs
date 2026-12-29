//! The Dealerships screen: the Buy Cars page's New Cars tile opens it (`screen:
//! "dealers"` in the layout): every installed car, and the cars for sale with their prices.
//!
//! * **The list**: every dealer with at least one installed car of any title, by name ("Other" last), with its
//!   country, the titles its cars come from and its car count. Up / down move, LB / RB (Q / E, Page Up / Down) and
//!   left / right move a page, A opens the dealer, B goes back to the menu as it was.
//! * **A dealer**: its cars from every installed title, grouped by title (GT1 to GT4), with name and year. The
//!   highlighted car turns in the panel on the right as soon as the highlight rests on it (controller, keyboard or
//!   mouse; no A needed; the menu's car view, as the Garage tile draws it); LB / RB go to
//!   the previous / next dealer, left / right jump between the title groups, B goes back to the list.
//! * A on a car that is for sale opens the purchase sheet ([`buy`]): the paint, the price, the credits, Buy. Which
//!   cars are for sale is one rule, `catalog::sale`; the rest say why not.
//! * A car of a model line has a Dealer Exclusive line under its facts; X opens its parts ([`exclusive`]).
//! * The Used Cars tile opens the same page over the day's used-car lot ([`used`]).
//! * Start shows or hides the cars the insertion files mark "not in game" (hidden at first).
//! * The mouse: the row under the pointer is selected, a click opens it, the wheel scrolls, a right click or the
//!   back button at the top right goes back.
//!
//! The cars come from the content volumes' catalogs (read the Showroom's way, `showroom::catalog`); each car's
//! dealer from its `Car` record's maker id through [`makers`] (the installed `Makers` record only).
//! It is drawn with the menu's own look ([`crate::draw::page`]). The screen's state ([`Dealers`]) holds no renderer
//! handles: the car shown lives in a [`CarPanel`] the draw side keeps, loaded into the renderer past a mark taken
//! when it is first needed; switching cars and leaving the screen clear back to that mark. Drawing reads the state
//! and never changes it.

pub mod buy;
pub mod data;
pub mod exclusive;
pub mod makers;
pub mod used;

use std::path::PathBuf;

use engine_render::{Quad2d, Renderer, ResourceMark, TargetId, TextureId};
use input::{Dir, MenuAction, PointerButton, Source};
use input::prompt::{CIRCLE, CROSS, L1_R1, START};

use crate::draw::page::Page;
use crate::draw::{Assets, View};
use crate::layout::{Align, Layout, Rgb};
use crate::list::look::{Colors, slashes};
use crate::list::{self, Rows, cars_word, inside};
use crate::paint::Trim;
use crate::state::Menu;
use catalog::sale::Sale;

use camera::orbit::Spin;

use crate::turntable::{MenuCar, orbit_camera, rate};
use buy::{Outcome, Sheet, credits_text};
use data::{Lineup, OTHER, title_label};
use makers::{MakerTable, country_name};

/// The name a tile's `screen` uses to open this screen.
pub const SCREEN: &str = "dealers";

type Res<T> = Result<T, String>;

/// Where things are, design units (1920 x 1080).
pub(crate) mod at {
    pub use crate::list::at::{BOTTOM, HINTS_RIGHT, TITLE_Y, X};
    /// The content's width (the menu's page strip).
    pub const W: f32 = 1400.0;
    pub const INFO_Y: f32 = 248.0;
    /// The list's top.
    pub const TOP: f32 = 276.0;
    /// The dealer list's rows.
    pub const ROW_H: f32 = 64.0;
    pub const ROW_STEP: f32 = 70.0;
    /// A dealer's car rows.
    pub const CAR_W: f32 = 680.0;
    pub const CAR_H: f32 = 50.0;
    pub const CAR_STEP: f32 = 56.0;
    /// The car panel.
    pub const PANEL: [f32; 4] = crate::list::at::panel(TOP);
    /// The back button (top right).
    pub const BACK: [f32; 4] = [1480.0, 140.0, 400.0, 60.0];
    /// The hint bar's least width.
    pub const HINTS_MIN_W: f32 = 880.0;
}

/// The dealer list's rows.
const LIST: Rows = Rows {
    x: at::X,
    top: at::TOP,
    bottom: at::BOTTOM,
    w: at::W - 20.0,
    h: at::ROW_H,
    step: at::ROW_STEP,
};

/// A dealer's car rows.
const CARS: Rows = Rows {
    x: at::X,
    top: at::TOP,
    bottom: at::BOTTOM,
    w: at::CAR_W,
    h: at::CAR_H,
    step: at::CAR_STEP,
};

/// Which part is up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    List,
    Dealer,
}

/// One row of a dealer's page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    /// A title's group heading: the title and its car count.
    Title(String, usize),
    /// A car (an index into the lineup's cars).
    Car(usize),
}

/// What the pointer is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// A row on screen (the list's or the dealer's, by row index).
    Row(usize),
    Back,
    /// A part of the purchase sheet.
    Sheet(buy::Focus),
    /// A paint's color chip on the sheet.
    Chip(usize),
    /// The line that opens the exclusives, a part in their window, and an answer to its question (true: Buy).
    Exclusives,
    Exclusive(usize),
    Answer(bool),
}

/// The read data: the lineup and the roots the cars are loaded from.
struct Loaded {
    lineup: Lineup,
    roots: Vec<content_library::Root>,
    makers: used::Makers,
    /// The installed used-car lots (None: no installed title has any).
    lots: Option<ovol::models::records::used_lots::UsedLots>,
    /// The other titles' cars that can be on them.
    older: Vec<catalog::used::Older>,
}

/// The draw side of the screen: the car shown and what it needs in the renderer. Kept by the driver next to the
/// menu's [`Assets`], not in the game state.
#[derive(Default)]
pub struct CarPanel {
    /// The panel's target and its texture (the texture made again after a tool screen's clear).
    target: Option<TargetId>,
    texture: Option<TextureId>,
    size: (u32, u32),
    /// The renderer's mark before the first car (cleared back to on a switch and on leaving).
    mark: Option<ResourceMark>,
    /// The car loaded (its content ID), the color and the wheels it was loaded with, and its drawing.
    car: Option<(String, Trim, MenuCar)>,
    spin: Spin,
    /// Why the wanted car (its content ID) could not be shown.
    error: Option<(String, String)>,
    /// The wheels last asked for on the car shown, and since when.
    wheel: (Option<u32>, f64),
    /// The shop wheels' pictures (GT Auto), read once.
    hubs: Option<std::sync::Arc<Hubs>>,
}

/// The shop wheels' pictures by their names.
type Hubs = Vec<(String, draw::wheels::Hub)>;

/// How long the highlight rests on a car before the panel loads it, seconds (none while no car is shown).
pub const SETTLE: f64 = 0.12;

impl CarPanel {
    /// Drops the car and clears the renderer back to the mark (leaving the screen). Nothing loaded: nothing done.
    pub fn release(&mut self, r: &mut dyn Renderer, a: &mut Assets) {
        if let Some(m) = self.mark.take() {
            self.car = None;
            match r.clear_resources_to(m) {
                Ok(()) => a.forget_after(m.textures),
                Err(e) => crate::log(&format!("dealers: clearing the car: {e}")),
            }
        }
    }

    /// A tool screen cleared the renderer: what the screen made there is gone (made again when needed).
    pub fn forget(&mut self) {
        self.texture = None;
        self.mark = None;
        self.car = None;
    }

    /// Loads the wanted car when it is not the one loaded.
    fn load_wanted(&mut self, d: &Dealers, r: &mut dyn Renderer, a: &mut Assets, l: &Layout, now: f64) -> Res<()> {
        let Some(want) = d.wanted else {
            return Ok(());
        };
        let (Some(data), Some(lineup)) = (&d.data, d.lineup()) else {
            if !self.shows(None) {
                crate::log("dealers: car view skipped: the catalogs are not read");
            }
            return Ok(());
        };
        let Some(car) = lineup.cars.get(want) else {
            return Ok(());
        };
        let ovol = data.roots.get(car.root).map(|r| &*r.ovol);
        self.load_car(&car.id, &car.title, d.shown_color().into(), ovol, d.wanted_since, r, a, l, now)
    }

    /// The car `id` (of title `title`, in `ovol`; None: its root is not open) is loaded and shown, once the
    /// highlight has rested on it ([`SETTLE`] after `since`, at once while no car is shown); nothing done when it is
    /// the one shown or the one that could not be. `trim`: its color and wheels. The Dealerships' and the Garage's
    /// panels.
    #[allow(clippy::too_many_arguments)]
    pub fn load_car(
        &mut self,
        id: &str,
        title: &str,
        trim: Trim,
        ovol: Option<&ovol::io::Ovol>,
        since: f64,
        r: &mut dyn Renderer,
        a: &mut Assets,
        l: &Layout,
        now: f64,
    ) -> Res<()> {
        let same = self.shows(Some(id));
        if (same && self.car.as_ref().is_some_and(|c| c.1 == trim)) || self.error.as_ref().is_some_and(|e| e.0 == id) {
            return Ok(());
        }
        // (other wheels on the same car: from when they were first asked for)
        let since = match &self.car {
            Some((_, was, _)) if same && was.wheel != trim.wheel => {
                if self.wheel.0 != trim.wheel {
                    self.wheel = (trim.wheel, now);
                }
                self.wheel.1
            }
            _ => since,
        };
        if !settle(self.car.is_some(), since, now) {
            return Ok(());
        }
        // the panel's target, one texel per art pixel; made before the mark, so a clear keeps it
        let g = l.pixel_grid.max(1.0);
        if self.target.is_none() {
            let size = (
                (at::PANEL[2] / g).round() as u32 - 2,
                (at::PANEL[3] / g).round() as u32 - 2,
            );
            self.target = Some(r.create_target(size.0, size.1).map_err(|e| e.to_string())?);
            self.size = size;
        }
        if self.texture.is_none()
            && let Some(t) = self.target
        {
            self.texture = Some(r.target_texture(t).map_err(|e| e.to_string())?);
        }
        match self.mark {
            None => self.mark = Some(r.resource_mark()),
            Some(m) => {
                self.car = None;
                r.clear_resources_to(m).map_err(|e| e.to_string())?;
                a.forget_after(m.textures);
            }
        }
        let t0 = std::time::Instant::now();
        let Some(ovol) = ovol else {
            let e = "its OVol root is not open".to_string();
            crate::log(&format!("car view: car {id} ({title}) skipped: {e}"));
            self.error = Some((id.to_string(), e));
            return Ok(());
        };
        let variant = crate::paint::variant(ovol, id, trim.color);
        match MenuCar::load(r, ovol, id, variant, trim.wheel, &l.car_view) {
            Ok(m) => {
                crate::log(&format!(
                    "car view: car {id} ({title}) shown, loaded in {:.2} s",
                    t0.elapsed().as_secs_f64()
                ));
                self.car = Some((id.to_string(), trim, m));
                self.error = None;
                // another paint of the same car keeps turning where it was
                if !same {
                    self.spin = Spin::new(l.car_view.start_yaw_deg.to_radians());
                }
            }
            Err(e) => {
                crate::log(&format!("car view: car {id} ({title}) not shown: {e}"));
                self.error = Some((id.to_string(), e));
            }
        }
        Ok(())
    }

    /// The shop wheels' pictures of the GT2 install `o` (none: it was made before they were kept; said once).
    pub fn wheels(&mut self, o: &ovol::io::Ovol) -> std::sync::Arc<Hubs> {
        let read = || {
            std::sync::Arc::new(draw::wheels::gt2_wheels(o).unwrap_or_else(|e| {
                crate::log(&format!("gt auto: no wheel pictures: {e}"));
                Vec::new()
            }))
        };
        self.hubs.get_or_insert_with(read).clone()
    }

    /// Whether car `id` is the one shown (None: whether none is).
    pub fn shows(&self, id: Option<&str>) -> bool {
        self.car.as_ref().map(|(c, _, _)| c.as_str()) == id
    }

    /// Draws the shown car turning into the panel's target (once a frame, before the page uses its texture).
    pub fn render(&mut self, r: &mut dyn Renderer, l: &Layout, now: f64) -> Res<()> {
        if let (Some((_, _, car)), Some(t)) = (&self.car, self.target) {
            let yaw = self.spin.advance(now, rate(&l.car_view), false);
            let (w, h) = self.size;
            let cam = orbit_camera(car.floor_point(), yaw, w as f32 / h as f32, &l.car_view);
            r.render(t, &car.scene(cam).frame()).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// The panel's picture in `rect` (design units): the car shown (the last one stays until the wanted one is
    /// loaded), the reason the wanted car `want` could not be shown, else `idle` ("Loading...", "Pick a car").
    pub fn draw(&self, p: &mut Page<'_>, rect: [f32; 4], want: Option<&str>, idle: &str) -> Res<()> {
        match (&self.car, self.texture, &self.error) {
            (_, _, Some((k, e))) if Some(k.as_str()) == want => {
                let e = p.fit("panel-body", &format!("Could not draw this car: {e}"), rect[2] - 40.0)?;
                p.text("panel-body", &e, [rect[0] + rect[2] * 0.5, rect[1] + rect[3] * 0.5], Align::Center)?;
            }
            (Some(_), Some(t), _) => {
                let g = p.layout().pixel_grid;
                let (w, h) = self.size;
                p.picture([rect[0] + g, rect[1] + g, rect[2] - 2.0 * g, rect[3] - 2.0 * g], t, w, h);
            }
            _ => {
                p.text("panel-body", idle, [rect[0] + rect[2] * 0.5, rect[1] + rect[3] * 0.5], Align::Center)?;
            }
        }
        Ok(())
    }
}

/// The wanted car is due to load at `now`: at once while no car is `shown`, else once the highlight has rested on
/// it for [`SETTLE`] seconds since it moved there (`since`), so a highlight moving on quickly never loads the cars
/// it passes (the last car stays shown meanwhile).
fn settle(shown: bool, since: f64, now: f64) -> bool {
    !shown || now - since >= SETTLE
}

/// The screen's state. A clone is cheap (the read data is shared, never changed once read): the game's snapshot
/// carries one for the draw side while the screen is open.
#[derive(Clone)]
pub struct Dealers {
    roots: Vec<PathBuf>,
    data: Option<std::sync::Arc<Loaded>>,
    /// The page is Used Cars: its lineup is the lot's ([`used`]).
    used: bool,
    lot: Option<std::sync::Arc<used::Lot>>,
    /// Days until the next lot.
    days_left: u32,
    open: bool,
    pub level: Level,
    /// The cars marked "not in game" are shown.
    pub show_hidden: bool,
    /// The selected dealer (an index into the lineup's dealers) and the list's first row on screen.
    pub dealer: usize,
    list_top: usize,
    /// The selected row of the dealer page and its first row on screen.
    pub car_row: usize,
    car_top: usize,
    /// The car the panel shows: the highlighted car row's (it follows the highlight, A not needed), loaded by the
    /// draw side once the highlight rests on it.
    pub wanted: Option<usize>,
    /// When the highlight last moved to another car (the game's tick time; [`Dealers::apply_at`]).
    pub wanted_since: f64,
    pointer: Option<(f32, f32)>,
    pointer_active: bool,
    hover: Option<Hit>,
    wheel: f32,
    /// The career's credits as the page shows them (the game keeps it current).
    pub credits: i64,
    /// The units the power and the weight show in.
    pub units: crate::garage::Units,
    /// The purchase sheet, while it is up.
    pub sheet: Option<Sheet>,
    /// The exclusives of the car the page is on, as the game gave them, and their window while it is up.
    pub shelf: Option<std::sync::Arc<exclusive::Shelf>>,
    pub window: Option<exclusive::Window>,
}

impl Dealers {
    /// The screen over the OVol roots `roots` (read at the first open).
    pub fn new(roots: Vec<PathBuf>) -> Dealers {
        Dealers {
            roots,
            data: None,
            used: false,
            lot: None,
            days_left: 0,
            open: false,
            level: Level::List,
            show_hidden: false,
            dealer: 0,
            list_top: 0,
            car_row: 0,
            car_top: 0,
            wanted: None,
            wanted_since: 0.0,
            pointer: None,
            pointer_active: false,
            hover: None,
            wheel: 0.0,
            credits: 0,
            units: Default::default(),
            sheet: None,
            shelf: None,
            window: None,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Where the screen is, as text (the game's state dump): open, level, selections, scroll, pointer.
    pub fn place(&self) -> String {
        format!(
            "open {} read {} level {:?} hidden {} dealer {} list_top {} car_row {} car_top {} wanted {:?} pointer {:?} \
             active {} hover {:?} wheel {}",
            self.open,
            self.data.is_some(),
            self.level,
            self.show_hidden,
            self.dealer,
            self.list_top,
            self.car_row,
            self.car_top,
            self.wanted,
            self.pointer,
            self.pointer_active,
            self.hover,
            self.wheel
        ) + &self.sheet_place()
            + &self.window_place()
            + &self.used_place()
    }

    /// The lineup of the page as it is open: the cars sold new, or the used-car lot's (None before the first open).
    pub fn lineup(&self) -> Option<&Lineup> {
        if self.used {
            return self.lot.as_ref().map(|l| &l.lineup);
        }
        self.data.as_ref().map(|d| &d.lineup)
    }

    /// Whether the content catalogs are read (the game reads them in its Loading state before it opens the screen).
    pub fn loaded(&self) -> bool {
        self.data.is_some()
    }

    /// Reads the content catalogs once: the lineup of every root's cars (a Loading job in the game).
    pub fn load(&mut self) {
        if self.data.is_none() {
            let t0 = std::time::Instant::now();
            let roots = content_library::open_roots(&self.roots, engine_ui::log);
            let inst = catalog_read(&roots);
            let table = MakerTable::new(inst.makers.as_ref());
            let rule = catalog::price::computed(&inst.cars);
            let lineup = Lineup::build(Lineup::cars_of(&inst, &rule), &table);
            log_lineup(&lineup, table.len(), t0.elapsed().as_secs_f64());
            let lots = used::read(&roots);
            let named = lots.iter().flat_map(|l| &l.cars).map(|c| c.car.as_str()).collect();
            let older = catalog::used::older(&inst.cars, &rule, &named);
            self.data = Some(std::sync::Arc::new(Loaded {
                lineup,
                roots,
                makers: table,
                lots,
                older,
            }));
            self.dealer = self.listed().first().copied().unwrap_or(0);
        }
    }

    /// What installed car `id` is worth new (its own price or the price rule's); the catalogs are read by
    /// [`Dealers::load`].
    pub fn worth(&self, id: &str) -> Option<u32> {
        self.data.as_ref()?.lineup.cars.iter().find(|c| c.id == id)?.worth
    }

    /// Opens the screen at the list (reading the catalogs on the first open).
    pub fn open(&mut self) {
        self.load();
        self.open_as(false);
        crate::log("screen Dealerships open");
    }

    /// Opens the list as Used Cars or as the Dealerships, on the maker the page was on last when it is listed.
    fn open_as(&mut self, used: bool) {
        let maker = |d: &Dealers| Some(d.lineup()?.dealers.get(d.dealer)?.id.clone());
        // (the lot may have turned: its dealers are not the last one's)
        if used || self.used {
            let was = maker(self);
            self.used = used;
            self.wanted = None;
            self.list_top = 0;
            let listed = self.listed();
            let at = |id: &String| {
                let l = self.lineup()?;
                listed.iter().position(|&d| &l.dealers[d].id == id)
            };
            let k = was.as_ref().and_then(at).unwrap_or(0);
            self.dealer = listed.get(k).copied().unwrap_or(0);
            self.select_listed(k);
        }
        self.open = true;
        self.sheet = None;
        self.window = None;
        self.level = Level::List;
    }

    /// The dealers listed (indices into the lineup's dealers).
    pub fn listed(&self) -> Vec<usize> {
        self.lineup().map(|l| l.listed(self.show_hidden)).unwrap_or_default()
    }

    /// The selected dealer's rows: per title a heading, then its cars.
    pub fn rows(&self) -> Vec<Row> {
        let Some(l) = self.lineup() else {
            return Vec::new();
        };
        let cars = l.shown(self.dealer, self.show_hidden);
        // (a used-car lot of GT2's own cars only has none)
        let headings = !self.used || l.cars.iter().any(|c| c.title != l.cars[0].title);
        let mut out = Vec::new();
        let mut i = 0;
        while i < cars.len() {
            let t = &l.cars[cars[i]].title;
            let n = cars[i..].iter().take_while(|&&c| &l.cars[c].title == t).count();
            if headings {
                out.push(Row::Title(t.clone(), n));
            }
            out.extend(cars[i..i + n].iter().map(|&c| Row::Car(c)));
            i += n;
        }
        out
    }

    /// Selects listed dealer number `k` (clamped) and keeps it in view.
    fn select_listed(&mut self, k: usize) {
        let listed = self.listed();
        if listed.is_empty() {
            return;
        }
        let k = k.min(listed.len() - 1);
        self.dealer = listed[k];
        self.list_top = list::keep(self.list_top, k, listed.len(), LIST.vis());
    }

    fn listed_pos(&self) -> usize {
        self.listed().iter().position(|&d| d == self.dealer).unwrap_or(0)
    }

    /// Selects row `r` of the dealer page, or the nearest car row past it going `down` (or up), and keeps it in view.
    fn select_car_row(&mut self, r: usize, down: bool) {
        let rows = self.rows();
        let is_car = |i: usize| matches!(rows.get(i), Some(Row::Car(_)));
        let found = if down {
            (r..rows.len())
                .find(|&i| is_car(i))
                .or_else(|| (0..r).rev().find(|&i| is_car(i)))
        } else {
            (0..=r.min(rows.len().saturating_sub(1)))
                .rev()
                .find(|&i| is_car(i))
                .or_else(|| (r..rows.len()).find(|&i| is_car(i)))
        };
        if let Some(i) = found {
            self.car_row = i;
            // a group's first car shows its heading too
            let want = if i > 0 && !is_car(i - 1) { i - 1 } else { i };
            self.car_top = list::keep(self.car_top, want, rows.len(), CARS.vis());
            self.car_top = list::keep(self.car_top, i, rows.len(), CARS.vis());
        }
    }

    /// The selected car (an index into the lineup's cars).
    pub fn selected_car(&self) -> Option<usize> {
        match self.rows().get(self.car_row) {
            Some(Row::Car(c)) => Some(*c),
            _ => None,
        }
    }

    /// Opens the selected dealer's page at its first car.
    fn open_dealer(&mut self) {
        self.level = Level::Dealer;
        self.car_top = 0;
        self.select_car_row(0, true);
        if let Some(l) = self.lineup() {
            crate::log(&format!(
                "dealer {} open: {} cars",
                l.dealers[self.dealer].name,
                self.rows().iter().filter(|r| matches!(r, Row::Car(_))).count()
            ));
        }
    }

    /// Another dealer's page, `step` listed dealers on.
    fn step_dealer(&mut self, step: i32) {
        let listed = self.listed();
        let k = self.listed_pos() as i32 + step;
        if k >= 0 && (k as usize) < listed.len() {
            self.select_listed(k as usize);
            self.open_dealer();
        }
    }

    /// Shows or hides the "not in game" cars, keeping the selection where it can.
    fn toggle_hidden(&mut self) {
        if self.used {
            return;
        }
        let car = self.selected_car();
        self.show_hidden = !self.show_hidden;
        let listed = self.listed();
        if !listed.contains(&self.dealer) {
            // its only cars went: the next dealer listed
            let k = listed
                .iter()
                .position(|&d| d > self.dealer)
                .unwrap_or(listed.len().saturating_sub(1));
            self.select_listed(k);
            if self.level == Level::Dealer {
                self.open_dealer();
            }
        } else {
            self.select_listed(self.listed_pos());
        }
        if self.level == Level::Dealer {
            let rows = self.rows();
            let r = car
                .and_then(|c| rows.iter().position(|x| *x == Row::Car(c)))
                .unwrap_or(self.car_row);
            self.select_car_row(r, true);
        }
        crate::log(&format!(
            "dealers: cars marked not in game {}",
            if self.show_hidden { "shown" } else { "hidden" }
        ));
    }

    /// Back: the dealer page to the list, the list to the menu.
    fn back(&mut self) {
        match self.level {
            Level::Dealer => {
                self.level = Level::List;
                let k = self.listed_pos();
                self.select_listed(k);
            }
            Level::List => {
                self.open = false;
                self.wanted = None;
                let name = if self.used { "Used Cars" } else { "Dealerships" };
                crate::log(&format!("screen {name} closed: back to the menu"));
            }
        }
    }

    /// The row rectangles on screen: (row index, rect).
    fn row_rects(&self) -> Vec<(usize, [f32; 4])> {
        match self.level {
            Level::List => LIST.rects(self.list_top, self.listed().len()),
            Level::Dealer => CARS.rects(self.car_top, self.rows().len()),
        }
    }

    /// What is under design point `p`.
    pub fn hit(&self, p: (f32, f32)) -> Option<Hit> {
        if inside(at::BACK, p) {
            return Some(Hit::Back);
        }
        if let Some(s) = &self.sheet {
            return Self::sheet_hit(s, p);
        }
        let window = self.window_hit(p);
        if window.is_some() || self.window.is_some() {
            return window;
        }
        let rows = self.rows();
        self.row_rects().into_iter().find_map(|(i, r)| {
            let car_row = self.level == Level::List || matches!(rows.get(i), Some(Row::Car(_)));
            (car_row && inside(r, p)).then_some(Hit::Row(i))
        })
    }

    /// Selects row `i` of the level up (the mouse).
    fn point_at(&mut self, i: usize) {
        match self.level {
            Level::List => {
                if let Some(&d) = self.listed().get(i) {
                    self.dealer = d;
                }
            }
            Level::Dealer => {
                if matches!(self.rows().get(i), Some(Row::Car(_))) {
                    self.car_row = i;
                }
            }
        }
    }

    /// A: open the dealer, or the purchase sheet of a car that is for sale.
    fn choose(&mut self) {
        match self.level {
            Level::List => {
                if !self.listed().is_empty() {
                    self.open_dealer();
                }
            }
            Level::Dealer => {
                if let Some(c) = self.selected_car() {
                    self.wanted = Some(c);
                }
                self.open_sheet();
            }
        }
    }

    /// Scrolls the level up by `up` rows (negative: down), the selection kept.
    fn scroll(&mut self, up: i32) {
        let (n, vis, top) = match self.level {
            Level::List => (self.listed().len(), LIST.vis(), &mut self.list_top),
            Level::Dealer => (self.rows().len(), CARS.vis(), &mut self.car_top),
        };
        *top = list::wheel(*top, up, n, vis);
    }

    /// One action from `source` (pointer positions in design units).
    /// [`Dealers::apply`] at time `now` (seconds, the caller's clock): a highlight that moves to another car
    /// starts the panel's wait ([`SETTLE`]) from `now`.
    pub fn apply_at(&mut self, a: MenuAction, source: Source, now: f64) -> Outcome {
        let before = (self.wanted, self.shown_color());
        let out = self.apply(a, source);
        if (self.wanted, self.shown_color()) != before {
            self.wanted_since = now;
        }
        out
    }

    /// [`Dealers::script`] at time `now` (as [`Dealers::apply_at`]).
    pub fn script_at(&mut self, step: &str, now: f64) -> Res<()> {
        let before = self.wanted;
        let r = self.script(step);
        if self.wanted != before {
            self.wanted_since = now;
        }
        r
    }

    pub fn apply(&mut self, a: MenuAction, source: Source) -> Outcome {
        let out = self.apply_inner(a, source);
        self.follow_highlight();
        out
    }

    /// The panel's car follows the highlight: on a dealer's page the highlighted car row's car is the one wanted.
    fn follow_highlight(&mut self) {
        if self.level == Level::Dealer
            && let Some(c) = self.selected_car()
        {
            self.wanted = Some(c);
        }
    }

    fn apply_inner(&mut self, a: MenuAction, source: Source) -> Outcome {
        match a {
            MenuAction::PointerMove { x, y } => {
                self.pointer = Some((x, y));
                self.pointer_active = true;
                self.hover = self.hit((x, y));
                match (self.hover, &mut self.sheet) {
                    (Some(Hit::Row(i)), _) => self.point_at(i),
                    (Some(Hit::Sheet(f)), Some(s)) => s.focus = f,
                    (Some(Hit::Chip(_)), Some(s)) => s.focus = buy::Focus::Paint,
                    _ => {}
                }
                if let Some(w) = &mut self.window {
                    match self.hover {
                        Some(Hit::Exclusive(k)) => w.row = k,
                        Some(Hit::Answer(a)) => w.ask = Some(a),
                        _ => {}
                    }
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
            let out = self.sheet_action(a);
            self.hover = self.pointer.and_then(|p| self.hit(p));
            return out;
        }
        if self.window.is_some() {
            let out = self.window_action(a);
            self.hover = self.pointer.and_then(|p| self.hit(p));
            return out;
        }
        let page = |s: &Self| match s.level {
            Level::List => LIST.vis(),
            Level::Dealer => CARS.vis(),
        };
        match (self.level, a) {
            (_, MenuAction::Back | MenuAction::PointerPress(PointerButton::Secondary)) => self.back(),
            (_, MenuAction::Select) => self.choose(),
            (_, MenuAction::Start) => self.toggle_hidden(),
            (_, MenuAction::PointerPress(PointerButton::Primary)) => match self.pointer.and_then(|p| self.hit(p)) {
                Some(Hit::Back) => self.back(),
                Some(Hit::Row(i)) => {
                    self.point_at(i);
                    self.choose();
                }
                Some(Hit::Exclusives) => self.open_window(),
                Some(Hit::Sheet(_) | Hit::Chip(_) | Hit::Exclusive(_) | Hit::Answer(_)) | None => {}
            },
            (_, MenuAction::PointerWheel(lines)) => {
                // one line: three rows (positive: away from the player, up)
                self.wheel += lines;
                let whole = self.wheel.trunc();
                self.wheel -= whole;
                self.scroll(whole as i32 * 3);
                self.hover = self.pointer.and_then(|p| self.hit(p));
            }
            (Level::List, MenuAction::Move(d)) => {
                let k = self.listed_pos();
                let n = page(self);
                let to = match d {
                    Dir::Up => k.saturating_sub(1),
                    Dir::Down => k + 1,
                    Dir::Left => k.saturating_sub(n),
                    Dir::Right => k + n,
                };
                self.select_listed(to);
            }
            (Level::List, MenuAction::PagePrev) => self.select_listed(self.listed_pos().saturating_sub(page(self))),
            (Level::List, MenuAction::PageNext) => self.select_listed(self.listed_pos() + page(self)),
            (Level::Dealer, MenuAction::Move(Dir::Up)) => {
                if self.car_row > 0 {
                    self.select_car_row(self.car_row - 1, false)
                }
            }
            (Level::Dealer, MenuAction::Move(Dir::Down)) => {
                if self.car_row + 1 < self.rows().len() {
                    self.select_car_row(self.car_row + 1, true)
                }
            }
            // a lot has no title groups: a page up or down
            (Level::Dealer, MenuAction::Move(d @ (Dir::Left | Dir::Right))) if self.used => {
                let (n, last) = (page(self), self.rows().len().saturating_sub(1));
                match d {
                    Dir::Left => self.select_car_row(self.car_row.saturating_sub(n), false),
                    _ => self.select_car_row((self.car_row + n).min(last), true),
                }
            }
            (Level::Dealer, MenuAction::Move(Dir::Left)) => {
                // the previous title group's first car (this group's first when past it)
                let rows = self.rows();
                let heads: Vec<usize> = (0..rows.len()).filter(|&i| matches!(rows[i], Row::Title(..))).collect();
                let cur = heads.iter().rev().find(|&&h| h < self.car_row).copied().unwrap_or(0);
                let to = if self.car_row > cur + 1 {
                    cur
                } else {
                    heads.iter().rev().find(|&&h| h < cur).copied().unwrap_or(cur)
                };
                self.select_car_row(to, true);
            }
            (Level::Dealer, MenuAction::Move(Dir::Right)) => {
                let rows = self.rows();
                if let Some(h) = (self.car_row + 1..rows.len()).find(|&i| matches!(rows[i], Row::Title(..))) {
                    self.select_car_row(h, true);
                }
            }
            (Level::Dealer, MenuAction::PagePrev) => self.step_dealer(-1),
            (Level::Dealer, MenuAction::PageNext) => self.step_dealer(1),
            (_, MenuAction::PointerMove { .. } | MenuAction::PointerLeft | MenuAction::PointerRelease) => {}
            (Level::Dealer, MenuAction::ButtonX) => self.open_window(),
            (_, MenuAction::ButtonX | MenuAction::ButtonY) => {}
        }
        Outcome::Stay
    }

    /// A headless script step: `dealer ID` selects that dealer in the list (opening the list), `car ID` opens its
    /// dealer's page with the car selected (the panel then shows it). Either closes the purchase sheet.
    pub fn script(&mut self, step: &str) -> Res<()> {
        let (verb, arg) = step.trim().split_once(' ').ok_or("dealers: dealer ID | car ID")?;
        let l = self.lineup().ok_or("dealers: not read yet")?;
        match verb {
            "dealer" => {
                let d = l
                    .dealers
                    .iter()
                    .position(|d| d.id == arg)
                    .ok_or(format!("no dealer {arg}"))?;
                let k = self
                    .listed()
                    .iter()
                    .position(|&x| x == d)
                    .ok_or(format!("dealer {arg} not listed"))?;
                self.level = Level::List;
                self.select_listed(k);
            }
            "car" => {
                let c = l.cars.iter().position(|c| c.id == arg).ok_or(format!("no car {arg}"))?;
                let d = l
                    .dealers
                    .iter()
                    .position(|d| d.cars.contains(&c))
                    .ok_or(format!("car {arg} in no dealer"))?;
                let k = self
                    .listed()
                    .iter()
                    .position(|&x| x == d)
                    .ok_or(format!("car {arg}: dealer not listed"))?;
                self.select_listed(k);
                self.open_dealer();
                let r = self
                    .rows()
                    .iter()
                    .position(|x| *x == Row::Car(c))
                    .ok_or(format!("car {arg} not shown"))?;
                self.select_car_row(r, true);
            }
            other => return Err(format!("dealers: no step {other:?} (dealer ID, car ID)")),
        }
        self.sheet = None;
        self.window = None;
        self.follow_highlight();
        Ok(())
    }

    /// The cursor: None hidden, Some(true) over something clickable.
    fn cursor(&self) -> Option<((f32, f32), bool)> {
        list::cursor(self.pointer_active, self.pointer, self.hover.is_some())
    }

    /// The screen's frame in target pixels, over the menu as it is at `now` (its background and mode); the car
    /// panel is the draw side's (the one argument past clippy's seven).
    #[allow(clippy::too_many_arguments)]
    pub fn frame(
        &self,
        panel: &mut CarPanel,
        r: &mut dyn Renderer,
        a: &mut Assets,
        l: &Layout,
        m: &Menu,
        now: f64,
        view: &View,
    ) -> Res<Vec<Quad2d>> {
        panel.load_wanted(self, r, a, l, now)?;
        // the car turns while shown
        panel.render(r, l, now)?;
        let mut p = Page::new(r, a, l, view);
        p.background(m.scroll(now));
        let ghost = match self.level {
            _ if self.used => "USED",
            Level::List => "DEALERS",
            Level::Dealer => "CARS",
        };
        p.ghost(ghost, at::X)?;
        match self.level {
            Level::List => self.draw_list(&mut p)?,
            Level::Dealer => self.draw_dealer(&mut p, panel)?,
        }
        p.chrome(l.mode_of(m.page))?;
        self.draw_back_and_hints(&mut p)?;
        Ok(p.finish(self.cursor()))
    }

    fn draw_list(&self, p: &mut Page<'_>) -> Res<()> {
        let Some(lineup) = self.lineup() else {
            return Ok(());
        };
        let c = Colors::of(p);
        let title = if self.used { "Used Cars" } else { "Dealerships" };
        p.text("page-title", title, [at::X, at::TITLE_Y], Align::Left)?;
        let listed = self.listed();
        let cars: usize = listed.iter().map(|&d| lineup.shown(d, self.show_hidden).len()).sum();
        let info = match (self.used, self.show_hidden) {
            (true, _) if listed.is_empty() => String::new(),
            (true, _) => self.used_info(listed.len(), &cars_word(cars)),
            (false, true) => format!("{} dealers, {cars} cars (with the cars not in the game)", listed.len()),
            (false, false) => format!("{} dealers, {cars} cars", listed.len()),
        };
        p.text("sub", &info, [at::X, at::INFO_Y], Align::Left)?;
        if listed.is_empty() {
            p.text(
                "panel-body",
                if self.used {
                    "No used cars are installed. Install Gran Turismo 2 again to add them."
                } else {
                    "No cars installed. Install a title to see its dealers."
                },
                [at::X, at::TOP + 40.0],
                Align::Left,
            )?;
            return Ok(());
        }
        let sel = self.listed_pos();
        for (i, r) in self.row_rects() {
            let d = &lineup.dealers[listed[i]];
            let on = i == sel;
            let [x, y, w, h] = r;
            if on {
                p.rect(r, c.amber, Some(c.deep), false, None)?;
                slashes(p, x + 18.0, y + 12.0, h - 24.0, 10.0, c.black)?;
            } else {
                p.rect(r, c.bar, None, false, Some(0.88))?;
            }
            let (name_st, sub_st, tag_st, n_st) = if on {
                ("mode-on", "badge", "badge", "button")
            } else {
                ("mode-off", "small-label", "accent-small", "accent")
            };
            p.text(name_st, &d.name, [x + 70.0, p.mid_line(name_st, y, h)?], Align::Left)?;
            let country = d.country.as_deref().map(country_name).unwrap_or_default();
            let country = if d.id == OTHER {
                "Maker not known".to_string()
            } else {
                country
            };
            p.text(sub_st, &country, [x + 520.0, p.mid_line(sub_st, y, h)?], Align::Left)?;
            if !self.used {
                let titles: Vec<String> = lineup
                    .titles(listed[i], self.show_hidden)
                    .iter()
                    .map(|t| title_label(t))
                    .collect();
                p.text(tag_st, &titles.join("  "), [x + 900.0, p.mid_line(tag_st, y, h)?], Align::Left)?;
            }
            let n = lineup.shown(listed[i], self.show_hidden).len();
            p.text(n_st, &cars_word(n), [x + w - 24.0, p.mid_line(n_st, y, h)?], Align::Right)?;
        }
        LIST.scrollbar(p, at::X + at::W - 10.0, self.list_top, listed.len())?;
        Ok(())
    }

    fn draw_dealer(&self, p: &mut Page<'_>, panel: &CarPanel) -> Res<()> {
        let Some(lineup) = self.lineup() else {
            return Ok(());
        };
        let c = Colors::of(p);
        let d = &lineup.dealers[self.dealer];
        p.text("page-title", &d.name, [at::X, at::TITLE_Y], Align::Left)?;
        let rows = self.rows();
        let per: Vec<String> = rows
            .iter()
            .filter_map(|r| match r {
                Row::Title(t, n) => Some(format!("{} {n}", title_label(t))),
                Row::Car(_) => None,
            })
            .collect();
        let n: usize = rows.iter().filter(|r| matches!(r, Row::Car(_))).count();
        let place = match (&d.country, d.id == OTHER) {
            (_, true) => "Cars whose maker is not known".to_string(),
            (Some(k), _) => country_name(k),
            (None, _) => String::new(),
        };
        let count = match per.is_empty() {
            true => cars_word(n),
            false => format!("{}: {}", cars_word(n), per.join(", ")),
        };
        let info = [place, count]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(". ");
        p.text("sub", &info, [at::X, at::INFO_Y], Align::Left)?;
        if let Some(s) = &self.sheet {
            self.draw_sheet(p, s)?;
            return self.draw_panel(p, &c, panel);
        }
        if let Some(w) = &self.window {
            self.draw_window(p, w)?;
            return self.draw_panel(p, &c, panel);
        }
        for (i, r) in self.row_rects() {
            let [x, y, w, h] = r;
            match &rows[i] {
                Row::Title(t, n) => {
                    let line = p.mid_line("accent", y, h)?;
                    p.text("accent", &title_label(t), [x + 4.0, line], Align::Left)?;
                    p.text("small-label", &cars_word(*n), [x + 80.0, line], Align::Left)?;
                    p.rect([x + 200.0, y + h * 0.5, w - 200.0, 2.0], c.amber, None, false, Some(0.5))?;
                }
                Row::Car(k) => {
                    let car = &lineup.cars[*k];
                    let on = i == self.car_row;
                    if on {
                        p.rect(r, c.amber, Some(c.deep), false, None)?;
                        slashes(p, x + 12.0, y + 10.0, h - 20.0, 10.0, c.black)?;
                    } else {
                        p.rect(r, c.bar, None, false, Some(0.88))?;
                    }
                    let (name_st, year_st) = match (on, car.sale.price()) {
                        (true, _) => ("sub-black", "badge"),
                        (false, Some(_)) => ("sub-ink", "accent-small"),
                        (false, None) => ("sub-ink", "small-label"),
                    };
                    let right = match car.sale.price() {
                        _ if car.hidden => "not in game".to_string(),
                        Some(p) => credits_text(i64::from(p)),
                        None => "not for sale".to_string(),
                    };
                    let right_w = if right.is_empty() {
                        0.0
                    } else {
                        p.width(year_st, &right)? + 24.0
                    };
                    // (a used car's own paint: the same car is there again in others)
                    let chip_w = match car.used.as_ref().and_then(|u| u.chip) {
                        Some(rgb) => {
                            chip(p, &c, [x + 58.0, y + 12.0, h - 24.0, h - 24.0], rgb)?;
                            h - 12.0
                        }
                        None => 0.0,
                    };
                    let name = p.fit_car(name_st, &car.name, &d.name, w - 70.0 - chip_w - right_w - 16.0)?;
                    p.text(name_st, &name, [x + 58.0 + chip_w, p.mid_line(name_st, y, h)?], Align::Left)?;
                    if !right.is_empty() {
                        p.text(year_st, &right, [x + w - 16.0, p.mid_line(year_st, y, h)?], Align::Right)?;
                    }
                }
            }
        }
        CARS.scrollbar(p, at::X + at::CAR_W + 8.0, self.car_top, rows.len())?;
        self.draw_panel(p, &c, panel)
    }

    /// The car panel: the shown car turning, its name and facts under it.
    fn draw_panel(&self, p: &mut Page<'_>, c: &Colors, panel: &CarPanel) -> Res<()> {
        let Some(lineup) = self.lineup() else {
            return Ok(());
        };
        let r = at::PANEL;
        p.rect(r, c.black, None, false, Some(0.85))?;
        // the last car shown stays until the highlighted one is loaded
        let want = self.wanted.map(|k| lineup.cars[k].id.as_str());
        let idle = if self.wanted.is_some() { "Loading..." } else { "Pick a car" };
        panel.draw(p, r, want, idle)?;
        p.frame(r, c.amber, 2.0);
        // the facts of the car shown (else the one selected)
        let Some(k) = self.wanted.or(self.selected_car()) else {
            return Ok(());
        };
        let car = &lineup.cars[k];
        let x = r[0];
        let mut y = r[1] + r[3] + 46.0;
        let maker = lineup.dealers.get(self.dealer).map_or("", |d| d.name.as_str());
        let name = p.fit_car("panel-title", &car.name, maker, r[2])?;
        p.text("panel-title", &name, [x, y], Align::Left)?;
        let mut facts = Vec::new();
        if let Some(yr) = car.year {
            facts.push(format!("Year {yr}"));
        }
        match &car.used {
            Some(u) => {
                facts.push(u.paint.clone());
                facts.push(format!("From {}", title_label(&car.title)));
            }
            None => facts.push(format!("From {}", title_label(&car.title))),
        }
        if car.hidden {
            facts.push("Marked not in game".into());
        }
        if let (Some(t), Sale::For(_)) = (&car.priced, car.sale) {
            facts.push(t.clone());
        }
        let facts = p.flow("panel-body", &facts, "    ", r[2])?;
        let spec: Vec<String> = [
            car.power_w.map(crate::garage::power_text),
            car.mass_kg.map(|m| crate::garage::mass_text(m, self.units)),
            car.layout.map(|l| crate::garage::layout_word(l).to_string()),
            car.used.as_ref().and_then(|u| u.mileage_m).map(|m| crate::garage::distance_text(m, self.units)),
        ]
        .into_iter()
        .flatten()
        .collect();
        let spec = p.flow("sub-ink", &spec, "    ", r[2])?;
        // (closer when a long line was broken: the price stays over the link under it)
        let step = 46.0f32.min(138.0 / (facts.len() + spec.len() + 1) as f32);
        y += step;
        for (st, line) in facts.iter().map(|l| ("panel-body", l)).chain(spec.iter().map(|l| ("sub-ink", l))) {
            p.text(st, line, [x, y], Align::Left)?;
            y += step;
        }
        match car.sale {
            Sale::For(n) => p.text("sub-ink", &format!("Price {}", credits_text(i64::from(n))), [x, y], Align::Left)?,
            Sale::Not(why) => p.text("note", why.text(), [x, y], Align::Left)?,
        }
        if self.sheet.is_some() { Ok(()) } else { self.draw_link(p, c) }
    }

    fn draw_back_and_hints(&self, p: &mut Page<'_>) -> Res<()> {
        let c = Colors::of(p);
        let b = at::BACK;
        let over = self.cursor().is_some() && self.hover == Some(Hit::Back);
        p.rect(b, c.bar, None, false, Some(0.9))?;
        p.frame(b, if over { c.red } else { c.amber }, 2.0);
        let label = match self.level {
            _ if self.sheet.is_some() || self.window.is_some() => "Back to the cars",
            Level::List => "Back to the menu",
            Level::Dealer if self.used => "All makers",
            Level::Dealer => "All dealers",
        };
        let line = p.mid_line("hint", b[1], b[3])?;
        p.text("hint-key", CIRCLE, [b[0] + 34.0, line], Align::Center)?;
        p.text("hint", label, [b[0] + 64.0, line], Align::Left)?;
        // on a dealer's page the car shows as the highlight rests on it: Up / Down are the keys to name
        let (open_key, open) = match self.level {
            Level::List => (CROSS, "Open"),
            Level::Dealer => ("Up / Down", "Car"),
        };
        let pages = match self.level {
            Level::List => "Page",
            Level::Dealer if self.used => "Maker",
            Level::Dealer => "Dealer",
        };
        let hidden = if self.show_hidden {
            "Hide not in game"
        } else {
            "Show not in game"
        };
        let mut hints = vec![(L1_R1, pages), (open_key, open)];
        if self.on_dealer()
            && self
                .selected_car()
                .zip(self.lineup())
                .is_some_and(|(k, l)| l.cars[k].sale.price().is_some())
        {
            hints.push((CROSS, "Buy"));
        }
        hints.push((CIRCLE, "Back"));
        if !self.used {
            hints.push((START, hidden));
        }
        if let Some(s) = &self.sheet {
            hints = Self::sheet_hints(s);
        }
        if let Some(w) = &self.window {
            hints = self.window_hints(w);
        }
        p.hint_bar(
            &hints,
            at::HINTS_RIGHT,
            crate::draw::page::HINT_TOP,
            at::HINTS_MIN_W,
        )
    }
}

/// A paint's color chip: the color in a black edge.
fn chip(p: &mut Page<'_>, c: &Colors, r: [f32; 4], rgb: Rgb) -> Res<()> {
    p.rect(r, c.black, None, false, None)?;
    p.rect([r[0] + 2.0, r[1] + 2.0, r[2] - 4.0, r[3] - 4.0], rgb, None, false, None)
}

/// The lineup's counts to the log: cars per title and how many have a maker, the dealers, the "Other" cars.
fn log_lineup(l: &Lineup, makers: usize, secs: f64) {
    crate::log(&format!(
        "dealers: {} cars in {} dealers, makers from {} ({makers} rows), read in {secs:.2} s",
        l.cars.len(),
        l.dealers.len(),
        l.source.name()
    ));
    for (t, n, k) in l.coverage() {
        crate::log(&format!("dealers: {t}: {n} cars, {k} with a maker id"));
    }
    let hidden = l.cars.iter().filter(|c| c.hidden).count();
    crate::log(&format!("dealers: {hidden} cars marked not in game (hidden at first)"));
    for c in l.others() {
        crate::log(&format!(
            "dealers: Other: {} ({}), maker {}",
            c.id,
            c.name,
            c.maker.as_deref().unwrap_or("none")
        ));
    }
    match l.check() {
        Ok(()) => crate::log("dealers: every installed car is in exactly one dealer"),
        Err(e) => crate::log(&format!("dealers: CHECK FAILED: {e}")),
    }
}

/// Every installed car of the opened roots (the `catalog` crate's read).
pub(crate) fn catalog_read(roots: &[content_library::Root]) -> catalog::cars::Installed {
    let r: Vec<catalog::Root<'_>> = roots
        .iter()
        .map(|r| catalog::Root {
            path: &r.path,
            ovol: &r.ovol,
        })
        .collect();
    catalog::cars::Installed::read(&r)
}

#[cfg(test)]
mod tests;
