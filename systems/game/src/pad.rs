//! The player's controller, as legacy's port plays it (G2b): the controller options (`game.cfg` lines and flags,
//! [`Controls`]), the host side of legacy psx-play's pad path ([`HostPad`]: the gamepad read as gilrs reads XInput,
//! the trigger buttons' hysteresis, the stick shaping of gt2r-pad `stick_shape.rs`, the digital stick as the d-pad,
//! the DualShock's ANALOG button, the neGcon's bytes), and the keyboard's drive keys as PS buttons. GT2's own side
//! (the dead zone, the set-up row, the record) is `profile_classic::pad`.
//!
//! Legacy sources the numbers come from: gilrs 0.11.2 `gamepad.rs` `axis_value` /
//! `btn_value` and the default `axis_to_btn` 0.75 / 0.65 (psx-play's gilrs, XInput backend, its default filters off
//! with `--stick-shape gt2`); psx-play `main.rs` (the gamepad read: `pos = [rx, -ry, lx, -ly]`, L3 / R3 dropped off a
//! DualShock, Select+R3, the neGcon's triggers); gt2r-pad `pad.rs` (`gamepad_button`, `stick_dpad`) and
//! `stick_shape.rs` (`AxisShape`, `AxisMap::from_row`, `StickShape::resolve`, `plain_byte`, `negcon_bytes`);
//! psx-pad `device.rs` (the neGcon's buttons; Cross, Square, L1 press I, II, L fully).

use engine_controller::PadSnapshot;
use profile_classic::pad::{ControllerSetup, PadReport, ReportKind, wire};

pub mod bind;
pub mod lost;
pub mod players;

pub use crate::rumble::Vibration;
pub use players::{DeviceSet, KeyMap, PadPick, Player, Transmission};

/// The controller on port 1 (`pad =`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PadKind {
    /// A digital pad.
    Digital,
    /// A DualShock: analog mode (the ANALOG LED) or digital.
    #[default]
    DualShock,
    /// A Namco neGcon (left stick X twist, RT I, LT II).
    Negcon,
}

impl PadKind {
    pub fn parse(s: &str) -> Result<PadKind, String> {
        Ok(match s {
            "digital" => PadKind::Digital,
            "dualshock" => PadKind::DualShock,
            "negcon" => PadKind::Negcon,
            _ => return Err(format!("pad {s:?}: digital, dualshock or negcon")),
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            PadKind::Digital => "digital",
            PadKind::DualShock => "dualshock",
            PadKind::Negcon => "negcon",
        }
    }
}

/// One axis group's shaping (gt2r-pad `AxisShape`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AxisShape {
    /// The host dead zone, a fraction of the throw (0..0.9).
    pub deadzone: f64,
    /// Gain on the travel past the dead zone (0.1..10).
    pub sens: f64,
    /// Response exponent (0.2..5; 1 linear).
    pub curve: f64,
}

impl Default for AxisShape {
    fn default() -> Self {
        AxisShape {
            deadzone: 0.05,
            sens: 1.0,
            curve: 1.0,
        }
    }
}

/// GT2's first live steering bytes (`800857A0`: 90 to 126, 166 to 129).
pub const STEER_EDGES: (u8, u8) = (90, 166);
/// GT2's first bytes with pedal step 1 on a half-axis channel.
pub const PEDAL_EDGES: (u8, u8) = (85, 171);
/// neGcon twist with the default calibration: the first live bytes off the center and the full-lock bytes.
pub const TWIST_EDGES: (u8, u8) = (0x77, 0x89);
pub const TWIST_ENDS: (u8, u8) = (0x40, 0xC0);
/// neGcon I / II: the first byte with pedal step 1 and the first with step 15.
pub const PRESSURE_EDGES: (u8, u8) = (0x1E, 0xE2);

impl AxisShape {
    /// The travel past the dead zone, shaped: 0 inside it, else 0 < t' <= 1.
    pub fn travel(&self, a: f64) -> f64 {
        let a = a.abs().min(1.0);
        if a <= self.deadzone {
            return 0.0;
        }
        let t = (a - self.deadzone) / (1.0 - self.deadzone);
        (self.sens * libm::pow(t, self.curve)).min(1.0)
    }

    /// A position -1..1 (left/up negative) as the byte, between GT2's edges and the ends.
    pub fn byte(&self, x: f64, edges: (u8, u8)) -> u8 {
        let t = self.travel(x);
        if t <= 0.0 || x == 0.0 {
            return 0x80;
        }
        let (lo, hi) = (f64::from(edges.0), f64::from(edges.1));
        let v = if x < 0.0 {
            lo - (t * lo).round()
        } else {
            hi + (t * (255.0 - hi)).round()
        };
        v.clamp(0.0, 255.0) as u8
    }

    /// A twist position -1..1 as the neGcon byte.
    pub fn twist(&self, x: f64) -> u8 {
        let t = self.travel(x);
        if t <= 0.0 || x == 0.0 {
            return 0x80;
        }
        let (lo, hi) = (f64::from(TWIST_EDGES.0), f64::from(TWIST_EDGES.1));
        let (l0, h1) = (f64::from(TWIST_ENDS.0), f64::from(TWIST_ENDS.1));
        let v = if x < 0.0 {
            lo - (t * (lo - l0)).round()
        } else {
            hi + (t * (h1 - hi)).round()
        };
        v.clamp(0.0, 255.0) as u8
    }

    /// A pressure 0..1 as the neGcon byte.
    pub fn pressure(&self, p: f64) -> u8 {
        let t = self.travel(p.max(0.0));
        if t <= 0.0 {
            return 0;
        }
        let (lo, hi) = (f64::from(PRESSURE_EDGES.0), f64::from(PRESSURE_EDGES.1));
        (lo + (t * (hi - lo)).round()).clamp(0.0, 255.0) as u8
    }

    fn describe(&self) -> String {
        format!("deadzone={},sens={},curve={}", self.deadzone, self.sens, self.curve)
    }

    fn parse_into(&mut self, k: &str, v: &str, what: &str) -> Result<(), String> {
        let x: f64 = v.parse().map_err(|_| format!("{what} {k}={v}: a number"))?;
        match k {
            "deadzone" | "dz" if (0.0..=0.9).contains(&x) => self.deadzone = x,
            "sens" | "sensitivity" if (0.1..=10.0).contains(&x) => self.sens = x,
            "curve" if (0.2..=5.0).contains(&x) => self.curve = x,
            "deadzone" | "dz" | "sens" | "sensitivity" | "curve" => {
                return Err(format!(
                    "{what} {k}={v}: out of range (deadzone 0..0.9, sens 0.1..10, curve 0.2..5)"
                ));
            }
            _ => return Err(format!("{what}: unknown key {k:?} (deadzone, sens, curve, axis)")),
        }
        Ok(())
    }
}

/// The plain neGcon twist: `round(128 + 64 x)`.
pub fn plain_twist(x: f64) -> u8 {
    (128.0 + 64.0 * x.clamp(-1.0, 1.0)).round() as u8
}

/// The plain neGcon pressure: `round(255 p)`.
pub fn plain_pressure(p: f64) -> u8 {
    (255.0 * p.clamp(0.0, 1.0)).round() as u8
}

/// The plain stick byte (`floor(128 + 127.5 x)`, clamped; 0.0 is 80h).
pub fn plain_byte(x: f64) -> u8 {
    if x == 0.0 {
        return 0x80;
    }
    (128.0 + 127.5 * x).floor().clamp(0.0, 255.0) as u8
}

/// The stick axes in the pad's byte order.
pub const AXES: [&str; 4] = ["rx", "ry", "lx", "ly"];

/// What one half of an axis does in GT2's set-up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Half {
    Plain,
    Steer,
    Pedal,
}

/// Per axis (`RX RY LX LY`), its halves `[left/up, right/down]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AxisMap(pub [[Half; 2]; 4]);

impl AxisMap {
    pub const PLAIN: AxisMap = AxisMap([[Half::Plain; 2]; 4]);

    /// From a DualShock set-up row: the steering channel's whole axis gets the steer profile; each throttle / brake
    /// half the pedal profile, unless that half already steers.
    pub fn from_row(row: &[u8]) -> AxisMap {
        let mut m = AxisMap::PLAIN;
        let axis = |c: u8| (c >= 0x80 && (c & 0x1F) < 4).then_some(usize::from(c & 0x1F));
        if let Some(&c) = row.first()
            && let Some(a) = axis(c)
            && c < 0xA0
        {
            m.0[a] = [Half::Steer; 2];
        }
        for &c in row.iter().skip(2).take(2) {
            let Some(a) = axis(c) else { continue };
            let halves: &[usize] = match c {
                0xA0..=0xBF => &[0],
                0xC0..=0xDF => &[1],
                0xE0..=0xFF => &[0, 1],
                _ => &[],
            };
            for &h in halves {
                if m.0[a][h] == Half::Plain {
                    m.0[a][h] = Half::Pedal;
                }
            }
        }
        m
    }
}

/// The stick shaping (gt2r-pad `StickShape`): off, or the steer and pedal profiles on the axes the set-up row
/// gives them (`axis=` overrides).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StickShape {
    pub on: bool,
    pub steer: AxisShape,
    pub pedals: AxisShape,
    pub steer_axis: Option<usize>,
    pub pedal_axis: Option<usize>,
}

impl StickShape {
    /// The mapping for a set-up row, with the overrides.
    pub fn resolve(&self, row: &[u8]) -> AxisMap {
        let mut m = AxisMap::from_row(row);
        for (ov, role) in [(self.steer_axis, Half::Steer), (self.pedal_axis, Half::Pedal)] {
            if let Some(a) = ov {
                for h in m.0.iter_mut().flatten() {
                    if *h == role {
                        *h = Half::Plain;
                    }
                }
                m.0[a] = [role; 2];
            }
        }
        m
    }

    /// The four stick bytes for positions -1..1 (left/up negative).
    pub fn bytes_mapped(&self, map: &AxisMap, pos: [f64; 4]) -> [u8; 4] {
        std::array::from_fn(|i| {
            let x = pos[i];
            if !self.on {
                return plain_byte(x);
            }
            match if x < 0.0 { map.0[i][0] } else { map.0[i][1] } {
                Half::Plain => plain_byte(x),
                Half::Steer => self.steer.byte(x, STEER_EDGES),
                Half::Pedal => self.pedals.byte(x, PEDAL_EDGES),
            }
        })
    }

    /// A neGcon's four bytes: twist, I, II, L.
    pub fn negcon_bytes(&self, twist: f64, i: f64, ii: f64, l: f64) -> [u8; 4] {
        if !self.on {
            return [
                plain_twist(twist),
                plain_pressure(i),
                plain_pressure(ii),
                plain_pressure(l),
            ];
        }
        [
            self.steer.twist(twist),
            self.pedals.pressure(i),
            self.pedals.pressure(ii),
            plain_pressure(l),
        ]
    }
}

/// Where the controller set-up rows come from (`controller-setup =`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SetupSource {
    /// GT2's default rows.
    #[default]
    Gt2,
    /// Player 1's rows from the `--garage` save.
    Garage,
}

/// The chase camera's lag setting (`camera-lag`): the save's byte GT2 reads (save +0xB0, the Chase View option)
/// or a setting given. Setting 0 follows the car's body (GT2's new-game default), 1 the
/// direction of travel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CameraLag {
    /// From the `--garage` save; resolved to a setting when the options are read (0 with no save).
    #[default]
    Save,
    Setting(u8),
}

impl CameraLag {
    /// The setting the race starts with (an unresolved `Save`: 0, GT2's default options).
    pub fn setting(self) -> u8 {
        match self {
            CameraLag::Save => 0,
            CameraLag::Setting(n) => n,
        }
    }
}

/// How a player's controller is read: the kind it stands for, its sticks' shaping and its buttons. The defaults are the
/// legacy launcher's ("original (test)": `--pad dualshock --analog on --stick-shape gt2`, both groups at gt2r-pad's
/// defaults, the axes following the set-up).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PadSetup {
    pub kind: PadKind,
    /// A DualShock's ANALOG LED at the start (Select+R3 toggles it).
    pub analog: bool,
    pub shape: StickShape,
    /// The set-up rows the race reads (GT2's default rows, or the player's own).
    pub setup: ControllerSetup,
    /// The stick axis each trigger (LT, RT) is sent on while it works a pedal ([`bind`]; None: a button only).
    pub triggers: [Option<usize>; 2],
    /// GT2's look back (the rows' place 9) is a control like the others. False in a start file from before it was:
    /// those sessions never looked back.
    pub look_back: bool,
}

impl Default for PadSetup {
    fn default() -> Self {
        PadSetup {
            kind: PadKind::DualShock,
            analog: true,
            shape: StickShape {
                on: true,
                steer: AxisShape::default(),
                pedals: AxisShape::default(),
                steer_axis: None,
                pedal_axis: None,
            },
            setup: ControllerSetup::default(),
            triggers: [None; 2],
            look_back: true,
        }
    }
}

/// The newest [`Controls::generation`].
pub const GENERATION: u8 = 16;
/// From this one on GT Auto sells the rev limiter and the torque camshafts ([`career::parts::kinds::REVS`]).
pub const REV_PARTS: u8 = 16;
/// From this one on the Options page has the players' Vibration rows.
pub const VIBRATION: u8 = 12;

/// Whose physics an event entered from a league's page runs on (`league-physics = league | own`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LeaguePhysics {
    /// A recording from before the leagues had theirs: as [`LeaguePhysics::Own`], and Options has no row for it.
    Before,
    /// Each league's level ([`crate::events::leagues::level`]).
    #[default]
    ByLeague,
    /// The player's own setting.
    Own,
}

impl LeaguePhysics {
    /// Its word in game.cfg.
    pub fn word(self) -> &'static str {
        match self {
            LeaguePhysics::ByLeague => "league",
            LeaguePhysics::Before | LeaguePhysics::Own => "own",
        }
    }
}

/// The controller options (G2b): the four players' ([`Player`]) and the session's. G4: also the physics the race runs
/// (`physics = classic|modern`, modern's knobs), kept with the controls because they share the cfg, the flags and the
/// recording's start file.
#[derive(Clone, PartialEq)]
pub struct Controls {
    /// The four local players. Player 1's lines in `game.cfg` are the ones from before there were others (`pad`,
    /// `row-analog`, ...); the others' have `p2-` to `p4-` in front.
    pub players: [Player; 4],
    /// Where player 1's set-up rows come from (Garage: the save's, when one was read).
    pub setup_source: SetupSource,
    /// What the input side does, for old recordings: 1 (a start file without the line) has no look back, no pause when
    /// a controller is unplugged and the Options page's rows from before the players; 2 has an Options tab for each
    /// player; 3 lets the AI's rescue win a car a lap at the lap line (`Race::rescue_keeps_laps`); 4 lets it
    /// put a car off the road or give it another place's distance (`Race::rescue_checks_place`), lets a computer car's
    /// reversing go on where its way is free (`Race::reversing_ends`), keeps GT3's and GT4's grids as they were
    /// (`course::present::PresentOptions::grid_along`) and has the two courses without a finish in the Arcade
    /// (`arcade::NO_FINISH`); 5 has no graphics rows on the Options page; 6 no Music rows there; 7 no Debug tab; 8 has
    /// no rows for the player's own mods on the Library page (`library::MORE_ROWS`); 9 no Export track row there
    /// (`library::TRACK_ROW`); 10 no Quality row on the Options page (`options::QUALITY_ROW`); 11
    /// no Vibration rows ([`VIBRATION`]); 12
    /// shows and hides the HUD with Select and has the Music page and the Sound rows from before the player's own songs
    /// ([`crate::music::PLAYER`]; 13 was never given out); 14 no Difficulty row on the Options page
    /// (`difficulty::ROW`); 15 no parts that take the revs down ([`REV_PARTS`]); [`GENERATION`] otherwise.
    pub generation: u8,
    /// The chase camera's lag setting.
    pub camera_lag: CameraLag,
    /// The physics the race runs: `physics`, `modern-defaults`, `modern-set`, `modern-rate`.
    pub physics: physics::PhysicsChoice,
    /// Whose physics a league's events run on.
    pub league_physics: LeaguePhysics,
    /// The HUD's speed units (`units = mph | km/h`; mph by default).
    pub units: hud::Units,
    /// The race HUD shown (`hud = on | off`); H on the keyboard still hides and shows it in a race.
    pub hud: bool,
    /// GT Auto sells graded parts (`graded-parts = on | off`; off: GT2's own parts only. Those owned stay).
    pub graded_parts: bool,
    /// The dealers sell exclusives (with graded parts on). Not an option: a recording's start file has it, so that one
    /// from before them replays without.
    pub exclusives: bool,
    /// The other titles' events, and what came with them (`title-events`; not an option, as `exclusives`). Off:
    /// the halls list GT2's events only, and four of GT1's courses, whose lap line is inside a
    /// section, have the distances they had ([`course::present::PresentOptions::wrap_inside`]).
    pub title_events: bool,
    /// The imported courses' racing lines and section planes, and what came to the
    /// other titles' events with them (`ai-lines`; not an option, as `exclusives`). Off, as in the recordings of the
    /// first build with `title-events`: the lines and the AI's distances it had, its rule for which events can be raced
    /// (no rallies, [`crate::events::title::not_yet_at_first`]), no dirt tires for the other titles' rally cars, and on
    /// classic physics no car of the AI's put back after 15 s ([`profile_classic::ai::recovery_fix::OwnAi`]).
    pub ai_lines: bool,
    /// Imported courses have their pit lane in a race with tire wear, and so the other titles' endurance events wear
    /// their tires (`pit-lanes`; not an option, as `exclusives`).
    pub pit_lanes: bool,
    /// A race of 99 laps that is not one by the clock is driven to its last lap (`full-distance`; not an option, as
    /// `exclusives`). Off: GT2 ends every race of 99 laps after 2 hours.
    pub full_distance: bool,
    /// The races by the clock of any length, and a long race saved at the pit stops and gone on with (`long-races`; not an
    /// option, as `exclusives`).
    pub long_races: bool,
    /// An opponent that stands in the pits of an imported course is put back too (`pit-rescue`; not an option, as
    /// `exclusives`).
    pub pit_rescue: bool,
    /// On the Master level, where every race wears its tires, an imported course has its pit lane in every race
    /// (`pits-open`; not an option, as `exclusives`). Off in recordings from before.
    pub pits_open: bool,
    /// On GT2's own courses whose way into the pits begins too late for racing speed it begins earlier, on the modern levels
    /// (`gt2-lanes`; not an option, as `exclusives`). Off in recordings from before.
    pub gt2_lanes: bool,
    /// On an imported course the opponents brake for the next two bends of their line, not for the next alone
    /// (`early-braking`; not an option, as `exclusives`).
    pub early_braking: bool,
    /// The opponents' driver ([`computer_driver::DRIVER`]; `computer-driver`, not an option). 0, and in a
    /// recording without it: GT2's.
    pub computer_driver: u8,
    /// The Ice Race's fifth grid place is on the road (`ice-grid`; not an option, as `exclusives`).
    pub ice_grid: bool,
    /// On an imported course the cars stand behind their grid places, not beside them (`grid-back`; not an option, as
    /// `exclusives`).
    pub grid_back: bool,
    /// Cars with one speed, and those that get away slowly, do so under the computer drivers (`slow-cars`; not an option, as
    /// `exclusives`).
    pub slow_cars: bool,
    /// Races with one of the weakest cars keep the game's computer driver (`weak-cars`; not an option, as `slow_cars`).
    pub weak_cars: bool,
    /// How hard the opponents are to beat (`difficulty = easy | normal | hard`). None: a recording from
    /// before the setting, whose races are as they were.
    pub difficulty: Option<crate::difficulty::Difficulty>,
    /// GT2's rubber band and split screen's catch-up run. In no new race: only a recording from before has
    /// them, by its start file having no `rubber-band = off`. Nothing turns them on.
    pub rubber_band: bool,
    /// The title screen has its list ([`menu::title`]; `title-list`, not an option, as `exclusives`). Off in a recording from
    /// before it: any press leaves the title for the menu.
    pub title_list: bool,
    /// The physics switches go through the levels ([`physics::Level`]; `physics-levels`, not an option, as
    /// `exclusives`); off: between classic and modern, as they did before the levels.
    pub physics_levels: bool,
    /// Which knobs the levels have ([`profiles::LEVEL_SET`]; `level-set`, not an option): a level picked inside a
    /// recording gets the knobs it had when it was recorded.
    pub level_set: u8,
    /// The courses the installer makes of the discs' ([`crate::arcade::OWN_COURSES`]) and their events are in the lists
    /// (`own-courses`; not an option, as `exclusives`). Off in a recording from before them: its
    /// inputs move through the lists it had.
    pub own_courses: bool,
    /// A maker's turbos and NA tunes are climbed stage by stage, and its stages are in stock together
    /// ([`crate::garage::ladder`]; `maker-stages`, not an option, as `exclusives`).
    pub maker_stages: bool,
    /// The engine's parts come from fourteen vendors in four tiers, and GT2's turbos and NA tunes are not sold
    /// ([`career::parts::vendor`]; `engine-vendors`, not an option, as `exclusives`).
    pub engine_vendors: bool,
    /// GT Auto has a one-off part now and then ([`career::parts::oneoff`]; `one-offs`, not an option, as `exclusives`).
    pub one_offs: bool,
    /// GT Auto sells the kinds of part GT2 never did ([`career::parts::kinds`]; `part-kinds`, not an option, as
    /// `exclusives`).
    pub part_kinds: bool,
    /// Every part outside the engine has makers in four tiers too, and comes off again ([`career::parts::makers`];
    /// `part-makers`, not an option, as `exclusives`).
    pub part_makers: bool,
    /// A traction control works as soon as it is fitted ([`crate::garage::shop::Shop::traction_on`]; `traction-on`, not an
    /// option, as `exclusives`).
    pub traction_on: bool,
    /// The events' and the Arcade's opponents come from every installed title's cars (`mixed-fields = on | off`; off: GT2's own
    /// fields).
    pub mixed_fields: bool,
    /// The players' transmission settings ([`Player::transmission`]) decide a garage car's gearbox too, and the Options
    /// page has their rows (not an option, as `exclusives`: its start file line is player 1's `transmission`). Off in a
    /// recording from before them: a garage car drives with the transmission its drive's words name, an Arcade car
    /// automatic.
    pub transmissions: bool,
    /// The page before a race ([`crate::prerace`]; `pre-race = on | off`). Off in a recording from before it, and for a
    /// script that presses its way into a race.
    pub pre_race: bool,
    /// The Debug tab's test settings ([`crate::testing`]; `debug-...`). In a start file only where one is not at rest.
    pub testing: crate::testing::Testing,
}

impl std::fmt::Debug for Controls {
    /// As the derived form; the physics only when it is not classic (so a classic session's state dump, and its
    /// hash, are the same as before G4).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("Controls");
        let p = &self.players[0].pad;
        d.field("pad", &p.kind)
            .field("analog", &p.analog)
            .field("shape", &p.shape)
            .field("setup_source", &self.setup_source)
            .field("setup", &p.setup)
            .field("camera_lag", &self.camera_lag);
        if p.triggers != [None; 2] {
            d.field("triggers", &p.triggers);
        }
        // (classic with the defaults of generation 10 and up is the usual: each day's sessions read so)
        let usual = |k: &physics::ModernKnobs| {
            k.generation >= 10 && *k == physics::ModernKnobs { generation: k.generation, ..Default::default() }
        };
        if self.physics.model != physics::ModelKind::Classic || !usual(&self.physics.modern) {
            d.field("physics", &self.physics);
        }
        // the display settings only when not the defaults (the dumps from before HUDPAUSE keep their text)
        if self.units != hud::Units::Mph {
            d.field("units", &self.units);
        }
        if !self.hud {
            d.field("hud", &self.hud);
        }
        // the players only when they are not as they come (one player on any controller and the keyboard)
        for (i, p) in self.players.iter().enumerate() {
            if i > 0 && *p != Player::of(i) {
                d.field(["p1", "p2", "p3", "p4"][i], p);
            }
        }
        let (one, was) = (&self.players[0], Player::of(0));
        if (one.devices, one.keys) != (was.devices, was.keys) {
            d.field("p1", &(one.devices, one.keys));
        }
        if one.transmission != was.transmission {
            d.field("p1_transmission", &one.transmission);
        }
        if one.vibration != was.vibration {
            d.field("p1_vibration", &one.vibration);
        }
        if self.testing != Default::default() {
            d.field("testing", &self.testing);
        }
        // (`graded_parts`, `exclusives`, `title_events`, `ai_lines`, `pit_lanes`, `full_distance`, `long_races`, `pit_rescue`, `pits_open`, `gt2_lanes`,
        // `early_braking`, `computer_driver`, `ice_grid`, `grid_back`, `slow_cars`, `weak_cars`, `difficulty`, `rubber_band`, `title_list`, `physics_levels`, `own_courses`, `maker_stages`, `engine_vendors`, `one_offs`, `part_kinds`, `part_makers` and `traction_on` are left out: a replay of a recording from before one runs with it off, and its dumps never had it; what they
        // change shows in the GT Auto page's and the dealers' own lines)
        // (`mixed_fields` too: a mixed field is in its race's request; and `league_physics`: the league's level is there; and `pre_race`: its page is a state of its own)
        d.finish()
    }
}

impl Default for Controls {
    fn default() -> Self {
        Controls {
            players: std::array::from_fn(Player::of),
            setup_source: SetupSource::Gt2,
            generation: GENERATION,
            camera_lag: CameraLag::Save,
            physics: physics::PhysicsChoice::classic(),
            league_physics: LeaguePhysics::ByLeague,
            units: hud::Units::Mph,
            hud: true,
            graded_parts: true,
            exclusives: true,
            title_events: true,
            ai_lines: true,
            pit_lanes: true,
            full_distance: true,
            long_races: true,
            pit_rescue: true,
            pits_open: true,
            gt2_lanes: true,
            early_braking: true,
            computer_driver: computer_driver::DRIVER,
            ice_grid: true,
            grid_back: true,
            slow_cars: true,
            weak_cars: true,
            difficulty: Some(crate::difficulty::Difficulty::default()),
            title_list: true,
            rubber_band: false,
            physics_levels: true,
            level_set: profiles::LEVEL_SET,
            own_courses: true,
            maker_stages: true,
            engine_vendors: true,
            one_offs: true,
            part_kinds: true,
            part_makers: true,
            traction_on: true,
            mixed_fields: true,
            transmissions: true,
            pre_race: true,
            testing: Default::default(),
        }
    }
}

/// The session's option keys (cfg keys; flags are `--KEY VALUE`).
const SESSION_KEYS: [&str; 39] = [
    "controller-setup",
    "camera-lag",
    "physics",
    "modern-defaults",
    "modern-set",
    "modern-rate",
    "league-physics",
    "units",
    "hud",
    "graded-parts",
    "exclusives",
    "title-events",
    "ai-lines",
    "pit-lanes",
    "full-distance",
    "long-races",
    "pit-rescue",
    "pits-open",
    "gt2-lanes",
    "early-braking",
    "computer-driver",
    "ice-grid",
    "grid-back",
    "slow-cars",
    "weak-cars",
    "rubber-band",
    "title-list",
    "physics-levels",
    "level-set",
    "own-courses",
    "maker-stages",
    "engine-vendors",
    "one-offs",
    "part-kinds",
    "part-makers",
    "traction-on",
    "mixed-fields",
    "difficulty",
    "pre-race",
];

/// A player's controller's keys (player 1's as they are, the others' after `p2-`, `p3-`, `p4-`).
const PAD_KEYS: [&str; 8] = [
    "pad",
    "analog",
    "stick-shape",
    "stick-steer",
    "stick-pedals",
    "row-digital",
    "row-analog",
    "trigger-axes",
];

/// The option keys [`Controls::set`] takes from `game.cfg` and as flags.
pub fn keys() -> Vec<String> {
    let own = SESSION_KEYS.iter().chain(&PAD_KEYS).map(|k| k.to_string());
    let of = |p: usize, k: &str| format!("p{}-{k}", p + 1);
    let players = (0..4).flat_map(|p| ["device", "keys"].map(|k| of(p, k)));
    let pads = (1..4).flat_map(|p| PAD_KEYS.map(|k| of(p, k)));
    let gearbox = std::iter::once("transmission".to_string()).chain((1..4).map(|p| of(p, "transmission")));
    let tests = crate::testing::ROWS.iter().map(|r| r.key.to_string());
    let motors = std::iter::once("vibration".to_string()).chain((1..4).map(|p| of(p, "vibration")));
    own.chain(players).chain(pads).chain(gearbox).chain(motors).chain(tests).collect()
}

/// `p2-row-analog`: player 1 (from 0) and `row-analog`.
fn player_key(key: &str) -> Option<(usize, &str)> {
    let (p, k) = key.strip_prefix('p')?.split_once('-')?;
    let p: usize = p.parse().ok().filter(|p| (1..=4).contains(p))?;
    Some((p - 1, k))
}

/// A speed unit's cfg word.
pub fn units_word(u: hud::Units) -> &'static str {
    match u {
        hud::Units::Mph => "mph",
        hud::Units::Kmh => "km/h",
    }
}

fn on_off(k: &str, v: &str) -> Result<bool, String> {
    match v {
        "on" => Ok(true),
        "off" => Ok(false),
        _ => Err(format!("{k} {v:?}: on or off")),
    }
}

fn hex_row(v: &str) -> Result<[u8; 11], String> {
    let b: Vec<u8> = v
        .split_whitespace()
        .map(|h| u8::from_str_radix(h, 16).map_err(|_| format!("set-up row {v:?}")))
        .collect::<Result<_, _>>()?;
    b.try_into().map_err(|_| format!("set-up row {v:?}: 11 bytes"))
}

impl PadSetup {
    /// One option of the controller.
    fn set(&mut self, key: &str, value: &str) -> Result<(), String> {
        let v = value.trim();
        match key {
            "pad" => self.kind = PadKind::parse(v)?,
            "analog" => self.analog = on_off(key, v)?,
            "stick-shape" => {
                self.shape.on = match v {
                    "gt2" => true,
                    "off" => false,
                    _ => return Err(format!("stick-shape {v:?}: gt2 or off")),
                }
            }
            "stick-steer" | "stick-pedals" => {
                let pedals = key == "stick-pedals";
                for kv in v.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    let (k, x) = kv.split_once('=').ok_or_else(|| format!("{key} {kv}: KEY=VALUE"))?;
                    let (k, x) = (k.trim().to_ascii_lowercase(), x.trim().to_ascii_lowercase());
                    if k == "axis" {
                        let a = if x == "auto" {
                            None
                        } else {
                            Some(
                                AXES.iter()
                                    .position(|n| *n == x)
                                    .ok_or_else(|| format!("{key} axis={x}: auto, rx, ry, lx or ly"))?,
                            )
                        };
                        let other = if pedals {
                            self.shape.steer_axis
                        } else {
                            self.shape.pedal_axis
                        };
                        if a.is_some() && a == other {
                            return Err(format!("{key} axis={x}: the steer and pedal axes must differ"));
                        }
                        if pedals {
                            self.shape.pedal_axis = a;
                        } else {
                            self.shape.steer_axis = a;
                        }
                        continue;
                    }
                    let g = if pedals {
                        &mut self.shape.pedals
                    } else {
                        &mut self.shape.steer
                    };
                    g.parse_into(&k, &x, key)?;
                }
            }
            // the axes the triggers are sent on as pedals (the Options page writes it with the rows)
            "trigger-axes" => {
                let mut t = [None; 2];
                for kv in v.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    let (k, x) = kv.split_once('=').ok_or_else(|| format!("{key} {kv}: lt=AXIS or rt=AXIS"))?;
                    let k = ["lt", "rt"].iter().position(|n| *n == k.trim());
                    let k = k.ok_or_else(|| format!("{key} {kv}: lt or rt"))?;
                    t[k] = match x.trim() {
                        "none" => None,
                        x => Some(
                            AXES.iter()
                                .position(|n| *n == x)
                                .ok_or_else(|| format!("{key} {kv}: none, rx, ry, lx or ly"))?,
                        ),
                    };
                }
                self.triggers = t;
            }
            // the start file's own lines: the rows and calibration the race reads
            "row-digital" | "row-analog" | "row-negcon" | "row-jogcon" => {
                let k = ["row-digital", "row-analog", "row-negcon", "row-jogcon"]
                    .iter()
                    .position(|n| *n == key)
                    .unwrap_or(0);
                self.setup.rows[k] = hex_row(v)?;
            }
            "negcon-calibration" => {
                let b: Vec<u8> = v
                    .split_whitespace()
                    .map(|h| u8::from_str_radix(h, 16).map_err(|_| format!("negcon-calibration {v:?}")))
                    .collect::<Result<_, _>>()?;
                let b: [u8; 10] = b
                    .try_into()
                    .map_err(|_| format!("negcon-calibration {v:?}: 10 bytes"))?;
                self.setup.negcon.twist = [b[0], b[1], b[2], b[3]];
                self.setup.negcon.press = [[b[4], b[5]], [b[6], b[7]], [b[8], b[9]]];
            }
            _ => return Err(format!("unknown controller option {key:?}")),
        }
        Ok(())
    }

    /// The lines of how the controller is read, each key after `pre`.
    fn options_text(&self, pre: &str) -> String {
        format!(
            "{pre}pad = {}\n{pre}analog = {}\n{pre}stick-shape = {}\n{pre}stick-steer = {}\n{pre}stick-pedals = {}\n",
            self.kind.name(),
            if self.analog { "on" } else { "off" },
            if self.shape.on { "gt2" } else { "off" },
            self.stick_text(false),
            self.stick_text(true),
        )
    }

    /// The lines of its buttons and calibration, each key after `pre`.
    fn rows_text(&self, pre: &str) -> String {
        let mut t = String::new();
        for (n, r) in ["row-digital", "row-analog", "row-negcon", "row-jogcon"].iter().zip(&self.setup.rows) {
            t.push_str(&format!("{pre}{n} = {}\n", ControllerSetup::row_text(r)));
        }
        if self.triggers != [None; 2] {
            t.push_str(&format!("{pre}trigger-axes = {}\n", self.triggers_text()));
        }
        let c = &self.setup.negcon;
        let bytes: Vec<String> =
            c.twist.iter().chain(c.press.iter().flatten()).map(|b| format!("{b:02X}")).collect();
        t.push_str(&format!("{pre}negcon-calibration = {}\n", bytes.join(" ")));
        t
    }

    /// The `trigger-axes` value.
    pub fn triggers_text(&self) -> String {
        let ax = |a: Option<usize>| a.map_or("none", |a| AXES[a]);
        format!("lt={},rt={}", ax(self.triggers[0]), ax(self.triggers[1]))
    }

    /// The `stick-steer` (or `stick-pedals`) value.
    pub fn stick_text(&self, pedals: bool) -> String {
        let (g, a) = if pedals {
            (&self.shape.pedals, self.shape.pedal_axis)
        } else {
            (&self.shape.steer, self.shape.steer_axis)
        };
        format!("{},axis={}", g.describe(), a.map_or("auto", |a| AXES[a]))
    }
}

impl Controls {
    /// One option (a cfg line `KEY = VALUE` or a flag `--KEY VALUE`).
    pub fn set(&mut self, key: &str, value: &str) -> Result<(), String> {
        let v = value.trim();
        if let Some(done) = self.testing.set(key, v) {
            return done;
        }
        if let Some((p, k)) = player_key(key) {
            let was = self.players[p];
            let player = &mut self.players[p];
            return match k {
                "device" => DeviceSet::parse(v, p).map(|d| player.devices = d),
                "keys" => player.keys.set(v),
                "transmission" => Transmission::parse(v).map(|t| player.transmission = t),
                "vibration" => Vibration::parse(v).map(|t| player.vibration = t),
                k => player.pad.set(k, v),
            }
            .map_err(|e| {
                // (a line that is refused changes nothing)
                self.players[p] = was;
                format!("{key}: {e}")
            });
        }
        match key {
            "controller-setup" => {
                self.setup_source = match v {
                    "gt2" => SetupSource::Gt2,
                    "garage" => SetupSource::Garage,
                    _ => return Err(format!("controller-setup {v:?}: gt2 or garage")),
                }
            }
            "camera-lag" => {
                self.camera_lag = match v {
                    "save" => CameraLag::Save,
                    "0" => CameraLag::Setting(0),
                    "1" => CameraLag::Setting(1),
                    _ => return Err(format!("camera-lag {v:?}: save, 0 or 1")),
                }
            }
            "physics" => {
                // (classic and modern leave the modern-... lines as they are; a level sets them all)
                match (physics::ModelKind::parse(v), physics::Level::parse(v)) {
                    (Some(m), _) => self.physics.model = m,
                    (None, Some(l)) => self.physics = profiles::choice_in(l, self.level_set),
                    _ => return Err(format!("physics {v:?}: classic, amateur, professional, master or modern")),
                }
            }
            "modern-defaults" => {
                let g: u8 = v.parse().map_err(|_| {
                    format!(
                        "modern-defaults {v:?}: a generation, 1 to {}",
                        modern_core::settings::generations::DEFAULTS_GENERATION
                    )
                })?;
                let k = physics::ModernKnobs {
                    generation: g,
                    ..self.physics.modern.clone()
                };
                k.globals()?;
                self.physics.modern = k;
            }
            "modern-set" => {
                let k = physics::ModernKnobs {
                    set: v.to_string(),
                    ..self.physics.modern.clone()
                };
                k.globals()?;
                self.physics.modern = k;
            }
            "modern-rate" => {
                let r: u32 = v
                    .parse()
                    .map_err(|_| format!("modern-rate {v:?}: 60, 120, 150, 300, 360 or 600"))?;
                let k = physics::ModernKnobs {
                    rate: r,
                    ..self.physics.modern.clone()
                };
                k.check()?;
                self.physics.modern = k;
            }
            "league-physics" => {
                self.league_physics = match v {
                    "league" => LeaguePhysics::ByLeague,
                    "own" => LeaguePhysics::Own,
                    _ => return Err(format!("league-physics {v:?}: league or own")),
                }
            }
            "units" => {
                self.units = match v.to_ascii_lowercase().as_str() {
                    "mph" => hud::Units::Mph,
                    "km/h" | "kmh" => hud::Units::Kmh,
                    _ => return Err(format!("units {v:?}: mph or km/h")),
                }
            }
            "hud" => self.hud = on_off(key, v)?,
            "graded-parts" => self.graded_parts = on_off(key, v)?,
            "exclusives" => self.exclusives = on_off(key, v)?,
            "title-events" => self.title_events = on_off(key, v)?,
            "ai-lines" => self.ai_lines = on_off(key, v)?,
            "pit-lanes" => self.pit_lanes = on_off(key, v)?,
            "full-distance" => self.full_distance = on_off(key, v)?,
            "long-races" => self.long_races = on_off(key, v)?,
            "pit-rescue" => self.pit_rescue = on_off(key, v)?,
            "pits-open" => self.pits_open = on_off(key, v)?,
            "gt2-lanes" => self.gt2_lanes = on_off(key, v)?,
            "early-braking" => self.early_braking = on_off(key, v)?,
            "ice-grid" => self.ice_grid = on_off(key, v)?,
            "grid-back" => self.grid_back = on_off(key, v)?,
            "slow-cars" => self.slow_cars = on_off(key, v)?,
            "weak-cars" => self.weak_cars = on_off(key, v)?,
            "difficulty" => {
                let d = crate::difficulty::Difficulty::parse(v).ok_or(format!("difficulty {v:?}: easy, normal or hard"))?;
                self.difficulty = Some(d);
            }
            "title-list" => self.title_list = on_off(key, v)?,
            "rubber-band" => {
                if v != "off" {
                    return Err(format!("rubber-band {v:?}: it is off in every race"));
                }
                self.rubber_band = false;
            }
            "computer-driver" => {
                let n = v.parse().ok().filter(|n| *n <= computer_driver::DRIVER);
                self.computer_driver = n.ok_or(format!("computer-driver {v:?}: 0 to {}", computer_driver::DRIVER))?;
            }
            "physics-levels" => self.physics_levels = on_off(key, v)?,
            "level-set" => {
                self.level_set = v.parse().ok().filter(|n| *n >= 1).ok_or(format!("level-set {v:?}: 1 and up"))?;
            }
            "own-courses" => self.own_courses = on_off(key, v)?,
            "maker-stages" => self.maker_stages = on_off(key, v)?,
            "engine-vendors" => self.engine_vendors = on_off(key, v)?,
            "one-offs" => self.one_offs = on_off(key, v)?,
            "part-kinds" => self.part_kinds = on_off(key, v)?,
            "part-makers" => self.part_makers = on_off(key, v)?,
            "traction-on" => self.traction_on = on_off(key, v)?,
            "mixed-fields" => self.mixed_fields = on_off(key, v)?,
            "pre-race" => self.pre_race = on_off(key, v)?,
            "transmission" => {
                self.players[0].transmission = Transmission::parse(v).map_err(|e| format!("transmission: {e}"))?;
            }
            "vibration" => self.players[0].vibration = Vibration::parse(v).map_err(|e| format!("vibration: {e}"))?,
            "input-generation" => {
                self.generation = v.parse().map_err(|_| format!("input-generation {v:?}: a number"))?;
                // (the others were not there before)
                self.players[0].pad.look_back = self.generation >= 2;
            }
            _ => {
                let was = self.players[0].pad;
                return self.players[0].pad.set(key, v).inspect_err(|_| self.players[0].pad = was);
            }
        }
        Ok(())
    }

    /// The options from `KEY = VALUE` pairs (the cfg's; other keys are left alone).
    pub fn from_pairs<'a>(pairs: impl IntoIterator<Item = (&'a str, &'a str)>) -> Result<Controls, String> {
        let mut c = Controls::default();
        for (k, v) in pairs {
            let known = k.starts_with("row-")
                || crate::testing::ROWS.iter().any(|r| r.key == k)
                || matches!(k, "negcon-calibration" | "input-generation" | "transmission" | "vibration");
            if known || SESSION_KEYS.contains(&k) || PAD_KEYS.contains(&k) || player_key(k).is_some() {
                c.set(k, v)?;
            }
        }
        Ok(c)
    }

    /// Turns the physics `by` steps through the levels ([`physics::Level`]), round at the ends if `round`; `own` is the
    /// session's modern, which stands in Professional's place when its knobs are no level's. Before the levels
    /// ([`Controls::physics_levels`] off): classic or `own`.
    pub fn turn_physics(&mut self, own: &physics::PhysicsChoice, by: i32, round: bool) {
        use physics::{Level, ModelKind, PhysicsChoice};
        let turned = |at: usize, n: usize| {
            let to = at as i32 + by;
            (if round { to.rem_euclid(n as i32) } else { to.clamp(0, n as i32 - 1) }) as usize
        };
        if !self.physics_levels {
            let modern = turned(usize::from(self.physics.model == ModelKind::Modern), 2) == 1;
            self.physics = if modern { own.clone() } else { PhysicsChoice::classic() };
            return;
        }
        let is = profiles::level_of_in(&self.physics, self.level_set).unwrap_or(Level::Professional);
        let at = Level::ALL.iter().position(|l| *l == is).unwrap_or(0);
        let to = Level::ALL[turned(at, Level::ALL.len())];
        let own_is_none = profiles::level_of_in(own, self.level_set).is_none();
        self.physics = if to == Level::Professional && own_is_none {
            own.clone()
        } else {
            profiles::choice_in(to, self.level_set)
        };
    }

    /// The start file's text (`controls.cfg` in a recording's start folder): every option and the set-up the race
    /// reads, so a replay needs no cfg and no save.
    pub fn to_text(&self) -> String {
        let mut t = "# the controller options this session ran with (G2b)\n".to_string();
        let one = &self.players[0].pad;
        t.push_str(&one.options_text(""));
        t.push_str(&format!(
            "controller-setup = {}\n",
            match self.setup_source {
                SetupSource::Gt2 => "gt2",
                SetupSource::Garage => "garage",
            }
        ));
        t.push_str(&match self.camera_lag {
            CameraLag::Save => "camera-lag = save\n".to_string(),
            CameraLag::Setting(n) => format!("camera-lag = {n}\n"),
        });
        // G4: the physics (a start file without these lines ran classic)
        let p = &self.physics;
        t.push_str(&format!("physics = {}\n", p.model.name()));
        // (modern's knobs with classic on too, always since generation 11: the player can turn modern on, and a start
        // file without them reads as generation 10's)
        {
            t.push_str(&format!(
                "modern-defaults = {}\nmodern-rate = {}\n",
                p.modern.generation, p.modern.rate
            ));
            // no line for an empty knob list (a start file without it reads as none; older files' empty line too)
            if !p.modern.set.is_empty() {
                t.push_str(&format!("modern-set = {}\n", p.modern.set));
            }
        }
        if self.league_physics != LeaguePhysics::Before {
            t.push_str(&format!("league-physics = {}\n", self.league_physics.word()));
        }
        // HUDPAUSE: the display settings (a start file without them ran with mph and the HUD on)
        t.push_str(&format!(
            "units = {}\nhud = {}\n",
            units_word(self.units),
            if self.hud { "on" } else { "off" }
        ));
        t.push_str(&format!("graded-parts = {}\n", if self.graded_parts { "on" } else { "off" }));
        t.push_str(&format!("exclusives = {}\n", if self.exclusives { "on" } else { "off" }));
        t.push_str(&format!("title-events = {}\n", if self.title_events { "on" } else { "off" }));
        t.push_str(&format!("ai-lines = {}\n", if self.ai_lines { "on" } else { "off" }));
        t.push_str(&format!("pit-lanes = {}\n", if self.pit_lanes { "on" } else { "off" }));
        t.push_str(&format!("full-distance = {}\n", if self.full_distance { "on" } else { "off" }));
        t.push_str(&format!("long-races = {}\n", if self.long_races { "on" } else { "off" }));
        t.push_str(&format!("pit-rescue = {}\n", if self.pit_rescue { "on" } else { "off" }));
        t.push_str(&format!("pits-open = {}\n", if self.pits_open { "on" } else { "off" }));
        t.push_str(&format!("gt2-lanes = {}\n", if self.gt2_lanes { "on" } else { "off" }));
        t.push_str(&format!("early-braking = {}\n", if self.early_braking { "on" } else { "off" }));
        t.push_str(&format!("computer-driver = {}\n", self.computer_driver));
        t.push_str(&format!("ice-grid = {}\n", if self.ice_grid { "on" } else { "off" }));
        t.push_str(&format!("grid-back = {}\n", if self.grid_back { "on" } else { "off" }));
        t.push_str(&format!("slow-cars = {}\n", if self.slow_cars { "on" } else { "off" }));
        t.push_str(&format!("weak-cars = {}\n", if self.weak_cars { "on" } else { "off" }));
        if let Some(d) = self.difficulty {
            t.push_str(&format!("difficulty = {}\n", d.word()));
        }
        if !self.rubber_band {
            t.push_str("rubber-band = off\n");
        }
        t.push_str(&format!("title-list = {}\n", if self.title_list { "on" } else { "off" }));
        t.push_str(&format!("physics-levels = {}\n", if self.physics_levels { "on" } else { "off" }));
        t.push_str(&format!("level-set = {}\n", self.level_set));
        t.push_str(&format!("own-courses = {}\n", if self.own_courses { "on" } else { "off" }));
        t.push_str(&format!("maker-stages = {}\n", if self.maker_stages { "on" } else { "off" }));
        t.push_str(&format!("engine-vendors = {}\n", if self.engine_vendors { "on" } else { "off" }));
        t.push_str(&format!("one-offs = {}\n", if self.one_offs { "on" } else { "off" }));
        t.push_str(&format!("part-kinds = {}\n", if self.part_kinds { "on" } else { "off" }));
        t.push_str(&format!("part-makers = {}\n", if self.part_makers { "on" } else { "off" }));
        t.push_str(&format!("traction-on = {}\n", if self.traction_on { "on" } else { "off" }));
        t.push_str(&format!("mixed-fields = {}\n", if self.mixed_fields { "on" } else { "off" }));
        t.push_str(&format!("pre-race = {}\n", if self.pre_race { "on" } else { "off" }));
        // player 1's gearbox (a start file without the line drives a garage car as its words say)
        if self.transmissions {
            t.push_str(&format!("transmission = {}\n", self.players[0].transmission.word()));
        }
        t.push_str(&one.rows_text(""));
        if self.generation > 1 {
            t.push_str(&format!("input-generation = {}\n", self.generation));
        }
        t.push_str(&self.testing.to_text());
        // the players, when they are not as they come
        for (i, p) in self.players.iter().enumerate() {
            let (was, n) = (Player::of(i), format!("p{}-", i + 1));
            if p.devices != was.devices {
                t.push_str(&format!("{n}device = {}\n", p.devices.word()));
            }
            if p.keys != was.keys {
                t.push_str(&format!("{n}keys = {}\n", p.keys.text()));
            }
            if i > 0 && p.transmission != was.transmission {
                t.push_str(&format!("{n}transmission = {}\n", p.transmission.word()));
            }
            if p.vibration != was.vibration {
                t.push_str(&format!("{}vibration = {}\n", if i == 0 { "" } else { &n }, p.vibration.word()));
            }
            if i > 0 && (PadSetup { look_back: was.pad.look_back, ..p.pad }) != was.pad {
                t.push_str(&p.pad.options_text(&n));
                t.push_str(&p.pad.rows_text(&n));
            }
        }
        t
    }

    /// GT Auto sells the makers' parts, so the opponents may have them too.
    pub fn brand_parts(&self) -> bool {
        self.graded_parts && self.engine_vendors && self.part_makers
    }

    /// From a start file's text.
    pub fn from_text(text: &str) -> Result<Controls, String> {
        let pairs: Vec<(&str, &str)> = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .filter_map(|l| l.split_once('='))
            .map(|(k, v)| (k.trim(), v.trim()))
            .collect();
        let old = !pairs.iter().any(|(k, _)| *k == "camera-lag");
        let before_players = !pairs.iter().any(|(k, _)| *k == "input-generation");
        let before_graded = !pairs.iter().any(|(k, _)| *k == "graded-parts");
        let before_exclusives = !pairs.iter().any(|(k, _)| *k == "exclusives");
        let before_titles = !pairs.iter().any(|(k, _)| *k == "title-events");
        let before_lines = !pairs.iter().any(|(k, _)| *k == "ai-lines");
        let before_pits = !pairs.iter().any(|(k, _)| *k == "pit-lanes");
        let before_distance = !pairs.iter().any(|(k, _)| *k == "full-distance");
        let before_long = !pairs.iter().any(|(k, _)| *k == "long-races");
        let before_pit_rescue = !pairs.iter().any(|(k, _)| *k == "pit-rescue");
        let before_pits_open = !pairs.iter().any(|(k, _)| *k == "pits-open");
        let before_gt2_lanes = !pairs.iter().any(|(k, _)| *k == "gt2-lanes");
        let before_early = !pairs.iter().any(|(k, _)| *k == "early-braking");
        let before_driver = !pairs.iter().any(|(k, _)| *k == "computer-driver");
        let before_ice = !pairs.iter().any(|(k, _)| *k == "ice-grid");
        let before_back = !pairs.iter().any(|(k, _)| *k == "grid-back");
        let before_slow = !pairs.iter().any(|(k, _)| *k == "slow-cars");
        let before_weak = !pairs.iter().any(|(k, _)| *k == "weak-cars");
        let before_difficulty = !pairs.iter().any(|(k, _)| *k == "difficulty");
        let before_band_off = !pairs.iter().any(|(k, _)| *k == "rubber-band");
        let before_title_list = !pairs.iter().any(|(k, _)| *k == "title-list");
        let before_levels = !pairs.iter().any(|(k, _)| *k == "physics-levels");
        let before_own = !pairs.iter().any(|(k, _)| *k == "own-courses");
        let before_stages = !pairs.iter().any(|(k, _)| *k == "maker-stages");
        let before_vendors = !pairs.iter().any(|(k, _)| *k == "engine-vendors");
        let before_one_offs = !pairs.iter().any(|(k, _)| *k == "one-offs");
        let before_kinds = !pairs.iter().any(|(k, _)| *k == "part-kinds");
        let before_makers = !pairs.iter().any(|(k, _)| *k == "part-makers");
        let before_traction = !pairs.iter().any(|(k, _)| *k == "traction-on");
        let before_leagues = !pairs.iter().any(|(k, _)| *k == "league-physics");
        let before_level_set = !pairs.iter().any(|(k, _)| *k == "level-set");
        let before_generation = !pairs.iter().any(|(k, _)| *k == "modern-defaults");
        // (the slower Master wear came a recording before the level set: its start file has it in modern-set)
        let wear_set = pairs.iter().any(|(k, v)| *k == "modern-set" && v.contains("wear_scale"));
        let before_mixed = !pairs.iter().any(|(k, _)| *k == "mixed-fields");
        let before_page = !pairs.iter().any(|(k, _)| *k == "pre-race");
        let before_transmissions = !pairs.iter().any(|(k, _)| *k == "transmission");
        let mut c = Controls::from_pairs(pairs)?;
        c.exclusives &= !before_exclusives;
        c.title_events &= !before_titles;
        c.ai_lines &= !before_lines;
        c.pit_lanes &= !before_pits;
        c.full_distance &= !before_distance;
        c.long_races &= !before_long;
        c.pit_rescue &= !before_pit_rescue;
        c.pits_open &= !before_pits_open;
        c.gt2_lanes &= !before_gt2_lanes;
        c.early_braking &= !before_early;
        c.ice_grid &= !before_ice;
        c.grid_back &= !before_back;
        c.slow_cars &= !before_slow;
        c.weak_cars &= !before_weak;
        if before_difficulty {
            c.difficulty = None;
        }
        c.rubber_band = before_band_off;
        c.title_list &= !before_title_list;
        if before_driver {
            c.computer_driver = 0;
        }
        c.physics_levels &= !before_levels;
        c.own_courses &= !before_own;
        c.maker_stages &= !before_stages;
        c.engine_vendors &= !before_vendors;
        c.one_offs &= !before_one_offs;
        c.part_kinds &= !before_kinds;
        c.part_makers &= !before_makers;
        c.traction_on &= !before_traction;
        c.transmissions &= !before_transmissions;
        c.pre_race &= !before_page;
        if before_leagues {
            c.league_physics = LeaguePhysics::Before;
        }
        if before_level_set {
            c.level_set = if wear_set { 2 } else { 1 };
        }
        if before_generation {
            // a start file without modern's lines ran the generation of its day's defaults (10 until generation 11)
            c.physics.modern.generation = 10;
        }
        if old {
            // a start file from before camera-lag: those sessions ran with setting 1 (camfix)
            c.camera_lag = CameraLag::Setting(1);
        }
        if before_players {
            c.set("input-generation", "1")?;
        }
        if before_graded {
            // the sessions from before graded parts had none in GT Auto
            c.graded_parts = false;
        }
        if before_mixed {
            // the sessions from before mixed fields raced GT2's own
            c.mixed_fields = false;
        }
        Ok(c)
    }
}

/// The drive keys as PS buttons (wire bits), through which the keyboard plays as legacy's keyboard does (a key is a
/// pad button): throttle Cross, brake Square, left / right the d-pad, shift up R2, shift down L2, handbrake Circle,
/// reverse Triangle (GT2's default rows), the HUD key Select (GT2's HUD toggle; a controller's Select is the music's and does not reach it), the view key R1 (GT2's view
/// change), the look back key L1. While the race is paused the drive keys are not buttons: the arrows and Enter work
/// the pause menu (Up, Down, Cross) and Esc is Start. After the player's finish Enter is Cross too: GT2 waits there
/// for a press before the results.
pub fn key_wire(keys: u16, presses: &crate::race::KeyPresses, paused: bool, finishing: bool) -> u16 {
    use crate::race::DriveKey as K;
    let mut w = 0;
    if !paused {
        for (k, b) in [
            (K::Throttle, wire::CROSS),
            (K::Brake, wire::SQUARE),
            (K::Left, wire::LEFT),
            (K::Right, wire::RIGHT),
            (K::ShiftUp, wire::R2),
            (K::ShiftDown, wire::L2),
            (K::Handbrake, wire::CIRCLE),
            (K::Reverse, wire::TRIANGLE),
            (K::Hud, wire::SELECT),
            (K::View, wire::R1),
            (K::LookBack, wire::L1),
        ] {
            if keys & k.bit() != 0 {
                w |= b;
            }
        }
    }
    for (on, b) in [
        (presses.pause, wire::START),
        (presses.up && paused, wire::UP),
        (presses.down && paused, wire::DOWN),
        (presses.confirm && (paused || finishing), wire::CROSS),
    ] {
        if on {
            w |= b;
        }
    }
    w
}

/// A stick axis as gilrs gives it from XInput (`axis_value`, range -32768..32767: odd, so one is added to the range
/// and the value), in f32 as gilrs computes it.
pub fn gilrs_axis(raw: i16) -> f32 {
    let range = 65535.0f32 + 1.0;
    let val = (f32::from(raw) - (-32768.0f32)) + 1.0;
    val / range * 2.0 - 1.0
}

/// A trigger as gilrs gives it (`btn_value`, 0..255).
pub fn gilrs_trigger(raw: u8) -> f32 {
    (f32::from(raw) / 255.0).clamp(0.0, 1.0)
}

/// The d-pad bits for a stick position (x right, y up): past 0.5 (gt2r-pad `stick_dpad`).
pub fn stick_dpad(x: f32, y: f32) -> u16 {
    let mut b = 0;
    if x > 0.5 {
        b |= wire::RIGHT;
    }
    if x < -0.5 {
        b |= wire::LEFT;
    }
    if y > 0.5 {
        b |= wire::UP;
    }
    if y < -0.5 {
        b |= wire::DOWN;
    }
    b
}

/// The host's pad state across ticks (a race's): the ANALOG mode and the button states gilrs keeps (the triggers'
/// hysteresis, the Select+R3 press).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HostPad {
    pub analog: bool,
    l2: bool,
    r2: bool,
    combo: bool,
}

impl HostPad {
    pub fn new(c: &PadSetup) -> HostPad {
        HostPad {
            analog: c.analog,
            ..Default::default()
        }
    }

    /// A trigger as a button: pressed at 0.75, released at 0.65 (gilrs' default `axis_to_btn`).
    fn trigger(held: &mut bool, v: f32) -> bool {
        if v >= 0.75 && !*held {
            *held = true;
        } else if v <= 0.65 && *held {
            *held = false;
        }
        *held
    }

    /// [`HostPad::report`] with the keyboard's drive keys held and its presses of this tick.
    pub fn report_with_keys(
        &mut self,
        c: &PadSetup,
        pad: Option<&PadSnapshot>,
        keys: u16,
        presses: &crate::race::KeyPresses,
        paused: bool,
        finishing: bool,
    ) -> PadReport {
        if !c.own_buttons() {
            return self.report(c, pad, key_wire(keys, presses, paused, finishing));
        }
        let mut r = self.report(c, pad, key_wire(0, presses, paused, finishing));
        if !paused {
            c.add_keys(&mut r, keys);
        }
        r
    }

    /// The report port 1 sends for a tick: the gamepad (None: none connected) and the keyboard's buttons.
    pub fn report(&mut self, c: &PadSetup, pad: Option<&PadSnapshot>, keys: u16) -> PadReport {
        let ds = c.kind == PadKind::DualShock;
        let Some(p) = pad else {
            // the keyboard alone: a pad with no sticks moved (a neGcon at rest, a DualShock as a digital pad)
            return match c.kind {
                PadKind::Negcon => negcon_report(keys, [0x80, 0, 0, 0]),
                _ => PadReport {
                    kind: ReportKind::Digital,
                    wire: keys,
                    bytes: [0x80; 4],
                },
            };
        };
        let mut b = 0u16;
        for (on, bit) in [
            (p.a, wire::CROSS),
            (p.b, wire::CIRCLE),
            (p.x, wire::SQUARE),
            (p.y, wire::TRIANGLE),
            (p.up, wire::UP),
            (p.down, wire::DOWN),
            (p.left, wire::LEFT),
            (p.right, wire::RIGHT),
            (p.start, wire::START),
            (p.back, wire::SELECT),
            (p.lb, wire::L1),
            (p.rb, wire::R1),
            (p.l3, wire::L3),
            (p.r3, wire::R3),
        ] {
            if on {
                b |= bit;
            }
        }
        let (lt, rt) = (gilrs_trigger(p.lt), gilrs_trigger(p.rt));
        if HostPad::trigger(&mut self.l2, lt) {
            b |= wire::L2;
        }
        if HostPad::trigger(&mut self.r2, rt) {
            b |= wire::R2;
        }
        if !ds {
            b &= !(wire::L3 | wire::R3);
        }
        let combo = ds && b & (wire::SELECT | wire::R3) == wire::SELECT | wire::R3;
        if combo {
            b &= !(wire::SELECT | wire::R3);
            if !self.combo {
                self.analog = !self.analog;
            }
        }
        self.combo = combo;
        let (lx, ly) = (gilrs_axis(p.lx), gilrs_axis(p.ly));
        match c.kind {
            PadKind::Negcon => {
                b &= !(wire::L2 | wire::R2);
                let bytes = c.shape.negcon_bytes(f64::from(lx), f64::from(rt), f64::from(lt), 0.0);
                negcon_report(b | keys, bytes)
            }
            PadKind::DualShock if self.analog => {
                let (rx, ry) = (gilrs_axis(p.rx), gilrs_axis(p.ry));
                let mut pos = [rx, -ry, lx, -ly].map(f64::from);
                // a trigger that works a pedal, on its axis ([`bind`])
                for (a, v) in c.triggers.iter().zip([lt, rt]) {
                    if let Some(a) = a {
                        pos[*a] = f64::from(v);
                    }
                }
                let map = c.shape.resolve(&c.setup.rows[1]);
                PadReport {
                    kind: ReportKind::Sticks,
                    wire: b | keys,
                    bytes: c.shape.bytes_mapped(&map, pos),
                }
            }
            _ => PadReport {
                kind: ReportKind::Digital,
                wire: b | keys | stick_dpad(lx, ly),
                bytes: [0x80; 4],
            },
        }
    }
}

/// A neGcon's report (psx-pad `device.rs`): Cross, Square and L1 press I, II and L fully; only the neGcon's own
/// buttons go on.
fn negcon_report(wire_held: u16, mut bytes: [u8; 4]) -> PadReport {
    for (k, b) in [(1, wire::CROSS), (2, wire::SQUARE), (3, wire::L1)] {
        if wire_held & b != 0 {
            bytes[k] = 0xFF;
        }
    }
    PadReport {
        kind: ReportKind::Negcon,
        wire: wire_held & wire::NEGCON,
        bytes,
    }
}

#[cfg(test)]
mod tests;
