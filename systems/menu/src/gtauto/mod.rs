//! GT Auto: the current garage car's parts and
//! settings. The GT Mode page's GT Auto tile opens it (`screen: "gtauto"`).
//!
//! * **Shop** ([`shop`]): the eight categories of GT2's tune shop as tiles, with the new parts and the kits under them; a
//!   category's kinds as tiles (left out when it has one); a kind's page: the stages across, the makers down, the part
//!   under the cursor beside the one on the car. Cross fits an owned part, and asks before buying; a fit that takes a second part off
//!   (an NA tune and a turbo) asks too. A cell with several parts opens into them.
//! * **Installed** ([`installed`]): the car's 22 slots with what is on, and the parts owned for the slot, to fit or sell. The last
//!   line has the loose parts that do not fit this car.
//! * **Settings** ([`settings`]): what the fitted parts open, a slider for each value. Left / Right change it by one GT2 step, Start
//!   puts one setting back, Square the group, Triangle opens the car's presets.
//! * **Machine Test**: GT2's three runs, each with the car's best. Cross starts the run.
//! * L1 / R1 go between the four, and each stays where it was. The wheels have a sheet of their own ([`wheels`]).
//!
//! The page holds no rules: the game works everything out and hands it over as a [`Model`] (the parts with
//! their texts and curves, the settings with theirs) and gets back an [`Outcome`].

mod draw;
mod installed;
mod pictures;
mod settings;
mod shop;
pub mod wheels;

use std::path::PathBuf;
use std::sync::Arc;

use input::prompt::{CIRCLE, CROSS, L1_R1, SQUARE, START, TRIANGLE};
use input::{Dir, MenuAction, PointerButton, Source};

use crate::arcade::PowerCurve;
use crate::list::inside;

pub use installed::Inst;
pub use shop::{Level, Place};

/// The name a tile's `screen` uses to open this page.
pub const SCREEN: &str = "gtauto";
/// The names that open it at a run of its Machine Test (no tile has them now: the page's own tab does), in the runs' order.
pub const TEST_SCREENS: [&str; 3] = ["machine-400", "machine-1000", "machine-max"];

/// Does a tile's `screen` open this page?
pub fn opens(screen: &str) -> bool {
    screen == SCREEN || TEST_SCREENS.contains(&screen)
}

/// Where things are, design units.
pub(crate) mod at {
    /// The left edge, and the rows of the lists beside the car (the wheels, the runs) and of the presets.
    pub use crate::list::at::{ROW_H, ROW_STEP, ROW_W, X};
    pub const W: f32 = 1440.0;
    /// The four pages' tabs, and Back beside them.
    pub const SPACE: [[f32; 4]; 4] = [
        [700.0, 142.0, 160.0, 56.0],
        [868.0, 142.0, 220.0, 56.0],
        [1096.0, 142.0, 210.0, 56.0],
        [1314.0, 142.0, 300.0, 56.0],
    ];
    pub const BACK: [f32; 4] = [1712.0, 142.0, 168.0, 56.0];
    pub const TITLE_Y: f32 = 186.0;
    pub const INFO_Y: f32 = 244.0;
    pub const TOP: f32 = 336.0;
    pub const BOTTOM: f32 = 984.0;
    /// The picture (the car panel).
    pub const PANEL: [f32; 4] = crate::list::at::panel(TOP);
    /// The sheets' box and its buttons.
    pub const PAD: f32 = 28.0;
    pub const SHEET: [f32; 4] = [X, TOP, ROW_W, 560.0];
    pub const ANSWER_Y: f32 = TOP + 336.0;
    pub const ANSWER_H: f32 = 60.0;
    pub const ANSWER_STEP: f32 = 68.0;
    /// The presets sheet's lines and their three buttons.
    pub const SLOT_Y: f32 = TOP + 92.0;
    pub const SLOT_STEP: f32 = 76.0;
    pub const SLOT_H: f32 = 60.0;
    pub const SLOT_X: f32 = X + 250.0;
    pub const SLOT_W: f32 = 126.0;
    /// The question: its box, and its buttons' line.
    pub const ASK: [f32; 4] = [520.0, 210.0, 1280.0, 760.0];
    /// The hints.
    pub const HINT_Y: f32 = 996.0;
    pub const HINT_H: f32 = 64.0;
}

/// A part: its kind (a `PartKinds` ID) and stage (0: the original part), and which one of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartKey {
    pub kind: String,
    pub stage: u8,
    pub which: Which,
}

/// The state dump's words: a Standard part reads as before parts had grades.
impl std::fmt::Display for PartKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PartKey {{ kind: {:?}, stage: {}", self.kind, self.stage)?;
        if self.which != Which::Standard {
            write!(f, ", which: {:?}", self.which)?;
        }
        f.write_str(" }")
    }
}

/// Which part of a kind and stage.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Which {
    /// GT2's own.
    #[default]
    Standard,
    /// The owned graded part with this number.
    Owned(u32),
    /// The graded part for sale with this serial number.
    Stock(String),
}

/// A part's grade, as the page shows it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Grade {
    #[default]
    Standard,
    /// The engine's vendors' cheap line, and the one at GT2's level.
    Budget,
    Club,
    Tuned,
    Works,
    /// A piece of a kit.
    Kit,
    /// A maker's dealer's.
    Exclusive,
    /// One of a kind, for some days.
    OneOff,
}

impl Grade {
    pub fn name(self) -> &'static str {
        match self {
            Grade::Standard => "Standard",
            Grade::Budget => "Budget",
            Grade::Club => "Club",
            Grade::Tuned => "Tuned",
            Grade::Works => "Works",
            Grade::Kit => "Kit",
            Grade::Exclusive => "Exclusive",
            Grade::OneOff => "One-off",
        }
    }
}

/// The kit of a part, or the bonus for several parts of its vendor: its name with how much of it is on the car, and its
/// bonuses (the reached ones true).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KitText {
    pub title: String,
    pub bonuses: Vec<(String, bool)>,
}

/// A rolled modifier: what it changes and by how much (`High-rev power`, `+6.1%`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mod {
    pub name: String,
    pub value: String,
}

impl Mod {
    /// `High-rev power +6.1%`
    pub fn text(&self) -> String {
        format!("{} {}", self.name, self.value)
    }
}

/// What a part can do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// On the car.
    Fitted,
    /// A stage that stays on, with a higher one of it on the car.
    Under,
    /// The car's, not on it.
    Owned,
    ForSale,
    /// Why it cannot be bought or fitted now.
    Blocked(String),
    /// Not a part: the wheels.
    Opens,
}

/// A part that a fit takes off with it (an NA tune the turbo).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Off {
    pub kind: String,
    pub stage: u8,
    /// `NA tune, stage 1`
    pub name: String,
    pub maker: String,
    pub grade: Grade,
}

/// One part of a kind.
#[derive(Clone, Debug, PartialEq)]
pub struct PartRow {
    pub key: PartKey,
    /// The whole name (`Turbo stage 3`).
    pub name: String,
    /// Its stage's word (`Stage 3`, `Racing`); empty where the kind has one stage.
    pub stage: String,
    /// `Original`, `Standard`, or who made it.
    pub maker: String,
    /// The stage it goes on this car as (a kit's piece or an exclusive: maybe another than its own).
    pub col: u8,
    /// A list's second line (a kit and where its piece comes from).
    pub sub: String,
    /// What is to be said of it: what it is for, or where it lies.
    pub note: String,
    pub state: State,
    pub price: i64,
    /// It stays on for good.
    pub for_good: bool,
    /// What changes (`280 hp to 309 hp`), one a line.
    pub changes: Vec<String>,
    /// The power curve with it, when it differs.
    pub curve: Option<PowerCurve>,
    /// The bodies a racing modification can be bought with, as car IDs (none for any other part).
    pub bodies: Vec<String>,
    pub grade: Grade,
    /// A graded part's modifiers and serial number.
    pub mods: Vec<Mod>,
    pub serial: String,
    /// The car's power and weight with it on.
    pub figures: [String; 2],
    /// What it brings when sold (None: it cannot be sold).
    pub sell: Option<i64>,
    /// How much of the car's limit on graded parts is used with it on (1: all of it).
    pub limit: f32,
    pub kit: Option<KitText>,
    /// What else comes off when it goes on.
    pub off: Vec<Off>,
    /// The stages of the same maker the player has to have first (its state says it in words).
    pub needs: Vec<u8>,
    /// Another part has to be on the car first.
    pub later: bool,
}

impl PartRow {
    /// `Stage 3, Corvane`
    pub fn title(&self) -> String {
        match self.stage.as_str() {
            "" => self.maker.clone(),
            s => format!("{s}, {}", self.maker),
        }
    }

    /// It is the player's, and could go on this car or is on it.
    fn mine(&self) -> bool {
        match self.state {
            State::Fitted | State::Owned => true,
            State::Blocked(_) => matches!(self.key.which, Which::Owned(_)),
            _ => false,
        }
    }
}

/// A kind of part: a slot of the car.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Kind {
    /// The `PartKinds` ID; `wheels` for the wheels.
    pub id: String,
    pub name: String,
    /// The car is offered it, or has it.
    pub offered: bool,
    /// The stages its page has a column for, the original part first.
    pub stages: Vec<(u8, String)>,
    /// The original part, GT2's own stages, then the makers' parts.
    pub rows: Vec<PartRow>,
}

impl Kind {
    /// The part on the car (the wheels: what is on is in their one row).
    pub fn on(&self) -> Option<&PartRow> {
        self.rows.iter().find(|r| r.state == State::Fitted).or(self.rows.first().filter(|_| self.id == wheels::KIND))
    }

    /// The original part.
    fn original(&self) -> Option<&PartRow> {
        self.rows.iter().find(|r| r.key.stage == 0 && r.key.which == Which::Standard)
    }
}

/// A tile of the Shop.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Category {
    /// Its pictures' name (`turbo`).
    pub id: String,
    pub name: String,
    /// Its kinds, places in [`Model::kinds`].
    pub kinds: Vec<usize>,
}

/// One value of a setting.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cell {
    /// Which value of the setting (front 0, rear 1, a gear's place).
    pub at: u8,
    pub text: String,
    /// The value and the range's ends, in GT2's steps.
    pub value: i32,
    pub min: i32,
    pub max: i32,
    pub least: String,
    pub most: String,
    /// Where the fitted part came set, and that value's text.
    pub came: i32,
    pub came_text: String,
    /// The part of the range a graded part opened: the ends without it, and the part's grade.
    pub wider: Option<(i32, i32, Grade)>,
}

impl Cell {
    /// Where `v` is in the range, 0 to 1.
    pub fn place(&self, v: i32) -> f32 {
        ((v - self.min) as f32 / (self.max - self.min).max(1) as f32).clamp(0.0, 1.0)
    }
}

/// One line of the Settings: a setting's values, front and rear, or one.
#[derive(Clone, Debug, PartialEq)]
pub struct SetRow {
    /// The game's number of the setting.
    pub setting: u8,
    /// Its picture's name (`ride_height`).
    pub art: &'static str,
    pub name: String,
    pub cells: Vec<Cell>,
    pub help: String,
}

/// A group of settings.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SetTab {
    pub name: String,
    /// The values are front and rear.
    pub axles: bool,
    pub rows: Vec<SetRow>,
    /// What an empty tab says, and the kind of part that opens it.
    pub empty: String,
    pub opened_by: String,
}

/// The gear chart: the power against the speed in each gear (km/h or mph, W), and the top speed's text.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GearChart {
    pub gears: Vec<Vec<[f32; 2]>>,
    pub unit: String,
    pub note: String,
}

/// A run of the Machine Test.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TestRow {
    pub name: String,
    pub sub: String,
    /// The car's best, or that there is none.
    pub best: String,
    /// What is told under the picture.
    pub lines: Vec<String>,
}

/// Everything the page shows, worked out by the game.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Model {
    /// The car as it is drawn (a racing modification is another car's model).
    pub car_id: String,
    pub car_title: String,
    pub car_root: Option<PathBuf>,
    pub color: Option<u32>,
    /// The shop's wheel on it (None: its own).
    pub wheel: Option<u32>,
    pub car_name: String,
    /// Power, weight.
    pub figures: [String; 2],
    /// How much of the car's limit on graded parts is used (0: no graded part is on).
    pub limit: f32,
    /// When the graded parts for sale change, in days (None: none are sold).
    pub days: Option<u32>,
    pub credits: i64,
    /// Why the car cannot have parts (then there are no pages).
    pub refused: Option<String>,
    /// The Shop's tiles.
    pub cats: Vec<Category>,
    /// The car's slots, in the Installed page's order.
    pub kinds: Vec<Kind>,
    /// Every kit's pieces (none: no kits are sold).
    pub kits: Vec<PartRow>,
    /// The loose parts that do not fit this car.
    pub loose: Vec<PartRow>,
    /// The one-off for sale that does not fit this car (one that does is with its kind).
    pub one_off: Option<PartRow>,
    /// The car's own wheels, then those the shops sell (empty: they have none for it).
    pub wheels: Vec<wheels::Wheel>,
    pub sets: Vec<SetTab>,
    /// The settings tab the gear chart belongs to.
    pub gear_tab: Option<usize>,
    pub curve: Option<PowerCurve>,
    pub gears: GearChart,
    /// The three presets: what each holds (None: empty).
    pub presets: [Option<String>; 3],
    /// A setting was changed since the page was entered.
    pub changed: bool,
    pub tests: Vec<TestRow>,
}

impl Model {
    pub fn kind(&self, id: &str) -> Option<(usize, &Kind)> {
        self.kinds.iter().enumerate().find(|(_, k)| k.id == id)
    }

    /// Every part of the car's kinds.
    pub fn rows(&self) -> impl Iterator<Item = &PartRow> {
        self.kinds.iter().flat_map(|k| &k.rows)
    }

    /// The graded parts for sale that can go on this car now and were not always there: the Budget and Club ones always are,
    /// and a stage whose lower ones are missing waits for them. The one-off comes first, whatever it waits for.
    pub fn fresh(&self) -> impl Iterator<Item = &PartRow> {
        let of = |c: &Category| c.kinds.clone();
        let rows = self.cats.iter().flat_map(of).filter_map(|k| self.kinds.get(k)).flat_map(|k| &k.rows);
        let rows = rows.filter(|r| matches!(r.key.which, Which::Stock(_)));
        let once = rows.clone().filter(|r| r.grade == Grade::OneOff).chain(&self.one_off);
        once.chain(rows.filter(|r| !r.later && !matches!(r.grade, Grade::Budget | Grade::Club | Grade::OneOff)))
    }
}

/// The page's parts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Space {
    Shop,
    Installed,
    Settings,
    Tests,
}

impl Space {
    pub(crate) const ALL: [(Space, &str); 4] = [
        (Space::Shop, "Shop"),
        (Space::Installed, "Installed"),
        (Space::Settings, "Settings"),
        (Space::Tests, "Machine Test"),
    ];
}

/// What an action asks the game for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Stay,
    Leave,
    /// Buy a part (`body`: a racing modification's, from 1), and fit it or not.
    Buy { key: PartKey, fit: bool, body: u8 },
    /// Fit an owned part (stage 0: the original part).
    Fit(PartKey),
    /// Sell an owned part that is not on the car.
    Sell(PartKey),
    /// Buy the shop's wheel with this number and fit it (0: the car's own back).
    Wheel(u32),
    /// Change value `at` of a setting by `by` steps.
    Step { setting: u8, at: u8, by: i32 },
    /// Put settings back to the fitted parts' own.
    Reset(Vec<u8>),
    /// All settings as they were when the page was entered.
    Revert,
    /// A preset (0 to 2) stored, put on the car, or emptied.
    Save(usize),
    Load(usize),
    Clear(usize),
    /// The other space (the game keeps what was changed).
    Space,
    /// Drive run `0` of [`Model::tests`].
    Run(usize),
}

/// What a question is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    Buy,
    /// Fit an owned part that takes another kind's off.
    Fit,
    Sell,
}

/// A sheet over the page.
#[derive(Clone, Debug, PartialEq)]
pub enum Sheet {
    /// Buy, fit or sell this part? (the answer lit: 0 yes (buy and fit), 1 buy only, 2 cancel; a racing modification's body).
    Ask { what: Ask, row: Box<PartRow>, answer: u8, body: u8 },
    /// The presets: the line (3: revert) and the button.
    Presets { line: u8, button: u8 },
    /// The wheels.
    Wheels(wheels::Place),
}

/// The Settings alone, as the page before a race has them ([`crate::prerace`]): no shop, no parts, no runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Only {
    /// The whole page.
    #[default]
    No,
    /// The settings and the car's presets.
    Settings,
    /// The settings of a car that is not the player's: it has no presets.
    Loaned,
}

/// What the pointer is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Back,
    Space(Space),
    /// A Shop tile or bar.
    Tile(usize),
    /// A part page's cell (line, column), and one of the parts beside the fitted one.
    Grid(usize, usize),
    Card(usize),
    /// A line of a list (the new parts, the kits, the runs).
    Row(usize),
    /// A slot of the Installed page, and a part of its list.
    Slot(usize),
    Own(usize),
    /// A group of settings, and a setting's value (line, value).
    Tab(usize),
    Bar(usize, usize),
    Answer(u8),
    Preset(u8, u8),
    Wheel(usize),
    /// A button named in the hints.
    Hint(usize),
}

/// A hint: the button, its word, and the action a click on it does (None: the directions).
pub(crate) type Hint = (&'static str, &'static str, Option<MenuAction>);

/// The page's state.
#[derive(Clone)]
pub struct GtAuto {
    open: bool,
    /// Only the Settings ([`GtAuto::open_settings`]).
    only: Only,
    pub model: Arc<Model>,
    pub space: Space,
    pub shop: Place,
    pub inst: Inst,
    /// The group and the line of the Settings, the value of the line, and whether the groups have the focus.
    pub tab: usize,
    pub line: usize,
    pub cell: usize,
    pub on_tabs: bool,
    /// The slider value held by the mouse (its setting and value).
    drag: Option<(u8, u8)>,
    /// The run of the Machine Test.
    pub test: usize,
    pub sheet: Option<Sheet>,
    /// The last thing done, shown until a game time.
    said: Option<(String, f64)>,
    /// When the page was entered (the panel's wait starts there).
    since: f64,
    pointer: Option<(f32, f32)>,
    pointer_active: bool,
    hover: Option<Hit>,
    wheel: f32,
}

impl Default for GtAuto {
    fn default() -> GtAuto {
        GtAuto {
            open: false,
            only: Only::No,
            model: Arc::default(),
            space: Space::Shop,
            shop: Place::default(),
            inst: Inst::default(),
            tab: 0,
            line: 0,
            cell: 0,
            on_tabs: false,
            drag: None,
            test: 0,
            sheet: None,
            said: None,
            since: 0.0,
            pointer: None,
            pointer_active: false,
            hover: None,
            wheel: 0.0,
        }
    }
}

impl GtAuto {
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The page for the car of `model`, at the Shop's first category.
    pub fn open(&mut self, model: Model, now: f64) {
        *self = GtAuto {
            open: true,
            model: Arc::new(model),
            since: now,
            pointer: self.pointer,
            ..GtAuto::default()
        };
        self.tab = self.model.sets.iter().position(|t| !t.rows.is_empty()).unwrap_or(0);
        self.on_tabs = self.setting().is_none();
        crate::log(&format!("screen GT Auto open: {}, {} parts", self.model.car_id, self.model.rows().count()));
    }

    /// The Settings alone, for the car of `model`.
    pub fn open_settings(&mut self, model: Model, only: Only, now: f64) {
        self.open(model, now);
        (self.only, self.space) = (only, Space::Settings);
    }

    /// The open page at run `k` of the Machine Test (back from it).
    pub fn show_tests(&mut self, k: usize) {
        self.go_space(Space::Tests);
        if self.space == Space::Tests {
            self.test = k.min(self.model.tests.len().saturating_sub(1));
        }
    }

    pub fn close(&mut self) {
        self.open = false;
        self.sheet = None;
        self.drag = None;
    }

    /// The car changed (a part, a setting): what is highlighted stays.
    pub fn set_model(&mut self, model: Model) {
        let was = self.shop_mark();
        let own = self.own_row().map(|r| r.key.clone());
        self.model = Arc::new(model);
        self.sheet = match self.sheet.take() {
            Some(Sheet::Wheels(w)) if !self.model.wheels.is_empty() => Some(Sheet::Wheels(wheels::Place { ask: None, ..w })),
            _ => None,
        };
        self.shop_back(was);
        self.own_back(own);
        self.clamp_settings();
        self.hover = self.pointer.and_then(|p| self.hit(p));
    }

    /// Shows `text` beside the car's figures until `until`.
    pub fn say(&mut self, text: String, until: f64) {
        self.said = Some((text, until));
    }

    fn go_space(&mut self, s: Space) -> Outcome {
        if self.space == s || self.model.refused.is_some() || self.only != Only::No {
            return Outcome::Stay;
        }
        self.space = s;
        self.sheet = None;
        self.drag = None;
        self.wheel = 0.0;
        self.shop.from_installed = false;
        Outcome::Space
    }

    /// The space `by` along from this one (none past the ends).
    fn space_by(&mut self, by: isize) -> Outcome {
        let here = Space::ALL.iter().position(|s| s.0 == self.space).unwrap_or(0);
        match here.checked_add_signed(by).and_then(|k| Space::ALL.get(k)) {
            Some((s, _)) => self.go_space(*s),
            None => Outcome::Stay,
        }
    }

    /// The runs' lines.
    pub(crate) fn test_rects(&self) -> impl Iterator<Item = (usize, [f32; 4])> + use<> {
        (0..self.model.tests.len()).map(|i| (i, [at::X, at::TOP + i as f32 * at::ROW_STEP, at::ROW_W, at::ROW_H]))
    }

    pub(crate) fn answer_rects() -> [[f32; 4]; 3] {
        [0.0, 1.0, 2.0].map(|k| {
            [
                at::X + at::PAD,
                at::ANSWER_Y + k * at::ANSWER_STEP,
                at::ROW_W - 2.0 * at::PAD,
                at::ANSWER_H,
            ]
        })
    }

    /// The question's buttons, with their answers.
    pub(crate) fn ask_rects(what: Ask, row: &PartRow) -> Vec<(u8, [f32; 4])> {
        let [x, y, w, h] = at::ASK;
        let all: &[u8] = if what == Ask::Buy && !row.for_good { &[0, 1, 2] } else { &[0, 2] };
        let n = all.len() as f32;
        let bw = (w - 60.0 - 16.0 * (n - 1.0)) / n;
        all.iter().enumerate().map(|(k, &a)| (a, [x + 30.0 + k as f32 * (bw + 16.0), y + h - 84.0, bw, 60.0])).collect()
    }

    /// The presets sheet's buttons: (line, button, box).
    pub(crate) fn slot_rects() -> Vec<(u8, u8, [f32; 4])> {
        let mut v = Vec::new();
        for line in 0..3u8 {
            for b in 0..3u8 {
                let x = at::SLOT_X + f32::from(b) * (at::SLOT_W + 8.0);
                let y = at::SLOT_Y + f32::from(line) * at::SLOT_STEP;
                v.push((line, b, [x, y, at::SLOT_W, at::SLOT_H]));
            }
        }
        let y = at::SLOT_Y + 3.0 * at::SLOT_STEP + 20.0;
        v.push((3, 0, [at::X + at::PAD, y, at::ROW_W - 2.0 * at::PAD, at::SLOT_H]));
        v
    }

    /// The hints' boxes, from the left; the last ends at the page's right edge. (The state knows no fonts: each is as wide as its letters
    /// ask.)
    pub(crate) fn hint_rects(&self) -> Vec<(Hint, [f32; 4])> {
        let hints = self.hints();
        // (a face's shape is short, its key's name longer)
        let letters = |s: &str| match s {
            CROSS | CIRCLE | SQUARE | TRIANGLE => 2.5,
            START => 5.0,
            L1_R1 => 7.0,
            s => s.chars().count() as f32,
        };
        let ws: Vec<f32> = hints.iter().map(|(k, w, _)| 40.0 + 18.5 * (letters(k) + letters(w))).collect();
        let k = (at::W / ws.iter().sum::<f32>()).min(1.0);
        let mut x = at::X + at::W - ws.iter().sum::<f32>() * k;
        hints
            .into_iter()
            .zip(ws)
            .map(|(h, w)| {
                let r = [x.round(), at::HINT_Y, (w * k).floor(), at::HINT_H];
                x += w * k;
                (h, r)
            })
            .collect()
    }

    pub fn hit(&self, p: (f32, f32)) -> Option<Hit> {
        if inside(at::BACK, p) {
            return Some(Hit::Back);
        }
        if let Some(k) = self.hint_rects().iter().position(|(h, r)| h.2.is_some() && inside(*r, p)) {
            return Some(Hit::Hint(k));
        }
        match &self.sheet {
            Some(Sheet::Ask { what, row, .. }) => {
                return Self::ask_rects(*what, row).into_iter().find(|(_, r)| inside(*r, p)).map(|(a, _)| Hit::Answer(a));
            }
            Some(Sheet::Wheels(w)) if w.ask.is_none() => return self.wheel_at(p).map(Hit::Wheel),
            Some(Sheet::Wheels(_)) => {
                let k = Self::answer_rects().iter().position(|r| inside(*r, p)).filter(|k| *k != 1)?;
                return Some(Hit::Answer(k as u8));
            }
            Some(Sheet::Presets { .. }) => {
                let hit = Self::slot_rects().into_iter().find(|(_, _, r)| inside(*r, p));
                return hit.map(|(l, b, _)| Hit::Preset(l, b));
            }
            None => {}
        }
        if self.model.refused.is_some() {
            return None;
        }
        for (r, s) in at::SPACE.into_iter().zip(Space::ALL.map(|s| s.0)) {
            if self.only == Only::No && inside(r, p) {
                return Some(Hit::Space(s));
            }
        }
        match self.space {
            Space::Shop => self.shop_hit(p),
            Space::Installed => self.installed_hit(p),
            Space::Settings => self.settings_hit(p),
            Space::Tests => self.test_rects().find(|(_, r)| inside(*r, p)).map(|(i, _)| Hit::Row(i)),
        }
    }

    /// One action from `source` (pointer positions in design units).
    pub fn apply(&mut self, a: MenuAction, source: Source) -> Outcome {
        match a {
            MenuAction::PointerMove { x, y } => {
                self.pointer = Some((x, y));
                self.pointer_active = true;
                if self.drag.is_some() {
                    return self.drag_to(x);
                }
                self.hover = self.hit((x, y));
                self.point();
                return Outcome::Stay;
            }
            MenuAction::PointerLeft => {
                self.pointer = None;
                self.hover = None;
                self.drag = None;
                return Outcome::Stay;
            }
            MenuAction::PointerRelease => {
                self.drag = None;
                self.hover = self.pointer.and_then(|p| self.hit(p));
                return Outcome::Stay;
            }
            _ => {}
        }
        self.pointer_active = source.is_pointer();
        let a = self.clicked(a);
        let out = match self.sheet {
            Some(_) => self.sheet_action(a),
            None => self.page_action(a),
        };
        self.hover = self.pointer.and_then(|p| self.hit(p));
        out
    }

    /// The pointer moved onto something: what follows it there.
    fn point(&mut self) {
        match (self.hover, &mut self.sheet) {
            (Some(Hit::Answer(k)), Some(Sheet::Ask { answer, .. })) => *answer = k,
            (Some(Hit::Answer(k)), Some(Sheet::Wheels(w))) => w.ask = Some(k),
            (Some(Hit::Wheel(i)), _) => self.select_wheel(i),
            (Some(Hit::Preset(l, b)), Some(Sheet::Presets { line, button })) => (*line, *button) = (l, b),
            (Some(Hit::Bar(i, c)), None) => (self.on_tabs, self.line, self.cell) = (false, i, c),
            (Some(Hit::Row(i)), None) if self.space == Space::Tests => self.test = i,
            (Some(h), None) if self.space == Space::Shop => self.shop_point(h),
            (Some(Hit::Own(i)), None) => self.own_point(i),
            _ => {}
        }
    }

    /// A click on a button named in the hints is that button, one on Back is Circle, and so is a right click.
    fn clicked(&self, a: MenuAction) -> MenuAction {
        match a {
            MenuAction::PointerPress(PointerButton::Secondary) => MenuAction::Back,
            MenuAction::PointerPress(PointerButton::Primary) => match self.pointer.and_then(|p| self.hit(p)) {
                Some(Hit::Back) => MenuAction::Back,
                Some(Hit::Hint(k)) => self.hints().get(k).and_then(|h| h.2).unwrap_or(a),
                _ => a,
            },
            _ => a,
        }
    }

    /// The whole lines the wheel has turned (up: above 0).
    fn turned(&mut self, lines: f32) -> i32 {
        self.wheel += lines;
        let whole = self.wheel.trunc();
        self.wheel -= whole;
        whole as i32
    }

    fn page_action(&mut self, a: MenuAction) -> Outcome {
        if self.model.refused.is_some() {
            return if a == MenuAction::Back { Outcome::Leave } else { Outcome::Stay };
        }
        match a {
            MenuAction::PagePrev => return self.space_by(-1),
            MenuAction::PageNext => return self.space_by(1),
            MenuAction::PointerPress(PointerButton::Primary) => {
                if let Some(Hit::Space(s)) = self.pointer.and_then(|p| self.hit(p)) {
                    return self.go_space(s);
                }
            }
            _ => {}
        }
        match self.space {
            Space::Shop => self.shop_action(a),
            Space::Installed => self.installed_action(a),
            Space::Settings => self.settings_action(a),
            Space::Tests => self.tests_action(a),
        }
    }

    fn tests_action(&mut self, a: MenuAction) -> Outcome {
        let over = self.pointer.and_then(|p| self.hit(p));
        match a {
            MenuAction::Back => return Outcome::Leave,
            MenuAction::Move(Dir::Up) => self.test = self.test.saturating_sub(1),
            MenuAction::Move(Dir::Down) if self.test + 1 < self.model.tests.len() => self.test += 1,
            MenuAction::Select if !self.model.tests.is_empty() => return Outcome::Run(self.test),
            MenuAction::PointerPress(PointerButton::Primary) => {
                if let Some(Hit::Row(i)) = over {
                    self.test = i;
                    return Outcome::Run(i);
                }
            }
            _ => {}
        }
        Outcome::Stay
    }

    /// Cross on a part: an owned one goes on (asked first when another kind's comes off with it), one for sale asks.
    fn choose(&mut self, r: &PartRow) -> Outcome {
        let ask = |what, answer| Some(Sheet::Ask { what, row: Box::new(r.clone()), answer, body: 1 });
        // (Cancel is lit first when something else comes off)
        match &r.state {
            State::Owned if r.off.is_empty() => return Outcome::Fit(r.key.clone()),
            State::Owned => self.sheet = ask(Ask::Fit, 2),
            State::ForSale => self.sheet = ask(Ask::Buy, if r.off.is_empty() { 0 } else { 2 }),
            State::Opens => self.open_wheels(),
            State::Fitted | State::Under | State::Blocked(_) => {}
        }
        Outcome::Stay
    }

    /// Square: kind `k`'s original part goes back on.
    fn original_back(&mut self, k: usize) -> Outcome {
        let Some(kind) = self.model.kinds.get(k) else { return Outcome::Stay };
        if kind.id == wheels::KIND {
            let own = self.model.wheels.first().filter(|w| w.state == State::Owned);
            return own.map_or(Outcome::Stay, |w| Outcome::Wheel(w.id));
        }
        match kind.original().filter(|r| r.state == State::Owned).cloned() {
            Some(r) => self.choose(&r),
            None => Outcome::Stay,
        }
    }

    /// Sell this part?
    fn ask_sale(&mut self, r: &PartRow) {
        if r.sell.is_some() {
            self.sheet = Some(Sheet::Ask { what: Ask::Sell, row: Box::new(r.clone()), answer: 2, body: 1 });
        }
    }

    fn sheet_action(&mut self, a: MenuAction) -> Outcome {
        let over = self.pointer.and_then(|p| self.hit(p));
        if let Some(w) = self.wheels() {
            return self.wheels_action(w, a, over);
        }
        let Some(sheet) = &mut self.sheet else { return Outcome::Stay };
        if a == MenuAction::Back {
            self.sheet = None;
            return Outcome::Stay;
        }
        let press = match a {
            MenuAction::Select | MenuAction::Start => true,
            MenuAction::PointerPress(PointerButton::Primary) => matches!(over, Some(Hit::Answer(_) | Hit::Preset(..))),
            _ => false,
        };
        match sheet {
            Sheet::Ask { what, row, answer, body } => {
                let all: Vec<u8> = Self::ask_rects(*what, row).iter().map(|(k, _)| *k).collect();
                let here = all.iter().position(|k| k == answer).unwrap_or(0);
                let turn = match a {
                    MenuAction::PagePrev | MenuAction::Move(Dir::Up) => -1i32,
                    MenuAction::PageNext | MenuAction::Move(Dir::Down) => 1,
                    _ => 0,
                };
                if turn != 0 && *what == Ask::Buy && row.bodies.len() > 1 {
                    let n = row.bodies.len() as i32;
                    *body = ((i32::from(*body) - 1 + turn).rem_euclid(n) + 1) as u8;
                }
                match a {
                    MenuAction::Move(Dir::Left) if here > 0 => *answer = all[here - 1],
                    MenuAction::Move(Dir::Right) if here + 1 < all.len() => *answer = all[here + 1],
                    _ => {}
                }
                if !press {
                    return Outcome::Stay;
                }
                if let (MenuAction::PointerPress(_), Some(Hit::Answer(k))) = (a, over) {
                    *answer = k;
                }
                let key = row.key.clone();
                let out = match (*what, *answer) {
                    (_, 2..) => Outcome::Stay,
                    (Ask::Buy, n) => Outcome::Buy { key, fit: n == 0, body: *body },
                    (Ask::Fit, _) => Outcome::Fit(key),
                    (Ask::Sell, _) => Outcome::Sell(key),
                };
                self.sheet = None;
                out
            }
            // (handled above)
            Sheet::Wheels(_) => Outcome::Stay,
            Sheet::Presets { line, button } => {
                match a {
                    MenuAction::Move(Dir::Up) => *line = line.saturating_sub(1),
                    MenuAction::Move(Dir::Down) => *line = (*line + 1).min(3),
                    MenuAction::Move(Dir::Left) => *button = button.saturating_sub(1),
                    MenuAction::Move(Dir::Right) => *button = (*button + 1).min(2),
                    _ => {}
                }
                if !press {
                    return Outcome::Stay;
                }
                let k = usize::from(*line);
                let held = self.model.presets.get(k).is_some_and(Option::is_some);
                let out = match (*line, *button) {
                    (3, _) if self.model.changed => Outcome::Revert,
                    (3, _) => Outcome::Stay,
                    (_, 0) if held => Outcome::Load(k),
                    (_, 1) => Outcome::Save(k),
                    (_, 2) if held => Outcome::Clear(k),
                    _ => Outcome::Stay,
                };
                if out != Outcome::Stay {
                    self.sheet = None;
                }
                out
            }
        }
    }

    /// What Cross does to a part.
    fn verb(r: &PartRow) -> Option<Hint> {
        let word = match r.state {
            State::Owned => "Fit",
            State::ForSale => "Buy",
            State::Opens => "Open",
            _ => return None,
        };
        Some((CROSS, word, Some(MenuAction::Select)))
    }

    /// The buttons of the page as it is.
    pub(crate) fn hints(&self) -> Vec<Hint> {
        let back = |word| (CIRCLE, word, Some(MenuAction::Back));
        let choose = (CROSS, "Choose", Some(MenuAction::Select));
        match &self.sheet {
            Some(Sheet::Wheels(w)) => return self.wheel_hints(*w),
            Some(Sheet::Ask { what, row, .. }) => {
                let mut v = vec![("Left / Right", "Answer", None)];
                if *what == Ask::Buy && row.bodies.len() > 1 {
                    v.push((L1_R1, "Body", Some(MenuAction::PageNext)));
                }
                v.extend([choose, back("Cancel")]);
                return v;
            }
            Some(Sheet::Presets { .. }) => return vec![choose, back("Close")],
            None => {}
        }
        if self.model.refused.is_some() {
            return vec![back("Back")];
        }
        match self.space {
            Space::Shop => self.shop_hints(),
            Space::Installed => self.installed_hints(),
            Space::Settings => self.settings_hints(),
            Space::Tests => vec![(CROSS, "Start", Some(MenuAction::Select)), (L1_R1, "Page", None), back("Back")],
        }
    }

    /// Left and Right change a value here (a line of the Settings).
    pub fn on_value(&self) -> bool {
        self.space == Space::Settings && self.sheet.is_none() && !self.on_tabs
    }

    /// The mouse holds a slider.
    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// The page's place as text (the game's state dump, while the page is open).
    pub fn place(&self) -> String {
        format!(
            "car {} space {:?} {} changed {} figures {} credits {} sheet {:?}",
            self.model.car_id,
            self.space,
            match self.space {
                Space::Shop => self.shop.text(),
                Space::Installed => self.inst.text(),
                Space::Settings => format!("tab {} line {} cell {} tabs {}", self.tab, self.line, self.cell, self.on_tabs),
                Space::Tests => format!("test {}", self.test),
            },
            self.model.changed,
            self.model.figures.join("    "),
            self.model.credits,
            self.sheet.as_ref().map(|s| match s {
                Sheet::Ask { what, row, answer, body } => format!("{what:?} {} {answer} body {body}", row.key),
                Sheet::Presets { line, button } => format!("presets {line} {button}"),
                Sheet::Wheels(w) => format!("wheels {} ask {:?}", w.sel, w.ask),
            }),
        )
    }
}

#[cfg(test)]
mod tests;
