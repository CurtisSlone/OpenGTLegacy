//! The race the game runs (G2: free drive). Loading builds it from OVol ([`build`]); the Race state hands the
//! model each tick's driver input ([`drive_input`]) and reads its phase; Results shows what it ended with. The
//! physics is a [`PhysicsModel`] (Strategy): GT2's classic, or the modern model, by the `physics` control. The
//! car can be a garage car from a GT2 save ([`crate::garage`]), and the player's controller goes through the pad
//! path ([`crate::pad`]) to GT2's own record.

use std::path::PathBuf;

use engine_controller::PadSnapshot;
use input::prompt::{CIRCLE, CROSS, PAUSE};
use ovol::io::Ovol;
use profile_classic::load::{self, ClassicData, RaceOptions};
use physics::{DriverInput, Physics, PhysicsModel};

use crate::garage::GarageCar;
use crate::mixed::entry::Tires;
use crate::pad::players::{PLAYERS, PlayerInputs, Raw};
use crate::pad::{Controls, HostPad};
use crate::pause::{PauseItem, PauseMenu, PausePage};
use crate::snapshot::{CameraMode, CameraShot, HudShot, MapArt};
use cardb::setup::SETUP_SIZE;

/// A free drive asked for: a course (GT2's course stem, or any title's course by content ID: `gt4-nurburgring`;
/// `None`: the demo's own course) and a car: GT2's license demo `demo`'s car on its stored spec (0 to 59, in test
/// order: S-1 .. B-10), or with `garage` a garage car from a save (its stored set-up through GT2's car builder), or
/// with `car` (Arcade) any title's car by content ID on its stock set-up (GT2's own rows for a GT2 car, the
/// vehicle presenter for the others).
#[derive(Clone, PartialEq, Eq)]
pub struct DriveRequest {
    pub course: Option<String>,
    pub demo: u8,
    pub garage: Option<GarageCar>,
    pub car: Option<String>,
    /// The garage's set-up of `car` when it is another title's (its parts and settings, `cardb::own`); None: stock.
    pub own_setup: Option<[u8; SETUP_SIZE]>,
    /// The modifiers of the garage car's graded parts, added up ([`crate::garage::parts::fit`]).
    pub parts: career::parts::Totals,
    /// The garage car's color (`menu::paint`'s number; None: as installed). Drawing only, and the garage's: not
    /// in the state's dump (the garage's line has it) nor in the words below.
    pub paint: Option<u32>,
    /// What the drive is: a free drive, Arcade's road race or its time trial.
    pub mode: RaceMode,
    /// Tire wear and cold tires: GT2's rule (the default: on where the event's bytes say so, off
    /// elsewhere) or this race's own choice. The data a later Single Race option sets; no menu sets it yet.
    pub tires: TireChoice,
    /// The opponents of an event or of a Single Race: None: not drawn yet (the game draws them
    /// when it loads the race, the option `mixed-fields` on), empty: GT2's own field, as its races always had.
    pub field: Option<Vec<crate::mixed::Rival>>,
    /// Split screen: the cars of players 2 to 4 in their order, each a free drive's request (its car, set-up, parts
    /// and paint; its course is not read). Empty in every other race.
    pub others: Vec<DriveRequest>,
    /// The record of the event when it is one of the game's own ([`crate::events::programs`]): no install has it. The
    /// mode names it, so it is not in the state's dump.
    pub own_event: Option<crate::events::programs::OwnEvent>,
    /// The physics the league it was entered from sets ([`DriveRequest::physics`]). Not in [`DriveRequest::words`]: only
    /// an event entered from a league's page has one, and a replay enters it there again.
    pub league: Option<crate::events::leagues::SetPhysics>,
    /// Which computer driver the opponents have, and their styles (None: not settled yet, by the
    /// race's level). In neither the dump nor the words: a recording has a line of its own for it.
    pub drivers: Option<crate::drivers::Choice>,
    /// A race taken up from its save has these from there and not from the options of today ([`crate::saved`]). In neither
    /// the dump nor the words.
    pub kept: Option<crate::saved::Kept>,
}

/// A drive's tire wear switch: GT2's rule, off, or on with one of GT2's three rule sets (the
/// endurance events', the two-player battle's options 1 and 2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TireChoice {
    #[default]
    Event,
    Off,
    On,
    Short,
    Shortest,
}

impl TireChoice {
    /// The switch's word in a drive request (`None`: the default, GT2's rule).
    pub fn word(self) -> Option<&'static str> {
        match self {
            TireChoice::Event => None,
            TireChoice::Off => Some("off"),
            TireChoice::On => Some("on"),
            TireChoice::Short => Some("short"),
            TireChoice::Shortest => Some("shortest"),
        }
    }

    pub fn parse(w: &str) -> Option<TireChoice> {
        Some(match w {
            "event" => TireChoice::Event,
            "off" => TireChoice::Off,
            "on" => TireChoice::On,
            "short" => TireChoice::Short,
            "shortest" => TireChoice::Shortest,
            _ => return None,
        })
    }

    /// The race build's switch.
    pub fn switch(self) -> TireWear {
        match self {
            TireChoice::Event => TireWear::Event,
            TireChoice::Off => TireWear::Off,
            TireChoice::On => TireWear::On(TireWear::ENDURANCE),
            TireChoice::Short => TireWear::On(TireWear::BATTLE_1),
            TireChoice::Shortest => TireWear::On(TireWear::BATTLE_2),
        }
    }
}

use race::resources::MachineTest;
use profile_classic::resources::TireWear;

/// What a drive is: a free drive (one car, no laps), Arcade's road race (Single Race: five
/// rivals picked as GT2's Arcade picks them on the field seed `seed`, `laps` laps, the level's event), its time
/// trial (one car, a rolling start, lap times) or its rally (GT2's Arcade builds it as the time trial, on its dirt
/// courses: race kind 6 for both).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RaceMode {
    #[default]
    Free,
    Single {
        laps: u8,
        level: Level,
        seed: u32,
    },
    TimeTrial,
    Rally,
    /// A GT Mode event: GT2's record `code` (or another title's) with five rivals picked on `seed`. `round`: a
    /// championship's round from 1 (`code` is then the series' ID, `GT305`); 0 a single race.
    Event {
        code: EventCode,
        seed: u32,
        round: u8,
    },
    /// A license test: GT2's record `code`, in the test's own car. `demo`: the developers' run of it.
    License {
        code: EventCode,
        demo: bool,
    },
    /// Split screen's race: two to four players and the rivals beside them.
    Split(crate::split::Rules),
    /// GT2's Machine Test: 0-400 m, 0-1000 m or top speed, alone on the test's own course.
    Machine(MachineTest),
}

/// What an event is asked for by: GT2's own ID (`GTA0001`, `GT305`), or another title's content ID
/// (`gt4-event-am-sunday-0001`). Kept in place so a mode can be copied.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct EventCode([u8; 48]);

impl EventCode {
    /// None: neither 1 to 12 ASCII letters and digits nor a content ID of at most 48.
    pub fn new(id: &str) -> Option<EventCode> {
        let b = id.as_bytes();
        let mut v = [0u8; 48];
        let fits = if id.contains('-') {
            // (GT2's are asked for by GT2's own)
            !id.starts_with("gt2-") && b.iter().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'))
        } else {
            (1..=12).contains(&b.len()) && b.iter().all(u8::is_ascii_alphanumeric)
        };
        v.get_mut(..b.len()).filter(|_| fits)?.copy_from_slice(b);
        Some(EventCode(v))
    }

    /// Another title's event, by its content ID; else GT2's own record.
    pub fn is_content(&self) -> bool {
        self.0.contains(&b'-')
    }

    pub fn as_str(&self) -> &str {
        let n = self.0.iter().position(|&b| b == 0).unwrap_or(self.0.len());
        std::str::from_utf8(&self.0[..n]).unwrap_or("")
    }

    /// GT2's record of round `round` (0: a single race's own).
    pub fn round(&self, round: u8) -> String {
        match round {
            0 => self.as_str().to_string(),
            n => format!("{}{n:02}", self.as_str()),
        }
    }
}

impl std::fmt::Debug for EventCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

pub use race::field::Level;

impl RaceMode {
    /// One car against the clock: a time trial or a rally (best laps kept, the ghost).
    pub fn timed(self) -> bool {
        matches!(self, RaceMode::TimeTrial | RaceMode::Rally)
    }

    /// A race against rivals (laps counted, places, the results' table).
    pub fn rivals(self) -> bool {
        matches!(self, RaceMode::Single { .. } | RaceMode::Event { .. } | RaceMode::Split(_))
    }

    /// The script's words after the car (`single LAPS LEVEL SEED`, `time`, `rally`; nothing for a free drive).
    pub fn words(self) -> String {
        match self {
            RaceMode::Free => String::new(),
            RaceMode::Single { laps, level, seed } => {
                format!(" single {laps} {} {seed}", level.name().to_ascii_lowercase())
            }
            RaceMode::TimeTrial => " time".into(),
            RaceMode::Rally => " rally".into(),
            RaceMode::Event { code, seed, round: 0 } => format!(" event {} {seed}", code.as_str()),
            RaceMode::Event { code, seed, round } => format!(" event {} {seed} {round}", code.as_str()),
            RaceMode::License { code, demo } => {
                format!(" license {}{}", code.as_str(), if demo { " demo" } else { "" })
            }
            RaceMode::Split(r) => r.words(),
            RaceMode::Machine(t) => format!(" machine {}", t.event_id()),
        }
    }

    /// The mode at the end of a request's words (`single LAPS [LEVEL [SEED]]`, `event ID [SEED [ROUND]]`, `time` or
    /// `rally`), and the words before it.
    fn split<'a, 'b>(w: &'a [&'b str]) -> Result<(&'a [&'b str], RaceMode), String> {
        if w.last() == Some(&"time") {
            return Ok((&w[..w.len() - 1], RaceMode::TimeTrial));
        }
        if w.last() == Some(&"rally") {
            return Ok((&w[..w.len() - 1], RaceMode::Rally));
        }
        if let Some(k) = w.iter().position(|x| *x == "split") {
            return Ok((&w[..k], RaceMode::Split(crate::split::Rules::parse(&w[k + 1..])?)));
        }
        if let Some(k) = w.iter().position(|x| *x == "machine") {
            let test = MachineTest::ALL.into_iter().find(|t| w.get(k + 1..) == Some(&[t.event_id()][..]));
            let test = test.ok_or_else(|| format!("drive: {}: machine G400, G1000 or GMAX", w[k..].join(" ")))?;
            return Ok((&w[..k], RaceMode::Machine(test)));
        }
        if let Some(k) = w.iter().position(|x| *x == "license") {
            let code = w.get(k + 1).and_then(|c| EventCode::new(c));
            return match (code, w.get(k + 2..).unwrap_or_default()) {
                (Some(code), []) => Ok((&w[..k], RaceMode::License { code, demo: false })),
                (Some(code), ["demo"]) => Ok((&w[..k], RaceMode::License { code, demo: true })),
                _ => Err(format!("drive: {}: license ID [demo]", w[k..].join(" "))),
            };
        }
        if let Some(k) = w.iter().position(|x| *x == "event") {
            let code = w.get(k + 1).and_then(|c| EventCode::new(c));
            let num = |at: usize| w.get(at).map_or(Ok(0), |n| n.parse::<u32>());
            let (Some(code), Ok(seed), Ok(Ok(round))) = (code, num(k + 2), num(k + 3).map(u8::try_from)) else {
                return Err(format!("drive: {}: event ID [SEED [ROUND]]", w[k..].join(" ")));
            };
            return Ok((&w[..k], RaceMode::Event { code, seed, round }));
        }
        let Some(k) = w.iter().position(|x| *x == "single") else {
            return Ok((w, RaceMode::Free));
        };
        let laps: u8 = match w.get(k + 1) {
            Some(n) => n
                .parse()
                .map_err(|_| format!("drive: single: laps {n:?} is not a number"))?,
            None => 2,
        };
        if !(1..=99).contains(&laps) {
            return Err(format!("drive: single: {laps} laps: 1 to 99"));
        }
        let level = match w.get(k + 2).copied() {
            None | Some("normal") => Level::Normal,
            Some("easy") => Level::Easy,
            Some("difficult") => Level::Difficult,
            Some(l) => return Err(format!("drive: single: level {l:?}: easy, normal or difficult")),
        };
        let seed = match w.get(k + 3) {
            Some(n) => n
                .parse()
                .map_err(|_| format!("drive: single: seed {n:?} is not a number"))?,
            None => 0,
        };
        Ok((&w[..k], RaceMode::Single { laps, level, seed }))
    }

    /// The mode's name on the pause menu's status line.
    pub fn title(self) -> &'static str {
        match self {
            RaceMode::Free => "FREE DRIVE",
            RaceMode::Single { .. } => "SINGLE RACE",
            RaceMode::TimeTrial => "TIME TRIAL",
            RaceMode::Rally => "RALLY",
            RaceMode::Split(_) => "SPLIT SCREEN",
            RaceMode::Event { .. } => "EVENT",
            RaceMode::License { demo: false, .. } => "LICENSE TEST",
            RaceMode::License { demo: true, .. } => "DEMONSTRATION",
            RaceMode::Machine(_) => "MACHINE TEST",
        }
    }
}

impl std::fmt::Debug for DriveRequest {
    /// The derived text, with `car` only when there is one (so the dumps of drives before G5 keep their text).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "DriveRequest {{ course: {:?}, demo: {:?}, garage: {:?}",
            self.course, self.demo, self.garage
        )?;
        if let Some(c) = &self.car {
            write!(f, ", car: {c:?}")?;
        }
        if let Some(x) = &self.own_setup {
            write!(f, ", own_setup: {}", crate::garage::file::hex(x))?;
        }
        if !self.parts.is_empty() {
            write!(f, ", parts: {}", self.parts)?;
        }
        if self.mode != RaceMode::Free {
            write!(f, ", mode: {:?}", self.mode)?;
        }
        if self.tires != TireChoice::Event {
            write!(f, ", tires: {:?}", self.tires)?;
        }
        if let Some(x) = self.field.as_ref().filter(|x| !x.is_empty()) {
            write!(f, ", field: {}", crate::mixed::words(x))?;
        }
        if let Some(x) = &self.league {
            write!(f, ", physics: {:?}", x.level)?;
        }
        if !self.others.is_empty() {
            write!(f, ", others: {:?}", self.others)?;
        }
        write!(f, " }}")
    }
}

impl DriveRequest {
    /// The physics it runs on: its save's, the league's that set it, else the player's own.
    pub fn physics<'a>(&'a self, c: &'a Controls) -> &'a physics::PhysicsChoice {
        match (&self.kept, &self.league) {
            (Some(k), _) => &k.physics,
            (None, Some(l)) => &l.choice,
            (None, None) => &c.physics,
        }
    }

    /// `COURSE DEMO`, `COURSE garage CAR BODY TRANSMISSION SETUP` or `COURSE car ID`, `-` for the demo's course (the
    /// script's and the recording's words).
    pub fn parse(w: &[&str]) -> Result<DriveRequest, String> {
        // split screen's other players (`... with - car ID with - garage ...`)
        let mut each = w.split(|x| *x == "with");
        let mut q = DriveRequest::parse_one(each.next().unwrap_or_default())?;
        q.others = each.map(DriveRequest::parse_one).collect::<Result<_, _>>()?;
        let split = matches!(q.mode, RaceMode::Split(_));
        if split != (1..PLAYERS).contains(&q.others.len()) || q.others.iter().any(|o| o.mode != RaceMode::Free) {
            return Err(format!("drive: {}: split RULES with - car ID [with ...], 2 to {PLAYERS} cars", w.join(" ")));
        }
        Ok(q)
    }

    /// One player's words.
    fn parse_one(w: &[&str]) -> Result<DriveRequest, String> {
        // the last two words may be an event's drawn field (`field gt4-a:3,listed,...`; `-`: GT2's own)
        let (w, field) = match w {
            [rest @ .., "field", t] => (rest, Some(crate::mixed::parse(t).map_err(|e| format!("drive: {e}"))?)),
            _ => (w, None),
        };
        // before them may be the graded parts' modifiers (`parts 0:800,16:-5000`)
        let (w, parts) = match w {
            [rest @ .., "parts", t] => (rest, t.parse().map_err(|e| format!("drive: {e}"))?),
            _ => (w, Default::default()),
        };
        // and before them the tire wear switch (`wear off`, `wear on`, `wear short`, `wear shortest`)
        let (w, tires) = match w {
            [rest @ .., "wear", t] => (
                rest,
                TireChoice::parse(t).ok_or_else(|| format!("drive: wear {t:?}: event, off, on, short or shortest"))?,
            ),
            _ => (w, TireChoice::Event),
        };
        let (w, mode) = RaceMode::split(w)?;
        let mut q = DriveRequest::parse_free(w)?;
        q.mode = mode;
        q.tires = tires;
        q.parts = parts;
        q.field = field;
        Ok(q)
    }

    fn parse_free(w: &[&str]) -> Result<DriveRequest, String> {
        let course = match w.first().copied() {
            None | Some("-") => None,
            Some(c) => Some(c.to_string()),
        };
        if w.get(1) == Some(&"garage") {
            let car = GarageCar::parse(&w[2..]).map_err(|e| format!("drive: {e}"))?;
            return Ok(DriveRequest {
                course,
                demo: 59,
                garage: Some(car),
                car: None,
                own_setup: None,
                parts: Default::default(),
                paint: None,
                mode: RaceMode::Free,
                tires: TireChoice::Event,
                field: None,
                others: Vec::new(),
                own_event: None,
                league: None,
                drivers: None,
                kept: None,
            });
        }
        if w.get(1) == Some(&"car") {
            let id = w.get(2).ok_or("drive: car: a content ID")?;
            let own_setup = match (w.get(3).copied(), w.get(4)) {
                (None, _) => None,
                (Some("setup"), Some(x)) => Some(
                    crate::garage::file::unhex(x)?
                        .try_into()
                        .map_err(|_| format!("drive: setup: {SETUP_SIZE} bytes hex"))?,
                ),
                _ => return Err(format!("drive: {w:?}: COURSE car ID [setup HEX]")),
            };
            return Ok(DriveRequest {
                course,
                demo: 59,
                garage: None,
                car: Some(id.to_string()),
                own_setup,
                parts: Default::default(),
                paint: None,
                mode: RaceMode::Free,
                tires: TireChoice::Event,
                field: None,
                others: Vec::new(),
                own_event: None,
                league: None,
                drivers: None,
                kept: None,
            });
        }
        let demo = match w.get(1) {
            None => 59,
            Some(d) => d.parse().map_err(|_| format!("drive: demo {d:?} is not a number"))?,
        };
        if demo >= 60 {
            return Err(format!("drive: demo {demo}: 0 to 59"));
        }
        Ok(DriveRequest {
            course,
            demo,
            garage: None,
            car: None,
            own_setup: None,
            parts: Default::default(),
            paint: None,
            mode: RaceMode::Free,
            tires: TireChoice::Event,
            field: None,
            others: Vec::new(),
            own_event: None,
            league: None,
            drivers: None,
            kept: None,
        })
    }

    pub fn words(&self) -> String {
        let course = self.course.as_deref().unwrap_or("-");
        let car = match (&self.garage, &self.car) {
            (Some(g), _) => format!("{course} garage {}", g.words()),
            (None, Some(c)) => {
                let own = self.own_setup.map(|x| format!(" setup {}", crate::garage::file::hex(&x)));
                format!("{course} car {c}{}", own.unwrap_or_default())
            }
            (None, None) => format!("{course} {}", self.demo),
        };
        let wear = self.tires.word().map(|w| format!(" wear {w}")).unwrap_or_default();
        let parts = if self.parts.is_empty() { String::new() } else { format!(" parts {}", self.parts) };
        let field = self.field.as_ref().map(|f| format!(" field {}", crate::mixed::words(f))).unwrap_or_default();
        let others: String = self.others.iter().map(|o| format!(" with {}", o.words())).collect();
        car + &self.mode.words() + &wear + &parts + &field + &others
    }
}

impl Default for DriveRequest {
    /// B-10's car (`ljb09`) on its own course.
    fn default() -> Self {
        DriveRequest {
            course: None,
            demo: 59,
            garage: None,
            car: None,
            own_setup: None,
            parts: Default::default(),
            paint: None,
            mode: RaceMode::Free,
            tires: TireChoice::Event,
            field: None,
            others: Vec::new(),
            own_event: None,
            league: None,
            drivers: None,
            kept: None,
        }
    }
}

/// The finished racing lines of imported course `id` in `o`, as its installer wrote them. Without them it is not raced:
/// nothing else makes lines for a new race.
fn race_lines(o: &Ovol, id: &str) -> Result<course::race_lines::RaceLines, String> {
    use ovol::models::container::{key::Key, kind::Kind};
    let key = Key { id: id.into(), kind: Kind::RaceLines.tag(), sub: 0 };
    o.read_record(&key)
        .ok_or_else(|| format!("{id}: this install has no racing lines for it. {}", install_again(id)))?
        .map_err(|e| format!("{id}: its racing lines: {e}"))
}

/// Why course `id` is not there: it is a mod's and the mod is not installed (any more), or `why`.
fn gone(id: &str, why: &str) -> String {
    match ovol::models::records::catalog::edition_tag(id) {
        Some(mod_) => format!("This track belongs to a mod that is not installed ({mod_})."),
        None if why.starts_with(id) => why.to_string(),
        None => format!("{id}: {why}"),
    }
}

/// What the player does about an older install of content `id`'s game.
pub(crate) fn install_again(id: &str) -> String {
    let game = id.strip_prefix("gt").and_then(|n| n.split('-').next()).unwrap_or_default();
    format!("Install Gran Turismo {game} again with this version's installer.")
}

/// Whether the race of `req` is one that gets the level's tires ([`modern_core::setup::level_tires`]): a race, on
/// modern, with the tire switch not off. A license test, a time trial and a Machine Test are measured on warm tires.
/// (GT2's ghost rallies are left out where the tires are put on: their ghost is known only after the course.)
fn level_race(req: &DriveRequest, controls: &Controls) -> bool {
    matches!(req.mode, RaceMode::Single { .. } | RaceMode::Event { .. } | RaceMode::Split(_))
        && controls.physics.model == physics::ModelKind::Modern
        && req.tires != TireChoice::Off
}

/// The level a race runs on: its league's (the Endurance League's is Master's with more wear), else the one its physics are.
pub(crate) fn level_of(req: &DriveRequest, controls: &Controls) -> Option<physics::Level> {
    req.league.as_ref().map(|l| l.level).or_else(|| profiles::level_of_in(&controls.physics, controls.level_set))
}

/// Whether an imported course has its pit lane for the wear of the Master level, which every race there has
/// (`pits-open`): by the league's level or by the player's own setting.
fn pits_open(req: &DriveRequest, controls: &Controls) -> bool {
    let master = level_of(req, controls) == Some(physics::Level::Master);
    controls.pits_open && master && level_race(req, controls)
}

/// Whether a course name is another title's course by content ID (presented by the whole-course lookup), not GT2's.
pub fn imported_course(name: &str) -> bool {
    ["gt1-", "gt3-", "gt4-", "gtl-"].iter().any(|p| name.starts_with(p))
}

/// A race in the game.
#[derive(Clone)]
pub struct RaceSession {
    pub request: DriveRequest,
    /// The course's key text (GT2's course stem, or an imported course's content ID).
    pub course_stem: String,
    /// The car's GT2 code in the race (an imported car's own code from its presentation).
    pub car: u32,
    /// The OVol root GT2's classic data came from.
    pub root: PathBuf,
    /// What the drawing loads (G5: course and car may come from other roots and titles).
    pub draw: DrawContent,
    /// The race's physics (G4: classic or modern, the `physics` control).
    pub model: Physics,
    /// The race's cameras on the race world: every view's shot is from here.
    pub camera: crate::race_camera::RaceCamera,
    /// The fastest the car went, m/s.
    pub top_speed: f64,
    /// The distance the player's car drove, m (from its speed each tick; a garage car's mileage grows by it).
    pub driven_m: f64,
    /// The race ended by the player's Exit in the pause menu.
    pub quit: bool,
    /// The controller options the race reads the pad with, and the host pad's state (G2b).
    pub controls: Controls,
    pub host: HostPad,
    /// Players 2 to 4's.
    pub hosts: [HostPad; PLAYERS - 1],
    /// How many of the players drive in this race (split screen: 2 to 4, their cars the first ones). Their inputs go to
    /// the physics, and the race pauses when one of them loses the controller.
    pub racing: usize,
    /// Presentation notes of an imported car or course (the load log).
    pub notes: Vec<String>,
    /// The pause menu (HUDPAUSE): its page and cursors while the race is paused, at rest otherwise.
    pub pause: PauseMenu,
    /// Continue was chosen this tick: the model gets GT2's confirm (its own pause menu at Continue) on it.
    pub resume: bool,
    /// GT2's Start still held from the pause, kept from GT2 until let go ([`pause_mask`]).
    pub pause_held: u32,
    /// The pause menu offers the physics switch (Arcade and practice drives; an event's race will not).
    pub physics_switch: bool,
    /// The course map the HUD draws (GT2's art, or drawn from the route; None: none could be made).
    pub map: Option<MapArt>,
    /// The wheels' smoke and dust (WHEELFX): render only, stepped from the physics read only, not in the dump.
    pub fx: crate::wheel_fx::WheelFx,
    /// The cars in the race, in the world's order (G6: the player's first).
    pub field: Vec<Entrant>,
    /// A GT Mode event: its name, and what its result gave (the lines Results shows under the time; C7).
    pub event_name: String,
    pub settled: Vec<String>,
    /// A license test: its gold, silver and bronze times (ms), and the career's best time with its top speed
    /// (0.01 mph).
    pub targets: Vec<u32>,
    pub test_best: Option<(u32, u32)>,
    /// The race's laps (the event's, the Laps chip's for a Single Race, 100 for a time trial).
    pub laps: u16,
    /// A race by the clock: its minutes (None: by laps, or GT2's own 2 hours). `laps` is then no limit.
    pub minutes: Option<u16>,
    /// It is an endurance event's, and the lap it was saved on last, if it was ([`crate::saved`]).
    pub endurance: bool,
    pub saved_lap: Option<u32>,
    /// A line of the game's own in the place of the race's messages, and the race clock it goes at.
    pub told: Option<(&'static str, f64)>,
    /// Names for the field's cars (content ID to name; the Arcade's list fills it), for the results.
    pub names: std::collections::HashMap<String, String>,
    /// The session's best lap on this course in this car before this drive (time trial; ms).
    pub session_best: Option<u32>,
    /// What its best laps and ghosts are kept under as the course ([`record_key`]).
    pub kept_as: Option<String>,
    /// The ghost (GHOST): the best lap shown and the lap being recorded. Render only: it reads the race and is not
    /// in the dump.
    pub ghost: crate::ghost::GhostRun,
    /// YAWLOG: the player's yaw watched for sharp changes and spins (log lines only; not in the dump).
    pub yaw: crate::yawlog::YawWatch,
}

/// What the best laps and ghosts on `course` are kept under: its ID, and for a mod's course also what its road and its
/// lines are, `<id>#<8 hex digits>`. A mod can be replaced by another version of it that has another road under the same ID,
/// where the old times and ghosts mean nothing.
pub fn record_key(roots: &[PathBuf], course: &str) -> String {
    use ovol::models::container::{key::Key, kind::Kind};
    use ovol::models::records::origin::Origin;
    if ovol::models::records::catalog::edition_tag(course).is_none() {
        return course.to_string();
    }
    let key = Key { id: course.into(), kind: Kind::Origin.tag(), sub: 0 };
    let from = roots.iter().find_map(|r| Ovol::shared(r).ok()?.read_record::<Origin>(&key)?.ok());
    from.map_or_else(|| course.to_string(), |o| course_key(course, &o.parts))
}

/// `course` with the hash of those of its `parts` that a lap depends on.
fn course_key(course: &str, parts: &[ovol::models::records::origin::Part]) -> String {
    let of = |role: &str| parts.iter().find(|p| p.role == role).map(|p| p.sha).unwrap_or_default();
    let h = ovol::format::sha256(&[of("road"), of("lines")].concat());
    format!("{course}#{:02x}{:02x}{:02x}{:02x}", h[0], h[1], h[2], h[3])
}

#[cfg(test)]
mod kept_tests;

/// One car of a race.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entrant {
    /// GT2's car code (the body raced).
    pub car: u32,
    /// The drawn car's content ID (None: none can be drawn).
    pub id: Option<String>,
    /// The color letter (0: the car's own paint).
    pub color: u8,
    /// The paint variant the drawing loads (the color's place in the car's color list).
    pub variant: u32,
}

/// Why a course has no Single Race: no racing line the rivals can drive.
pub const SOLO_ONLY: &str = "Time Trial only (no racing line the rivals can drive)";

/// What the race's drawing loads: the course's content ID and root, the car's content ID (None: no drawable car)
/// and root, and for an imported course the frame its records are drawn in.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DrawContent {
    pub course_id: String,
    pub course_root: PathBuf,
    pub car_id: Option<String>,
    pub car_root: PathBuf,
    /// An imported course: its records' frame to the race's (column-major 4 x 4; a scale and a move, no turn).
    pub frame: Option<[[f32; 4]; 4]>,
    /// An imported car: where its drawn body and wheels sit on GT2's wheels (None: drawn as the record lies, GT2).
    pub seat: Option<vehicle::seat::Seat>,
    /// The race entry's set-up word (the wheel and its variant; GT2's car draw picks the hub's inset by it), None
    /// when the drive has no set-up (a license demo's stored spec, an imported car).
    pub wheel: Option<u32>,
    /// The car's color ([`DriveRequest::paint`]).
    pub paint: Option<u32>,
    /// The car's engine sound variant (GT2's set-up +0x78: the muffler stage, + 4 with a turbo kit), from the
    /// tune's spec build for a GT2 car; 0 (the stock exhaust) otherwise. Sound only; not in the
    /// state's dump.
    pub sound_variant: u8,
    /// G6: the other cars of the field (car index 1 on).
    pub field: Vec<FieldCar>,
}

/// An opponent as the race's drawing loads it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FieldCar {
    /// Its content ID (empty: not drawable), paint variant and the root it loads from.
    pub id: String,
    pub variant: u32,
    pub root: PathBuf,
    /// As the player's car's ([`DrawContent::seat`], [`DrawContent::wheel`]; GT2's own opponents have neither).
    pub seat: Option<vehicle::seat::Seat>,
    pub wheel: Option<u32>,
    /// Its engine sound ([`DrawContent::sound_variant`]), and whether it has a turbo (for a car with no sound of its own).
    pub sound_variant: u8,
    pub turbo: bool,
}

impl std::fmt::Debug for RaceSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "RaceSession {{ request: {:?}, course: {}, car: {:#x}, top_speed: {:?}, quit: {}, host: {:?}",
            self.request, self.course_stem, self.car, self.top_speed, self.quit, self.host
        )?;
        // the pause menu only when it is off its rest (the dumps from before HUDPAUSE keep their text)
        if self.pause != PauseMenu::default() {
            write!(f, ", pause: {:?}", self.pause)?;
        }
        if self.pause_held != 0 {
            write!(f, ", pause_held: {:#x}", self.pause_held)?;
        }
        if self.controls.others() {
            write!(f, ", hosts: {:?}", self.hosts)?;
        }
        write!(f, " }}")
    }
}

/// A race message in words (GT2's twelve, worded here).
fn message_words(m: race::components::HudMessageCode) -> &'static str {
    use race::components::HudMessageCode::*;
    match m {
        WrongWay => "Wrong way",
        WarningWrongWay => "Warning: wrong way",
        WarningDontGoBack => "Warning: do not turn back",
        FullThrottle => "Full throttle",
        Ready => "Ready",
        Go => "Go",
        TooFastToStop => "Too fast to stop in the pits",
        PitStopSkipped => "Pit stop missed",
        NoNeedToPit => "No pit stop needed",
        SpeedLimited => "Pit lane: speed limited",
        PitWork => "In the pits",
        ExitAhead => "Pit exit ahead",
    }
}

impl RaceSession {
    /// The HUD at this tick (HUDPAUSE: the storyboard's free-drive HUD, panel 18): lap, lap time, the lap list,
    /// the best lap with its top speed, the map with the car, tach, gear, pedal bars and speed in `c.units`; the position, the
    /// total time and the course record stay off in a free drive (the layout keeps them for field races).
    pub fn hud(&self, c: &crate::pad::Controls) -> HudShot {
        self.hud_of(c, 0)
    }

    /// Player `p`'s (from 0; the split screen's other players have their own).
    pub fn hud_of(&self, c: &crate::pad::Controls, p: usize) -> HudShot {
        let h = self.model.hud_of(p);
        let r = self.model.race();
        let u = c.units;
        let car = self.model.cars().get(p).copied().unwrap_or_default();
        let single = self.request.mode.rivals();
        // (a Machine Test shows what a license test does) a license test counts laps only when it is driven in laps (GT2's test kind 5)
        let test = matches!(self.request.mode, RaceMode::License { .. } | RaceMode::Machine(_));
        let lapped = single || (test && self.model.world().race.rules.test_kind == 5);
        let state = hud::HudState {
            // GT2 truncates the speedometer's mph x 100 to whole units
            speed: u.from_mph100(h.speed_mph100) / 100,
            units: u,
            rpm: h.rpm,
            rev_limit_rpm: h.rev_limit_rpm,
            redline_rpm: h.redline_rpm,
            gear: match h.gear {
                0 => hud::Gear::Reverse,
                g => hud::Gear::Forward(g),
            },
            engaged: h.engaged,
            throttle: f32::from(h.throttle) / 4096.0,
            brake: f32::from(h.brake) / 4096.0,
            boost_bar: None,
            boost_max_bar: 0.0,
            lap: match (test, lapped) {
                (true, false) => 0,
                (_, true) => (h.lap.max(1) as u32).min(u32::from(self.lap_limit())),
                _ => h.lap.max(1) as u32,
            },
            laps: (lapped && self.minutes.is_none()).then_some(u32::from(self.laps)),
            left_ms: self.minutes.filter(|_| lapped).map(|m| (u32::from(m) * 60_000).saturating_sub(h.clock_ms)),
            position: single.then(|| self.place(p)).flatten(),
            total_ms: single.then_some(h.clock_ms),
            lap_ms: h.lap_ms,
            lap_list: h.lap_list.clone(),
            // a time trial's record panel: the session's best lap here before this drive
            record: match self.request.mode {
                RaceMode::License { .. } | RaceMode::Machine(_) => Some(hud::RecordShown {
                    time_ms: self.test_best.map(|b| b.0),
                    top_speed: self.test_best.map_or(0, |b| u.from_mph100(b.1)),
                }),
                m => m.timed().then_some(hud::RecordShown {
                    time_ms: self.session_best,
                    top_speed: 0,
                }),
            },
            targets: self.targets.clone(),
            // (a license test shows its medals' times there)
            best_lap: (!test).then(|| hud::RecordShown {
                time_ms: h.best.map(|b| b.0),
                top_speed: h.best.map_or(0, |b| u.from_mph100(b.1)),
            }),
            map_dots: self
                .model
                .cars()
                .iter()
                .enumerate()
                .map(|(k, c)| hud::MapDot {
                    x_m: c.draw_position[0],
                    z_m: c.draw_position[2],
                    own: k == p,
                })
                .collect(),
            tires: h.tires,
        };
        HudShot {
            shown: c.hud && !h.hidden,
            paused: r.paused,
            pause: r.paused.then(|| self.pause_shot(c, &h)),
            text: format!(
                "{} {}  {}  {} rpm  lap {}  {}",
                state.speed,
                crate::pad::units_word(u),
                car.gear_label(),
                h.rpm,
                state.lap,
                hud::text::race_time(h.lap_ms)
            ),
            state,
            map: self.map.clone(),
            message: self.told.filter(|t| physics::PhysicsModel::race(&self.model).clock < t.1).map(|t| t.0).or(h.message.map(message_words)),
            prompt: match h.finish_waits && !r.paused {
                // (with the player's own button rows Cross may be another control: Enter always goes on)
                true if !c.players[p].on_pad() || c.players[p].pad.own_buttons() => Some("Press Enter to continue"),
                true => Some("Press Cross or Enter to continue"),
                // split screen: done, while the others still drive
                false if self.racing > 1 && self.model.player_race(p).finish.is_some() => Some("Finished"),
                false => None,
            },
        }
    }

    /// The pause overlay of this tick.
    fn pause_shot(&self, c: &crate::pad::Controls, h: &physics::HudView) -> menu::pause::PauseShot {
        use menu::pause::{PauseRow, PauseShot};
        let row = |label: &str, value: Option<String>| PauseRow {
            label: label.to_string(),
            value,
        };
        let physics = profiles::name(&c.physics);
        let (again, leave) = match self.saved_lap {
            _ if !c.long_races || !crate::saved::is_long(self) => (None, None),
            Some(n) => (Some(format!("Lap {n}")), Some(format!("Saved at lap {n}"))),
            None => (None, Some("Not saved".into())),
        };
        let (title, rows, cursor) = match self.pause.page {
            PausePage::Main => (
                "Paused",
                crate::pause::items(self.physics_switch)
                    .into_iter()
                    .map(|i| match i {
                        PauseItem::Continue => row("Continue", None),
                        PauseItem::Restart => row("Restart", again.clone()),
                        PauseItem::Settings => row("Settings", None),
                        PauseItem::Physics => row("Physics", Some(physics.into())),
                        PauseItem::Quit => row("Quit race", leave.clone()),
                    })
                    .collect(),
                usize::from(self.pause.cursor),
            ),
            PausePage::Settings => (
                "Settings",
                crate::pause::SETTINGS
                    .iter()
                    .map(|i| match i {
                        crate::pause::SettingItem::Units => row("Speed", Some(crate::pad::units_word(c.units).into())),
                        crate::pause::SettingItem::Hud => row("HUD", Some(if c.hud { "On" } else { "Off" }.into())),
                        crate::pause::SettingItem::Back => row("Back", None),
                    })
                    .collect(),
                usize::from(self.pause.setting),
            ),
        };
        let hints = match self.pause.page {
            PausePage::Main => vec![(CROSS.into(), "Select".into()), (PAUSE.into(), "Continue".into())],
            PausePage::Settings => vec![("Left / Right".into(), "Change".into()), (CIRCLE.into(), "Back".into())],
        };
        PauseShot {
            title: title.into(),
            rows,
            cursor,
            status: match self.request.mode {
                RaceMode::License { .. } | RaceMode::Machine(_) => {
                    format!("{}   {}", self.request.mode.title(), self.event_name.to_uppercase())
                }
                _ => format!(
                    "LAP {}   {}   {}",
                    h.lap.max(1),
                    self.request.mode.title(),
                    self.course_stem.to_uppercase()
                ),
            },
            hints,
            fixed: self.request.league.as_ref().filter(|_| self.pause.page == PausePage::Main).map(|l| menu::pause::Fixed {
                label: "Physics".into(),
                value: l.level.name().into(),
                why: format!("Set by the {}", l.league.title()),
            }),
            notice: None,
        }
    }

    /// The chase camera at this tick, for the drawing (None before the camera's first step).
    pub fn camera_shot(&self) -> Option<CameraShot> {
        self.camera_of(0)
    }

    /// Player `p`'s (from 0): the race camera's shot of view `p`.
    pub fn camera_of(&self, p: usize) -> Option<CameraShot> {
        let c = &self.camera;
        let s = c.shot(p)?;
        let (kind, index) = crate::race_camera::kind_code(s.kind);
        Some(CameraShot::of(
            &s,
            CameraMode {
                kind,
                index,
                player_view: c.view(p).map_or(0, |v| v as u8),
                target: u8::try_from(s.target).unwrap_or(u8::MAX),
                look_back: c.cameras.views.get(p).is_some_and(|v| v.look_back),
                // HOODCAM: the in-car view is drawn from the hood (and the fly-by's zoom into it)
                hood: c.hood(p),
            },
            c.mirror(p),
        ))
    }

    /// Car `k`'s place in the running order (None before the order ranks it).
    pub fn place(&self, k: usize) -> Option<u32> {
        let o = &self.model.world().race.order;
        if o.unranked.get(k).copied().unwrap_or(false) {
            return None;
        }
        o.place.get(k).map(|p| u32::from(p.0.get()))
    }

    /// A car's name for the results: the Arcade list's name of its content ID, else the ID, else GT2's code.
    pub(crate) fn car_name(&self, e: &Entrant) -> String {
        car_name(&self.names, e)
    }

    /// What [`crate::Game::name_event`] names.
    pub(crate) fn naming(&mut self) -> Naming<'_> {
        Naming {
            request: &mut self.request,
            field: &self.field,
            course_stem: &self.course_stem,
            event_name: &mut self.event_name,
            names: &mut self.names,
            endurance: &mut self.endurance,
            targets: &mut self.targets,
            test_best: &mut self.test_best,
        }
    }

    /// The result lines Results shows (speeds in `units`).
    pub fn result_lines(&self, units: hud::Units) -> Vec<String> {
        let r = self.model.race();
        let top = match units {
            hud::Units::Mph => format!("{:.0} mph", self.top_speed / 0.44704),
            hud::Units::Kmh => format!("{:.0} km/h", self.top_speed * 3.6),
        };
        let best = r.best_lap.map(|b| format!("Best lap: {}", race_time_s(b)));
        // the course's name where the Arcade's list names it, else its stem
        let course = self
            .request
            .course
            .as_ref()
            .and_then(|c| self.names.get(c))
            .unwrap_or(&self.course_stem);
        match self.request.mode {
            RaceMode::Free => {
                let mut v = vec![
                    format!("Free drive on {course}"),
                    format!("Laps completed: {}", r.laps_done),
                    format!("Top speed: {top}"),
                ];
                v.extend(best);
                v
            }
            RaceMode::Single { laps, level, .. } => {
                let head = format!("Single Race on {course}, {}, {}", laps_word(laps.into()), level.name());
                let mut v = vec![head, self.finish_line()];
                v.extend(best);
                v.push(format!("Top speed: {top}"));
                v
            }
            RaceMode::Split(r) => {
                let mut v = vec![format!("Split Screen on {course}, {}", laps_word(self.laps))];
                v.extend((0..self.racing).map(|p| self.player_line(p)));
                // (an old recording's)
                if r.catch_up > 0 {
                    v.push(format!("Catch-up {}", r.catch_up));
                }
                v
            }
            RaceMode::Event { .. } => {
                let mut v = vec![
                    format!("{} on {course}, {}", self.event_name, self.length_word()),
                    self.finish_line(),
                ];
                v.extend(self.settled.iter().cloned());
                v
            }
            RaceMode::License { demo, .. } => {
                let what = if demo { "Demonstration" } else { "License test" };
                let mut v = vec![format!("{what} {}", self.event_name)];
                v.extend(self.settled.iter().cloned());
                v.push(format!("Top speed: {top}"));
                v
            }
            RaceMode::Machine(_) => {
                let mut v = vec![format!("Machine Test, {}", self.event_name)];
                v.extend(self.settled.iter().cloned());
                v
            }
            RaceMode::TimeTrial | RaceMode::Rally => {
                let h = self.model.hud();
                let name = if self.request.mode == RaceMode::Rally { "Rally" } else { "Time Trial" };
                let mut v = vec![
                    format!("{name} on {course}"),
                    format!("Laps completed: {}", r.laps_done),
                ];
                v.extend(best);
                if let Some(b) = self.best_this_session() {
                    v.push(format!("Session best: {}", hud::text::race_time(Some(b))));
                }
                if !h.lap_list.is_empty() {
                    let times: Vec<String> = h.lap_list.iter().map(|&t| hud::text::race_time(Some(t))).collect();
                    v.push(format!("Laps: {}", times.join("  ")));
                }
                v.push(format!("Top speed: {top}"));
                v
            }
        }
    }

    /// `You finished 2nd, 4'10.123`.
    fn finish_line(&self) -> String {
        let res = &self.model.world().race.result;
        match (res.place, res.total) {
            (Some(p), Some(t)) => format!(
                "You finished {}, {}",
                ordinal(u32::from(p.0.get())),
                hud::text::race_time(Some(t.0))
            ),
            _ => "You did not finish".into(),
        }
    }

    /// `Player 2: 1st, 4'10.123`.
    fn player_line(&self, p: usize) -> String {
        let r = self.model.player_race(p);
        match r.finish {
            Some((place, ms)) => {
                format!("Player {}: {}, {}", p + 1, ordinal(place.into()), hud::text::race_time(Some(ms)))
            }
            None => format!("Player {}: did not finish", p + 1),
        }
    }

    /// The player's place at the finish (None: not finished).
    pub fn finished(&self) -> Option<u32> {
        self.model.world().race.result.place.map(|p| u32::from(p.0.get()))
    }

    /// The session's best lap here, this drive's best counted (time trial; ms).
    pub fn best_this_session(&self) -> Option<u32> {
        let now = self.model.hud().best.map(|b| b.0);
        match (self.session_best, now) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// The last lap that counts.
    fn lap_limit(&self) -> u16 {
        if self.minutes.is_some() { 999 } else { self.laps.max(1) }
    }

    /// `42 laps`, `4 hours`.
    pub(crate) fn length_word(&self) -> String {
        length_word(self.laps, self.minutes)
    }

    /// Split screen: the running order as lines (`1st  Player 2, lap 1`; empty in every other race).
    pub fn standings(&self) -> Vec<String> {
        if self.racing < 2 {
            return Vec::new();
        }
        let w = self.model.world();
        let line = |(k, ci): (usize, &race::ids::CarIndex)| {
            let c = usize::from(ci.0);
            let name = if c < self.racing { format!("Player {}", c + 1) } else { self.car_name(self.field.get(c)?) };
            let lap = w.cars.laps.rows.get(c)?.lap.clamp(1, self.lap_limit() as i16);
            Some(format!("{}  lap {lap}  {name}", ordinal(k as u32 + 1)))
        };
        w.race.order.order.iter().enumerate().filter_map(line).collect()
    }

    /// The results table of a Single Race: per place, the place, the car, its total time (or the laps it had
    /// driven when the player finished), and its best lap where the race keeps one (the player's).
    pub fn result_table(&self) -> Vec<[String; 4]> {
        if !self.request.mode.rivals() {
            return Vec::new();
        }
        let w = self.model.world();
        let o = &w.race.order;
        let mut rows = Vec::new();
        for (k, ci) in o.order.iter().enumerate() {
            let c = usize::from(ci.0);
            let Some(e) = self.field.get(c) else { continue };
            let lap = w.cars.laps.rows.get(c);
            let time = match lap.and_then(|l| l.finish_time) {
                Some(t) => hud::text::race_time(Some(t.0)),
                None => match lap.map(|l| l.lap) {
                    Some(l) if l > 0 && self.minutes.is_some() => format!("lap {l}"),
                    Some(l) if l > 0 => format!("lap {} of {}", l.min(self.laps as i16), self.laps),
                    _ => "-".into(),
                },
            };
            let best = if c < self.racing {
                self.model
                    .hud_of(c)
                    .best
                    .map_or("-".into(), |b| hud::text::race_time(Some(b.0)))
            } else {
                "-".into()
            };
            let mut name = self.car_name(e);
            if self.racing > 1 && c < self.racing {
                name = format!("Player {}: {name}", c + 1);
            } else if c == 0 {
                name += " (you)";
            }
            rows.push([ordinal(k as u32 + 1), name, time, best]);
        }
        rows
    }
}

fn laps_word(laps: u16) -> String {
    format!("{laps} {}", if laps == 1 { "lap" } else { "laps" })
}

/// A time in seconds as GT2's race clock text.
fn race_time_s(s: f64) -> String {
    hud::text::race_time(Some((s * 1000.0).round().max(0.0) as u32))
}

/// 1st, 2nd, 3rd, 4th ...
pub fn ordinal(n: u32) -> String {
    let suffix = match (n % 10, n % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

/// A line to the log: the menu's (the game's log when the binary set it, else stderr). HITCHLOG: it was a direct
/// stderr write on the window's thread.
pub fn log(s: &str) {
    menu::log(s);
}

/// Builds a free drive (G5: any title's car and course). GT2's classic data comes from the first root holding it;
/// an imported course or car from the first root holding its record.
pub fn build(roots: &[PathBuf], req: &DriveRequest, controls: &Controls) -> Result<RaceSession, String> {
    on_roots(roots, "race: build (course physics, car, world, camera)", |root, o, data| {
        build_on(roots, root, o, data, req, controls)
    })
}

/// The race of `req` as far as its field and grid, without its world: what a page lists before the race ([`Lineup`]).
pub(crate) fn lineup(roots: &[PathBuf], req: &DriveRequest, controls: &Controls) -> Result<Lineup, String> {
    on_roots(roots, "race: field and grid (course physics, cars)", |root, o, data| {
        let mut x = draw(roots, root, o, data, req, controls)?;
        // (a grid of more than GT2's six has the cars the course's road has room for: the Classic profile's world
        // still finds that room, `physics::grid::line_up`)
        if x.b.entries.len() > ::race::grid::GT2 {
            line_up(&mut x, data, req)?;
        }
        let grid = ::race::grid::front_first(x.b.entries.iter().map(|e| e.grid));
        Ok(Lineup {
            request: x.settled,
            course_stem: x.stem,
            field: x.field,
            grid,
            racing: req.others.len() + 1,
            laps: x.b.rules.laps.into(),
            minutes: x.b.minutes,
            event_name: String::new(),
            names: std::collections::HashMap::new(),
            endurance: false,
            targets: Vec::new(),
            test_best: None,
        })
    })
}

/// `f` on the first root whose GT2 classic data reads; Err: why none did. `what`: the load time's line for `f`.
fn on_roots<T>(
    roots: &[PathBuf],
    what: &str,
    f: impl FnOnce(&std::path::Path, &Ovol, &ClassicData) -> Result<T, String>,
) -> Result<T, String> {
    let mut why = Vec::new();
    for root in roots {
        let ph = draw::loadtime::Phase::start();
        let o = Ovol::shared(root);
        ph.done(&format!("race: OVol open {}", root.display()));
        let o = match o {
            Ok(o) => o,
            Err(e) => {
                why.push(format!("{}: {e}", root.display()));
                continue;
            }
        };
        let ph = draw::loadtime::Phase::start();
        let data = ClassicData::read(&o);
        ph.done("race: GT2 classic data (tables, cars, demos)");
        let data = match data {
            Ok(d) => d,
            Err(e) => {
                why.push(format!("{}: {e}", root.display()));
                continue;
            }
        };
        let ph = draw::loadtime::Phase::start();
        let r = f(root, &o, &data);
        ph.done(what);
        return r;
    }
    Err(if why.is_empty() {
        "no OVol roots".into()
    } else {
        why.join("; ")
    })
}

/// The first root (other than none) whose volume holds record `id` of `kind`, opened.
pub(crate) fn root_with(
    roots: &[PathBuf],
    id: &str,
    kind: ovol::models::container::kind::Kind,
) -> Option<(PathBuf, std::sync::Arc<Ovol>)> {
    use ovol::models::container::key::Key;
    let key = Key {
        id: id.to_string(),
        kind: kind.tag(),
        sub: 0,
    };
    roots.iter().find_map(|r| {
        let o = Ovol::shared(r).ok()?;
        o.which(&key).is_some().then(|| (r.clone(), o))
    })
}

/// The Ice Race's fifth grid place has the left wheels of its car on the snow bank, and on the modern levels that car did not get
/// down from it: it stands this far to the right now, m. (The course, the place from 0.)
const ICE_GRID: (&str, usize, f64) = ("gt4-icerace", 4, 2.0);

/// A race's field and grid as the race flow has them, drawn without the race's world ([`lineup`]): the request as the
/// draw settled it, the entries (the players' first) and their grid order, and what the page names the race by.
pub(crate) struct Lineup {
    /// The request with its field drawn.
    pub request: DriveRequest,
    pub course_stem: String,
    /// Every car of the race, the players' first.
    pub field: Vec<Entrant>,
    /// The cars in grid order, the front first: indices into `field` (`race::grid::front_first`).
    pub grid: Vec<usize>,
    /// The players racing.
    pub racing: usize,
    pub laps: u16,
    pub minutes: Option<u16>,
    /// What [`crate::Game::name_event`] tells of the race (as [`RaceSession`]'s).
    pub event_name: String,
    pub names: std::collections::HashMap<String, String>,
    pub endurance: bool,
    pub targets: Vec<u32>,
    pub test_best: Option<(u32, u32)>,
}

impl Lineup {
    /// What [`crate::Game::name_event`] names.
    pub(crate) fn naming(&mut self) -> Naming<'_> {
        Naming {
            request: &mut self.request,
            field: &self.field,
            course_stem: &self.course_stem,
            event_name: &mut self.event_name,
            names: &mut self.names,
            endurance: &mut self.endurance,
            targets: &mut self.targets,
            test_best: &mut self.test_best,
        }
    }

    /// A car's name ([`RaceSession::car_name`]).
    pub(crate) fn car_name(&self, e: &Entrant) -> String {
        car_name(&self.names, e)
    }

    /// `42 laps`, `4 hours`.
    pub(crate) fn length_word(&self) -> String {
        length_word(self.laps, self.minutes)
    }
}

/// The parts of a race [`crate::Game::name_event`] reads and names: a [`RaceSession`]'s or a [`Lineup`]'s.
pub(crate) struct Naming<'a> {
    pub request: &'a mut DriveRequest,
    pub field: &'a [Entrant],
    pub course_stem: &'a str,
    pub event_name: &'a mut String,
    pub names: &'a mut std::collections::HashMap<String, String>,
    pub endurance: &'a mut bool,
    pub targets: &'a mut Vec<u32>,
    pub test_best: &'a mut Option<(u32, u32)>,
}

/// A car's name: the Arcade list's name of its content ID, else the ID, else GT2's code.
fn car_name(names: &std::collections::HashMap<String, String>, e: &Entrant) -> String {
    match &e.id {
        Some(id) => names.get(id).cloned().unwrap_or_else(|| id.clone()),
        None => cardb::ids::CarId(e.car).label(),
    }
}

/// `42 laps`, `4 hours`.
fn length_word(laps: u16, minutes: Option<u16>) -> String {
    minutes.map_or_else(|| laps_word(laps), |m| crate::events::book::minutes_word(m.into()))
}

/// A race drawn: its course, the player's car and the field, before the world is built ([`draw`]).
struct Drawn<'a> {
    controls: Controls,
    test: Option<(EventCode, bool)>,
    d: &'a ovol::models::records::gt2_classic::LicenceDemo,
    stem: String,
    course: profile_classic::course::Course,
    course_id: String,
    course_root: PathBuf,
    frame: Option<[[f32; 4]; 4]>,
    snow: bool,
    car: u32,
    car_id: Option<String>,
    car_root: PathBuf,
    seat: Option<vehicle::seat::Seat>,
    wheel: Option<u32>,
    sound_variant: u8,
    b: load::RaceBuild,
    field: Vec<Entrant>,
    ghost_run: Option<std::sync::Arc<[profile_classic::input::PadCommand]>>,
    pool_cars: Vec<(usize, FieldCar)>,
    settled: DriveRequest,
    paint: Option<u32>,
    notes: Vec<String>,
}

/// The race of `req` on GT2's classic data `data` (from root `root`, opened as `o`).
pub fn build_on(
    roots: &[PathBuf],
    root: &std::path::Path,
    o: &Ovol,
    data: &ClassicData,
    req: &DriveRequest,
    controls: &Controls,
) -> Result<RaceSession, String> {
    let mut x = draw(roots, root, o, data, req, controls)?;
    let ph = draw::loadtime::Phase::start();
    let mut w = line_up(&mut x, data, req)?;
    let Drawn {
        controls,
        test,
        d,
        stem,
        course,
        course_id,
        course_root,
        frame,
        snow,
        car,
        car_id,
        car_root,
        seat,
        wheel,
        sound_variant,
        b,
        field,
        ghost_run,
        pool_cars,
        mut settled,
        paint,
        mut notes,
    } = x;
    let controls = &controls;
    if !controls.rubber_band {
        // every car's time runs as it is, whatever the event's bytes ask for
        w.race.rubber_band.enabled = false;
        w.race.split.catch_up = None;
    }
    if controls.gt2_lanes && controls.physics.model == physics::ModelKind::Modern && w.race.ai_lines.earlier_way_in(&course_id) {
        notes.push(format!("{stem}: the way into the pits begins earlier"));
    }
    if controls.generation >= crate::difficulty::ROW
        && controls.physics.model == physics::ModelKind::Modern
        && w.race.ai_lines.tight_way_in(&course_id)
    {
        notes.push(format!("{stem}: the bend into the pits is driven by a nearer point"));
    }
    w.race.rescue_keeps_laps = controls.generation >= 4;
    w.race.rescue_checks_place = controls.generation >= 5;
    w.race.reversing_ends = controls.generation >= 5;
    w.race.slow_cars = controls.slow_cars;
    w.race.weak_cars = controls.weak_cars;
    // the level's tires: in races only (a license test, a time trial and a Machine Test are measured on warm tires)
    if level_race(req, controls) && ghost_run.is_none() {
        modern_core::setup::level_tires(&mut w, &controls.physics.modern.globals()?);
    }
    // (on every physics, with tire wear or without)
    let races = matches!(req.mode, RaceMode::Single { .. } | RaceMode::Event { .. } | RaceMode::Split(_)) && ghost_run.is_none();
    if races && field.len() > 1 && req.kept.is_none() && controls.testing.rolling() {
        notes.push(match profile_classic::rolling::start(&mut w, b.rules.start_speed_kmh) {
            Ok(()) => format!("rolling start, {} km/h", w.race.rolling.as_ref().map_or(0, |r| r.file.kmh)),
            Err(why) => format!("standing start: {why}"),
        });
    }
    ph.done("race: world (course lookup, AI lines, entries)");
    let ph = draw::loadtime::Phase::start();
    let boxes: Vec<_> = b.entries.iter().map(|e| e.model).collect();
    // (the demonstration's input makes its run on the physics it was driven on)
    let demo = test.is_some_and(|t| t.1);
    let classic = physics::PhysicsChoice::classic();
    let mut model = profiles::load(w, if demo { &classic } else { &controls.physics }, 0)?;
    if demo {
        model.set_demo(d.inputs.iter().map(profile_classic::input::PadCommand::from).collect());
    }
    let ghost_run_none = ghost_run.is_none();
    if let Some(run) = ghost_run {
        model.set_ghost(run);
    }
    let racing = req.others.len() + 1;
    ph.done("race: physics model");
    if ghost_run_none {
        let ph = draw::loadtime::Phase::start();
        let level = level_of(&settled, controls);
        let styles = crate::drivers::put_in(model.world_mut(), &settled, controls.computer_driver, level, racing, controls.difficulty);
        settled.drivers = Some(styles.map_or(crate::drivers::Choice::Gt2, crate::drivers::Choice::Styles));
        ph.done("race: the computer driver (road, the cars' grip, speeds)");
    }
    let race_camera = crate::race_camera::RaceCamera::new(
        &model,
        &data.tables.camera,
        &boxes,
        racing,
        controls.camera_lag.setting(),
    )?;
    let ph = draw::loadtime::Phase::start();
    // (GT2 shows a license test no map, but in the S license)
    let map = if test.is_some() && d.licence != 0 { None } else { course_map(roots, &course_id, &course) };
    ph.done("race: course map (GT2's art or drawn from the route)");
    match &map {
        Some(m) if m.0.frame.is_some() => notes.push(format!("{course_id}: course map drawn from the route")),
        Some(_) => {}
        None if test.is_some() => {}
        None => notes.push(format!("{course_id}: no course map")),
    }
    Ok(RaceSession {
        request: settled,
        course_stem: stem,
        car,
        root: root.to_path_buf(),
        draw: DrawContent {
            course_id,
            course_root,
            // a racing modification's body is another car's model (the lap times stay the car's own)
            car_id: req
                .garage
                .as_ref()
                .filter(|g| g.body != g.car)
                .and_then(|g| crate::race_draw::car_id(g.body))
                .or(car_id),
            car_root,
            frame,
            seat,
            wheel,
            paint,
            sound_variant,
            field: field
                .iter()
                .enumerate()
                .skip(1)
                .map(|(k, e)| {
                    let own = pool_cars.iter().find(|(at, _)| *at == k).map(|(_, c)| c.clone());
                    own.unwrap_or_else(|| FieldCar {
                        id: e.id.clone().unwrap_or_default(),
                        variant: e.variant,
                        root: root.to_path_buf(),
                        sound_variant: b.entries.get(k).map_or(0, |e| e.sound),
                        turbo: b.entries.get(k).is_some_and(|e| e.sound >= 4),
                        ..FieldCar::default()
                    })
                })
                .collect(),
        },
        model,
        camera: race_camera,
        field,
        event_name: String::new(),
        settled: Vec::new(),
        targets: Vec::new(),
        test_best: None,
        laps: b.rules.laps.into(),
        minutes: b.minutes,
        endurance: false,
        saved_lap: None,
        told: None,
        top_speed: 0.0,
        driven_m: 0.0,
        quit: false,
        controls: controls.clone(),
        host: HostPad::new(&controls.players[0].pad),
        hosts: std::array::from_fn(|p| HostPad::new(&controls.players[p + 1].pad)),
        racing,
        notes,
        pause: PauseMenu::default(),
        resume: false,
        // a Start still held from the menu that started the drive (the Arcade's START: race now) is no pause press
        pause_held: START,
        // an event or a test is driven on the physics it was entered with
        physics_switch: !matches!(req.mode, RaceMode::Event { .. } | RaceMode::License { .. } | RaceMode::Machine(_)),
        map,
        // the wheels' puffs; on a snow course (the course physics' `snow`, GT4's course type 3) dirt sprays snow
        fx: crate::wheel_fx::WheelFx::new(snow),
        names: std::collections::HashMap::new(),
        session_best: None,
        kept_as: None,
        ghost: crate::ghost::GhostRun::default(),
        yaw: crate::yawlog::YawWatch::default(),
    })
}

/// The world of the race drawn as `x`, its cars on the grid: a grid the course's road has no room for loses the cars
/// past that room (`x`'s field with them, `crate::grid::fewer`).
fn line_up(
    x: &mut Drawn<'_>,
    data: &ClassicData,
    req: &DriveRequest,
) -> Result<profile_classic::World<classic_core::units::Classic>, String> {
    let Drawn { stem, course, b, field, settled, pool_cars, notes, .. } = x;
    let mut w = load::build_world(&data.tables, course, b).map_err(|e| e.0)?;
    if let Err(room) = physics::grid::line_up(&mut w, computer_driver::road::Road::of) {
        notes.push(format!("{stem}: room for {room} cars on the grid, not {}", b.entries.len()));
        crate::grid::fewer(b, field, &mut settled.field, pool_cars, req.others.len() + 1, room);
        w = load::build_world(&data.tables, course, b).map_err(|e| e.0)?;
        physics::grid::line_up(&mut w, computer_driver::road::Road::of)
            .map_err(|n| format!("{stem}: room for {n} cars on the grid"))?;
    }
    Ok(w)
}

/// The race of `req` drawn on GT2's classic data `data`: its course, the player's car and the field ([`Drawn`]).
fn draw<'a>(
    roots: &[PathBuf],
    root: &std::path::Path,
    o: &Ovol,
    data: &'a ClassicData,
    req: &DriveRequest,
    controls: &Controls,
) -> Result<Drawn<'a>, String> {
    use ovol::models::container::key::Key;
    use ovol::models::container::kind::Kind;
    // (everything below reads the physics this race has)
    let controls = &Controls {
        physics: req.physics(controls).clone(),
        computer_driver: req.kept.as_ref().map_or(controls.computer_driver, |k| k.driver),
        ..controls.clone()
    };
    // a license test: its demo's car and course, whatever the request's own say
    let test = match req.mode {
        RaceMode::License { code, demo } => Some((code, demo)),
        _ => None,
    };
    let d = match test {
        Some((code, _)) => data.demos.iter().find(|d| d.event_id.eq_ignore_ascii_case(code.as_str())),
        None => data.demos.get(usize::from(req.demo)),
    };
    let d = d.ok_or_else(|| match test {
        Some((code, _)) => format!("no license test {}", code.as_str()),
        None => format!("no license demo {}", req.demo),
    })?;
    let demo_course = data.demo_race(d).map_err(|e| e.0)?.course_stem;
    // another title's event: its own record
    let title = match req.mode {
        RaceMode::Event { code, round, .. } if code.is_content() => {
            let e = match &req.own_event {
                Some(e) => (*e.0).clone(),
                None => crate::events::title::read(roots, code.as_str())?,
            };
            let r = crate::events::title::race_of(&e, round)?.clone();
            Some((e, r))
        }
        _ => None,
    };
    // a GT Mode event's own record (a championship's round: that round's, for its course and laps)
    let event = match req.mode {
        _ if title.is_some() => None,
        RaceMode::Event { code, round, .. } => {
            let id = code.round(round);
            let e = data.event(ovol::models::records::gt2_classic::EventSource::GtMode, &id);
            Some(e.ok_or_else(|| format!("no GT Mode event {id}"))?)
        }
        RaceMode::Machine(t) => {
            let e = data.event(ovol::models::records::gt2_classic::EventSource::GtMode, t.event_id());
            Some(e.ok_or("Gran Turismo 2's Machine Test is not installed")?)
        }
        _ => None,
    };
    let mut notes = Vec::new();
    // the course: GT2's own (exact lookup) or another title's, presented (whole-course lookup)
    let name = match (&req.course, test) {
        (Some(c), None) => c.clone(),
        _ => match &title {
            Some((e, r)) => {
                let drawn = r.course.clone().or_else(|| r.courses.first().cloned());
                drawn.ok_or_else(|| format!("{}: its race has no course", e.id))?
            }
            None => event.map_or(demo_course, |e| e.course.clone()),
        },
    };
    let ph = draw::loadtime::Phase::start();
    let (stem, course, wide, course_id, course_root, frame, snow, ai) = if imported_course(&name) {
        let (r, co) =
            root_with(roots, &name, Kind::Physics).ok_or_else(|| gone(&name, "no course physics installed"))?;
        let key = Key {
            id: name.clone(),
            kind: Kind::Physics.tag(),
            sub: 0,
        };
        let p = co
            .read_record::<ovol::models::records::course::Physics>(&key)
            .ok_or_else(|| format!("{name}: no course physics"))?
            .map_err(|e| format!("{name}: {e}"))?;
        // (a race without tire wear has nothing to do in the pits, and keeps the course it had)
        let wears = match &title {
            Some((e, _)) => e.kind == ovol::models::records::event::EventKind::Endurance,
            None => false,
        };
        let pit_lane = controls.pit_lanes && (wears || matches!(req.tires.switch(), TireWear::On(_)) || pits_open(req, controls));
        let grid_along = controls.generation >= 5;
        let pr = if controls.title_events && controls.ai_lines {
            let lines = race_lines(&co, &name)?;
            notes.push(format!("{name}: the install's racing lines (rules {})", lines.rules));
            let o = course::present::PresentOptions { pit_lane, grid_along, grid_back: controls.grid_back, ..Default::default() };
            course::race_lines::present_as(&p, &lines, &o)?
        } else {
            // a recording of a build that worked its lines out at the start of a race, by that build's rules
            notes.push(format!("{name}: racing lines as in the recording's build"));
            let then = course::present::PresentOptions {
                pit_lane,
                wrap_inside: controls.title_events,
                line_walk: false,
                disc_arcs: false,
                planes_to_next: name.starts_with("gt4-"),
                grid_along,
                grid_back: controls.grid_back,
                ..Default::default()
            };
            course::present::present(&p, &then)?
        };
        notes.push(format!(
            "{name}: presented at scale {:.2}, origin ({:.1}, {:.1}, {:.1}) m, wide math {}",
            pr.scale, pr.origin_m[0], pr.origin_m[1], pr.origin_m[2], pr.wide
        ));
        if pit_lane {
            notes.push(match &pr.pits {
                Ok(l) => format!("{name}: {}", l.summary()),
                Err(e) => format!("{name}: no pit lane ({e})"),
            });
        }
        let mut pr = pr;
        if controls.ice_grid && name.split('~').next() == Some(ICE_GRID.0) && course::present::move_grid_place(&mut pr.course, ICE_GRID.1, ICE_GRID.2) {
            notes.push(format!("{name}: grid place {} moved {} m onto the road", ICE_GRID.1 + 1, ICE_GRID.2));
        }
        let frame = pr.draw_frame().record_to_physics();
        if p.snow {
            notes.push(format!("{name}: snow course (the wheels spray snow on its dirt)"));
        }
        let ai = pr.ai_lines.ai;
        (name.clone(), pr.course, pr.wide, name, r, Some(frame), p.snow, ai)
    } else {
        let stem = name.strip_prefix("gt2-").unwrap_or(&name).to_string();
        let c = load::read_course(o, &stem).map_err(|e| gone(&stem, &e.0))?;
        let id = format!("gt2-{}", stem.to_ascii_lowercase());
        let ai = c.has_racing_line();
        (stem, c, false, id, root.to_path_buf(), None, false, ai)
    };
    ph.done("race: course physics (read, present for imports)");
    let options = RaceOptions::default();
    let ph = draw::loadtime::Phase::start();
    let gearbox = controls.transmissions.then(|| controls.players.map(|p| p.transmission.byte()));
    let cx = CarCx { roots, root, o, data, stem: &stem, options, gearbox };
    let BuiltCar { mut b, car, car_id, car_root, seat, wheel, sound_variant } =
        build_car(&cx, req, d, test.is_none(), 0, &mut notes)?;
    ph.done("race: car (record, presenter for imports, spec)");
    // G6: Arcade's road race and time trial are built around the player's car as the free drive built it
    let mut field = vec![Entrant {
        car,
        id: car_id.clone(),
        color: 0,
        variant: 0,
    }];
    let mut ghost_run = None;
    let mut pool_cars = Vec::new();
    // (an Arcade race's field is drawn here, after GT2's own: its class and its cars are the player's)
    let mut settled = req.clone();
    if let (RaceMode::Split(r), false) = (&mut settled.mode, controls.rubber_band) {
        r.catch_up = 0;
    }
    let mut paint = req.paint;
    match req.mode {
        RaceMode::Free => {}
        RaceMode::License { demo, .. } => {
            b = if demo { data.demo_race(d) } else { data.licence_race(d, options) }.map_err(|e| e.0)?;
            // the color the test's record names
            let spec = data.licence_test(d.licence, d.test).and_then(|e| e.cars.first()).map_or(0, |w| w.color_spec);
            let letters = data.picks.as_ref().map(|p| &p.color_letters);
            let letter = letters.and_then(|l| l.get(usize::from(spec))).copied().unwrap_or(0);
            paint = (letter != 0).then_some(u32::from(letter));
            notes.push(format!("{stem}: license test {}{}", b.event_id, if demo { ", demonstration" } else { "" }));
        }
        RaceMode::TimeTrial | RaceMode::Rally => {
            let player = b.entries.swap_remove(0);
            b = data.time_trial(player, &stem, options).map_err(|e| e.0)?;
        }
        RaceMode::Machine(t) => {
            let player = b.entries.swap_remove(0);
            b = data.machine_test(t, player, options).map_err(|e| e.0)?;
            notes.push(format!("{stem}: Machine Test {}", b.event_id));
        }
        RaceMode::Single { laps, level, seed } => {
            if !ai {
                return Err(format!("{course_id}: {SOLO_ONLY}"));
            }
            let player = b.entries.swap_remove(0);
            let class = data.player_class(&player);
            // a point-to-point course is driven once: GT2's lap rule never finishes it with a limit over 1
            let laps = if course.point_to_point { 1 } else { laps };
            let (nb, picks) = data
                .arcade_race(player, &stem, level, class, laps, seed, options)
                .map_err(|e| e.0)?;
            b = nb;
            notes.push(format!(
                "{stem}: Single Race, {} {laps} lap(s), event {} (class {class}), seed {seed}",
                level.name(),
                b.event_id
            ));
            let (rivals, cars) = draw_rivals(&cx, &mut settled, controls, car_id.as_deref(), &course_id, seed, &mut b, &picks, &mut notes)?;
            field.extend(rivals);
            pool_cars = cars;
        }
        RaceMode::Split(mut rules) => {
            if !ai && rules.rivals > 0 {
                rules.rivals = 0;
                notes.push(format!("{course_id}: no racing line the rivals can drive, so the players race alone"));
            }
            let laps = if course.point_to_point { 1 } else { rules.laps };
            let built = crate::split::field(&cx, req, d, b, rules, laps, &mut notes, |b, picks, notes| {
                draw_rivals(&cx, &mut settled, controls, car_id.as_deref(), &course_id, rules.seed, b, picks, notes)
            })?;
            b = built.b;
            field.extend(built.entrants);
            pool_cars = built.drawn;
        }
        RaceMode::Event { .. } if title.is_some() => {
            let Some((e, r)) = &title else { return Err("no event".into()) };
            if !ai {
                return Err(format!("{course_id}: {SOLO_ONLY}"));
            }
            let player = b.entries.swap_remove(0);
            let pits = course.ai_lines[profile_classic::components::race::AiLine::PitLane as usize].is_some();
            let mut race = crate::events::title::race(e, r, course.point_to_point, pits)?;
            let drawn = req.field.as_deref().unwrap_or_default();
            let own = usize::from(race.cars).saturating_sub(1);
            race.cars = race.cars.max(drawn.len() as u8 + 1);
            if drawn.contains(&crate::mixed::Rival::Listed) {
                return Err(format!("{}: its field names a car of Gran Turismo 2's own lists", e.id));
            }
            b = data.title_race(&race, &stem, player, options).map_err(|e| e.0)?;
            if drawn.len() > own {
                let places: Vec<Option<u8>> = b.entries.iter().map(|e| e.grid).collect();
                for (e, at) in b.entries.iter_mut().zip(crate::grid::behind(&places, own)) {
                    e.grid = Some(at);
                }
            }
            notes.push(format!(
                "{stem}: {}, {}, {} cars, driven as {}",
                e.id,
                race.minutes.map_or_else(|| format!("{} lap(s)", race.laps), |m| format!("{m} minutes")),
                race.cars,
                race.like
            ));
            field.resize(b.entries.len(), Entrant::default());
            let maker = crate::mixed::entry::Maker::new(roots, o, data)?;
            pool_cars = crate::mixed::entry::take_places(&maker, drawn, &mut b, &mut field, options, crate::events::title::tires(e))?;
            notes.push(format!("field: {}", crate::mixed::words(drawn)));
        }
        RaceMode::Event { code, seed, round } => {
            if !ai {
                return Err(format!("{course_id}: {SOLO_ONLY}"));
            }
            let player = b.entries.swap_remove(0);
            let first = code.round(round.min(1));
            let laps = event.map_or(1, |e| e.rules.laps);
            let rally = event.is_some_and(|e| e.rules.rally != 0);
            if rally {
                // one opponent: the developer's run of this rally, with no contacts
                let (car, run) = crate::events::rally::ghost(o, data, code)?;
                field.push(entrant(data, car.car, car.color));
                ghost_run = Some(run);
                b = data.rally_race(&first, player, car, seed, options).map_err(|e| e.0)?;
                notes.push(format!("{stem}: GT Mode rally {}, {laps} lap(s)", code.as_str()));
            } else {
                let (nb, picks) =
                    data.event_race_on(&first, &stem, laps, player, seed, options).map_err(|e| e.0)?;
                b = nb;
                notes.push(format!("{stem}: GT Mode event {}, {laps} lap(s), seed {seed}", code.round(round)));
                // (the first pick is the player's place, thrown away as GT2 does)
                field.extend(picks.iter().skip(1).map(|p| rival(data, p)));
                let from = crate::grid::Listed { src: ovol::models::records::gt2_classic::EventSource::GtMode, event: &first, picks: &picks[1.min(picks.len())..], seed, player: car };
                // (a race gone on with has the cars it was saved with, whatever Cars on grid is now)
                let grid = req.kept.as_ref().map_or(controls.testing.grid(), |k| k.cars);
                let count = crate::grid::more(grid, 1, picks.len().saturating_sub(1));
                crate::grid::enter(data, &mut b, &mut field, req.field.as_deref().unwrap_or_default(), count, &from)?;
                if let Some(drawn) = req.field.as_ref().filter(|f| !f.is_empty()) {
                    let maker = crate::mixed::entry::Maker::new(roots, o, data)?;
                    pool_cars = crate::mixed::entry::take_places(&maker, drawn, &mut b, &mut field, options, Tires::Stock)?;
                    notes.push(format!("mixed field: {}", crate::mixed::words(drawn)));
                }
            }
        }
    }
    b.wide_math = wide;
    // (a bigger grid's cars are put back on GT2's own courses too)
    let imported = imported_course(&course_id);
    b.own_ai = controls.ai_lines && (imported || b.entries.len() > race::grid::GT2);
    b.pit_rescue = controls.pit_rescue;
    b.pits_two = controls.pits_open && imported;
    b.early_braking = controls.early_braking && imported;
    // (GT2's only event of 99 laps is its 2 Hours; a race of another title says itself when it is by the clock)
    let by_the_clock = match &title {
        Some((_, r)) => crate::events::title::minutes(r).is_some(),
        None => matches!(req.mode, RaceMode::Event { .. }),
    };
    b.full_distance = controls.full_distance && !by_the_clock;
    b.tire_wear = req.tires.switch();
    Ok(Drawn {
        controls: controls.clone(),
        test,
        d,
        stem,
        course,
        course_id,
        course_root,
        frame,
        snow,
        car,
        car_id,
        car_root,
        seat,
        wheel,
        sound_variant,
        b,
        field,
        ghost_run,
        pool_cars,
        settled,
        paint,
        notes,
    })
}

/// What every car of a race is built with ([`build_car`]).
pub(crate) struct CarCx<'a> {
    pub roots: &'a [PathBuf],
    pub root: &'a std::path::Path,
    pub o: &'a Ovol,
    pub data: &'a ClassicData,
    pub stem: &'a str,
    pub options: RaceOptions,
    /// Each player's transmission byte ([`crate::pad::Controls::transmissions`]); None: a recording from before them.
    pub gearbox: Option<[u8; PLAYERS]>,
}

/// A player's car built: a free drive with it (its entry is the race's), and what the drawing and the sound load.
pub(crate) struct BuiltCar {
    pub b: load::RaceBuild,
    pub car: u32,
    pub car_id: Option<String>,
    pub car_root: PathBuf,
    pub seat: Option<vehicle::seat::Seat>,
    /// The set-up word: the drawing's hub inset.
    pub wheel: Option<u32>,
    pub sound_variant: u8,
}

/// The car `req` names, for player `p` (from 0). `d`: the license demo whose car it is when the request names none, or
/// (`own` false) whatever the request names.
pub(crate) fn build_car(
    cx: &CarCx,
    req: &DriveRequest,
    d: &ovol::models::records::gt2_classic::LicenceDemo,
    own: bool,
    p: usize,
    notes: &mut Vec<String>,
) -> Result<BuiltCar, String> {
    use ovol::models::container::key::Key;
    use ovol::models::container::kind::Kind;
    let &CarCx { data, stem, options, .. } = cx;
    // the player's gearbox; before the setting an Arcade car's was automatic, a garage car's its words'
    let player = cx.gearbox.and_then(|g| g.get(p).copied());
    let arcade = player.unwrap_or(ARCADE_TRANSMISSION);
    // the engine sound's variant of a GT2 tune (what GT2's spec build writes back to the set-up)
    let variant = |data: &ClassicData, tune: &cardb::tune::Tune| {
        cardb::build::race_spec(&data.cars, tune).map_or(0, |(_, wb)| wb.muffler_sound)
    };
    let mut sound_variant = 0u8;
    let (mut b, car, car_id, car_root, seat, wheel) = match (&req.garage, &req.car) {
        // (a license test brings its own car)
        (Some(g), _) if own => {
            let tune = cardb::setup::decode(&g.setup);
            sound_variant = variant(data, &tune);
            let b = data
                .free_drive_tuned(g.car, g.body, &tune, stem, options, player.unwrap_or(g.transmission))
                .map_err(|e| e.0)?;
            (
                b,
                g.car,
                crate::race_draw::car_id(g.car),
                cx.root.to_path_buf(),
                None,
                Some(tune.wheel),
            )
        }
        (None, Some(id)) if own && id.starts_with("gt2-") => {
            // an edition's car is built as GT2's are, from its own disc's rows
            let (stock, tag) = id.split_once('~').map_or((id.as_str(), None), |(s, t)| (s, Some(t)));
            let code = cardb::ids::CarId::from_code(&stock[4..])
                .ok_or_else(|| format!("{id}: not a GT2 car code"))?
                .0;
            let edition;
            let (data, root) = match tag {
                Some(t) => {
                    let (r, co) = root_with(cx.roots, id, Kind::Car).ok_or_else(|| format!("{id}: no car installed"))?;
                    edition = data.edition(&co, t).map_err(|e| e.0)?;
                    (&edition, r)
                }
                None => (data, cx.root.to_path_buf()),
            };
            let row = cardb::build::car_row(&data.cars, code).map_err(|e| format!("{id}: {e}"))?;
            let tune =
                cardb::build::stock_setup(&data.cars, row).map_err(|e| format!("{id}: {e}"))?;
            sound_variant = variant(data, &tune);
            let b = data
                .free_drive_tuned(code, code, &tune, stem, options, arcade)
                .map_err(|e| e.0)?;
            (b, code, Some(id.clone()), root, None, Some(tune.wheel))
        }
        (None, Some(id)) if own => {
            let (r, co) = root_with(cx.roots, id, Kind::Car).ok_or_else(|| format!("{id}: no car installed"))?;
            let key = Key {
                id: id.clone(),
                kind: Kind::Car.tag(),
                sub: 0,
            };
            let rec = co
                .read_record::<ovol::models::records::car::Car>(&key)
                .ok_or_else(|| format!("{id}: no car record"))?
                .map_err(|e| format!("{id}: {e}"))?;
            let pr = vehicle::Presenter::new(cx.o)?;
            let (p, b) = match &req.own_setup {
                None => {
                    let p = pr.present(&rec)?;
                    let b = data.free_drive_presented(&p, stem, options, arcade);
                    (p, b)
                }
                Some(x) => {
                    use cardb::{own, setup};
                    let ranges = crate::garage::parts::ranges(&req.parts);
                    let (p, tune) = own::present(&pr, &rec, &data.cars, &data.gear_fill, &setup::decode(x), None, ranges)?;
                    let b = data.free_drive_own(&p, &tune, stem, options, arcade);
                    (p, b)
                }
            };
            let b = b.map_err(|e| e.0)?;
            notes.extend(p.notes.iter().map(|n| format!("{id}: {n}")));
            // where the drawn body and wheels sit on GT2's wheels (CARFIX)
            let seat = seat_of(id, &rec, &p);
            if let Some(s) = &seat {
                notes.push(format!(
                    "{id}: body seated on GT2's wheel centers: y {:+.3} m, z {:+.3} m",
                    s.body[1], s.body[2]
                ));
            }
            (b, p.car_code, Some(id.clone()), r, seat, None)
        }
        _ => (
            data.free_drive(d.car, &d.spec, stem, options).map_err(|e| e.0)?,
            d.car,
            crate::race_draw::car_id(d.car),
            cx.root.to_path_buf(),
            None,
            None,
        ),
    };
    if let Some(e) = b.entries.first_mut().filter(|_| own) {
        crate::garage::parts::fit(&mut e.spec, &req.parts);
    }
    Ok(BuiltCar { b, car, car_id, car_root, seat, wheel, sound_variant })
}

/// Where the drawn body and wheels of imported car `id` (its record and as presented) sit on GT2's wheels.
pub(crate) fn seat_of(
    id: &str,
    rec: &ovol::models::records::car::Car,
    p: &vehicle::Presented,
) -> Option<vehicle::seat::Seat> {
    let wheels: Vec<vehicle::seat::RecordWheel> = rec
        .visual
        .wheels
        .iter()
        .map(|w| vehicle::seat::RecordWheel {
            place: w.place,
            centre: w.centre,
        })
        .collect();
    let title = id.split('-').next().unwrap_or("");
    vehicle::seat::seat(title, &wheels, &p.axles)
}

/// An Arcade race's rivals, and what the drawing loads for those of them that need more, by car.
pub(crate) type Rivals = (Vec<Entrant>, Vec<(usize, FieldCar)>);

/// The rivals of an Arcade race `b` whose cars from the second on are GT2's `picks`, and what the drawing loads for
/// those drawn from every title's cars, by car: the request's field, or with the option on one
/// drawn here and kept in `req`. `player`: the player's car, which no rival has; `course`: where they race.
#[allow(clippy::too_many_arguments)]
fn draw_rivals(
    cx: &CarCx<'_>,
    req: &mut DriveRequest,
    controls: &crate::pad::Controls,
    player: Option<&str>,
    course: &str,
    seed: u32,
    b: &mut load::RaceBuild,
    picks: &[race::field::Pick],
    notes: &mut Vec<String>,
) -> Result<Rivals, String> {
    // (the first place is the player's)
    let mut field = vec![Entrant { car: 0, id: None, color: 0, variant: 0 }];
    field.extend(picks.iter().map(|p| rival(cx.data, p)));
    let mut cars = Vec::new();
    let mut maker = crate::mixed::entry::Maker::new(cx.roots, cx.o, cx.data)?;
    if req.field.is_none() && controls.mixed_fields {
        let ph = draw::loadtime::Phase::start();
        let pool = crate::mixed::data::Pool::read(cx.roots);
        let entries: Vec<u16> = picks.iter().map(|p| p.entry).collect();
        let profile = crate::mixed::data::Profile::of(&controls.physics);
        // (the race card's own level is the difficulty)
        let (have, players) = (picks.len(), req.others.len() + 1);
        let hard = crate::drivers::of_race(&req.mode, controls.difficulty).and_then(|d| d.field(level_of(req, controls)));
        let drawn = hard.and_then(|by| {
            let count = have + crate::grid::more(controls.testing.grid(), players, have);
            let r = crate::mixed::rivals::Race { by, own: have, count, seed, profile, player, parts: controls.brand_parts() };
            crate::mixed::rivals::arcade(&mut maker, cx.roots, &pool, course, &entries, &r).unwrap_or_else(|e| {
                notes.push(format!("difficulty: the field from before it: {e}"));
                None
            })
        });
        let old = drawn.is_none();
        let first = match drawn {
            Some(d) => Ok(d),
            None => crate::mixed::draw_arcade(&mut maker, &pool, player, course, &entries, seed, profile),
        };
        let d = first.unwrap_or_else(|e| {
            crate::mixed::Drawn { field: Vec::new(), notes: vec![format!("GT2's own field: {e}")] }
        });
        notes.extend(d.notes.iter().map(|n| format!("mixed field: {n}")));
        req.field = Some(d.field);
        let count = if old { crate::grid::more(controls.testing.grid(), players, have) } else { 0 };
        if let Some(f) = req.field.as_mut().filter(|f| count > 0 && !f.is_empty()) {
            let targets: Vec<_> = entries.iter().filter_map(|e| pool.figures.listed(ovol::models::records::gt2_classic::EventSource::Arcade, *e, profile)).collect();
            let want = crate::mixed::pick::Wants::arcade(player, &pool);
            let more = crate::grid::from_pool(&mut maker, cx.roots, &pool, &want, f, &targets, player, &[course], count, seed, profile, Tires::Stock)?;
            notes.push(format!("grid: {} of {count} more opponents", more.len()));
            f.extend(more);
        }
        ph.done("race: mixed field drawn");
    }
    {
        let event = b.event_id.clone();
        let from = crate::grid::Listed { src: ovol::models::records::gt2_classic::EventSource::Arcade, event: &event, picks, seed, player: b.entries[0].car };
        let count = crate::grid::more(controls.testing.grid(), req.others.len() + 1, picks.len());
        crate::grid::enter(cx.data, b, &mut field, req.field.as_deref().unwrap_or_default(), count, &from)?;
    }
    if let Some(drawn) = req.field.as_ref().filter(|f| !f.is_empty()) {
        cars = crate::mixed::entry::take_places(&maker, drawn, b, &mut field, cx.options, Tires::Stock)?;
        notes.push(format!("mixed field: {}", crate::mixed::words(drawn)));
    }
    field.remove(0);
    Ok((field, cars))
}

/// A picked rival as the race draws it.
pub(crate) fn rival(data: &ClassicData, p: &race::field::Pick) -> Entrant {
    entrant(data, p.body, p.color)
}

/// Car `body` in the color of letter `color` as the race draws it.
fn entrant(data: &ClassicData, body: u32, color: u8) -> Entrant {
    let variant = data
        .car_colors
        .as_deref()
        .and_then(|cs| cs.iter().find(|c| c.car == body))
        .and_then(|c| c.letters.iter().position(|&l| l == color))
        .unwrap_or(0) as u32;
    Entrant {
        car: body,
        id: crate::race_draw::car_id(body),
        color,
        variant,
    }
}

/// The course's map: GT2's own (the course's Ui2d record, a GT2 course's `crsmap` art), else drawn from the
/// middle of the course's road the same way for every title ([`course::center`], [`hud::map::route_map`]: the
/// course's x and z in meters, the frame the cars' drawn places are in).
fn course_map(roots: &[PathBuf], course_id: &str, course: &course::Course) -> Option<MapArt> {
    use ovol::models::container::key::Key;
    use ovol::models::container::kind::Kind;
    if let Some((_, o)) = root_with(roots, course_id, Kind::Ui2d) {
        let key = Key {
            id: course_id.to_string(),
            kind: Kind::Ui2d.tag(),
            sub: 0,
        };
        if let Some(Ok(art)) = o.read_record::<ovol::models::records::ui2d::Ui2d>(&key)
            && art.piece("minimap").is_some()
        {
            return Some(MapArt(std::sync::Arc::new(hud::CourseMap { art, frame: None })));
        }
    }
    let c = course::center::center(course);
    (c.points.len() >= 2).then(|| MapArt(std::sync::Arc::new(hud::map::route_map(course_id, &c.points, !c.closed))))
}

/// The transmission of an Arcade car (`car ID` drives) in a recording from before the players' setting
/// ([`crate::pad::Controls::transmissions`]): 0, automatic (GT2's 0 automatic, 1 manual); E / Q and the shift buttons
/// still shift.
pub const ARCADE_TRANSMISSION: u8 = 0;

/// The keys that drive (held state kept by the game from key-down and key-up items).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DriveKey {
    #[default]
    Throttle,
    Brake,
    Left,
    Right,
    ShiftUp,
    ShiftDown,
    Handbrake,
    Reverse,
    /// The HUD toggle (GT2's Select; H on the keyboard).
    Hud,
    /// The view change (GT2's R1, logical slot 8: chase near, chase far, the hood view; V on the keyboard).
    View,
    /// The look back, while held (GT2's L1, logical slot 9; C on the keyboard).
    LookBack,
}

impl DriveKey {
    pub const ALL: [DriveKey; 11] = [
        DriveKey::Throttle,
        DriveKey::Brake,
        DriveKey::Left,
        DriveKey::Right,
        DriveKey::ShiftUp,
        DriveKey::ShiftDown,
        DriveKey::Handbrake,
        DriveKey::Reverse,
        DriveKey::Hud,
        DriveKey::View,
        DriveKey::LookBack,
    ];

    pub fn name(self) -> &'static str {
        match self {
            DriveKey::Throttle => "throttle",
            DriveKey::Brake => "brake",
            DriveKey::Left => "left",
            DriveKey::Right => "right",
            DriveKey::ShiftUp => "shift-up",
            DriveKey::ShiftDown => "shift-down",
            DriveKey::Handbrake => "handbrake",
            DriveKey::Reverse => "reverse",
            DriveKey::Hud => "hud",
            DriveKey::View => "view",
            DriveKey::LookBack => "look-back",
        }
    }

    pub fn parse(w: &str) -> Option<DriveKey> {
        DriveKey::ALL.into_iter().find(|k| k.name() == w)
    }

    pub fn bit(self) -> u16 {
        1 << (self as u16)
    }
}

/// A controller's state as GT2's race gets it: its Select is the music's, not GT2's HUD toggle (with R3 it still switches a
/// DualShock's ANALOG).
pub(crate) fn drive_state(generation: u8, kind: crate::pad::PadKind, s: PadSnapshot) -> PadSnapshot {
    let analog = kind == crate::pad::PadKind::DualShock && s.r3;
    PadSnapshot { back: s.back && (generation < crate::music::PLAYER || analog), ..s }
}

/// The players' inputs for a tick: what each one's device says ([`Raw`]) through the pad path ([`crate::pad`])
/// and the player's own set-up to GT2's record. Every player's are made, whoever drives in the race
/// ([`RaceSession::racing`]).
///
/// The keyboard's menu presses of the tick are player 1's, as GT2 reads its first pad alone for the pause and the finish;
/// in split screen everyone's controller has them, and the keyboard's are those of the player who has it.
/// While the race is paused the pause menu is the game's ([`crate::pause`]): GT2's own pause menu gets none of its
/// buttons (it stays at Continue), and on the tick Continue is chosen it gets GT2's confirm, so the model leaves its
/// pause as it always did.
pub fn drive_inputs(s: &mut RaceSession, raw: &[Raw; PLAYERS], presses: &KeyPresses) -> PlayerInputs {
    use profile_classic::pad::{frame_record, look_back_held, view_change_held};
    let paused = s.model.race().paused;
    let finishing = s.model.race().phase == physics::RacePhase::Finishing;
    let mut out = PlayerInputs::default();
    let none = KeyPresses::default();
    let (racing, generation) = (s.racing, s.controls.generation);
    let typing = (0..racing).find(|&p| s.controls.players[p].on_keyboard()).unwrap_or(0);
    // (Continue's confirm goes in with the first of them who has a device)
    let first = (0..racing).find(|&p| raw[p].playing);
    let resume = paused && first.is_some() && std::mem::take(&mut s.resume);
    let mut started = None;
    for (p, (o, r)) in out.iter_mut().zip(raw).enumerate() {
        let pad = &s.controls.players[p].pad;
        let host = match p {
            0 => &mut s.host,
            p => &mut s.hosts[p - 1],
        };
        let presses = if p == typing { presses } else { &none };
        o.playing = r.playing;
        o.connected = r.connected;
        if !r.playing {
            continue;
        }
        let state = r.pad.map(|s| drive_state(generation, pad.kind, s));
        let report = host.report_with_keys(pad, state.as_ref(), r.keys, presses, paused, finishing);
        let mut record = frame_record(&report, &pad.setup);
        if p < racing {
            let mut kept = s.pause_held;
            record.race_held = pause_mask(&mut kept, record.race_held, paused);
            started = Some(started.unwrap_or(0) | kept);
            if first == Some(p) && resume {
                record.race_held |= PAUSE_CONFIRM;
            }
        }
        o.drive = DriverInput {
            record: Some(record),
            // the camera's view change and look back (GT2's logical slots 8 and 9): never read by the physics
            view_change: view_change_held(&report, &pad.setup),
            look_back: pad.look_back && look_back_held(&report, &pad.setup),
            ..DriverInput::default()
        };
    }
    s.pause_held = started.unwrap_or(s.pause_held);
    out
}

/// GT2's pause-menu buttons: Up, Down and its confirms (`Buttons::CONFIRM`, Start among them).
const PAUSE_BUTTONS: u32 = {
    use race::pause::Buttons;
    Buttons::UP.0 | Buttons::DOWN.0 | Buttons::CONFIRM.0
};

/// GT2's Start.
const START: u32 = race::pause::Buttons::START.0;

/// The race word `held` as GT2 gets it: while paused, without its pause-menu buttons (the game's menu has them);
/// after the pause, a Start still held from it stays out until let go, so GT2 sees no new press (RACEFIX: a pad's
/// Start that closed the pause paused again on the next tick). The other buttons come back at once (Cross held is
/// the throttle, as in GT2). `kept`: Start held from the pause.
pub fn pause_mask(kept: &mut u32, held: u32, paused: bool) -> u32 {
    if paused {
        *kept = held & START;
        held & !PAUSE_BUTTONS
    } else {
        *kept &= held;
        held & !*kept
    }
}

/// The race word's confirm bit the game hands GT2's pause menu for Continue (Cross; one of `Buttons::CONFIRM`).
const PAUSE_CONFIRM: u32 = 0x0800;

/// The keyboard's menu presses of a tick, as the race reads them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyPresses {
    pub pause: bool,
    pub up: bool,
    pub down: bool,
    pub confirm: bool,
}

/// One tick of the race with the players' inputs (those of the first [`RaceSession::racing`] drive): returns the model's
/// phase as a state step, or None when the drive ended.
pub fn tick(s: &mut RaceSession, inputs: &PlayerInputs) -> Option<crate::state::RaceStep> {
    use crate::state::RaceStep;
    use physics::model::RacePhase;
    let drives = inputs.map(|i| i.drive);
    let paused = s.model.race().paused;
    let r = s.model.tick(&drives[..s.racing.clamp(1, PLAYERS)]);
    let stepped = if r.ticked { s.camera.step(&s.model, &drives, paused) } else { s.camera.outputs(&s.model) };
    if let Err(e) = stepped {
        log(&format!("race camera: {e}"));
    }
    // WHEELFX: the puffs move on with the physics' tick (read only), and stay put while it does not run
    if r.ticked && !s.model.race().paused {
        s.fx.step_race(&s.camera.world);
        // YAWLOG: player 1's yaw (read only)
        for l in s.yaw.step(&s.model, 0) {
            log(&l);
        }
        // GHOST: the lap's poses recorded and the ghost placed, from the physics read only
        let laps = s.ghost.laps.len();
        s.ghost.step(&s.model);
        if let Some(&(ms, valid, best)) = s.ghost.laps.get(laps) {
            log(&format!(
                "ghost: lap {}.{:03} s recorded, {}",
                ms / 1000,
                ms % 1000,
                match (valid, best) {
                    (true, true) => "the session's best: the ghost from now",
                    (true, false) => "not the best",
                    _ => "not valid: no ghost",
                }
            ));
        }
    } else {
        s.fx.hold();
    }
    if let Some(c) = s.model.cars().first() {
        s.top_speed = s.top_speed.max(c.speed);
        if r.ticked && !s.model.race().paused {
            s.driven_m += crate::TICK_RATE.per_tick_of(c.speed.abs());
        }
    }
    if let Some(quit) = r.ended {
        s.quit = quit;
        if let Some(l) = s.yaw.summary() {
            log(&l);
        }
        return None;
    }
    let v = s.model.race();
    if v.phase == RacePhase::Ended
        && let Some(l) = s.yaw.summary()
    {
        log(&l);
    }
    Some(if v.paused {
        RaceStep::Paused
    } else {
        match v.phase {
            RacePhase::Holding => RaceStep::Holding,
            RacePhase::Racing => RaceStep::Racing,
            RacePhase::Finishing => RaceStep::Finishing,
            RacePhase::Ended => return None,
        }
    })
}

#[cfg(test)]
mod pause_mask_tests;

#[cfg(test)]
mod tire_wear_tests;
