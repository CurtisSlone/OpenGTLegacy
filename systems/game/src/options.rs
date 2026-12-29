//! The Options page's settings: what rows there are ([`model`]), what a step does to each
//! ([`Game::options_outcome`]) and the button or key a driving control, or a player, waits for ([`Capture`]).
//!
//! The Controllers tab has a sheet for each of the four players ([`player_of`]): the device first, then that device's own
//! assignments.
//!
//! A setting has its `game.cfg` key. Changing one changes the session and says so ([`GameEvent::Setting`]); the window
//! writes it to `game.cfg`, a replay only logs it. Most are the session's ([`pad::Controls`]: kept in a recording). The
//! window's own ([`Host`]: the sound and how pictures are shown) change nothing in the game, so they are in the
//! snapshot for the window to follow and neither in the state's dump nor in a recording.

use engine_controller::PadSnapshot;
use engine_controller::keys::Key;
use engine_render::{Backend, GpuOptions, Present, Quality};
use input::{MenuAction, Source};
use menu::options::{Kind, Model, OptionsScreen, Outcome, Row, Sheet, Tab};

use crate::difficulty::Difficulty;
use crate::pad::bind::{DRIVES, Input, Steer};
use crate::pad::players::{DeviceSet, KeyWants, PLAYERS, Player, Raw, Transmission, drive_name, player_name, raw};
use audio::songs::RaceMusic;
use input::prompt::{self, CROSS, NEXT_SONG, PREVIOUS_SONG};

use crate::music::PLAYER;
use crate::pad::{self, AxisShape, CameraLag, Controls, LeaguePhysics, PadSetup};
use crate::race::DriveKey;
use crate::rumble::Vibration;
use crate::{Game, GameEvent, MenuSystem, library, testing};

/// A menu page that is rows of this kind ([`menu::options`]), each with its own view in the layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowPage {
    Options,
    Library,
    Saves,
    Music,
}

impl RowPage {
    pub const ALL: [RowPage; 4] = [RowPage::Options, RowPage::Library, RowPage::Saves, RowPage::Music];

    /// Its view in the layout, and the screen the side menu asks for.
    pub fn view(self) -> &'static str {
        match self {
            RowPage::Options => menu::layout::OPTIONS_VIEW,
            RowPage::Library => menu::layout::LIBRARY_VIEW,
            RowPage::Saves => menu::layout::SAVES_VIEW,
            RowPage::Music => menu::layout::MUSIC_VIEW,
        }
    }
}

impl MenuSystem {
    pub fn rows(&self, p: RowPage) -> &OptionsScreen {
        match p {
            RowPage::Options => &self.options,
            RowPage::Library => &self.library,
            RowPage::Saves => &self.saves,
            RowPage::Music => &self.music,
        }
    }

    pub(crate) fn rows_mut(&mut self, p: RowPage) -> &mut OptionsScreen {
        match p {
            RowPage::Options => &mut self.options,
            RowPage::Library => &mut self.library,
            RowPage::Saves => &mut self.saves,
            RowPage::Music => &mut self.music,
        }
    }

    /// The page of rows with the focus in it.
    pub fn rows_open(&self) -> Option<RowPage> {
        RowPage::ALL.into_iter().find(|p| self.rows(*p).is_open())
    }

    /// The page of rows the menu shows (the focus in it or on the side menu).
    pub fn rows_shown(&self) -> Option<RowPage> {
        let v = self.layout.view_of(self.menu.page)?;
        RowPage::ALL.into_iter().find(|p| p.view() == v)
    }
}

/// The window's picture and sound options (`game.cfg` and the flags of the same names). `interp = off` with `present =
/// immediate` on a VRR display is the earlier port's interp=off + VRR: one picture per tick, not blended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Host {
    pub interp: bool,
    pub present: Present,
    /// `frame-rate = 30..1000|off` (60): the most pictures drawn a second, 0 for no limit ([`crate::pace`]).
    pub frame_rate: u16,
    /// `sound = on|off` (on): the audio device opens with the window.
    pub sound: bool,
    /// `volume = 0..100` (80): the level of everything but the music.
    pub volume: u8,
    /// `menu-volume = 0..100` (100): the menus' sounds, of the volume.
    pub menu_volume: u8,
    /// `music = on|off` (on): songs in the menus and in races.
    pub music: bool,
    /// `music-volume = 0..100` (80): the music's level, on its own.
    pub music_volume: u8,
    /// `race-music = course|artists|game-music|my-music|everything` (course): which songs races play.
    pub race_music: RaceMusic,
    /// `song-display = on|off` (on): a strip with the song that begins.
    pub song_display: bool,
    /// `crt = on|off` (on): the whole screen through the tube of a television.
    pub crt: bool,
    /// `fullscreen = on|off` (off): the window fills the screen (F11 and Alt+Enter change it too).
    pub fullscreen: bool,
    /// `graphics = auto|dx12|vulkan|gl|metal` (auto): the graphics API tried first.
    pub graphics: Backend,
    /// `quality = auto|high|medium|low` (auto, None): how much of a race's picture is drawn.
    pub quality: Option<Quality>,
    /// What the pictures are drawn on.
    pub drawn_on: DrawnOn,
}

/// What the pictures are drawn on, for the Options page (the window says it once, at the start).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DrawnOn {
    /// The graphics API's name (empty: not known, in a replay).
    pub api: &'static str,
    /// The graphics card, and the APIs that were left out.
    pub about: &'static str,
}

impl Default for Host {
    fn default() -> Self {
        Host {
            interp: true,
            present: Present::Vsync,
            frame_rate: 60,
            sound: true,
            volume: 80,
            menu_volume: 100,
            music: true,
            music_volume: 80,
            race_music: RaceMusic::Course,
            song_display: true,
            crt: true,
            fullscreen: false,
            graphics: Backend::Auto,
            quality: None,
            drawn_on: DrawnOn::default(),
        }
    }
}

impl Host {
    pub const KEYS: [&str; 14] = [
        "interp", "present", "frame-rate", "sound", "volume", "menu-volume", "music", "music-volume", "crt", "fullscreen",
        "graphics", "quality", "race-music", "song-display",
    ];

    /// One option (a cfg line or a flag).
    pub fn set(&mut self, key: &str, value: &str) -> Result<(), String> {
        let v = value.trim();
        let on_off = || match v {
            "on" => Ok(true),
            "off" => Ok(false),
            _ => Err(format!("{key} {v:?}: on or off")),
        };
        let level = || v.parse::<u8>().ok().filter(|n| *n <= 100).ok_or(format!("{key} {v:?}: 0 to 100"));
        match key {
            "interp" => self.interp = on_off()?,
            "present" => self.present = Present::parse(v)?,
            "frame-rate" => {
                let n = v.parse::<u16>().ok().filter(|n| (30..=1000).contains(n));
                self.frame_rate = match v {
                    "off" => 0,
                    _ => n.ok_or(format!("{key} {v:?}: 30 to 1000, or off"))?,
                };
            }
            "sound" => self.sound = on_off()?,
            "volume" => self.volume = level()?,
            "menu-volume" => self.menu_volume = level()?,
            "music" => self.music = on_off()?,
            "music-volume" => self.music_volume = level()?,
            "race-music" => {
                self.race_music =
                    RaceMusic::of(v).ok_or(format!("{key} {v:?}: course, artists, game-music, my-music or everything"))?;
            }
            "song-display" => self.song_display = on_off()?,
            "crt" => self.crt = on_off()?,
            "fullscreen" => self.fullscreen = on_off()?,
            "graphics" => {
                self.graphics =
                    GpuOptions::parse_backend(v).map_err(|_| format!("{key} {v:?}: auto, dx12, vulkan, gl or metal"))?;
            }
            "quality" => {
                self.quality = match v {
                    "auto" => None,
                    _ => Some(Quality::parse(v).ok_or(format!("{key} {v:?}: auto, high, medium or low"))?),
                }
            }
            _ => return Err(format!("unknown window option {key:?}")),
        }
        Ok(())
    }
}

const PRESENTS: [(Present, &str, &str); 3] = [
    (Present::Vsync, "vsync", "Vsync"),
    (Present::Immediate, "immediate", "At once (VRR)"),
    (Present::Mailbox, "mailbox", "Newest, no tearing"),
];

/// The Options page's frame rate limits (0: none); `game.cfg` takes others.
const FRAME_RATES: [u16; 7] = [60, 90, 120, 144, 165, 240, 0];

/// The first [`Controls::generation`] with the Quality row.
pub const QUALITY_ROW: u8 = 11;

/// The Quality row's values, in its order.
const QUALITIES: [Option<Quality>; 4] = [None, Some(Quality::High), Some(Quality::Medium), Some(Quality::Low)];

/// The Quality row; `now`: the level in use (None: not known, in a replay).
fn quality_row(set: Option<Quality>, now: Option<Quality>) -> Row {
    let value = match (set, now) {
        (Some(q), _) => q.name().to_string(),
        (None, Some(q)) => format!("Auto ({})", q.name()),
        (None, None) => "Auto".to_string(),
    };
    let note = match set {
        None => "Aims at 60 pictures a second. A slow race takes the next one a level lower.",
        Some(Quality::High) => "The whole picture.",
        Some(Quality::Medium) => "A race is drawn smaller, with fewer reflections.",
        Some(Quality::Low) => "A race is drawn smallest, without glow. No CRT look anywhere.",
    };
    row("quality", "Quality", value, note, Kind::Choice)
}

/// The page's rows `m` with the quality level in use, which only the window knows.
pub fn with_quality(m: &Model, set: Option<Quality>, now: Option<Quality>) -> Model {
    let mut m = m.clone();
    let rows = m.tabs.iter_mut().flat_map(|t| &mut t.sheets).flat_map(|s| &mut s.rows);
    rows.filter(|r| r.key == "quality").for_each(|r| *r = quality_row(set, now));
    m
}

/// A driving control's row: its key here and its name.
const BINDS: [(&str, &str); DRIVES.len()] = [
    ("bind-throttle", "Throttle"),
    ("bind-brake", "Brake"),
    ("bind-shift-up", "Shift up"),
    ("bind-shift-down", "Shift down"),
    ("bind-handbrake", "Handbrake"),
    ("bind-reverse", "Reverse"),
    ("bind-view", "Change view"),
    ("bind-look-back", "Look back"),
];

fn drive_of(key: &str) -> Option<DriveKey> {
    BINDS.iter().position(|b| b.0 == key).map(|k| DRIVES[k])
}

/// The keyboard's rows: each control's key here.
const KEY_ROWS: [(&str, DriveKey); DriveKey::ALL.len()] = [
    ("key-throttle", DriveKey::Throttle),
    ("key-brake", DriveKey::Brake),
    ("key-left", DriveKey::Left),
    ("key-right", DriveKey::Right),
    ("key-shift-up", DriveKey::ShiftUp),
    ("key-shift-down", DriveKey::ShiftDown),
    ("key-handbrake", DriveKey::Handbrake),
    ("key-reverse", DriveKey::Reverse),
    ("key-view", DriveKey::View),
    ("key-look-back", DriveKey::LookBack),
    ("key-hud", DriveKey::Hud),
];

/// A stick setting's row: its key, its name, its line, whether it is the pedals', its values' range and step.
struct Stick {
    key: &'static str,
    name: &'static str,
    note: &'static str,
    pedals: bool,
    range: (f64, f64),
    step: f64,
    of: fn(&mut AxisShape) -> &mut f64,
}

const STICKS: [Stick; 5] = [
    Stick {
        key: "steer-deadzone",
        name: "Steering dead zone",
        note: "How far the stick moves before the car steers.",
        pedals: false,
        range: (0.0, 0.4),
        step: 0.01,
        of: |s| &mut s.deadzone,
    },
    Stick {
        key: "steer-sens",
        name: "Steering sensitivity",
        note: "Above 100% the car is at full lock before the stick is at its end.",
        pedals: false,
        range: (0.5, 2.0),
        step: 0.05,
        of: |s| &mut s.sens,
    },
    Stick {
        key: "steer-curve",
        name: "Steering curve",
        note: "1.0 is even. Higher steers less near the center, for finer corrections.",
        pedals: false,
        range: (0.5, 3.0),
        step: 0.1,
        of: |s| &mut s.curve,
    },
    Stick {
        key: "pedal-deadzone",
        name: "Pedal dead zone",
        note: "For a trigger or a stick as the throttle or the brake.",
        pedals: true,
        range: (0.0, 0.4),
        step: 0.01,
        of: |s| &mut s.deadzone,
    },
    Stick {
        key: "pedal-curve",
        name: "Pedal curve",
        note: "1.0 is even. Higher gives less at the start of the travel.",
        pedals: true,
        range: (0.5, 3.0),
        step: 0.1,
        of: |s| &mut s.curve,
    },
];

impl Stick {
    fn shape<'a>(&self, c: &'a mut PadSetup) -> &'a mut AxisShape {
        if self.pedals { &mut c.shape.pedals } else { &mut c.shape.steer }
    }

    fn value(&self, c: &PadSetup) -> f64 {
        let mut s = if self.pedals { c.shape.pedals } else { c.shape.steer };
        *(self.of)(&mut s)
    }

    fn row(&self, c: &PadSetup) -> Row {
        let v = self.value(c);
        let (lo, hi) = self.range;
        let value = if self.key.ends_with("curve") { format!("{v:.1}") } else { format!("{:.0}%", v * 100.0) };
        let at = ((v - lo) / (hi - lo) * 100.0).clamp(0.0, 100.0).round() as u8;
        row(self.key, self.name, value, self.note, Kind::Level(at))
    }
}

fn row(key: &'static str, name: &str, value: impl Into<String>, note: &str, kind: Kind) -> Row {
    Row { key, name: name.into(), value: value.into(), note: note.into(), kind }
}

fn on(b: bool) -> &'static str {
    if b { "On" } else { "Off" }
}

/// What the players' sheets show beside the settings.
#[derive(Clone, Debug, Default)]
pub struct View {
    /// The controllers that are there.
    pub there: [bool; 4],
    /// What each player holds now.
    pub held: [String; PLAYERS],
    /// Whether each controller has motors (None: not known).
    pub shakes: [Option<bool>; 4],
}

/// The players, in the Controllers tab's selector.
const NAMES: [&str; PLAYERS] = ["Player 1", "Player 2", "Player 3", "Player 4"];

/// The player whose rows the page shows on its tab `k`, sheet `pick`. (In recordings of generation 2 each player has a
/// tab, in those from before the players there is one for player 1.)
fn player_of(c: &Controls, k: usize, pick: usize) -> Option<usize> {
    let n = if c.generation == 2 { PLAYERS } else { 1 };
    let p = k.checked_sub(1).filter(|p| *p < n)?;
    Some(if c.generation > 2 { pick.min(PLAYERS - 1) } else { p })
}

/// What a player plays with, for the selector.
fn plays_with(p: &Player, there: &[bool; 4]) -> String {
    let d = p.devices;
    match d.slot() {
        Some(s) if there[usize::from(s)] => format!("Controller {}", s + 1),
        Some(_) => "Not connected".into(),
        None if d.is_any() => "Any device".into(),
        None if d.keyboard => "Keyboard".into(),
        None => "None".into(),
    }
}

/// The rows of a controller's buttons and sticks.
fn pad_rows(p: &PadSetup) -> Vec<Row> {
    let mut v = vec![row(
        "steer",
        "Steering",
        p.steer().map_or("From the save", Steer::name),
        "The D-pad steers only here, or with the sticks off.",
        Kind::Choice,
    )];
    for ((key, name), d) in BINDS.iter().zip(p.drives()) {
        let note = match d {
            DriveKey::Throttle | DriveKey::Brake => "A button, trigger or stick. Triggers and sticks give part throttle or brake.",
            _ => "A button or a trigger. One already in use changes places.",
        };
        let none = if *d == DriveKey::LookBack { "Not set" } else { "From the save" };
        // (a controller's button by its own name, also while the prompts show player 1's keys)
        let value = p.bound(*d).map_or(none.into(), |b| prompt::say(b.name(), false));
        v.push(row(key, name, value, note, Kind::Bind));
    }
    v.extend(STICKS.iter().map(|s| s.row(p)));
    v
}

const DEFAULTS: (&str, &str) = ("Default controls", "The buttons and the sticks as they come.");

/// The rows of player `i`.
fn player_rows(c: &Controls, i: usize, v: &View) -> Vec<Row> {
    let p = &c.players[i];
    let note = match (i, p.devices) {
        (0, d) if d.is_any() => "Both drive until you choose one here. One player at a time has the keyboard.",
        (0, _) => "What Player 1 drives with. One player at a time has the keyboard.",
        _ => "For split screen. Whoever joins with this device has the buttons set here.",
    };
    let d = p.devices;
    let value = match (d.pad, d.keyboard) {
        (None, false) => "None",
        (Some(_), true) => "Controller and keyboard",
        (None, true) => "Keyboard",
        (Some(_), false) => "Controller",
    };
    let mut rows = vec![row("device", "Plays with", value, note, Kind::Choice)];
    if let Some(s) = d.slot() {
        let there = v.there[usize::from(s)];
        let value = if there { format!("Controller {}", s + 1) } else { "Not connected".into() };
        let note = format!("Left and Right choose. Or {CROSS}, then a button on the controller you want.");
        rows.push(row("which", "Which controller", value, &note, Kind::Pick));
    }
    if d.is_empty() {
        return rows;
    }
    rows.push(row("held", "Held now", v.held[i].clone(), "What this player holds. Stay on this row to try the controls out.", Kind::Show));
    // (not in a recording from before the setting: its moves meet the rows they met)
    if c.transmissions {
        let (value, note) = match p.transmission {
            Transmission::Automatic => ("Automatic", "The car changes gear itself. Shift up and Shift down still shift."),
            Transmission::Manual => ("Manual", "You change gear with Shift up and Shift down. From the next race."),
        };
        rows.push(row("transmission", "Transmission", value, note, Kind::Choice));
    }
    if p.on_pad() {
        if p.pad.kind == pad::PadKind::Negcon {
            rows.push(row("pad", "Controller", "neGcon", "Set in game.cfg (pad).", Kind::Show));
        } else {
            rows.extend(pad_rows(&p.pad));
        }
        if c.generation >= pad::VIBRATION {
            let slot = c.slot_of(i, v.there);
            let note = match slot.and_then(|s| v.shakes[s]) {
                Some(false) => "This controller has no vibration the game can use.",
                _ => "Curbs, bumps, braking and hits. A change is felt at once.",
            };
            rows.push(row("vibration", "Vibration", p.vibration.name(), note, Kind::Choice));
        }
    }
    if p.on_keyboard() {
        for (key, d) in KEY_ROWS {
            let note = "A key in use changes places. Arrows, Enter and Esc always work the menus.";
            // (with the controller's rows above, the name says which device it is)
            let name = if p.on_pad() { format!("Key: {}", drive_name(d)) } else { drive_name(d).into() };
            rows.push(row(key, &name, p.keys.name(d), note, Kind::Key));
        }
    }
    rows.push(row("reset", DEFAULTS.0, "", "This player's buttons, keys and sticks as they come.", Kind::Act));
    rows
}

/// What `p` holds at `r`, read as a race reads it.
fn held_text(p: &Player, r: &Raw) -> String {
    use profile_classic::pad::{frame_record, look_back_held, view_change_held};
    let mut host = pad::HostPad::new(&p.pad);
    let report = host.report_with_keys(&p.pad, r.pad.as_ref(), r.keys, &Default::default(), false, false);
    let c = frame_record(&report, &p.pad.setup).command;
    let on = |bit: u8| c.buttons >> bit & 1 != 0;
    let mut v: Vec<String> = Vec::new();
    if c.flags & 1 != 0 {
        let n = i32::from(c.steer) - 128;
        if n != 0 {
            v.push(format!("{} {}%", if n < 0 { "Left" } else { "Right" }, (n.abs() * 100 / 126).min(100)));
        }
    }
    for (bit, name, step, analog) in [(2, "Throttle", c.throttle_step, 2), (3, "Brake", c.brake_step, 4)] {
        if c.flags & analog != 0 {
            if step > 0 {
                v.push(format!("{name} {}%", (u32::from(step) * 100 / 15).min(100)));
            }
        } else if on(bit) {
            v.push(name.into());
        }
    }
    for (is, name) in [
        (c.flags & 1 == 0 && on(0), "Left"),
        (c.flags & 1 == 0 && on(1), "Right"),
        (on(4), "Handbrake"),
        (on(5), "Reverse"),
        (on(6), "Shift up"),
        (on(7), "Shift down"),
        (view_change_held(&report, &p.pad.setup), "Change view"),
        (look_back_held(&report, &p.pad.setup), "Look back"),
    ] {
        if is {
            v.push(name.into());
        }
    }
    if v.is_empty() { "-".into() } else { v.join(", ") }
}

/// The page's tabs and rows for the settings as they are. A recording from before the players
/// ([`Controls::generation`]) has the rows of then, and one of generation 2 its seven tabs, so its moves land where they
/// did.
pub fn model(c: &Controls, h: &Host, v: &View) -> Model {
    use Kind::{Act, Choice, Level};
    let mut game = vec![
        row(
            "physics",
            "Physics",
            profiles::name(&c.physics),
            match profiles::level_of_in(&c.physics, c.level_set) {
                Some(physics::Level::Classic) => "The physics of Gran Turismo 2, 30 steps a second.",
                Some(physics::Level::Amateur) => "GT3's handling, 60 steps a second, with a little extra grip.",
                Some(physics::Level::Professional) => "From GT3's handling toward a real car's, 120 steps a second. Tires start cold.",
                Some(physics::Level::Master) => "Nearest to a real car, 360 steps a second. Tires can overheat; walls cost more.",
                None => "The settings in game.cfg, not one of the four levels.",
            },
            Choice,
        ),
        row(
            "units",
            "Units",
            if c.units == hud::Units::Mph { "mph, hp, lbs." } else { "km/h, hp, kg" },
            "Speed, power and weight, in the menus and in a race.",
            Choice,
        ),
        row(
            "graded-parts",
            "Graded parts",
            on(c.graded_parts),
            "GT Auto's parts with grades. Off: GT2's own parts only. Those you own stay.",
            Choice,
        ),
        row(
            "mixed-fields",
            "Mixed fields",
            on(c.mixed_fields),
            "Rivals in events and Arcade come from every game. Off: GT2's own.",
            Choice,
        ),
    ];
    if c.league_physics != LeaguePhysics::Before {
        let (value, note) = match c.league_physics {
            LeaguePhysics::ByLeague => ("By league", "Each league's events run on its own level, and their page says which."),
            _ => ("My setting", "The leagues' events run on the physics chosen above, as all others do."),
        };
        game.insert(1, row("league-physics", "League physics", value, note, Choice));
    }
    if let Some(d) = c.difficulty.filter(|_| c.generation >= crate::difficulty::ROW) {
        let note = match d {
            Difficulty::Easy => "Opponents in stock cars, and careful. From the next race. Arcade has its own level.",
            Difficulty::Normal => "Some opponents have tuned cars. From the next race. Arcade has its own level.",
            Difficulty::Hard => "Most opponents have tuned cars and drive hard. From the next race. Arcade has its own level.",
        };
        game.push(row("difficulty", "Difficulty", d.name(), note, Choice));
    }
    let one = &c.players[0].pad;
    let now = c.generation > 1;
    let mut tabs = vec![Tab::of("Game", game)];
    if c.generation > 2 {
        let sheet = |i| Sheet { name: NAMES[i], value: plays_with(&c.players[i], &v.there), rows: player_rows(c, i, v) };
        let note = "Choose a player. Below are what they play with and its buttons.";
        tabs.push(Tab { name: "Controllers", sheets: (0..PLAYERS).map(sheet).collect(), note });
    } else if now {
        tabs.extend((0..PLAYERS).map(|i| Tab::of(NAMES[i], player_rows(c, i, v))));
    } else {
        let mut rows = vec![row("pad", "Controller", "neGcon", "Set in game.cfg (pad).", Act)];
        if one.kind != pad::PadKind::Negcon {
            rows = pad_rows(one);
            rows.push(row("reset", DEFAULTS.0, "", DEFAULTS.1, Act));
        }
        tabs.push(Tab::of("Controls", rows));
    }
    let chase = match c.camera_lag.setting() {
        0 => "With the car",
        _ => "With its travel",
    };
    let present = PRESENTS.iter().find(|p| p.0 == h.present).map_or("", |p| p.2);
    let mut display = vec![
        row("hud", "Race display", on(c.hud), "Speed, gears, lap times and the map. A key on the keyboard switches it too.", Choice),
        row("camera-lag", "Chase view", chase, "What the camera behind the car turns with. From the next race.", Choice),
        row("interp", "Smooth motion", on(h.interp), "Pictures between the game's 30 steps a second, up to the frame rate limit.", Choice),
        row("present", "Picture timing", present, "Vsync waits for the screen. At once is for variable refresh (VRR) screens.", Choice),
        row("crt", "CRT look", on(h.crt), "The picture as an old television shows it. Off: the plain picture.", Choice),
    ];
    if now {
        let note = "The picture over the whole screen. F11 and Alt+Enter do the same.";
        display.push(row("fullscreen", "Full screen", on(h.fullscreen), note, Choice));
        // (last, so the steps recorded on this page still meet the rows they met)
        let rate = match h.frame_rate {
            0 => "No limit".to_string(),
            n => format!("{n} a second"),
        };
        let note = "The most pictures drawn a second. Fewer keep the machine cooler and quieter.";
        display.push(row("frame-rate", "Frame rate limit", rate, note, Choice));
    }
    if c.generation >= QUALITY_ROW {
        display.push(quality_row(h.quality, None));
    }
    if c.generation > 5 {
        let d = &h.drawn_on;
        display.push(row("graphics", "Graphics", if d.api.is_empty() { "-" } else { d.api }, d.about, Kind::Show));
        let note = "The next start tries every graphics API again, also those that stopped it.";
        display.push(row("graphics-again", "Try all graphics again", "", note, Act));
    }
    let level = |key, name: &str, n: u8, note: &str| row(key, name, n.to_string(), note, Level(n));
    let mut sound = vec![
        row("sound", "Sound", on(h.sound), "All of the game's sound.", Choice),
        level("volume", "Volume", h.volume, "All but the music, which has its own."),
        level("menu-volume", "Menu sounds", h.menu_volume, "The menus' own sounds, of the volume above."),
    ];
    let songs_note = format!("Songs in the menus and in races. {NEXT_SONG}: next, {PREVIOUS_SONG}: previous.");
    if c.generation > 6 {
        sound.push(row("music", "Music", on(h.music), &songs_note, Choice));
        sound.push(level("music-volume", "Music volume", h.music_volume, "The music alone, apart from the volume above."));
    }
    if c.generation >= PLAYER {
        sound.push(row("race-music", "Race music", h.race_music.name(), crate::music::groups_note(), Choice));
        let note = "The song's name for a few seconds as it begins.";
        sound.push(row("song-display", "Song display", on(h.song_display), note, Choice));
    }
    if c.generation < 3 {
        // (a setting that is gone: the row holds its place for the steps recorded on this page)
        sound.push(row("tire-squeal", "Tire squeal", "On", "", Choice));
    }
    tabs.extend([Tab::of("Display", display), Tab::of("Sound", sound)]);
    if c.generation > 7 {
        let rows = testing::ROWS.iter().enumerate();
        tabs.push(Tab::of("Debug", rows.map(|(k, r)| row(r.key, r.name, c.testing.value(k).1, r.note, Choice)).collect()));
    }
    Model { title: "Options".into(), tabs, ..Model::default() }
}

/// The place `by` steps on from `at` in a list of `n`: round, or held at its ends.
fn turned(at: usize, by: i32, n: usize, round: bool) -> usize {
    let k = at as i32 + by;
    if round { k.rem_euclid(n as i32) as usize } else { k.clamp(0, n as i32 - 1) as usize }
}

/// What is waited for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Want {
    /// The controller's button for a driving control.
    Button(DriveKey),
    /// The keyboard's key for one.
    Key(DriveKey),
    /// The controller the player wants: a button on it.
    Pad,
}

/// Waiting for a driving control's button or key, or a player's device. The pads' menu actions are not used while it
/// waits; the pads' states are read for a button that goes down on a pad after all of it was let go (the A that asked
/// for it is still held at first).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Capture {
    player: usize,
    want: Want,
    /// The pads (a bit each) on which everything was let go: their next button counts.
    armed: u8,
    /// It has its button (or was cancelled) and waits for all to be let go, so that press does nothing else.
    done: bool,
}

impl std::fmt::Debug for Capture {
    /// Player 1's button as the dumps from before the players have it.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("Capture");
        match self.want {
            Want::Button(drive) => d.field("drive", &drive),
            w => d.field("want", &w),
        };
        if self.player > 0 {
            d.field("player", &(self.player + 1));
        }
        d.field("armed", &(self.armed != 0)).field("done", &self.done).finish()
    }
}

/// How long it waits, seconds.
const CAPTURE_SECONDS: f64 = 10.0;

impl Game {
    /// What page `p` shows now, given to it.
    pub(crate) fn rows_sync(&mut self, p: RowPage) {
        match p {
            RowPage::Options => self.options_sync(),
            // (its rows; what they say is the drawing's, from the disk)
            RowPage::Library => {
                let tab = self.menu.library.tab;
                let g = self.session.controls.generation;
                self.menu.library.set_model(library::model(&Default::default(), tab, g));
            }
            RowPage::Saves => {
                let m = self.saves_model();
                self.menu.saves.set_model(m);
                self.menu.saves.caret = self.name_caret();
            }
            RowPage::Music => self.music_sync(),
        }
    }

    /// The focus into page `p`.
    pub(crate) fn rows_enter(&mut self, p: RowPage) {
        match p {
            RowPage::Options => self.rows_sync(p),
            RowPage::Library => {
                self.rows_sync(p);
                if self.session.controls.generation >= library::MORE_ROWS {
                    let last = self.arcade.as_ref().and_then(|a| {
                        let id = a.last.as_ref()?.car.as_ref()?;
                        let c = a.cars.iter().find(|c| &c.id == id)?;
                        Some(library::Last { id: c.id.clone(), title: c.title.clone(), name: c.label.clone() })
                    });
                    let course = self.arcade.as_ref().and_then(|a| {
                        let id = a.last.as_ref()?.course.as_ref()?;
                        let c = a.courses.iter().find(|c| &c.id == id)?;
                        Some(library::Last { id: c.id.clone(), title: c.title.clone(), name: c.label.clone() })
                    });
                    self.events.push(GameEvent::LibraryLast(last, course));
                }
                self.library_ask(library::Ask::Look);
            }
            RowPage::Saves => self.saves_enter(false),
            RowPage::Music => self.rows_sync(p),
        }
        self.menu.rows_mut(p).open();
    }

    fn library_ask(&mut self, a: library::Ask) {
        self.library_asks += 1;
        self.events.push(GameEvent::Library(a));
    }

    fn library_outcome(&mut self, out: Outcome) {
        match out {
            Outcome::Leave => {
                self.menu.library.close();
                self.menu.menu.to_side(&self.menu.layout);
            }
            Outcome::Act(key) => library::Ask::of(key, None).into_iter().for_each(|a| self.library_ask(a)),
            Outcome::Step { key, by, .. } => {
                library::Ask::of(key, Some(by)).into_iter().for_each(|a| self.library_ask(a));
            }
            _ => {}
        }
    }

    /// The settings given to the Options page.
    pub(crate) fn options_sync(&mut self) {
        let c = &self.session.controls;
        let o = self.input.others;
        let raw = raw(c, &self.input.pads, &[self.input.keys, o[0], o[1], o[2]]);
        let v = View {
            there: self.input.pads.map(|p| p.is_some()),
            held: std::array::from_fn(|p| held_text(&c.players[p], &raw[p])),
            shakes: self.shakes,
        };
        self.menu.options.set_model(model(c, &self.host, &v));
    }

    /// What the window turns keys into ([`crate::pad::players::KeyDesk`]).
    pub(crate) fn key_wants(&self) -> KeyWants {
        let waits = self.menu.options.listening().is_some()
            && self.capture.is_some_and(|(c, _)| !c.done && matches!(c.want, Want::Key(_)));
        KeyWants { text: self.saves.edit.is_some(), ..KeyWants::of(&self.session.controls, waits) }
    }

    fn setting(&mut self, key: &str, value: String) {
        self.events.push(GameEvent::Setting(key.into(), value));
    }

    /// The same, of a player's own line (player 1's are the ones without a number).
    pub(crate) fn player_setting(&mut self, p: usize, key: &str, value: String) {
        let key = if p == 0 { key.to_string() } else { format!("p{}-{key}", p + 1) };
        self.events.push(GameEvent::Setting(key, value));
    }

    /// Player `p`'s buttons said, as `game.cfg` keeps them.
    fn say_binds(&mut self, p: usize) {
        use profile_classic::pad::ControllerSetup;
        let c = &self.session.controls.players[p].pad;
        let rows = c.setup.rows;
        let t = c.triggers_text();
        self.player_setting(p, "row-digital", ControllerSetup::row_text(&rows[0]));
        self.player_setting(p, "row-analog", ControllerSetup::row_text(&rows[1]));
        self.player_setting(p, "trigger-axes", t);
        // (the rows are the session's own from now on, wherever they came from)
        if p == 0 && self.session.controls.setup_source != pad::SetupSource::Gt2 {
            self.session.controls.setup_source = pad::SetupSource::Gt2;
            self.setting("controller-setup", "gt2".into());
        }
    }

    fn say_stick(&mut self, p: usize, pedals: bool) {
        let t = self.session.controls.players[p].pad.stick_text(pedals);
        self.player_setting(p, if pedals { "stick-pedals" } else { "stick-steer" }, t);
    }

    /// The devices and keys that are not as in `was` said.
    fn say_players(&mut self, was: &[Player; PLAYERS]) {
        let now = self.session.controls.players;
        for (i, (a, b)) in was.iter().zip(&now).enumerate() {
            if a.devices != b.devices {
                self.setting(&format!("p{}-device", i + 1), b.devices.word());
            }
            if a.keys != b.keys {
                self.setting(&format!("p{}-keys", i + 1), b.keys.text());
            }
            if a.devices != b.devices {
                // (what was held on the old device is not held any more)
                match i {
                    0 => self.input.keys = 0,
                    i => self.input.others[i - 1] = 0,
                }
            }
        }
    }

    /// What a player's choice of a device came to: the note about it, and the lines for `game.cfg`.
    fn chosen(&mut self, was: &[Player; PLAYERS], said: Result<Option<String>, String>, now: f64) {
        match said {
            Ok(Some(t)) | Err(t) => self.menu.menu.note(t, now, 6.0),
            Ok(None) => {}
        }
        self.say_players(was);
    }

    /// What an Options page action asked for.
    pub(crate) fn options_outcome(&mut self, out: Outcome, now: f64) {
        // (a tab that is not the players' has no row that asks for one)
        let p = player_of(&self.session.controls, self.menu.options.tab, self.menu.options.pick).unwrap_or(0);
        match out {
            Outcome::Stay => return,
            Outcome::Leave => {
                self.menu.options.close();
                self.menu.menu.to_side(&self.menu.layout);
                return;
            }
            Outcome::Listen(key) => {
                let want = match (drive_of(key), KEY_ROWS.iter().find(|k| k.0 == key)) {
                    (Some(d), _) => Want::Button(d),
                    (_, Some(k)) => Want::Key(k.1),
                    _ if key == "which" => Want::Pad,
                    _ => return,
                };
                if matches!(want, Want::Button(_)) && !self.players_pads(p).contains(&true) {
                    let whose = if p == 0 { "a controller".into() } else { format!("{}'s controller", player_name(p)) };
                    self.menu.menu.note(format!("Connect {whose} to set its buttons"), now, 4.0);
                    return;
                }
                self.capture = Some((Capture { player: p, want, armed: 0, done: false }, now + CAPTURE_SECONDS));
                self.menu.options.listen(Some(key));
                return;
            }
            Outcome::Act("reset") => {
                let was = self.session.controls.players;
                self.session.controls.reset_player(p);
                self.say_binds(p);
                self.say_stick(p, false);
                self.say_stick(p, true);
                self.say_players(&was);
                self.menu.menu.note("Default controls set".into(), now, 4.0);
            }
            Outcome::Act("graphics-again") => {
                self.events.push(GameEvent::GraphicsAgain);
                self.menu.menu.note("All are tried again at the next start".into(), now, 4.0);
            }
            Outcome::Act(_) => return,
            Outcome::Step { key: "device", by, round } => self.device_step(p, by, round, now),
            Outcome::Step { key: "which", by, round } => self.pad_step(p, by, round, now),
            Outcome::Step { key, by, round } => self.option_step(p, key, by, round),
        }
        self.options_sync();
        self.arcade_sync();
    }

    /// The slots whose buttons can be player `p`'s: the one chosen, or with "any" all that nobody has chosen.
    fn players_pads(&self, p: usize) -> [bool; 4] {
        let c = &self.session.controls;
        std::array::from_fn(|s| {
            self.input.pads[s].is_some()
                && match c.players[p].devices.slot() {
                    Some(x) => usize::from(x) == s,
                    None => c.owner(s).is_none(),
                }
        })
    }

    /// The player's first row: a controller, the keyboard, or (players 2 to 4) none. Player 1's "controller and
    /// keyboard" is left to one of them by the first step.
    fn device_step(&mut self, p: usize, by: i32, round: bool, now: f64) {
        let there = self.input.pads.map(|p| p.is_some());
        let c = &mut self.session.controls;
        let was = c.players;
        let n = if p == 0 { 2 } else { 3 };
        // (the row's values: a controller, the keyboard, none)
        let d = was[p].devices;
        let at = if d.slot().is_some() { 0 } else if d == DeviceSet::KEYBOARD { 1 } else { 2 };
        let to = if d.is_any() { usize::from(by > 0 && !round) } else { turned(at, by, n, round) };
        if to == at && !d.is_any() {
            return;
        }
        let said = match to {
            0 => c.choose_pad(p, there),
            1 => c.claim(p, DeviceSet::KEYBOARD, there),
            _ => c.claim(p, DeviceSet::NONE, there),
        };
        self.chosen(&was, said, now);
    }

    /// The next controller of those that are there and nobody else plays with.
    fn pad_step(&mut self, p: usize, by: i32, round: bool, now: f64) {
        let there = self.input.pads.map(|p| p.is_some());
        let c = &mut self.session.controls;
        let was = c.players;
        let Some(has) = was[p].devices.slot() else { return };
        let free = |s: usize| there[s] && (0..PLAYERS).all(|o| o == p || c.slot_of(o, there) != Some(s));
        let list: Vec<usize> = (0..4).filter(|&s| s == usize::from(has) || free(s)).collect();
        let at = list.iter().position(|s| *s == usize::from(has)).unwrap_or(0);
        let to = list[turned(at, by, list.len(), round)];
        if to != usize::from(has) {
            let said = c.claim(p, DeviceSet::pad(to as u8), there);
            self.chosen(&was, said, now);
        }
    }

    fn option_step(&mut self, p: usize, key: &str, by: i32, round: bool) {
        let word = |b: bool| if b { "on" } else { "off" }.to_string();
        // (two values: Left the first, Right the second, A the other)
        let two = |at: bool| turned(usize::from(at), by, 2, round) == 1;
        // on first, then off
        let flip = |v: bool| !two(!v);
        let level = |v: u8| (i32::from(v) + by * 5).clamp(0, 100) as u8;
        let (c, h) = (&mut self.session.controls, &mut self.host);
        let was = (c.clone(), *h);
        let said = match key {
            "physics" => {
                c.turn_physics(&self.modern, by, round);
                profiles::key(&c.physics).to_string()
            }
            "league-physics" => {
                let own = two(c.league_physics == LeaguePhysics::Own);
                c.league_physics = if own { LeaguePhysics::Own } else { LeaguePhysics::ByLeague };
                c.league_physics.word().to_string()
            }
            "difficulty" => {
                let at = Difficulty::ALL.iter().position(|d| Some(*d) == c.difficulty).unwrap_or(1);
                let d = Difficulty::ALL[turned(at, by, Difficulty::ALL.len(), round)];
                c.difficulty = Some(d);
                d.word().to_string()
            }
            "units" => {
                c.units = if two(c.units == hud::Units::Kmh) { hud::Units::Kmh } else { hud::Units::Mph };
                pad::units_word(c.units).to_string()
            }
            "graded-parts" => {
                c.graded_parts = flip(c.graded_parts);
                word(c.graded_parts)
            }
            "mixed-fields" => {
                c.mixed_fields = flip(c.mixed_fields);
                word(c.mixed_fields)
            }
            "hud" => {
                c.hud = flip(c.hud);
                word(c.hud)
            }
            "camera-lag" => {
                let n = u8::from(two(c.camera_lag.setting() != 0));
                c.camera_lag = CameraLag::Setting(n);
                n.to_string()
            }
            "interp" => {
                h.interp = flip(h.interp);
                word(h.interp)
            }
            "present" => {
                let at = PRESENTS.iter().position(|p| p.0 == h.present).unwrap_or(0);
                let p = PRESENTS[turned(at, by, PRESENTS.len(), round)];
                h.present = p.0;
                p.1.to_string()
            }
            "frame-rate" => {
                // (a rate only game.cfg can name counts as the next one above it)
                let now = if h.frame_rate == 0 { u16::MAX } else { h.frame_rate };
                let at = FRAME_RATES.iter().position(|n| *n >= now).unwrap_or(FRAME_RATES.len() - 1);
                h.frame_rate = FRAME_RATES[turned(at, by, FRAME_RATES.len(), round)];
                match h.frame_rate {
                    0 => "off".to_string(),
                    n => n.to_string(),
                }
            }
            "quality" => {
                let at = QUALITIES.iter().position(|q| *q == h.quality).unwrap_or(0);
                h.quality = QUALITIES[turned(at, by, QUALITIES.len(), round)];
                h.quality.map_or("auto", Quality::word).to_string()
            }
            "fullscreen" => {
                h.fullscreen = flip(h.fullscreen);
                word(h.fullscreen)
            }
            "crt" => {
                h.crt = flip(h.crt);
                word(h.crt)
            }
            "sound" => {
                h.sound = flip(h.sound);
                word(h.sound)
            }
            "volume" => {
                h.volume = level(h.volume);
                h.volume.to_string()
            }
            "menu-volume" => {
                h.menu_volume = level(h.menu_volume);
                h.menu_volume.to_string()
            }
            "music" => {
                h.music = flip(h.music);
                word(h.music)
            }
            "music-volume" => {
                h.music_volume = level(h.music_volume);
                h.music_volume.to_string()
            }
            "race-music" => {
                let at = RaceMusic::ALL.iter().position(|r| r.0 == h.race_music).unwrap_or(0);
                h.race_music = RaceMusic::ALL[turned(at, by, RaceMusic::ALL.len(), round)].0;
                h.race_music.id().to_string()
            }
            "song-display" => {
                h.song_display = flip(h.song_display);
                word(h.song_display)
            }
            "transmission" => {
                let t = &mut c.players[p].transmission;
                *t = if two(*t == Transmission::Manual) { Transmission::Manual } else { Transmission::Automatic };
                let word = t.word().to_string();
                if was.0 != *c {
                    self.player_setting(p, key, word);
                }
                return;
            }
            "vibration" => {
                let v = &mut c.players[p].vibration;
                *v = Vibration::ALL[turned(*v as usize, by, Vibration::ALL.len(), round)];
                let word = v.word().to_string();
                if was.0 != *c {
                    self.player_setting(p, key, word);
                    self.buzz(p);
                }
                return;
            }
            "steer" => {
                let pad = &mut c.players[p].pad;
                let at = pad.steer().and_then(|s| Steer::ALL.iter().position(|x| *x == s)).unwrap_or(0);
                pad.set_steer(Steer::ALL[turned(at, by, Steer::ALL.len(), round)]);
                if was.0 != *c {
                    self.say_binds(p);
                }
                return;
            }
            _ if testing::ROWS.iter().any(|r| r.key == key) => {
                let k = testing::ROWS.iter().position(|r| r.key == key).unwrap_or(0);
                let n = testing::ROWS[k].values.len();
                let at = testing::ROWS[k].values.iter().position(|v| *v == c.testing.value(k)).unwrap_or(0);
                c.testing.put(k, turned(at, by, n, round));
                c.testing.value(k).0.to_string()
            }
            _ => {
                let Some(s) = STICKS.iter().find(|s| s.key == key) else { return };
                // (a whole number of steps, so no error adds up)
                let pad = &mut c.players[p].pad;
                let n = (s.value(pad) / s.step).round() + f64::from(by);
                let places = if s.step < 0.1 { 100.0 } else { 10.0 };
                let v = ((n * s.step).clamp(s.range.0, s.range.1) * places).round() / places;
                *(s.of)(s.shape(pad)) = v;
                if was.0 != *c {
                    self.say_stick(p, s.pedals);
                }
                return;
            }
        };
        if was != (c.clone(), *h) {
            self.setting(key, said);
        }
        if key == "units" {
            // the current car's line in the top bar
            let rows = self.menu.garage.rows();
            let car = self.garage.current.and_then(|k| rows.get(k));
            self.top = crate::garage::TopBar::of(car, self.session.controls.units, &self.garage.progress);
        }
    }

    /// The pads' states of this tick (their slots, in order) while a control or a player waits for a button. True: the
    /// pads' menu actions of this tick are not to be used.
    pub(crate) fn capture_pads(&mut self, states: &[(usize, PadSnapshot)], now: f64) -> bool {
        let Some((mut cap, until)) = self.capture else { return false };
        let waits = self.menu.options.listening().is_some();
        if !waits {
            cap.done = true;
        }
        let pads: Vec<PadSnapshot> = self.input.pads.iter().flatten().copied().collect();
        let theirs = self.players_pads(cap.player);
        for (slot, s) in states {
            let held = Input::held(s);
            if cap.done {
                continue;
            }
            // (recordings from before the players armed all pads at once)
            let bit = if self.session.controls.generation > 1 { 1 << slot } else { 0xF };
            if s.start {
                cap.done = true;
            } else if cap.armed & bit == 0 {
                if held.is_empty() {
                    cap.armed |= bit;
                }
            } else if let Some(i) = held.first() {
                match cap.want {
                    Want::Button(d) if theirs[*slot] => {
                        match self.session.controls.players[cap.player].pad.bind(d, *i) {
                            Ok(()) => {
                                cap.done = true;
                                self.say_binds(cap.player);
                                self.options_sync();
                                self.cues = (self.cues.0.wrapping_add(1), Some(menu::cue::Cue::Confirm));
                            }
                            // (a stick for a shift: it goes on waiting)
                            Err(e) => {
                                self.menu.menu.note(e, now, 4.0);
                                cap.armed = 0;
                            }
                        }
                    }
                    Want::Button(_) => {
                        let who = player_name(cap.player);
                        self.menu.menu.note(format!("That is not {who}'s controller"), now, 4.0);
                        cap.armed &= !bit;
                    }
                    Want::Pad => {
                        cap.done = true;
                        let there = self.input.pads.map(|p| p.is_some());
                        let was = self.session.controls.players;
                        let said = self.session.controls.claim(cap.player, DeviceSet::pad(*slot as u8), there);
                        self.chosen(&was, said, now);
                        self.options_sync();
                        self.cues = (self.cues.0.wrapping_add(1), Some(menu::cue::Cue::Confirm));
                    }
                    Want::Key(_) => {}
                }
            }
        }
        if now > until || (pads.is_empty() && !matches!(cap.want, Want::Key(_))) {
            cap.done = true;
        }
        if cap.done {
            self.menu.options.listen(None);
        }
        let let_go = pads.iter().all(|p| Input::held(p).is_empty() && !p.start);
        self.capture = (!(cap.done && let_go)).then_some((cap, until));
        true
    }

    /// The key a control or a player waited for.
    pub(crate) fn capture_key(&mut self, k: Key, now: f64) {
        let Some((cap, _)) = self.capture.as_mut().filter(|(c, _)| !c.done) else { return };
        let (p, want) = (cap.player, cap.want);
        match want {
            Want::Key(d) => {
                cap.done = true;
                let was = self.session.controls.players;
                if let Some(said) = self.session.controls.bind_key(p, d, k) {
                    self.menu.menu.note(said, now, 6.0);
                }
                self.say_players(&was);
            }
            Want::Button(_) | Want::Pad => return,
        }
        self.menu.options.listen(None);
        self.options_sync();
        self.cues = (self.cues.0.wrapping_add(1), Some(menu::cue::Cue::Confirm));
    }

    /// A menu action while the focus is in the page of rows `p` (the mouse also moves over the menu, as on the Garage
    /// page).
    pub(crate) fn rows_action(&mut self, p: RowPage, a: MenuAction, src: Source, now: f64) {
        use input::PointerButton;
        if p == RowPage::Saves && self.name_action(a) {
            return;
        }
        if self.menu.options.listening().is_some() {
            // the keyboard's Esc (or a click) stops the waiting; the rest waits with it
            if matches!(a, MenuAction::Back | MenuAction::Start | MenuAction::PointerPress(_)) {
                self.menu.options.listen(None);
            }
            return;
        }
        let m = &mut self.menu;
        if let MenuAction::PointerMove { .. } | MenuAction::PointerLeft = a {
            m.menu.apply(&m.layout, a, src, now);
        }
        if a == MenuAction::PointerPress(PointerButton::Primary)
            && matches!(m.menu.hover, Some(menu::state::Hit::Hotspot(_)))
        {
            m.menu.apply(&m.layout, a, src, now);
            if m.layout.view_of(m.menu.page) != Some(p.view()) {
                m.rows_mut(p).close();
            }
            // the page's item again: it stays entered
            let screens = m.menu.take_screens();
            m.menu.screens = screens.into_iter().filter(|s| s != p.view()).collect();
            return;
        }
        let out = m.rows_mut(p).apply(a, src);
        match p {
            RowPage::Options => self.options_outcome(out, now),
            RowPage::Library => self.library_outcome(out),
            RowPage::Saves => self.saves_outcome(out, src, now),
            RowPage::Music => self.music_outcome(out),
        }
    }
}
