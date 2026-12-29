//! The game: the one typed game state ([`Game`]), the 30 Hz tick and the state machine (Boot, Title,
//! Menu, Screen at G0; Loading, Race and Results at G2). The window binary (`apps/game`) and the headless script
//! ([`script`]) drive it the same way: they hand in each tick's input ([`TickInput`]) and draw what the state is.
//!
//! | Module | What |
//! |---|---|
//! | [`state`] | [`GameState`]: the states and the data each holds |
//! | [`front`] | [`Front`]: the draw side (the menu's assets, the tool screens); reads the game, never writes it |
//! | [`race`] | the race: built in Loading from OVol, driven through the physics Strategy, its HUD line and result |
//! | [`record`] | session recording ([`record::Recorder`]) and its headless replay ([`record::replay`]) |
//! | [`snapshot`] | the draw snapshot a tick ends with ([`Snapshot`]), the two the draw side keeps ([`Shots`]) and the blend |
//! | [`script`] | the headless run: a script of inputs on a simulated display, shots to PNGs, state dumps |
//!
//! One tick: (1) the devices sampled once: the pads' states the caller read since the last tick; (2) mapped to
//! actions; (3, 4) the state handles them and updates; (5) the events go to the observers; (7) a transition asked for
//! is applied; (6) the draw snapshot is written last, so it shows the state the tick ended in. Nothing in a tick reads
//! the wall clock: time is the tick count ([`TickClock`]).
//!
//! Menus run on the tick: the menu's rules get the tick's time; its animations are functions of time from a start
//! stamped by a tick, so the draw side shows them at the display's time inside the current tick (smooth at any
//! display rate, no picture of a later tick).

pub mod arcade;
/// LOOKLOD measurement: load-phase timing (`GTL_LOAD_TIMES`).
pub use draw::loadtime;
pub mod camlog;
pub mod difficulty;
pub mod drivers;
pub mod events;
pub mod files;
pub mod front;
pub mod garage;
pub mod ghost;
pub mod heard;
pub mod hit;
pub mod hitch;
pub mod library;
pub mod music;
pub mod song_strip;
pub mod lobby;
pub mod mixed;
pub mod options;
pub mod pace;
pub mod pad;
pub mod pause;
pub mod prerace;
pub mod race;
pub mod race_camera;
pub mod race_draw;
pub mod race_mirror;
pub mod race_stats;
pub mod record;
pub mod rumble;
pub mod saved;
pub mod saves;
pub mod script;
pub mod sim;
pub mod snapshot;
pub mod split;
pub mod split_draw;
pub mod state;
pub mod testing;
pub mod tube;
pub(crate) mod grid;
pub mod wheel_fx;
pub mod yawlog;

use std::path::PathBuf;

use engine_controller::PadSnapshot;
use engine_core::{Events, Observer, Rate, TickClock};
use input::pads::{PadEvent, Slots};
use input::{MenuAction, Source};
use menu::Layout;
use menu::dealers::Dealers;
use screens::ScreenKind;

/// The least time between two sounds of a slider the mouse drags, in seconds.
/// The game's tick rate. Every race runs inside the Classic profile's tick today (the modern physics steps inside
/// it), so the game's clock takes that profile's rate; the clock and the pacer carry it from here on.
pub const TICK_RATE: Rate = profile_classic::TICK_RATE;

const DRAG_SOUND_GAP: f64 = 0.1;

pub use front::Front;
pub use race::{DriveKey, DriveRequest};
pub use snapshot::{Shots, Snapshot};
pub use state::{Boot, GameState, LoadJob, RaceStep, Title};

/// One pad slot as the caller read it for a tick.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum PadRead {
    /// Not read this tick (an empty slot is checked about once a second: [`Game::pad_due`]).
    #[default]
    NotRead,
    /// Read: nothing in the slot.
    Empty,
    /// Read: the pad's states since the last tick, oldest first (one when it did not change; a press and release
    /// between two ticks gives both, so no press is lost to the tick's rate).
    States(Vec<PadSnapshot>),
}

/// What the draw side, the window or a script asks of the game (applied in the tick, in order).
#[derive(Clone, Debug, PartialEq)]
pub enum GameCommand {
    /// Back from a tool screen to the menu (Esc, the screen's button).
    ScreenBack,
    /// A note on the menu for `seconds`.
    Note(String, f64),
    /// A step for the Dealerships screen (`dealer ID`, `car ID`; the headless script's `screen STEP`).
    Dealers(String),
    /// Leave the game.
    Quit,
    /// The race cannot be shown (why): back to where it was started from, with a note.
    LeaveRace(String),
    /// Start a free drive: through Loading to Race.
    Drive(Box<DriveRequest>),
    /// A step for Arcade Mode's select (`car ID`, `course ID`; the headless script's `arcade STEP`, G5).
    Arcade(String),
    /// A step for the career's money and days (`credits N`, `day N`, `earn N`, `spend N`, `advance N`; the
    /// headless script's `career STEP`, C1). Saved like any garage change.
    Career(String),
    /// A step for the Garage page (`car ID`, `current ID`, `sort W`, `maker M`, `title T`, `import K`; the
    /// headless script's `garage STEP`, GARAGE), a purchase (`buy ID [PAINT]`, `get-in`; C2), or for the parts shop
    /// (`part STEP`, [`garage::shop`], P0a).
    Garage(String),
    /// The garage becomes this one (a dev tool, a test; recorded as the file's bytes).
    GarageLoad(Box<garage::Garage>),
    /// The window filled the screen or not (F11; `true`: it does), so the Options page shows it.
    FullScreen(bool),
    /// A free drive on course COURSE (`-`: the default course) with the garage's current car (GARAGE).
    DriveCurrent(String),
    /// A step for the event halls (`open HALL`, `show ID`, `enter ID`; the headless script's `events STEP`, C7).
    Events(String),
    /// The careers as the save folder has them now (the answer to [`GameEvent::Career`]).
    Careers(Box<garage::careers::Careers>),
    /// The memory cards as their folder has them now (the answer to [`GameEvent::Cards`], when they changed).
    Cards(Box<garage::cards::Offers>),
    /// The menu's page of that name (a new career begins at the dealerships).
    ShowPage(String),
    /// How many songs the player has of their own (the window listed them): the Music page's rows for them.
    MySongs(usize),
}

/// One item of a tick's input, in the order it came.
#[derive(Clone, Debug, PartialEq)]
pub enum InputItem {
    /// A keyboard or mouse action (pointer positions in design units).
    Action(MenuAction, Source),
    Command(GameCommand),
    /// A drive key of player 1 went down (true) or up (false); the game keeps which are held.
    Key(DriveKey, bool),
    /// The same of player 2 to 4 (1 to 3 here), when that player is on the keyboard.
    PlayerKey(u8, DriveKey, bool),
    /// A key as it is, for a control or a player that waits for one (Options).
    KeyPressed(engine_controller::keys::Key),
    /// A character typed while a name is changed ([`saves::ERASE`]: the one before the caret out).
    Typed(char),
    /// The next song or the one before (the keyboard's keys for it).
    Music(music::Skip),
}

/// Everything a tick gets from outside: the pads read for it, and keyboard, mouse and commands in order. The pads'
/// actions go after the first `pads_after` items (0: before them all, as a window that reads its pads at the tick).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TickInput {
    pub pads: [PadRead; 4],
    pub items: Vec<InputItem>,
    pub pads_after: usize,
}

impl TickInput {
    pub fn action(&mut self, a: MenuAction, s: Source) {
        self.items.push(InputItem::Action(a, s));
    }

    pub fn command(&mut self, c: GameCommand) {
        self.items.push(InputItem::Command(c));
    }
}

/// What happened in a tick (observers: the log, later the recorder and sound).
#[derive(Clone, Debug, PartialEq)]
pub enum GameEvent {
    /// The game entered a state (its name).
    Entered(&'static str),
    PadConnected(u8),
    PadDisconnected(u8),
    /// A line worth logging.
    Said(String),
    /// A setting changed in the game (the pause menu's Settings): its cfg key and value. The window writes it to
    /// `game.cfg`; a replay and a headless run only log it.
    Setting(String, String),
    /// The save file's new bytes (the garage changed: an autosave, GARAGE). The session's save folder gets them
    /// ([`garage::Writer`]); a replay only logs it.
    Save(garage::SaveBytes),
    /// The Library page asked for something (the window's service does it; a replay only logs it).
    Library(library::Ask),
    /// The Library page opened: the car and the course last driven in Arcade Mode, for its Export car and Export
    /// track (None: no drive yet).
    LibraryLast(Option<library::Last>, Option<library::Last>),
    /// Options' "Try all graphics again" (the window forgets what it noted about them; a replay only logs it).
    GraphicsAgain,
    /// The ghosts to keep (a new one was driven): their own file beside the save gets them (the same writer).
    SaveGhosts(ghost::KeptGhosts),
    /// The long race to keep, or that it is over ([`saved`]): its own file beside the career gets it (the same writer).
    SaveRace(Option<Box<saved::SavedRace>>),
    /// The Saves page asked for something done to a career's file ([`garage::careers::Desk`] does it).
    Career(garage::careers::Op),
    /// A page shows the memory cards: their folder is looked at again ([`garage::cards::Desk`] does it).
    Cards,
    Quit,
}

/// One player's view (question 9: two players' views from the start; only player 1's is used before split screen).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerView {
    pub player: u8,
    /// The view is drawn.
    pub active: bool,
    /// Where on the screen, fractions of the window: x, y, width, height.
    pub viewport: [f32; 4],
}

/// The players' views.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Views {
    pub players: [PlayerView; 2],
}

impl Default for Views {
    fn default() -> Views {
        Views {
            players: [
                PlayerView {
                    player: 0,
                    active: true,
                    viewport: [0.0, 0.0, 1.0, 1.0],
                },
                PlayerView {
                    player: 1,
                    active: false,
                    viewport: [0.0, 0.5, 1.0, 0.5],
                },
            ],
        }
    }
}

/// The session: what is installed and how the game was started.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Session {
    /// The OVol roots the game reads content from.
    pub roots: Vec<PathBuf>,
    /// The titles found in them (`gt1` .. `gt4`), at Boot.
    pub titles: Vec<String>,
    /// The editions whose cars the session's lists show (tags: another disc's cars beside GT2's own). A recording
    /// names them; one from before them, or from a game without them, has none, so its lists stay as they were.
    pub editions: Vec<String>,
    /// The same for the courses: a recording from before mods had tracks names only the cars' editions.
    pub course_editions: Vec<String>,
    /// Boot goes straight to the menu (no title screen): the headless scripts and the tools' "open at" start.
    pub skip_title: bool,
    /// The controller options (G2b; a recording keeps them in its start folder).
    pub controls: pad::Controls,
    /// The leagues' own events (a recording keeps them in its start folder; one from before them has none).
    pub programs: events::programs::Programs,
    /// The save folder the garage is written to (GARAGE; None: nothing is written, as in a replay).
    pub store: Option<PathBuf>,
    /// The garage the session starts with (read from the save folder; a recording keeps it in its start folder).
    pub garage: garage::Garage,
    /// The GT2 saves offered for import (only read; a recording keeps them), the files that cannot be used, and where the
    /// player puts them.
    pub imports: Vec<garage::Import>,
    pub refused: Vec<garage::cards::Refused>,
    pub import_hint: String,
    /// Where they are read from, to look again while they are shown (None: never, as in a replay).
    pub cards: Option<garage::cards::Place>,
    /// What the start has to tell the player (a save that could not be read), shown in the menu once.
    pub notice: Option<String>,
    /// The ghosts kept from earlier sessions. None: ghosts last for this session only (a replay, no save folder, or
    /// a ghost file that must not be written over).
    pub ghosts: Option<ghost::KeptGhosts>,
    /// The careers in the save folder and which is played (a recording keeps the list in its start folder). None: there is
    /// no save folder, or the recording is from before there was more than one career: the title's New Game and Load Game
    /// stay closed then, and its Start Game goes on with whatever garage the session has.
    pub careers: Option<garage::careers::Careers>,
    /// The long race saved with the career (a recording keeps it in its start folder).
    pub saved: Option<saved::SavedRace>,
    /// What was in its place in the save folder, for the writer.
    pub race_file: saved::RaceFile,
}

/// The input state: the pads' mappers and repeat timers, each slot's newest state, the drive keys held.
#[derive(Debug, Default)]
pub struct InputState {
    pub slots: Slots,
    /// Each slot's newest state (None: no pad seen); the race reads the first one there is.
    pub pads: [Option<engine_controller::PadSnapshot>; 4],
    /// Select with R1 or L1 on each slot: a skip of the music ([`music::Combo`]). Not in the dump.
    combos: [music::Combo; 4],
    /// Player 1's drive keys held ([`DriveKey::bit`]), and the others'.
    pub keys: u16,
    pub others: [u16; pad::players::PLAYERS - 1],
    /// Whose controller comes back.
    desk: pad::players::Desk,
    /// The controllers of the race's players.
    lost: pad::lost::Watch,
    /// The inputs the race took in its last tick, player 1's first ([`pad::players`]).
    pub players: pad::players::PlayerInputs,
    /// The keyboard's race presses of this tick (pause, the pause menu's moves and confirm).
    presses: race::KeyPresses,
}

/// The menu system's state: the layout (fixed for a run), the menu, the Dealerships screen and the Garage page.
pub struct MenuSystem {
    pub layout: Layout,
    pub menu: menu::Menu,
    pub dealers: Dealers,
    pub garage: menu::garage::GarageScreen,
    pub options: menu::options::OptionsScreen,
    pub library: menu::options::OptionsScreen,
    pub saves: menu::options::OptionsScreen,
    pub music: menu::options::OptionsScreen,
    pub gtauto: menu::gtauto::GtAuto,
    pub events: menu::events::EventHall,
}

/// The one game state. Each part has one writer: the game, through [`Game::tick`].
pub struct Game {
    pub clock: TickClock,
    pub state: GameState,
    pub session: Session,
    pub menu: MenuSystem,
    pub views: Views,
    pub input: InputState,
    pub events: Events<GameEvent>,
    /// The race while the state is Loading(Race), Race or Results.
    pub race: Option<race::RaceSession>,
    /// The free drive Loading builds.
    pub request: Option<DriveRequest>,
    /// Arcade Mode's select: its lists are read once, on its first open, and kept with their cursors.
    pub arcade: Option<arcade::Arcade>,
    /// Arcade Mode's lists read ahead on a worker from the first menu tick (the window takes them when it first
    /// opens; the same lists whenever the read finished). Not part of the state: it is content, not input.
    arcade_lists: Prefetch<arcade::Lists>,
    /// Arcade Mode's page before its lists are read (its first page, from the layout alone): what the page shows
    /// while the left column's focus is on Arcade Mode.
    pub arcade_idle: Option<menu::arcade::Shot>,
    /// The player's garage (GARAGE): the cars owned and the current car. Written only through
    /// [`Game::garage_changed`] (the page's rows, the top bar, the Arcade's Home Garage and the autosave follow).
    pub garage: garage::Garage,
    /// The garage car (its place in the garage) of the drive asked for last, when it is one.
    driving: Option<usize>,
    /// GT2's parts shop, opened by the first `garage part` step.
    shop: Option<garage::shop::Shop>,
    /// GT Auto's work on the current car, while its page is open.
    desk: Option<garage::gtauto::Desk>,
    /// The installed events, read when the first hall opens, and the event being driven.
    event_book: Option<events::book::Book>,
    running: Option<events::Running>,
    /// The page before a race, while it loads and shows. Its line in the dump is there only then.
    pub pre: Option<prerace::PreRace>,
    /// The page the race under way was started from, for Pause's Quit race.
    pub waiting: Option<prerace::PreRace>,
    /// The long race saved at its last stop. Its line in the dump is there only when there is one.
    pub saved: Option<saved::SavedRace>,
    /// The field drawn for an event's race last and its tick (the recorder writes it down), and on a replay the fields
    /// the recording has, by tick. Not in the dump: a race's field is in its request.
    pub drawn_field: Option<(u64, Vec<mixed::Rival>)>,
    pub recorded_fields: Option<std::collections::BTreeMap<u64, Vec<mixed::Rival>>>,
    /// The styles the last race's opponents were dealt, with the tick, for a recording; and a
    /// recording's own, for a replay.
    pub drawn_styles: Option<(u64, drivers::Dealt)>,
    pub recorded_styles: Option<std::collections::BTreeMap<u64, drivers::Dealt>>,
    /// The top bar's texts: the current car (its name and its line: power, weight, drive), the credits, the day.
    pub top: garage::TopBar,
    /// When the last autosave was asked (game time; the icon shows for a while after).
    pub saved_at: Option<f64>,
    /// The session's ghosts and the Ghost chip's setting (GHOST). Not in the dump: a ghost is a picture of a lap,
    /// read by the drawing only, and the state is the same with it on or off.
    pub ghosts: ghost::Ghosts,
    /// The menu sounds asked for so far and the last one ([`menu::cue`]). Sound only: not in the dump.
    pub cues: (u32, Option<menu::cue::Cue>),
    /// Whose changed vibration is felt, and to which tick ([`rumble`]). Not in the dump.
    buzz: Option<(usize, u64)>,
    /// Whether the controller in each slot has motors (None: not known), from the pad thread. For the Options page's words:
    /// not in the dump.
    pub shakes: [Option<bool>; 4],
    /// How often the Library page asked for something (for the menus' sounds: nothing on the page moves then). Not in the
    /// dump.
    library_asks: u32,
    /// The Music page's songs, read on a worker from the first menu tick, and what was asked of it. Not in the dump.
    pub music: music::Page,
    /// The Saves page's level and what is being entered on it.
    pub saves: saves::Page,
    /// The memory cards were shown at the last tick. Not in the dump.
    cards_shown: bool,
    /// The career the session ends for.
    leave: Option<garage::careers::Next>,
    /// The window's own options (the Options page changes them, the window follows the snapshot's). Not in the dump.
    pub host: options::Host,
    /// A driving control waiting for its button (Options), and until when.
    capture: Option<(options::Capture, f64)>,
    /// Where the mouse went while a page that fills the screen was open (the menu under it is told before the next
    /// click it gets). Not in the dump.
    mouse: Option<MenuAction>,
    /// The last action and whether it was refused (a direction held against an edge is refused once).
    refused: Option<MenuAction>,
    /// When a slider the mouse drags was last heard ([`DRAG_SOUND_GAP`]).
    drag_heard: f64,
    /// The menu page the title screen opened (Options, Library) and the title as it was: Back goes there again. Forgotten
    /// when another page is shown.
    from_title: Option<(usize, menu::title::TitleList)>,
    /// A transition asked for this tick (applied at the tick's end).
    next: Option<GameState>,
    /// Input that came while booting, kept for the first state that takes input.
    deferred: Vec<InputItem>,
    quit: bool,
    /// The draw snapshot the last tick wrote (not part of the dump: it is made from the state).
    snapshot: Snapshot,
    /// The session's own modern ([`pad::Controls::turn_physics`]): its knobs when it started modern, else the defaults. Fixed for a run (made from the session at the start).
    modern: physics::PhysicsChoice,
}

impl Game {
    /// A game at Boot over `session`'s roots, with the menu `layout`.
    pub fn new(session: Session, layout: Layout) -> Game {
        let menu = menu::Menu::new(&layout);
        let mut dealers = Dealers::new(session.roots.clone());
        dealers.credits = session.garage.progress.credits;
        let mut garage_page = menu::garage::GarageScreen::new();
        garage_page.import_hint = session.import_hint.clone();
        garage_page.set_imports(saves::import_rows(&session));
        let start_garage = session.garage.clone();
        let ghosts = session.ghosts.clone().map(|g| g.0).unwrap_or_default();
        let arcade_idle = Some({
            let mut s = arcade::Arcade::new(Vec::new(), Vec::new()).shot();
            s.focus = false;
            s
        });
        // modern's knobs as the session has them, with either physics on (the Options page turns it on and off)
        let modern = physics::PhysicsChoice {
            model: physics::ModelKind::Modern,
            ..session.controls.physics.clone()
        };
        let snapshot = Snapshot {
            tick: 0,
            rate: TICK_RATE,
            state: GameState::Boot(Boot::default()),
            menu: menu.clone(),
            dealers: None,
            gtauto: None,
            events: None,
            pre_race: None,
            race: None,
            arcade: None,
            garage: None,
            top: garage::TopBar::of(None, session.controls.units, &session.garage.progress),
            saved_at: None,
            race_saved: None,
            cues: (0, None),
            music: Default::default(),
            options: None,
            keys: Default::default(),
            keyboard: false,
            host: options::Host::default(),
        };
        let top = snapshot.top.clone();
        let saved = session.saved.clone();
        Game {
            clock: TickClock::new(TICK_RATE),
            state: GameState::Boot(Boot::default()),
            session,
            menu: MenuSystem {
                layout,
                menu,
                dealers,
                gtauto: Default::default(),
                events: Default::default(),
                garage: garage_page,
                options: Default::default(),
                library: Default::default(),
                saves: Default::default(),
                music: Default::default(),
            },
            views: Views::default(),
            input: InputState::default(),
            events: Events::new(),
            race: None,
            request: None,
            arcade: None,
            arcade_lists: Prefetch::NotStarted,
            arcade_idle,
            garage: start_garage,
            shop: None,
            desk: None,
            event_book: None,
            running: None,
            pre: None,
            waiting: None,
            saved,
            drawn_field: None,
            recorded_fields: None,
            drawn_styles: None,
            recorded_styles: None,
            driving: None,
            top,
            saved_at: None,
            cues: (0, None),
            refused: None,
            drag_heard: f64::NEG_INFINITY,
            mouse: None,
            buzz: None,
            shakes: [None; 4],
            library_asks: 0,
            music: Default::default(),
            saves: Default::default(),
            cards_shown: false,
            leave: None,
            host: options::Host::default(),
            capture: None,
            ghosts,
            from_title: None,
            next: None,
            deferred: Vec::new(),
            quit: false,
            snapshot,
            modern,
        }
    }

    /// The draw snapshot the last tick wrote.
    pub fn snapshot(&self) -> &Snapshot {
        &self.snapshot
    }

    /// Game time of the last tick, seconds.
    pub fn now(&self) -> f64 {
        self.clock.seconds()
    }

    /// Whether pad slot `i` is to be read for the next tick (an empty slot about once a second).
    pub fn pad_due(&self, i: usize) -> bool {
        self.input.slots.due(i, self.clock.draw_seconds(1.0))
    }

    /// Whether a controller is in pad slot `i`.
    pub fn pad_connected(&self, i: usize) -> bool {
        self.input.slots.connected().contains(&(i as u8))
    }

    /// The game asked to quit.
    pub fn quit(&self) -> bool {
        self.quit
    }

    /// One tick: input in, the state updated, events to `observers`, a transition at the end.
    pub fn tick(&mut self, input: TickInput, observers: &mut [&mut dyn Observer<GameEvent>]) {
        self.clock.advance();
        if self.state == GameState::Menu && matches!(self.arcade_lists, Prefetch::NotStarted) {
            let roots = self.session.roots.clone();
            self.arcade_lists = Prefetch::start("arcade-lists", move || {
                let ph = draw::loadtime::Phase::start();
                let l = arcade::Lists::read(&roots);
                ph.done("arcade: car and course lists read ahead (worker)");
                l
            });
        }
        if self.state == GameState::Menu {
            self.music.read_ahead(&self.session.roots);
        }
        let now = self.now();
        // 1, 2: the pads read for this tick, to actions
        let mut items = std::mem::take(&mut self.deferred);
        // the keyboard and mouse input that came before the pads changed goes first
        let mut rest = input.items;
        let later = rest.split_off(input.pads_after.min(rest.len()));
        items.extend(rest);
        let mut pad_ev = Vec::new();
        let mut pad_states = Vec::new();
        self.input.presses = race::KeyPresses::default();
        let had = self.input.pads.map(|p| p.is_some());
        for (i, p) in input.pads.iter().enumerate() {
            match p {
                PadRead::NotRead => {}
                PadRead::Empty => {
                    self.input.pads[i] = None;
                    self.input.combos[i] = Default::default();
                    self.input.slots.feed(i, None, now, &mut pad_ev);
                }
                PadRead::States(states) => {
                    for s in states {
                        let (s, menus) = self.pad_read(i, s);
                        if self.capture.is_some() {
                            pad_states.push((i, s));
                        }
                        self.input.slots.feed(i, Some(menus), now, &mut pad_ev);
                        self.input.pads[i] = Some(s);
                    }
                }
            }
        }
        self.pads_changed(had, now);
        let captured = self.capture_pads(&pad_states, now);
        for e in pad_ev {
            match e {
                PadEvent::Action(..) if captured => {}
                PadEvent::Connected(i) => {
                    self.events.push(GameEvent::PadConnected(i));
                    let whose = self.whose(i);
                    self.menu.menu.note(format!("Controller {} connected{whose}", i + 1), now, 4.0);
                }
                PadEvent::Disconnected(i) => {
                    self.events.push(GameEvent::PadDisconnected(i));
                    let whose = self.whose(i);
                    self.menu
                        .menu
                        .note(format!("Controller {} disconnected{whose}", i + 1), now, 4.0);
                }
                PadEvent::Action(i, a) => items.push(InputItem::Action(a, Source::Pad(i))),
            }
        }
        items.extend(later);
        // 3, 4: the state handles its input and updates
        for item in items {
            let asked = match &item {
                InputItem::Action(a, _) => Some((*a, self.place())),
                _ => None,
            };
            self.handle(item, now);
            if let Some((a, before)) = asked {
                self.cue(a, &before, now);
            }
        }
        self.update(now);
        self.cards_look();
        // 5: observers
        self.events.notify(observers);
        // 7: the transition
        if let Some(next) = self.next.take() {
            self.enter(next, observers);
        }
        // 6: the draw snapshot (after the transition: the picture shows the state the tick ended in)
        self.snapshot = Snapshot::of(self, Some(&self.snapshot));
    }

    /// Where the menus are, for their sounds: the page open and what is highlighted on it. Empty where the menus take
    /// no input (a race that runs, a tool screen, loading).
    fn place(&self) -> String {
        let m = &self.menu;
        let page = match &self.state {
            GameState::Menu if m.gtauto.is_open() => {
                // (owned parts fitted change neither the page nor the money, only the car)
                format!("gtauto {} {}", m.gtauto.place(), self.garage.dump_line())
            }
            GameState::Menu if m.events.is_open() => format!("events {}", m.events.place()),
            GameState::Menu if m.dealers.is_open() => format!("dealers {}", m.dealers.place()),
            GameState::Menu if m.options.is_open() => {
                // (a setting changed is a move too: the row's value is part of the place)
                format!("options {} {:?} {:?}", m.options.place(), m.options.row(), m.menu.hover)
            }
            GameState::Menu if m.library.is_open() => {
                format!("library {} {:?} {}", m.library.place(), m.menu.hover, self.library_asks)
            }
            GameState::Menu if m.saves.is_open() => {
                format!("saves {} {} {:?}", m.saves.place(), self.saves.text(), m.menu.hover)
            }
            GameState::Menu if m.music.is_open() => {
                format!("music {} {:?} {}", m.music.place(), m.menu.hover, self.music.asks.chosen.0)
            }
            GameState::Menu if m.garage.is_open() => format!("garage {} {:?}", m.garage.place(), m.menu.hover),
            GameState::Menu => {
                let n = &m.menu;
                // (a tile's screen opens after the sound is chosen: the tick's update takes it)
                let asked = n.asked();
                format!("menu {} {:?} {:?} {:?} {:?} {} {asked}", n.page, n.selected, n.side, n.hover, n.panel, n.notes.len())
            }
            GameState::Arcade => {
                // (the card's chips that are the session's)
                let c = &self.session.controls;
                format!("{:?} {:?} {:?} {:?}", self.arcade, m.menu.hover, c.physics.model, self.ghosts.show)
            }
            GameState::PreRace => self.pre_place(),
            GameState::Title(state::Title { list: Some(l), .. }) => format!("title {l:?}"),
            GameState::Title(_) | GameState::Results => String::new(),
            GameState::Race(RaceStep::Paused) => {
                let r = self.race.as_ref();
                let c = &self.session.controls;
                format!("pause {:?} {:?} {}", r.map(|r| (r.pause, r.resume)), c.units, c.hud)
            }
            _ => return String::new(),
        };
        format!("{page} {} {:?}", self.state.name(), self.next)
    }

    /// The sound of action `a`, the menus at `before` when it came, at `now`.
    fn cue(&mut self, a: MenuAction, before: &str, now: f64) {
        if before.is_empty() {
            return;
        }
        let pointer = matches!(a, MenuAction::PointerMove { .. });
        let value = match self.state {
            // (the mouse is heard only while it drags a slider)
            _ if pointer => {
                matches!(self.state, GameState::Menu | GameState::PreRace)
                    && self.menu.gtauto.is_open()
                    && self.menu.gtauto.dragging()
            }
            GameState::PreRace if self.menu.gtauto.is_open() => self.menu.gtauto.on_value(),
            GameState::PreRace => self.pre.as_ref().is_some_and(|p| p.page.on_value()),
            GameState::Menu if self.menu.gtauto.is_open() => self.menu.gtauto.on_value(),
            GameState::Menu => self.menu.options.is_open() && self.menu.options.on_value(),
            GameState::Race(_) => self.race.as_ref().is_some_and(|r| r.pause.page == pause::PausePage::Settings),
            _ => false,
        };
        let moved = self.place() != before;
        let mut cue = menu::cue::cue(a, moved, value);
        if matches!(self.state, GameState::Title(_)) && moved && (self.next.is_some() || self.quit) {
            cue = Some(menu::cue::Cue::Start);
        }
        // (the Results page and the title leave on a press; nothing else there is refused)
        if matches!(self.state, GameState::Title(_) | GameState::Results) && !moved {
            return;
        }
        if pointer {
            if cue.is_none() || now - self.drag_heard < DRAG_SOUND_GAP {
                return;
            }
            self.drag_heard = now;
        }
        let refused = cue == Some(menu::cue::Cue::Refuse);
        if refused && self.refused == Some(a) {
            return;
        }
        self.refused = refused.then_some(a);
        if cue.is_some() {
            self.cues = (self.cues.0.wrapping_add(1), cue);
        }
    }

    fn handle(&mut self, item: InputItem, now: f64) {
        match item {
            InputItem::Command(GameCommand::Quit) => {
                self.quit = true;
                self.events.push(GameEvent::Quit);
            }
            InputItem::Command(GameCommand::LeaveRace(why)) => {
                if matches!(self.state, GameState::Race(_)) {
                    self.race_refused(&why, now);
                }
            }
            InputItem::Music(skip) => self.music.skip(skip),
            InputItem::Command(GameCommand::MySongs(n)) => self.music.mine = n,
            InputItem::Command(GameCommand::Note(text, secs)) => self.menu.menu.note(text, now, secs),
            InputItem::Command(GameCommand::Dealers(step)) => {
                if let Err(e) = self.menu.dealers.script_at(&step, now) {
                    self.events.push(GameEvent::Said(format!("dealers: {e}")));
                }
                self.show_exclusives(false);
            }
            InputItem::Command(GameCommand::Garage(step)) if step.starts_with("part ") => {
                self.part_step(&step["part ".len()..], now);
            }
            InputItem::Command(GameCommand::Garage(step)) if self.buy_step(&step, now) => {}
            InputItem::Command(GameCommand::Garage(step)) => {
                let r = self.menu.garage.script(&step, now);
                match r {
                    Ok(out) => self.garage_outcome(out, now),
                    Err(e) => self.events.push(GameEvent::Said(e)),
                }
            }
            InputItem::Command(GameCommand::Career(step)) => match self.garage.progress.step(&step) {
                Ok(said) => {
                    self.events.push(GameEvent::Said(said));
                    self.career_changed(now);
                }
                Err(e) => self.events.push(GameEvent::Said(e)),
            },
            InputItem::Command(GameCommand::Events(step)) => self.events_step(&step, now),
            InputItem::Command(GameCommand::GarageLoad(g)) => {
                self.garage = *g;
                self.garage_changed(true, now);
            }
            InputItem::Command(GameCommand::DriveCurrent(course)) if matches!(self.state, GameState::Boot(_)) => {
                self.deferred.push(InputItem::Command(GameCommand::DriveCurrent(course)));
            }
            InputItem::Command(GameCommand::DriveCurrent(course)) => match self.garage.drive_request(&course) {
                Ok(req) => {
                    self.handle(InputItem::Command(GameCommand::Drive(Box::new(req))), now);
                    if self.next == Some(GameState::Loading(LoadJob::Race)) {
                        self.driving = self.garage.current;
                    }
                }
                Err(e) => {
                    self.events.push(GameEvent::Said(format!("drive: {e}")));
                    self.menu.menu.note(format!("Free drive: {e}"), now, 6.0);
                }
            },
            InputItem::Command(GameCommand::Arcade(step)) if step.starts_with("ghost ") => {
                // GHOST: `arcade ghost off|best`, the Ghost chip's setting (with or without the card open)
                match ghost::GhostShow::parse(step["ghost ".len()..].trim()) {
                    Some(s) => {
                        self.ghosts.show = s;
                        if let Some(r) = self.race.as_mut() {
                            r.ghost.set_show(s);
                        }
                        self.arcade_sync();
                    }
                    None => self
                        .events
                        .push(GameEvent::Said(format!("arcade: {step}: off or best"))),
                }
            }
            InputItem::Command(GameCommand::Arcade(step)) if step.starts_with("lobby ") => {
                if let Err(e) = self.lobby_script(&step["lobby ".len()..]) {
                    self.events.push(GameEvent::Said(e));
                }
            }
            InputItem::Command(GameCommand::Arcade(step)) => {
                let r = match self.arcade.as_mut() {
                    Some(a) => a.script(&step, now),
                    None => Err("arcade: not open".into()),
                };
                match r {
                    Ok(arcade::Outcome::Lobby { before, course }) => self.open_lobby(before, course, Source::Keyboard),
                    Ok(out) => self.arcade_outcome(out),
                    Err(e) => self.events.push(GameEvent::Said(e)),
                }
            }
            // (held keys are kept in every state: one let go or pressed outside the race must count in the next one)
            InputItem::Key(k, down) => {
                if down {
                    self.input.keys |= k.bit();
                } else {
                    self.input.keys &= !k.bit();
                }
            }
            InputItem::PlayerKey(p, k, down) => {
                if let Some(keys) = usize::from(p).checked_sub(1).and_then(|p| self.input.others.get_mut(p)) {
                    *keys = if down { *keys | k.bit() } else { *keys & !k.bit() };
                }
            }
            InputItem::KeyPressed(k) => self.capture_key(k, now),
            InputItem::Typed(c) => self.typed(c),
            InputItem::Command(GameCommand::Careers(c)) => self.careers_read(*c),
            InputItem::Command(GameCommand::Cards(o)) => self.cards_read(*o),
            InputItem::Command(GameCommand::ShowPage(name)) if matches!(self.state, GameState::Boot(_)) => {
                self.deferred.push(InputItem::Command(GameCommand::ShowPage(name)));
            }
            InputItem::Command(GameCommand::ShowPage(name)) => match self.menu.layout.page_index(&name) {
                Some(k) => self.menu.menu.go_page(&self.menu.layout, k, now),
                None => self.events.push(GameEvent::Said(format!("no menu page {name:?}"))),
            },
            InputItem::Command(GameCommand::FullScreen(on)) => {
                if self.host.fullscreen != on {
                    self.host.fullscreen = on;
                    self.events.push(GameEvent::Setting("fullscreen".into(), if on { "on" } else { "off" }.into()));
                }
            }
            InputItem::Command(GameCommand::Drive(req)) if matches!(self.state, GameState::Boot(_)) => {
                self.deferred.push(InputItem::Command(GameCommand::Drive(req)));
            }
            InputItem::Command(GameCommand::Drive(req)) => {
                if matches!(
                    self.state,
                    GameState::Menu | GameState::Results | GameState::Title(_) | GameState::Arcade
                ) {
                    self.request = Some(*req);
                    self.running = None;
                    self.driving = None;
                    self.next = Some(GameState::Loading(LoadJob::Race));
                } else {
                    self.events
                        .push(GameEvent::Said(format!("drive: not from {}", self.state.name())));
                }
            }
            // a slider let go: GT Auto's alone
            InputItem::Action(MenuAction::PointerRelease, _)
                if !matches!(self.state, GameState::Menu | GameState::PreRace) || !self.menu.gtauto.is_open() => {}
            // the paused race: the pause menu takes the pads' and the keyboard's menu actions
            InputItem::Action(a, src) if self.state == GameState::Race(RaceStep::Paused) => self.pause_action(a, src),
            InputItem::Command(GameCommand::ScreenBack) => {
                if matches!(self.state, GameState::Screen(_)) {
                    self.next = Some(GameState::Menu);
                }
            }
            InputItem::Action(a, _) if self.back_to_title(a) => {}
            InputItem::Action(a, src) => match &mut self.state {
                GameState::Boot(_) => self.deferred.push(InputItem::Action(a, src)),
                GameState::Title(t) => match &mut t.list {
                    Some(l) => {
                        let m = &mut self.menu.menu;
                        match a {
                            MenuAction::PointerMove { x, y } => {
                                (m.pointer, m.pointer_active) = (Some((x, y)), true);
                            }
                            MenuAction::PointerLeft => m.pointer = None,
                            _ => m.pointer_active = src.is_pointer(),
                        }
                        t.idle_ticks = 0;
                        if let Some(row) = l.apply(a, m.pointer) {
                            self.title_row(row, now);
                        }
                    }
                    None => {
                        if t.leaves_on(a) {
                            self.next = Some(GameState::Menu);
                        }
                    }
                },
                GameState::Menu => {
                    let m = &mut self.menu;
                    if let MenuAction::PointerMove { .. } | MenuAction::PointerLeft = a {
                        let full = m.gtauto.is_open() || m.events.is_open() || m.dealers.is_open();
                        self.mouse = full.then_some(a);
                    }
                    if m.gtauto.is_open() {
                        let out = m.gtauto.apply(a, src);
                        self.gtauto_outcome(out, now);
                    } else if m.events.is_open() {
                        let out = m.events.apply(a, src, now);
                        self.hall_outcome(out, self.session.controls.pre_race, now);
                    } else if m.dealers.is_open() {
                        let out = m.dealers.apply_at(a, src, now);
                        self.dealers_outcome(out, now);
                        self.show_exclusives(false);
                    } else if m.garage.is_open() {
                        self.garage_action(a, src, now);
                    } else if let Some(p) = m.rows_open() {
                        self.rows_action(p, a, src, now);
                    } else {
                        if let (MenuAction::PointerPress(_), Some(to)) = (a, self.mouse.take()) {
                            m.menu.apply(&m.layout, to, src, now);
                        }
                        m.menu.apply(&m.layout, a, src, now);
                    }
                }
                // a tool screen: the keyboard and mouse go to the tool (draw side); a pad's B goes back
                GameState::Screen(_) => {
                    if a == MenuAction::Back {
                        self.next = Some(GameState::Menu);
                    }
                }
                // (nothing is started on a page that is not shown yet)
                GameState::Loading(LoadJob::PreRace)
                    if !matches!(a, MenuAction::PointerMove { .. } | MenuAction::PointerLeft) => {}
                GameState::Loading(_) => self.deferred.push(InputItem::Action(a, src)),
                GameState::PreRace => self.pre_action(a, src, now),
                // the race reads the pads' states, not their menu actions; the keyboard's presses go to it
                GameState::Race(_) => {
                    if src == Source::Keyboard {
                        let p = &mut self.input.presses;
                        match a {
                            MenuAction::Start | MenuAction::Back => p.pause = true,
                            MenuAction::Move(input::Dir::Up) => p.up = true,
                            MenuAction::Move(input::Dir::Down) => p.down = true,
                            MenuAction::Select => p.confirm = true,
                            _ => {}
                        }
                    }
                }
                GameState::Results => {
                    // a license test or a Machine Test: X drives it again
                    if a == MenuAction::ButtonX && self.retry_test() {
                        return;
                    }
                    if matches!(a, MenuAction::Select | MenuAction::Back | MenuAction::Start)
                        || a == MenuAction::PointerPress(input::PointerButton::Primary)
                    {
                        let next = self.after_race(true, now);
                        self.next = Some(next);
                    }
                }
                GameState::Arcade => {
                    // Arcade Mode is a page of the menu: the mouse moves over the menu as always (the left column
                    // stays clickable); a click on another left column item leaves the page for that item's
                    let m = &mut self.menu;
                    if let MenuAction::PointerMove { .. } | MenuAction::PointerLeft = a {
                        m.menu.apply(&m.layout, a, src, now);
                        return;
                    }
                    if let MenuAction::PointerPress(input::PointerButton::Primary) = a {
                        if matches!(m.menu.hover, Some(menu::state::Hit::Hotspot(_))) {
                            m.menu.apply(&m.layout, a, src, now);
                            if m.layout.view_of(m.menu.page) != Some(menu::layout::ARCADE_VIEW) {
                                self.next = Some(GameState::Menu);
                            }
                            // the arcade row again: its page stays entered
                            m.menu.screens.retain(|s| s != menu::ARCADE_SCREEN);
                        }
                        return;
                    }
                    if self.lobby_action(a, src, now) {
                        return;
                    }
                    // (a starting grid, which only a script opens with the page on, starts its race)
                    let was = self.arcade.as_ref().filter(|x| !x.grid).map(|x| (x.seed, x.last.clone()));
                    let out = match self.arcade.as_mut() {
                        Some(x) => x.apply(a, now),
                        None => arcade::Outcome::Leave,
                    };
                    match out {
                        arcade::Outcome::Lobby { before, course } => self.open_lobby(before, course, src),
                        arcade::Outcome::Drive { owned, mode, .. } if self.session.controls.pre_race => {
                            self.arcade_outcome(out);
                            if let Some((seed, last)) = was {
                                self.page_before(prerace::Origin::Arcade { seed, last }, vec![owned], mode == race::RaceMode::Rally);
                            }
                        }
                        out => self.arcade_outcome(out),
                    }
                }
            },
        }
    }

    /// The title screen at the start: what can be chosen depends on what is installed.
    fn title(&self) -> Title {
        use menu::title::{Row, TitleList};
        let content = !self.session.titles.is_empty();
        let gt2 = self.session.titles.iter().any(|t| t == "gt2");
        let careers = self.session.careers.as_ref().filter(|_| self.view_page(menu::layout::SAVES_VIEW).is_some());
        let list = TitleList::new(|r| match r {
            Row::Start => content && careers.is_none_or(|c| c.runs()),
            Row::New => gt2 && careers.is_some(),
            Row::Load => content && careers.is_some_and(|c| !c.list.is_empty()),
            Row::Library | Row::Options | Row::Exit => true,
        });
        Title { idle_ticks: 0, list: self.session.controls.title_list.then_some(list) }
    }

    /// Row `row` of the title screen chosen.
    fn title_row(&mut self, row: menu::title::Row, now: f64) {
        use menu::title::Row;
        let GameState::Title(Title { list: Some(list), .. }) = self.state else { return };
        let page = match row {
            Row::Start => None,
            Row::Options => self.view_page(menu::layout::OPTIONS_VIEW),
            Row::Library => {
                let l = &self.menu.layout;
                self.view_page(menu::layout::LIBRARY_VIEW).or_else(|| l.page_index("Library"))
            }
            Row::Exit => {
                self.quit = true;
                self.events.push(GameEvent::Quit);
                return;
            }
            Row::New | Row::Load => self.view_page(menu::layout::SAVES_VIEW),
        };
        if let Some(k) = page {
            self.menu.menu.go_page(&self.menu.layout, k, now);
            self.from_title = Some((k, list));
            match self.menu.rows_shown() {
                Some(p) => {
                    self.menu.menu.side = None;
                    self.rows_enter(p);
                    if row == Row::New {
                        self.saves_enter(true);
                    }
                }
                // (a layout whose Library is an empty page)
                None => self.menu.menu.to_side(&self.menu.layout),
            }
        }
        self.next = Some(GameState::Menu);
    }

    /// Back on the page the title screen opened: the title again, as it was. False: it is not that.
    fn back_to_title(&mut self, a: MenuAction) -> bool {
        let Some((page, list)) = self.from_title else { return false };
        let m = &self.menu;
        if a != MenuAction::Back
            || self.state != GameState::Menu
            || m.menu.page != page
            || m.menu.panel.is_some()
            || m.options.listening().is_some()
            || (m.saves.is_open() && !self.saves.at_root())
        {
            return false;
        }
        for p in options::RowPage::ALL {
            self.menu.rows_mut(p).close();
        }
        self.from_title = None;
        // (the career starts on the menu's first page)
        self.menu.menu.go_page(&self.menu.layout, 0, self.clock.seconds());
        self.menu.menu.side = None;
        self.saves = Default::default();
        // (a career may have come or gone)
        let list = list.reopened(self.title().list);
        self.next = Some(GameState::Title(Title { idle_ticks: 0, list: Some(list) }));
        true
    }

    fn update(&mut self, now: f64) {
        match &mut self.state {
            GameState::Boot(b) => {
                if !b.checked {
                    b.checked = true;
                    self.session.titles = installed_titles(&self.session.roots);
                    let line = format!("installed titles: {:?}", self.session.titles);
                    self.events.push(GameEvent::Said(line));
                    if !self.garage.is_empty() {
                        // the garage the session started with (from the save: nothing to write back)
                        self.garage_changed(false, now);
                    }
                    if !self.session.titles.iter().any(|t| t == "gt2") {
                        // Plan 3: GT2 is the one requirement; the error screen comes with the installer flow
                        self.events.push(GameEvent::Said(
                            "no GT2 install found in the OVol roots: the menu runs with stand-ins".into(),
                        ));
                    }
                    self.next = Some(if self.session.skip_title {
                        GameState::Menu
                    } else {
                        GameState::Title(self.title())
                    });
                }
            }
            GameState::Title(t) => t.idle_ticks += 1,
            GameState::Menu => {
                self.save_settings(now, 1.0);
                self.from_title = self.from_title.filter(|f| f.0 == self.menu.menu.page);
                // the Garage page left (another item's page shown): its focus goes with it
                if self.menu.garage.is_open() && self.garage_page() != Some(self.menu.menu.page) {
                    self.menu.garage.close();
                }
                let shown = self.menu.rows_shown();
                for p in options::RowPage::ALL {
                    if self.menu.rows(p).is_open() && shown != Some(p) {
                        self.menu.rows_mut(p).close();
                        if p == options::RowPage::Saves {
                            self.saves = Default::default();
                        }
                    }
                }
                // (the page shows its rows with the focus on the side menu too)
                if let Some(p) = shown {
                    self.rows_sync(p);
                }
                for name in self.menu.menu.take_screens() {
                    if name == menu::ARCADE_SCREEN {
                        self.next = Some(if self.arcade.is_some() {
                            GameState::Arcade
                        } else {
                            GameState::Loading(LoadJob::Arcade)
                        });
                    } else if name == menu::garage::SCREEN {
                        // the Garage page shown (the Drive page's tile) and the focus into it
                        if let Some(k) = self.garage_page() {
                            if self.menu.menu.page != k {
                                self.menu.menu.go_page(&self.menu.layout, k, now);
                            }
                            self.menu.menu.side = None;
                        }
                        self.menu.garage.units = garage::units(self.session.controls.units);
                        self.menu.garage.open(now);
                    } else if let Some(p) = options::RowPage::ALL.into_iter().find(|p| p.view() == name) {
                        self.rows_enter(p);
                    } else if name == menu::gtauto::SCREEN {
                        self.open_gtauto(now);
                    } else if let Some(k) = menu::gtauto::TEST_SCREENS.iter().position(|s| *s == name) {
                        self.open_gtauto(now);
                        self.menu.gtauto.show_tests(k);
                    } else if let Some(h) = menu::events::Hall::parse(&name) {
                        self.open_hall(h, now);
                    } else if name == menu::dealers::used::SCREEN {
                        self.menu.dealers.units = garage::units(self.session.controls.units);
                        if self.menu.dealers.loaded() {
                            self.menu.dealers.open_used(self.garage.progress.day);
                        } else {
                            self.next = Some(GameState::Loading(LoadJob::UsedCars));
                        }
                    } else if name == menu::dealers::SCREEN {
                        self.menu.dealers.units = garage::units(self.session.controls.units);
                        if self.menu.dealers.loaded() {
                            self.menu.dealers.open();
                        } else {
                            self.next = Some(GameState::Loading(LoadJob::Catalog));
                        }
                    } else {
                        match ScreenKind::parse(&name) {
                            Some(k) => self.next = Some(GameState::Screen(k)),
                            None => self.events.push(GameEvent::Said(format!("no screen {name:?}"))),
                        }
                    }
                }
            }
            GameState::Screen(_) | GameState::Results => {}
            GameState::Arcade => self.arcade_sync(),
            GameState::PreRace => self.pre_save(now, 1.0),
            GameState::Loading(LoadJob::PreRace) => self.pre_load(now),
            GameState::Loading(LoadJob::Arcade) => {
                let ph = draw::loadtime::Phase::start();
                let mut lists = std::mem::replace(&mut self.arcade_lists, Prefetch::Taken)
                    .take()
                    .unwrap_or_else(|| arcade::Lists::read(&self.session.roots));
                lists.courses.retain(|c| arcade::offers(&c.line.id, &self.session.controls));
                if lists.gt2_arcade.is_empty() && lists.courses.iter().any(|c| c.volume.dir() == "gt2") {
                    let why = "arcade: this GT2 install does not have GT2's own course lists, so all its courses are shown; \
                               install GT2 again for them";
                    self.events.push(GameEvent::Said(why.into()));
                }
                let shown = &self.session.editions;
                lists.cars.retain(|c| c.edition.as_ref().is_none_or(|(t, _)| shown.contains(t)));
                let shown = &self.session.course_editions;
                lists.courses.retain(|c| ovol::models::records::catalog::edition_tag(&c.line.id).is_none_or(|t| shown.iter().any(|s| s == t)));
                let mut a = arcade::Arcade::of(lists);
                a.set_home(garage::home(&self.garage), garage::looks(&self.garage, self.shop.as_ref()));
                ph.done("arcade: car and course lists (taken from the read ahead)");
                self.events.push(GameEvent::Said(format!(
                    "arcade: {} cars, {} courses",
                    a.cars.len(),
                    a.courses.len()
                )));
                self.arcade = Some(a);
                self.arcade_sync();
                self.next = Some(GameState::Arcade);
            }
            GameState::Loading(LoadJob::Catalog) => {
                let ph = draw::loadtime::Phase::start();
                self.menu.dealers.open();
                ph.done("dealers: catalog open");
                self.next = Some(GameState::Menu);
            }
            GameState::Loading(LoadJob::UsedCars) => {
                let ph = draw::loadtime::Phase::start();
                self.menu.dealers.open_used(self.garage.progress.day);
                ph.done("used cars: catalog and lot open");
                self.next = Some(GameState::Menu);
            }
            GameState::Loading(LoadJob::Race) => {
                let mut req = self.request.clone().unwrap_or_default();
                // (only for a request that goes on with it, from Continue or from a Restart after a stop: the same event entered
                // anew on the same day, after the career went back to its backup, has the same seed)
                let on = req.kept.is_some() && self.session.controls.long_races;
                let kept = self.saved.as_ref().filter(|s| on && s.is_of(&req)).cloned();
                if let Some(k) = &kept {
                    // (Restart too: the race goes on from its last stop)
                    req.kept = k.request.kept.clone();
                }
                let fresh = req.field.is_none();
                let field = self.settle_field(&mut req);
                let ph = draw::loadtime::Phase::start();
                self.settle_driver(&mut req);
                let built = field.and_then(|()| race::build(&self.session.roots, &req, &self.session.controls));
                ph.done("race: session build (total)");
                match built {
                    Ok(r) => {
                        let arcade =
                            matches!(r.request.mode, race::RaceMode::Single { .. } | race::RaceMode::Split(_));
                        if fresh && r.request.field.is_some() && arcade {
                            self.keep_single(&r.request);
                            self.request = Some(r.request.clone());
                        }
                        self.keep_styles(&r.request);
                        let from = match (&req.garage, &req.car) {
                            (Some(g), _) => format!("garage car {}", garage::GarageCar::code_text(g.car)),
                            (None, Some(c)) => format!("car {c}"),
                            (None, None) if matches!(req.mode, race::RaceMode::License { .. }) => "the test's own".into(),
                            (None, None) => format!("license demo {}", req.demo),
                        };
                        for n in &r.notes {
                            self.events.push(GameEvent::Said(format!("free drive: {n}")));
                        }
                        self.events.push(GameEvent::Said(format!(
                            "free drive: {} with car {:#x} ({from})",
                            r.course_stem, r.car
                        )));
                        let mut r = r;
                        r.names = self.arcade_names();
                        self.name_event(r.naming());
                        self.machine_names(&mut r);
                        if let Some(k) = kept {
                            match k.restore(&mut r) {
                                Ok((how, said)) => {
                                    self.events.push(GameEvent::Said(format!("saved race: {}, {}; {how}", k.name, k.said)));
                                    r.told = said.map(|w| (w, physics::PhysicsModel::race(&r.model).clock + 8.0));
                                }
                                Err(e) => return self.race_refused(&format!("the saved race: {e}"), now),
                            }
                        }
                        if let (Some(course), Some(car)) = (&req.course, &req.car) {
                            let course = race::record_key(&self.session.roots, course);
                            r.session_best = self.garage.best_laps.get(&(course.clone(), car.clone())).copied();
                            r.kept_as = Some(course.clone());
                            // GHOST: a time trial or a rally plays the session's ghost for this course, car and physics
                            if req.mode.timed() {
                                let key = ghost::GhostKey {
                                    course,
                                    car: car.clone(),
                                    modern: physics::Physics::kind(&r.model) == physics::ModelKind::Modern,
                                };
                                let best = self.ghosts.take(&key);
                                r.ghost = ghost::GhostRun::new(key, self.ghosts.show, best);
                            }
                        }
                        self.race = Some(r);
                        self.next = Some(GameState::Race(RaceStep::Holding));
                    }
                    Err(e) => {
                        self.race_refused(&e, now);
                    }
                }
            }
            GameState::Race(step) => {
                let Some(r) = self.race.as_mut() else {
                    // no race: the pause menu's Restart or Quit race already asked for the next state
                    if self.next.is_none() {
                        self.next = Some(GameState::Menu);
                    }
                    return;
                };
                if self.input.lost.pauses(*step, self.clock.tick()) {
                    self.input.presses.pause = true;
                }
                let o = self.input.others;
                let raw = pad::players::raw(&self.session.controls, &self.input.pads, &[self.input.keys, o[0], o[1], o[2]]);
                self.input.lost.driven(&raw);
                self.input.players = race::drive_inputs(r, &raw, &self.input.presses);
                let stopped = |r: &race::RaceSession| r.model.world().cars.race_state.rows.first().is_some_and(|c| c.pit_timer > 0);
                let was = stopped(r);
                let stepped = race::tick(r, &self.input.players);
                // a long race is saved as the player's stop begins
                if !was && stopped(r) && self.session.controls.long_races && saved::is_long(r) {
                    let hall = self.running.as_ref().map_or(menu::events::Hall::Endurance, |x| x.hall);
                    let car = self.driving.and_then(|k| Some((k, self.garage.cars.get(k)?.id.clone())));
                    if let Some(s) = saved::SavedRace::of(r, hall, car, self.clock.tick()) {
                        r.saved_lap = Some(s.lap);
                        // (a Restart from here on goes back to this stop)
                        if let Some(q) = &mut self.request {
                            q.kept = s.request.kept.clone();
                        }
                        self.saved_at = Some(now);
                        self.events.push(GameEvent::SaveRace(Some(Box::new(s.clone()))));
                        self.saved = Some(s);
                    }
                }
                // GHOST: a new best lap is the session's ghost from now on (kept past a restart)
                if let Some((key, g)) = r.ghost.take_new() {
                    self.ghosts.keep(key, g);
                    // (at most the kept limit: the ones used longest ago go first)
                    self.ghosts.trim(ghost::chunk::LIMIT);
                    if self.session.ghosts.is_some() {
                        let kept = ghost::KeptGhosts(self.ghosts.clone());
                        self.events.push(GameEvent::SaveGhosts(kept));
                    }
                }
                match stepped {
                    Some(s) if s != *step => {
                        // into or out of the pause: its menu at rest (the first page, Continue)
                        if s == RaceStep::Paused || *step == RaceStep::Paused {
                            r.pause = pause::PauseMenu::default();
                        }
                        if *step == RaceStep::Paused {
                            self.input.lost.resumed();
                        }
                        *step = s;
                    }
                    Some(_) => {}
                    None => {
                        // G6: a time trial's best lap is kept (in the save)
                        let best = r.request.mode.timed()
                            .then(|| (r.kept_as.clone(), r.request.car.clone(), r.best_this_session()));
                        if let Some((Some(course), Some(car), Some(b))) = best {
                            self.keep_best_lap(course, car, b);
                        }
                        self.machine_finished(now);
                        self.event_finished(now);
                        self.next = Some(GameState::Results)
                    }
                }
            }
        }
    }

    /// The race cannot be driven or shown: back to where it was started from, saying why.
    fn race_refused(&mut self, e: &str, now: f64) {
        self.pre = None;
        self.events.push(GameEvent::Said(format!("free drive: {e}")));
        self.menu.menu.note(format!("Free drive: {e}"), now, 6.0);
        let next = self.after_race(false, now);
        if let (GameState::Arcade, Some(a)) = (next, self.arcade.as_mut()) {
            a.refused(format!("Did not start: {e}"));
        }
        self.next = Some(next);
    }

    /// A menu action while the race is paused (HUDPAUSE): the pause menu's (the mouse is not read there).
    fn pause_action(&mut self, a: MenuAction, src: Source) {
        if src == Source::Mouse {
            return;
        }
        let c = &self.session.controls;
        let Some(r) = self.race.as_mut() else {
            return;
        };
        let choice = r.pause.apply(a, r.physics_switch, c.units, c.hud);
        use pause::PauseChoice as P;
        let racing = r.racing;
        if let Some(p) = self.input.lost.gone().filter(|_| matches!(choice, P::Continue | P::Restart | P::SwitchPhysics)) {
            if self.drives_with(src, racing).is_none_or(|q| q == p) {
                self.drive_with(p, src);
            } else if choice == P::Continue {
                // split screen: another player's device cannot drive this one's car too
                return;
            }
        }
        let Some(r) = self.race.as_mut() else {
            return;
        };
        match choice {
            pause::PauseChoice::Stay => {}
            pause::PauseChoice::Continue => r.resume = true,
            pause::PauseChoice::Restart => self.restart("pause: restart"),
            pause::PauseChoice::Quit
                if r.request.mode.timed()
                    && physics::PhysicsModel::race(&r.model).laps_done > 0 =>
            {
                // G6: a time trial ends by Quit; with a lap done, its lap times go to Results (the best kept)
                self.events.push(GameEvent::Said("pause: time trial over".into()));
                if let (Some(course), Some(car), Some(b)) =
                    (r.kept_as.clone(), r.request.car.clone(), r.best_this_session())
                {
                    self.keep_best_lap(course, car, b);
                }
                self.next = Some(GameState::Results);
            }
            pause::PauseChoice::Quit => {
                // back to where the drive started: the page before the race, else the event's hall, Arcade Mode or the menu
                self.events.push(GameEvent::Said("pause: quit race".into()));
                if self.pre_back() {
                    return;
                }
                let next = self.after_race(false, self.now());
                self.next = Some(next);
            }
            pause::PauseChoice::SwitchPhysics => {
                self.session.controls.turn_physics(&self.modern, 1, true);
                let name = profiles::key(&self.session.controls.physics).to_string();
                self.restart(&format!("pause: physics {name}; the drive starts again"));
            }
            pause::PauseChoice::Units(u) => {
                self.session.controls.units = u;
                self.events
                    .push(GameEvent::Setting("units".into(), pad::units_word(u).into()));
            }
            pause::PauseChoice::Hud(on) => {
                self.session.controls.hud = on;
                self.events
                    .push(GameEvent::Setting("hud".into(), if on { "on" } else { "off" }.into()));
            }
        }
    }

    /// What an Arcade action or script step asked for (ARCADE2).
    fn arcade_outcome(&mut self, out: arcade::Outcome) {
        match out {
            arcade::Outcome::Stay => {}
            arcade::Outcome::Leave => {
                // out of the page: the side menu's focus on Arcade Mode, the page still shown
                self.menu.menu.to_side(&self.menu.layout);
                self.next = Some(GameState::Menu);
            }
            arcade::Outcome::Grid => {
                // G6: the Single Race's rivals, picked by building the race the card would drive
                let rivals = self
                    .arcade
                    .as_ref()
                    .and_then(|a| Some((a.picked()?, a.race_mode(), a.owned)));
                let Some(((course, car), mode, owned)) = rivals else {
                    return;
                };
                let (garage, own_setup, parts) = self.owned_garage(owned, mode == race::RaceMode::Rally);
                let mut req = DriveRequest {
                    course: Some(course),
                    car: Some(car),
                    garage,
                    own_setup,
                    parts,
                    paint: self.owned_color(owned),
                    mode,
                    ..DriveRequest::default()
                };
                let settled = self.settle_field(&mut req);
                // (only who is on the grid is asked for here)
                req.drivers = Some(drivers::Choice::Gt2);
                let got = settled.and_then(|()| race::lineup(&self.session.roots, &req, &self.session.controls)).map(|r| {
                    self.keep_single(&r.request);
                    let names = self.arcade_names();
                    // the grid's front first, the player's car (entry 0) left out
                    let field: Vec<(bool, &race::Entrant)> = (r.grid.iter().filter(|&&k| k > 0))
                        .filter_map(|&k| Some((mixed::tuned(r.request.field.as_deref(), k - 1), r.field.get(k)?)))
                        .collect();
                    field
                        .into_iter()
                        .map(|(tuned, e)| {
                            let id = e.id.clone().unwrap_or_default();
                            let name = names.get(&id).cloned().unwrap_or_else(|| id.clone());
                            (id, if tuned { format!("{name} (tuned)") } else { name })
                        })
                        .collect()
                });
                if let Err(e) = &got {
                    self.events.push(GameEvent::Said(format!("arcade: grid: {e}")));
                }
                if let Some(a) = self.arcade.as_mut() {
                    a.by_level = self.session.controls.difficulty.is_some();
                    a.show_grid(got);
                }
            }
            arcade::Outcome::Drive {
                car,
                course,
                owned,
                mode,
            } => {
                // a Home Garage car: a GT2 car with its own set-up drives on it (back to the Arcade after, as any
                // Arcade drive: `car` is kept)
                let (garage, own_setup, parts) = self.owned_garage(owned, mode == race::RaceMode::Rally);
                self.driving = owned;
                self.running = None;
                self.request = Some(DriveRequest {
                    course: Some(course),
                    car: Some(car),
                    garage,
                    own_setup,
                    parts,
                    paint: self.owned_color(owned),
                    mode,
                    ..DriveRequest::default()
                });
                self.next = Some(GameState::Loading(LoadJob::Race));
            }
            arcade::Outcome::Lobby { .. } => {}
            arcade::Outcome::Split => self.split_drive(),
            arcade::Outcome::SwitchPhysics => {
                // the card's physics chip: the pause menu's switch
                self.session.controls.turn_physics(&self.modern, 1, true);
                let name = profiles::key(&self.session.controls.physics).to_string();
                self.events.push(GameEvent::Said(format!("arcade: physics {name}")));
                self.arcade_sync();
            }
            arcade::Outcome::SwitchGhost => {
                // the card's Ghost chip: Off, Best lap
                self.ghosts.show = self.ghosts.show.next();
                self.events
                    .push(GameEvent::Said(format!("arcade: ghost {}", self.ghosts.show.label())));
                self.arcade_sync();
            }
        }
    }

    /// The garage car picked on the Arcade card (its set-up drives): a GT2 car, or another title's parts and
    /// settings. A rally goes on the car's own dirt tires when it has them, any other race not
    /// ([`garage::shop::Shop::for_race`]).
    fn owned_garage(
        &mut self,
        owned: Option<usize>,
        rally: bool,
    ) -> garage::Tuned {
        use cardb::shop::Item;
        let Some(k) = owned.filter(|k| *k < self.garage.cars.len()) else {
            return Default::default();
        };
        let mut g = self.garage.clone();
        g.current = Some(k);
        if Item::of("tires", garage::shop::DIRT).is_some_and(|i| g.cars[k].owns(i)) {
            let got = self.open_shop().and_then(|()| match &self.shop {
                Some(s) => s.for_race(&g.cars[k], rally).map_err(|e| e.to_string()),
                None => Ok(g.cars[k].clone()),
            });
            match got {
                Ok(c) => g.cars[k] = c,
                Err(e) => self.events.push(GameEvent::Said(format!("garage: the race's tires: {e}"))),
            }
        }
        g.drive_request("-").map_or_else(|_| Default::default(), |q| (q.garage, q.own_setup, q.parts))
    }

    /// Its color.
    fn owned_color(&self, owned: Option<usize>) -> Option<u32> {
        owned.and_then(|k| self.garage.cars.get(k)).and_then(|c| c.color)
    }

    /// The Arcade's car names by content ID (G6: the grid and the results name the rivals).
    fn arcade_names(&self) -> std::collections::HashMap<String, String> {
        self.arcade
            .as_ref()
            .map(|a| {
                let cars = a.cars.iter().map(|c| (c.id.clone(), c.label.clone()));
                cars.chain(a.courses.iter().map(|c| (c.id.clone(), c.label.clone())))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The Arcade card's units and physics follow the session's settings.
    fn arcade_sync(&mut self) {
        let c = &self.session.controls;
        if let Some(a) = self.arcade.as_mut() {
            a.units = garage::units(c.units);
            a.physics = profiles::name(&c.physics);
            a.ghost = self.ghosts.show;
            a.page = c.pre_race;
        }
    }

    /// The menu's Garage page (a view page), if the layout has one.
    fn garage_page(&self) -> Option<usize> {
        self.view_page(menu::layout::GARAGE_VIEW)
    }

    /// The menu's page of view `v`, if the layout has one.
    fn view_page(&self, v: &str) -> Option<usize> {
        let l = &self.menu.layout;
        (0..l.pages.len()).find(|&k| l.view_of(k) == Some(v))
    }

    /// A menu action while the focus is in the Garage page. The mouse also moves over the menu (the side menu stays
    /// clickable: a click on another item leaves the page for that item's).
    fn garage_action(&mut self, a: MenuAction, src: Source, now: f64) {
        let m = &mut self.menu;
        if let MenuAction::PointerMove { .. } | MenuAction::PointerLeft = a {
            m.menu.apply(&m.layout, a, src, now);
        }
        if a == MenuAction::PointerPress(input::PointerButton::Primary)
            && matches!(m.menu.hover, Some(menu::state::Hit::Hotspot(_)))
        {
            m.menu.apply(&m.layout, a, src, now);
            if m.layout.view_of(m.menu.page) != Some(menu::layout::GARAGE_VIEW) {
                m.garage.close();
            }
            // the Garage item again: its page stays entered
            let screens = m.menu.take_screens();
            m.menu.screens = screens.into_iter().filter(|s| s != menu::garage::SCREEN).collect();
            return;
        }
        let out = m.garage.apply(a, src, now);
        self.garage_outcome(out, now);
    }

    /// What a Garage page action asked for.
    fn garage_outcome(&mut self, out: menu::garage::Outcome, now: f64) {
        use menu::garage::Outcome;
        match out {
            Outcome::Stay => {}
            Outcome::Leave => {
                self.menu.garage.close();
                self.menu.menu.to_side(&self.menu.layout);
            }
            Outcome::Current(k) => match self.garage.set_current(k) {
                Ok(()) => {
                    let id = self.garage.cars[k].id.clone();
                    self.events
                        .push(GameEvent::Said(format!("garage: current car {k} {id}")));
                    self.garage_changed(true, now);
                }
                Err(e) => self.events.push(GameEvent::Said(e)),
            },
            Outcome::Import(k) => {
                let Some(i) = self.session.imports.get(k) else {
                    if let Some(r) = self.session.refused.get(k - self.session.imports.len()) {
                        self.menu.menu.note(format!("{}: {}.", r.name, r.why), now, 6.0);
                    }
                    return;
                };
                // cars only: the career's credits and day stay
                let added = self.garage.take_cars(&i.garage);
                let here = i.garage.cars.len() - added;
                let cars = |n: usize| if n == 1 { "1 car".to_string() } else { format!("{n} cars") };
                let mut said = format!("mported {} from {}", cars(added), i.name);
                if here > 0 {
                    said.push_str(&format!(" ({here} imported before)"));
                }
                self.events.push(GameEvent::Said(format!("garage: i{said} (read only)")));
                self.menu.menu.note(format!("I{said}"), now, 5.0);
                if added == 0 {
                    return;
                }
                self.garage_changed(true, now);
            }
            Outcome::AskSell(k) => match self.quote(k) {
                Ok(q) => self.menu.garage.ask_sell(k, q),
                Err(e) => {
                    self.events.push(GameEvent::Said(format!("garage: car {k} cannot be sold: {e}")));
                    self.menu.menu.note(e, now, 5.0);
                }
            },
            Outcome::Sell(k) => {
                // (the price worked out again: the sheet only shows it)
                let sold = self.quote(k).and_then(|q| Ok((self.garage.sell(k, q.get)?, q.get)));
                match sold {
                    Ok((car, get)) => {
                        let name = self.menu.garage.rows().get(k).map_or(car.id.clone(), |r| r.name.clone());
                        let cr = menu::dealers::buy::credits_text(get);
                        let left = self.garage.progress.credits;
                        self.events
                            .push(GameEvent::Said(format!("garage: sold {} for {get} Cr., {left} Cr. now", car.id)));
                        self.menu.menu.note(format!("Sold the {name} for {cr}"), now, 5.0);
                        if let Some(a) = self.arcade.as_mut() {
                            a.car_sold(k);
                        }
                        self.driving = None;
                        let sel = self.menu.garage.sel;
                        self.garage_changed(true, now);
                        self.menu.garage.stay_at(sel, now);
                    }
                    Err(e) => {
                        self.events.push(GameEvent::Said(format!("garage: car {k} not sold: {e}")));
                        self.menu.menu.note(e, now, 5.0);
                    }
                }
            }
        }
    }

    /// What garage car `k` brings, or why it cannot be sold.
    /// Its price new is its record's, else the price rule's, which needs every installed car (read when they are not
    /// yet).
    fn quote(&mut self, k: usize) -> Result<menu::garage::Quote, String> {
        let row = self.menu.garage.rows().get(k).map(|r| (r.id.clone(), r.price, r.root.clone()));
        let (id, price, root) = row.ok_or_else(|| format!("garage: no car {k}"))?;
        let price = price.or_else(|| {
            self.menu.dealers.load();
            self.menu.dealers.worth(&id)
        });
        self.garage.quote(k, price, root.as_ref())
    }

    /// GT Auto on the current car; without one, a note.
    pub(crate) fn open_gtauto(&mut self, now: f64) {
        if self.garage.current_car().is_none() {
            return self.menu.menu.note("Pick a current car in the Garage first.".into(), now, 5.0);
        }
        let opened = self.open_shop().and_then(|()| match &self.shop {
            Some(shop) => garage::gtauto::Desk::open(shop, &self.garage).map_err(|e| e.to_string()),
            None => Err("no parts shop".into()),
        });
        match opened {
            Ok(d) => {
                self.desk = Some(d);
                // (the kits name the events their pieces come from)
                if self.session.controls.graded_parts {
                    self.event_book();
                }
                if let Some(m) = self.gtauto_model() {
                    self.menu.gtauto.open(m, now);
                }
            }
            Err(e) => {
                self.events.push(GameEvent::Said(format!("gt auto: {e}")));
                self.menu.menu.note(format!("GT Auto: {e}"), now, 6.0);
            }
        }
    }

    /// The GT Auto page's model, worked out anew.
    fn gtauto_model(&self) -> Option<menu::gtauto::Model> {
        let (shop, d) = (self.shop.as_ref()?, self.desk.as_ref()?);
        let units = garage::units(self.session.controls.units);
        let name = |id: &str| {
            let named = self.event_book.as_ref().and_then(|b| Some(b.event_name(b.event(id)?)));
            named.unwrap_or_else(|| id.to_string())
        };
        let graded = self.session.controls.graded_parts.then_some(&name as garage::gtauto::EventNames<'_>);
        let mut m = garage::gtauto::model(shop, &self.garage, d, self.menu.garage.rows(), graded, units);
        m.tests = garage::machine::rows(&self.garage, self.session.controls.graded_parts, units);
        Some(m)
    }

    /// What a GT Auto action asked for: the garage changed, the page shown again. A setting is saved once it has
    /// stood for a second, or when the page is left.
    fn gtauto_outcome(&mut self, out: menu::gtauto::Outcome, now: f64) {
        use menu::gtauto::Outcome;
        match out {
            Outcome::Run(k) => return self.machine_start(k, now),
            Outcome::Stay => return,
            Outcome::Space => return self.save_settings(now, 0.0),
            Outcome::Leave => {
                self.save_settings(now, 0.0);
                self.menu.gtauto.close();
                self.desk = None;
                return;
            }
            _ => {}
        }
        let (Some(shop), Some(d)) = (&self.shop, &mut self.desk) else {
            return;
        };
        match self.garage.gtauto(shop, d, &out) {
            Ok(None) => {}
            Ok(Some(done)) => {
                if !done.parts {
                    d.unsaved = Some(now);
                    let units = garage::units(self.session.controls.units);
                    let mut m = (*self.menu.gtauto.model).clone();
                    match garage::gtauto::settings_changed(&mut m, shop, &self.garage, d, units) {
                        Ok(()) => self.menu.gtauto.set_model(m),
                        Err(e) => self.events.push(GameEvent::Said(format!("gt auto: {e}"))),
                    }
                } else {
                    d.unsaved = None;
                    self.garage_changed(true, now);
                    if let Some(m) = self.gtauto_model() {
                        self.menu.gtauto.set_model(m);
                    }
                }
                self.events.push(GameEvent::Said(format!("gt auto: {}", done.said)));
                if let Some(n) = done.note {
                    self.menu.gtauto.say(n, now + 4.0);
                }
            }
            Err(e) => {
                self.events.push(GameEvent::Said(format!("gt auto: {e}")));
                self.menu.gtauto.say(format!("Not done, {e}."), now + 5.0);
            }
        }
    }

    /// Saves settings changed `after` seconds ago or longer.
    pub(crate) fn save_settings(&mut self, now: f64, after: f64) {
        if self.desk.as_ref().and_then(|d| d.unsaved).is_some_and(|t| now - t >= after) {
            if let Some(d) = &mut self.desk {
                d.unsaved = None;
            }
            self.garage_changed(true, now);
        }
    }

    /// What a Dealerships action asked for.
    fn dealers_outcome(&mut self, out: menu::dealers::buy::Outcome, now: f64) {
        use menu::dealers::buy::Outcome;
        match out {
            Outcome::Stay => {}
            Outcome::Buy { .. } | Outcome::BuyUsed { .. } => {
                let stay_in = self.garage.current.and_then(|k| self.menu.garage.rows().get(k));
                let stay_in = stay_in.map(|r| r.name.clone());
                let done = match out {
                    Outcome::Buy { id, paint } => self.buy_car(&id, paint, now),
                    Outcome::BuyUsed { row } => self.buy_used(row, now),
                    _ => Ok(()),
                };
                match done {
                    Ok(()) => self.menu.dealers.bought(stay_in),
                    Err(e) => self.menu.dealers.refused(e),
                }
            }
            Outcome::GetIn => self.get_in_newest(now),
            Outcome::BuyExclusive { car, part } => {
                let done = self.buy_exclusive(&car, part, now);
                self.menu.dealers.exclusive_bought(done);
                self.show_exclusives(true);
            }
        }
    }

    /// The garage commands `buy ID [PAINT]` (PAINT from 1), `buy-used ROW` (the day's lot, from 1) and `get-in`.
    /// False: another step.
    fn buy_step(&mut self, step: &str, now: f64) -> bool {
        let w: Vec<&str> = step.split_whitespace().collect();
        let (id, paint) = match w.as_slice() {
            ["get-in"] => {
                self.get_in_newest(now);
                return true;
            }
            ["buy-used", row] => {
                match row.parse::<usize>().ok().and_then(|n| n.checked_sub(1)) {
                    // (a refusal is logged by buy_used)
                    Some(n) => _ = self.buy_used(n, now),
                    None => self.events.push(GameEvent::Said(format!("garage {step:?}: a row's number from 1"))),
                }
                return true;
            }
            ["buy", id] => (*id, Some(1)),
            ["buy", id, n] => (*id, n.parse::<usize>().ok().filter(|n| *n > 0)),
            _ => return false,
        };
        match paint {
            // (a refusal is logged by buy_car)
            Some(n) => _ = self.buy_car(id, n - 1, now),
            None => self.events.push(GameEvent::Said(format!("garage {step:?}: a paint's number from 1"))),
        }
        true
    }

    /// Buys car `id` in its paint `paint` at the dealers' price (`catalog::sale`), then saves. The one way a car is
    /// bought: the Dealerships page and the script both come here. Refused: the reason, and nothing changed.
    fn buy_car(&mut self, id: &str, paint: usize, now: f64) -> Result<(), String> {
        let p = self.purchase(id, paint);
        self.take_car(p, &format!("{id} paint {}", paint + 1), now)
    }

    /// Buys the car at `row` of the career day's used-car lot (or of the lot the Used Cars page is open on), then
    /// saves: the page and the script both come here.
    fn buy_used(&mut self, row: usize, now: f64) -> Result<(), String> {
        self.menu.dealers.load();
        self.menu.dealers.turn_lot(self.garage.progress.day);
        let p = self.menu.dealers.used_offer(row);
        let p = p.map(|o| garage::buy::Purchase {
            id: o.id,
            color: o.color,
            price: o.price,
            mileage_m: o.mileage_m.unwrap_or(0),
        });
        let what = p.as_ref().map_or_else(|_| "a car".into(), |p| p.id.clone());
        self.take_car(p, &format!("{what} (used, row {})", row + 1), now)
    }

    /// The purchase `p` of `what` made: the credits, the garage, the parts that come with the car, the save.
    fn take_car(&mut self, p: Result<garage::buy::Purchase, String>, what: &str, now: f64) -> Result<(), String> {
        let bought = p.and_then(|p| self.garage.buy(&p).map(|_| p));
        match bought {
            Ok(p) => {
                self.give_included_parts();
                self.events.push(GameEvent::Said(format!(
                    "garage: bought {what} for {} Cr., {} Cr. left",
                    p.price,
                    self.garage.progress.credits
                )));
                self.garage_changed(true, now);
                Ok(())
            }
            Err(e) => {
                self.events.push(GameEvent::Said(format!("garage: {what} not bought: {e}")));
                Err(e)
            }
        }
    }

    /// Car `id` in paint `paint` as the dealers sell it (the catalogs are read when they are not yet).
    fn purchase(&mut self, id: &str, paint: usize) -> Result<garage::buy::Purchase, String> {
        self.menu.dealers.load();
        let (sale, paints) = self.menu.dealers.offer(id)?;
        let price = match sale {
            catalog::sale::Sale::For(p) => p,
            catalog::sale::Sale::Not(why) => return Err(why.text().into()),
        };
        if paint >= paints.len().max(1) {
            return Err(format!("It has {} paints.", paints.len()));
        }
        Ok(garage::buy::Purchase {
            id: id.to_string(),
            color: menu::paint::key(id, &paints, paint),
            price,
            mileage_m: 0,
        })
    }

    /// The newest car becomes the current car (GT2's "get in now?").
    fn get_in_newest(&mut self, now: f64) {
        match self.garage.cars.len().checked_sub(1) {
            Some(k) => self.garage_outcome(menu::garage::Outcome::Current(k), now),
            None => self.events.push(GameEvent::Said("garage: no car to get in".into())),
        }
    }

    /// The garage changed: the page's rows (read from the catalog for the cars owned), the top bar, the Arcade's
    /// Home Garage; `save`: the save file's new bytes go out as an autosave ([`GameEvent::Save`]).
    pub fn garage_changed(&mut self, save: bool, now: f64) {
        // (the shop works out each car's power and weight; without one the rows keep the rated figures)
        if !self.garage.cars.is_empty()
            && let Err(e) = self.open_shop()
        {
            race::log(&format!("garage: the rated figures are shown: {e}"));
        }
        let g = &self.garage;
        let mut rows = if self.menu.garage.rows().len() == g.cars.len()
            && self.menu.garage.rows().iter().zip(&g.cars).all(|(r, c)| {
                let parts = r.parts_owned == c.parts.len() as u32;
                // (a body that is not installed has a name but no ID)
                let body = match &r.body_id {
                    Some(b) => c.body.as_ref() == Some(b),
                    None => r.body == c.body,
                };
                r.id == c.id && r.tuned == c.setup.is_some() && parts && body
            }) {
            // the same cars (the current car changed): the rows stay
            self.menu.garage.rows().to_vec()
        } else {
            let ph = draw::loadtime::Phase::start();
            let cars: Vec<(String, Option<String>, bool, u64)> = g
                .cars
                .iter()
                .map(|c| (c.id.clone(), c.body.clone(), c.setup.is_some(), c.owned_bits()))
                .collect();
            let r = menu::garage::rows_of(&self.session.roots, &cars);
            ph.done("garage: rows from the catalog");
            r
        };
        let ph = draw::loadtime::Phase::start();
        for (r, c) in rows.iter_mut().zip(&g.cars) {
            r.color = c.color;
            r.wheel = c.wheel();
            r.mileage_m = c.mileage_m;
            r.parts_owned = c.parts.len() as u32; // (graded ones are not in GT2's mask)
            // the power and weight with its parts on, as GT Auto shows them
            if let Some(f) = self.shop.as_ref().and_then(|s| s.figures(c)) {
                r.power_w = f.power_w.or(r.power_w);
                r.mass_kg = f.mass_kg.or(r.mass_kg);
            }
        }
        ph.done("garage: each car's power and weight");
        self.menu.dealers.credits = g.progress.credits;
        self.top = garage::TopBar::of(g.current.and_then(|k| rows.get(k)), self.session.controls.units, &g.progress);
        self.menu.garage.set_rows(rows, g.current);
        if let Some(a) = self.arcade.as_mut() {
            a.set_home(garage::home(&self.garage), garage::looks(&self.garage, self.shop.as_ref()));
        }
        if save {
            self.saved_at = Some(now);
            self.events
                .push(GameEvent::Save(garage::SaveBytes(garage::file::encode(&self.garage))));
        }
    }

    /// The career's credits or day changed: the top bar, then an autosave.
    pub fn career_changed(&mut self, now: f64) {
        self.top.credits = self.garage.progress.credits_text();
        self.top.day = self.garage.progress.day_text();
        self.menu.dealers.credits = self.garage.progress.credits;
        self.saved_at = Some(now);
        self.events
            .push(GameEvent::Save(garage::SaveBytes(garage::file::encode(&self.garage))));
    }

    /// A time trial's best lap on `course` with `car`: kept in the garage and saved when it beats the one kept.
    fn keep_best_lap(&mut self, course: String, car: String, ms: u32) {
        let key = (course, car);
        if self.garage.best_laps.get(&key).is_some_and(|&kept| kept <= ms) {
            return;
        }
        self.garage.best_laps.insert(key, ms);
        let now = self.now();
        self.saved_at = Some(now);
        self.events
            .push(GameEvent::Save(garage::SaveBytes(garage::file::encode(&self.garage))));
    }

    /// The same drive again from the start (the pause menu's Restart, the physics switch): the race dropped, the
    /// request kept, through Loading.
    pub(crate) fn restart(&mut self, why: &str) {
        self.events.push(GameEvent::Said(why.to_string()));
        self.drop_race();
        self.next = Some(GameState::Loading(LoadJob::Race));
    }

    /// The race is over or left: what it built is dropped, and a garage car's mileage grows by what it drove (C3: the
    /// sell price reads it), then an autosave.
    pub(crate) fn drop_race(&mut self) {
        let Some(mut r) = self.race.take() else { return };
        // YAWLOG: a race left before its end (a restart, a quit) still has its yaw summary
        if let Some(l) = r.yaw.summary() {
            race::log(&l);
        }
        let meters = r.driven_m as u64;
        let car = self.driving.and_then(|k| self.garage.cars.get_mut(k));
        if let Some(car) = car.filter(|_| meters > 0) {
            car.mileage_m = Some(car.mileage_m.unwrap_or(0).saturating_add(meters));
            self.garage_changed(true, self.now());
        }
    }

    fn enter(&mut self, next: GameState, observers: &mut [&mut dyn Observer<GameEvent>]) {
        if matches!(next, GameState::Screen(_)) {
            // a tool screen takes the keyboard: a key let go there would not be heard here
            self.input.keys = 0;
            self.input.others = Default::default();
        }
        // (the lobby stays open while its race is driven)
        let lobby = matches!(
            next,
            GameState::Arcade | GameState::Loading(_) | GameState::PreRace | GameState::Race(_) | GameState::Results
        );
        if !lobby {
            self.close_lobby();
            self.waiting = None;
        }
        if !matches!(next, GameState::Race(_)) {
            self.input.lost = Default::default();
        }
        self.state = next;
        self.events.push(GameEvent::Entered(self.state.name()));
        self.events.notify(observers);
    }

    /// The state as text (the determinism gate): the clock, the state machine, the session, the menu's state,
    /// the Dealerships screen's place, the views and the pads' mappers. Plain values only; the same input gives the
    /// same text. The session's OVol roots are left out (their count stays): the hash is of the content, not of
    /// where it lives, so a recording made on one machine replays EXACT from another folder (FARLISTS).
    pub fn dump(&self) -> String {
        let s = &self.session;
        format!(
            "tick {}\nstate {:?}\nsession {{ roots: {}, titles: {:?}, skip_title: {}, controls: {:?} }}\nmenu {:?}\ndealers {}\nviews {:?}\npads {:?}\n{}",
            self.clock.tick(),
            self.state,
            s.roots.len(),
            s.titles,
            s.skip_title,
            s.controls,
            self.menu.menu,
            self.menu.dealers.place(),
            self.views,
            self.input.slots,
            self.race_dump(),
        ) + &self
            .arcade
            .as_ref()
            .map(|a| format!("arcade {a:?}\n"))
            .unwrap_or_default()
            + &self.garage_dump()
            + &self.gtauto_dump()
            + &self.pre_dump()
            + &self.options_dump()
            + &self.library_dump()
            + &self.events_dump()
            + &self.saved_dump()
            + &self.career_dump()
    }

    /// The garage's part of the dump: nothing while the garage is empty and its page was never entered and has no
    /// import offers (so the dumps of sessions without a garage keep their text).
    fn garage_dump(&self) -> String {
        let p = &self.menu.garage;
        if self.garage.is_empty() && !p.is_open() && p.imports().is_empty() {
            return String::new();
        }
        format!("garage {}\ngarage page {}\n", self.garage.dump_line(), p.place())
    }

    /// GT Auto's line of the dump: only while its page is open.
    fn gtauto_dump(&self) -> String {
        let p = &self.menu.gtauto;
        if p.is_open() { format!("gtauto {}\n", p.place()) } else { String::new() }
    }

    /// The Options page's line of the dump: only while the focus is in it.
    fn options_dump(&self) -> String {
        let p = &self.menu.options;
        if p.is_open() || self.capture.is_some() {
            format!("options {} {:?}\n", p.place(), self.capture)
        } else {
            String::new()
        }
    }

    /// The Library page's, the Saves page's and the Music page's: only while the focus is in it.
    fn library_dump(&self) -> String {
        let p = &self.menu.library;
        let mut t = if p.is_open() { format!("library {}\n", p.place()) } else { String::new() };
        let p = &self.menu.saves;
        if p.is_open() {
            t += &format!("saves {} {}\n", p.place(), self.saves.text());
        }
        let p = &self.menu.music;
        if p.is_open() {
            t += &format!("music {}\n", p.place());
        }
        t
    }

    /// The other players' line of a race's dump, and player 1's controller while it is gone: only then.
    fn players_dump(&self) -> String {
        let mut t = String::new();
        if self.session.controls.others() {
            t = format!("players {:04x?} {:?}\n", self.input.others, &self.input.players[1..]);
        }
        if self.input.lost.gone().is_some() {
            t.push_str("a controller is gone\n");
        }
        t
    }

    /// The career's line of the dump: only when the career is not a new one, so older dumps keep their text.
    fn career_dump(&self) -> String {
        let p = &self.garage.progress;
        if p.is_new() {
            return String::new();
        }
        format!("career credits {} day {}\n", p.credits, p.day)
    }

    /// The saved race's line. No hash of its bytes: they hold every field's name, so the next build's differ though the race
    /// is the same.
    fn saved_dump(&self) -> String {
        let s = self.saved.as_ref().filter(|_| self.session.controls.long_races);
        s.map_or_else(String::new, |s| format!("saved at tick {}: {}, lap {}\n", s.tick, s.name, s.lap))
    }

    /// The race's part of the dump: nothing without a race (so G0's dumps keep their text).
    fn race_dump(&self) -> String {
        let Some(r) = &self.race else {
            return match &self.request {
                Some(q) => format!("request {q:?}\n"),
                None => String::new(),
            };
        };
        use physics::PhysicsModel;
        format!(
            "request {:?}\nkeys {:04x} pads {:?}\nrace {:?}\n{}{}",
            self.request,
            self.input.keys,
            self.input.pads,
            r,
            r.model.dump(),
            r.camera.dump()
        ) + &self.players_dump()
    }
}

/// Content read ahead on a worker thread: plain data in, plain data out, joined when first needed (so the game's
/// state is the same whether the worker finished before or not).
enum Prefetch<T> {
    NotStarted,
    Running(std::thread::JoinHandle<T>),
    Taken,
}

impl<T: Send + 'static> Prefetch<T> {
    /// `f` started on a thread named `name` (Taken when no thread can be made: the caller reads it itself).
    fn start(name: &str, f: impl FnOnce() -> T + Send + 'static) -> Prefetch<T> {
        match std::thread::Builder::new().name(name.into()).spawn(f) {
            Ok(h) => Prefetch::Running(h),
            Err(_) => Prefetch::Taken,
        }
    }

    /// The result, waiting for the worker (None: never started, already taken, or the worker stopped).
    fn take(self) -> Option<T> {
        match self {
            Prefetch::Running(h) => h.join().ok(),
            _ => None,
        }
    }
}

/// The titles with an install in `roots` (a root holds a `gtN` folder per title it has). One whose install was stopped
/// before its end is none: nothing of it can be read.
pub fn installed_titles(roots: &[PathBuf]) -> Vec<String> {
    use ovol::io::lock::{InstallState, install_state};
    let whole = |dir: PathBuf| {
        dir.is_dir() && !matches!(install_state(&dir), Ok(InstallState::Incomplete(_) | InstallState::Installing(_)))
    };
    let mut out = Vec::new();
    for t in ["gt1", "gt2", "gt3", "gt4"] {
        if roots.iter().any(|r| whole(r.join(t))) {
            out.push(t.to_string());
        }
    }
    out
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod edition_tests;
#[cfg(test)]
mod mod_limits_tests;
