//! The draw snapshot: what a tick leaves for the drawing, as plain values. The tick ends by
//! writing one ([`Snapshot::of`]); the draw side keeps the last two ([`Shots`]) and draws each display frame at
//! `alpha` (the time since the last tick over a tick's length, 0..1) between them: positions lerped, rotations
//! slerped, the field of view lerped. Numbers (speed, rpm, time, lap) show the newest tick. A view whose newest
//! snapshot has `cut` set is drawn at the newest tick, never blended.
//!
//! So the race's picture is one tick behind the simulation (alpha 0 draws tick n-1, alpha 1 tick n), as GT2's own
//! frame drew the previous tick's picture first. The menu's animations are functions of time stamped by a tick, so
//! the menu is drawn at the draw time `(tick + alpha) / 30 s` from the newest snapshot's menu (as at G0).
//!
//! Nothing here reads or writes [`crate::Game`] after the snapshot is made.

use classic_core::units::Quantity;

use camera::math::{lerp, lerp_angle, lerp3, slerp_columns, transpose};

use crate::pad::players::PLAYERS;
use crate::state::GameState;
use crate::{Game, Views};

/// A place and a rotation: `rotation`'s rows are the object's axes in course space (the car's render rotation as
/// the physics gives it; it may carry a scale per axis).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pose {
    pub position: [f64; 3],
    pub rotation: [[f64; 3]; 3],
}

/// One car in a snapshot.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CarShot {
    pub pose: Pose,
    pub wheels: [physics::WheelPose; 4],
    /// The car draw's other inputs: light row, brake lamps, shine, the shadow's pose, the tires (G3b).
    pub look: physics::CarLook,
}

pub use camera::{CameraMode, CameraShot};

/// One view in a snapshot.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ViewShot {
    /// The view is drawn.
    pub active: bool,
    /// None: no camera yet (before the camera's first step, or no race).
    pub camera: Option<CameraShot>,
    /// Drawn at this tick, not blended with the one before: the race started, the camera changed (later: a reset,
    /// a replay seek).
    pub cut: bool,
}

/// The HUD and the pause overlay (shown at the newest tick, never blended).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HudShot {
    /// What the HUD shows (HUDPAUSE: the `hud` crate's state, the speed in the session's units).
    pub state: hud::HudState,
    /// The HUD is drawn: the `hud` setting on and not hidden by H.
    pub shown: bool,
    pub paused: bool,
    /// The pause overlay while paused.
    pub pause: Option<menu::pause::PauseShot>,
    /// The HUD as one line of text (the log, and the picture when no HUD art is installed).
    pub text: String,
    /// The course map.
    pub map: Option<MapArt>,
    /// The race's message to the driver (wrong way, the pit's).
    pub message: Option<&'static str>,
    /// What to press after the finish.
    pub prompt: Option<&'static str>,
}

/// A course map shared by the race and its snapshots (`Debug` names it only: the picture is not state).
#[derive(Clone, PartialEq)]
pub struct MapArt(pub std::sync::Arc<hud::CourseMap>);

/// GT Auto's page in a snapshot (its model shared with the game's, not copied).
#[derive(Clone)]
pub struct GtAutoShot(pub menu::gtauto::GtAuto);

impl std::fmt::Debug for GtAutoShot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "GtAutoShot({})", self.0.place())
    }
}

/// The page before a race in a snapshot (its model shared with the game's, not copied).
#[derive(Clone)]
pub struct PreRaceShot(pub menu::prerace::PreRacePage);

impl std::fmt::Debug for PreRaceShot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PreRaceShot({})", self.0.place())
    }
}

/// An event hall in a snapshot (its model shared with the game's, not copied).
#[derive(Clone)]
pub struct EventsShot(pub menu::events::EventHall);

impl std::fmt::Debug for EventsShot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "EventsShot({})", self.0.place())
    }
}

/// The Dealerships screen in a snapshot (its catalog shared with the game's, not copied).
#[derive(Clone)]
pub struct DealersShot(pub menu::dealers::Dealers);

impl std::fmt::Debug for DealersShot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "DealersShot(open, level {:?}, dealer {})",
            self.0.level, self.0.dealer
        )
    }
}

/// A page of rows (Options, Library) in a snapshot (its rows shared with the game's, not copied).
#[derive(Clone)]
pub struct OptionsShot(pub menu::options::OptionsScreen, pub crate::options::RowPage);

impl std::fmt::Debug for OptionsShot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "OptionsShot({:?}, {})", self.1, self.0.place())
    }
}

/// The Garage page in a snapshot (its rows shared with the game's, not copied).
#[derive(Clone)]
pub struct GarageShot(pub menu::garage::GarageScreen);

impl std::fmt::Debug for GarageShot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "GarageShot({})", self.0.place())
    }
}

impl std::fmt::Debug for MapArt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "MapArt({}, {})",
            self.0.art.id,
            if self.0.frame.is_some() { "drawn" } else { "art" }
        )
    }
}

impl HudShot {
    /// The HUD line (and the pause menu while paused).
    pub fn line(&self) -> String {
        match &self.pause {
            Some(p) => format!(
                "{}   PAUSE {}",
                self.text,
                p.rows.get(p.cursor).map_or("", |r| r.label.as_str())
            ),
            None => self.text.clone(),
        }
    }
}

/// Which race the drawing's course and car belong to: the course's key text, the car's code, and what the drawing
/// loads (roots, content IDs, an imported course's frame).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RaceKey {
    pub course_stem: String,
    pub car: u32,
    pub draw: crate::race::DrawContent,
}

/// The steps to go ([`RaceShot::to_go`]) at the start's three beeps and at the start itself: the race flow's
/// countdown moments.
pub const START_CUES: [i32; 4] = {
    let (b, go) = (race::timers::COUNTDOWN_BEEPS, race::timers::COUNTDOWN_PAST_HOLD.0);
    [b[0] - go, b[1] - go, b[2] - go, 0]
};

/// The race in a snapshot.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RaceShot {
    pub key: RaceKey,
    pub cars: Vec<CarShot>,
    /// One per player view (a race of one player has the first alone).
    pub views: [ViewShot; PLAYERS],
    pub hud: HudShot,
    /// Split screen: players 2 to 4's HUDs and their cars' sound inputs (empty otherwise).
    pub others: Vec<PlayerShot>,
    /// The lines Results shows.
    pub results: Vec<String>,
    /// Split screen: the running order's lines, for the free quarter of three players (empty otherwise).
    pub standings: Vec<String>,
    /// What Results' buttons do, when there is more than going on (a license test: driven again).
    pub results_hint: Option<&'static str>,
    /// A Single Race's results table: place, car, time, best lap per row; empty otherwise.
    pub table: Vec<[String; 4]>,
    /// Player 1's place on the course (HITCHLOG: the long-frame lines say where the car was).
    pub progress: Progress,
    /// Player 1's car's sound inputs (CARSOUND; read only, not part of the state's hash).
    pub sound: SoundShot,
    /// The steps of 1/60 s to the start, from 180 and more down to past 0 (the start's beeps; read only, not part of the
    /// state's hash).
    pub to_go: i32,
    /// Every car's sound inputs and place, and the listeners (read only, not part of the state's hash).
    pub heard: crate::heard::HeardShot,
    /// The wheels' smoke and dust puffs (WHEELFX; render only, not part of the state's hash).
    pub puffs: std::sync::Arc<[draw::wheelfx::Puff]>,
    /// The ghost at this tick (GHOST; render only, not part of the state's hash). None: none shown.
    pub ghost: Option<crate::ghost::GhostShot>,
}

/// What a split screen player after the first has of his own besides a view.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayerShot {
    pub hud: HudShot,
    pub sound: SoundShot,
}

/// Player 1's car's sound inputs after a tick, from the race world's (whichever physics runs writes them): the rpm
/// and the physics' two engine mix levels (GT2's car+0x783 / +0x784, the emitter's `AudioInputs`). Read only; not
/// part of the state's hash.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SoundShot {
    /// A car is there (false: no row yet).
    pub car: bool,
    /// The tach's rpm.
    pub rpm: f64,
    /// Layer A (intake, car+0x783) and layer B (exhaust, car+0x784) levels, 0..128.
    pub mix_load: u8,
    pub mix_throttle: u8,
    /// The blow-offs since the race's car came (GT2's turbo step: the blow-off state is positive for the one tick a
    /// boosted throttle drops; counted here so a frame that skips ticks still hears it), and the last one's strength
    /// (1..4096; GT2's car+0x770).
    pub blow_offs: u32,
    pub blow_off: i16,
    /// The turbo's load at the last one: the delivered throttle of the tick before, 1 at full throttle with no boost.
    pub blow_load: f32,
    /// The car's hits against walls and cars.
    pub hit: crate::hit::HitShot,
    /// GT2's blow-off state (car+0x770: -1 waiting for full throttle, 0 armed, positive the tick it blows) as this
    /// shot read it: the model's own (classic's), else run here by GT2's rule ([`blow_off_step`]; modern's turbo has
    /// none of its own, so on modern no shift or lift was heard).
    pub blow_state: i16,
    /// The turbo's delivered throttle (Q12) this tick: the next tick's blow-off strength, as GT2 reads it before its
    /// turbo step.
    pub delivered: i32,
    /// The tarmac squeal loop's level, 0..16384 (GT2's sound block o+0x1C for the player's own car in the chase
    /// view, `800146D8`: the squeal volume bytes of the wheels on surface 0, summed, x 16 x 3, capped at 16384).
    pub squeal: u16,
    /// The tarmac, kerb and dirt loops (the wheels on surfaces 0, 1 and 5) before a player's x 3.
    pub loops: [crate::heard::TireLoop; 3],
    /// How fast the car goes, m/s, how much of the air another car keeps from it (0..1), and its tires' widths, front and
    /// rear, m.
    pub speed: f32,
    pub draft: f32,
    pub tire_width: [f32; 2],
    /// How each wheel slides: FL, FR, RL, RR.
    pub slides: [crate::heard::Slide; 4],
    /// The turbo whine's level byte (GT2's car+0x785) and the boost state its pitch follows (car+0x772): classic's
    /// own, modern's worked out by GT2's rule (`physics::outputs::whine`).
    pub turbo: u8,
    pub boost: i16,
    /// Player 1's camera is an inside view of this car (`800146D8`: the camera's target is the car, view+0x10B
    /// clear (it rides the car) and view+0x10A set: the in-car view, on-board rows 0 and 7): GT2's inside engine mix.
    pub inside: bool,
}

impl SoundShot {
    /// Car 0's sound inputs; `prev` is the last tick's (same race and car) for the blow-off count.
    pub fn of(camera: &crate::race_camera::RaceCamera, prev: Option<&SoundShot>) -> SoundShot {
        SoundShot::of_player(camera, 0, prev)
    }

    /// Player `k`'s car's, heard from his own camera (GT2's battle: each player's car from its own view alone).
    pub fn of_player(camera: &crate::race_camera::RaceCamera, k: usize, prev: Option<&SoundShot>) -> SoundShot {
        let w = &camera.world;
        let Some(s) = w.physics.sound.rows.get(k).copied().flatten() else {
            return SoundShot::default();
        };
        let loops = crate::heard::loops_of(w, k);
        let squeal = (loops[0].level * 3).min(0x4000) as u16;
        let (mut blow_offs, mut blow_off) = prev.map_or((0, 0), |s| (s.blow_offs, s.blow_off));
        let mut blow_load = prev.map_or(0.0, |s| s.blow_load);
        let t = &s.turbo;
        let blow_state = match t.blow_off {
            Some(state) => state,
            None if t.fitted => blow_off_step(
                prev.map_or(-1, |s| s.blow_state),
                i32::from(t.asked),
                prev.map_or(0, |s| s.delivered),
            ),
            None => -1,
        };
        if blow_state > 0 {
            blow_offs = blow_offs.wrapping_add(1);
            blow_off = blow_state;
            blow_load = prev.map_or(0.0, |s| s.delivered as f32 / 4096.0);
        }
        // (the player's own view, its eye in the car it watches: GT2's in-car sound)
        let inside = camera.inside(k) && camera.shot(k).is_some_and(|s| s.target as usize == k);
        SoundShot {
            car: true,
            inside,
            rpm: s.rpm,
            mix_load: s.mix_load,
            mix_throttle: s.mix_throttle,
            blow_offs,
            blow_off,
            blow_load,
            hit: crate::hit::HitShot::of(w, k, prev.map(|s| s.hit).unwrap_or_default()),
            blow_state,
            delivered: t.delivered,
            squeal,
            loops,
            speed: s.speed,
            draft: s.draft,
            tire_width: s.tire_width,
            slides: crate::heard::slides_of(w, k, prev.map(|s| s.slides).unwrap_or_default()),
            turbo: t.whine,
            boost: t.boost,
        }
    }
}

/// GT2's blow-off state after a tick: from `state`,
/// with the throttle `throttle` and the turbo's delivered throttle `delivered` (both Q12). Full throttle (3841 and up)
/// arms it; a throttle that then drops under 3584 (a lift, or the shift's cut) blows off at `(delivered - 6144) / 2`,
/// 1 to 4096, for one tick.
pub fn blow_off_step(state: i16, throttle: i32, delivered: i32) -> i16 {
    match state {
        0 if throttle < 3584 => ((delivered - 6144) / 2).clamp(1, 4096) as i16,
        0 => 0,
        -1 if throttle >= 3841 => 0,
        -1 => -1,
        _ => -1,
    }
}

/// Player 1's place on the course after a tick, from the race's classic state (both models write it): the course
/// distance along the route, the lap and the next sector line. Every title's course has its sector lines in the
/// classic timing: GT1's header splits, GT2's `.tro` splits, GT3's kind 2 marks, GT4's split points (checkpoint set 0).
/// Read only; not part of the state's hash.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Progress {
    /// The course distance, m, and the course's length.
    pub route_m: f64,
    pub length_m: f64,
    /// 0 on the grid, 1 on the first lap.
    pub lap: i16,
    /// The next sector line (0 after each lap line), and how many the course has.
    pub sector: u8,
    pub sectors: u8,
}

impl Progress {
    /// Player 1's place in `p` (default when the race has no car).
    pub fn of(p: &physics::Physics) -> Progress {
        let w = p.world();
        let c = &w.cars;
        let (Some(at), Some(lap)) = (c.progress.rows.first(), c.laps.rows.first()) else {
            return Progress::default();
        };
        Progress {
            route_m: at.distance.to_si(),
            length_m: w.race.timing.length.to_si(),
            lap: lap.lap,
            sector: lap.sector,
            sectors: w.race.timing.sector_lines.len().min(255) as u8,
        }
    }

    /// The line or lines crossed from `before` to `self`: a lap line (`lap 1->2`), else a sector line (`sector
    /// 0->1`); None when neither changed.
    pub fn crossed(&self, before: &Progress) -> Option<String> {
        if self.lap != before.lap {
            Some(format!("lap {}->{}", before.lap, self.lap))
        } else if self.sector != before.sector {
            Some(format!("sector {}->{}", before.sector, self.sector))
        } else {
            None
        }
    }

    /// `1234.5 m of 2400.0, lap 2, sector 1 of 3`.
    pub fn text(&self) -> String {
        format!(
            "{:.1} m of {:.1}, lap {}, sector {} of {}",
            self.route_m, self.length_m, self.lap, self.sector, self.sectors
        )
    }
}

/// What a tick leaves for the drawing.
#[derive(Clone, Debug)]
pub struct Snapshot {
    /// The tick it was made at.
    pub tick: u64,
    /// The game clock's rate (ticks a second).
    pub rate: engine_core::Rate,
    pub state: GameState,
    /// The menu's draw state (page, selection, slide, notes, pointer): its animations are functions of time.
    pub menu: menu::Menu,
    /// The Dealerships screen while it is open (its state, the read catalog shared: THREADS, so the draw side never
    /// reads the game).
    pub dealers: Option<DealersShot>,
    /// GT Auto's page, while it is open.
    pub gtauto: Option<GtAutoShot>,
    /// The event hall open.
    pub events: Option<EventsShot>,
    /// The page before a race (a car's settings over it are in `gtauto`).
    pub pre_race: Option<PreRaceShot>,
    /// The race, while there is one.
    pub race: Option<RaceShot>,
    /// Arcade Mode's select, while it shows.
    pub arcade: Option<menu::arcade::Shot>,
    /// The Garage page, while the menu shows it (the focus in it or on the side menu; GARAGE).
    pub garage: Option<GarageShot>,
    /// The Options page or another of rows, while the menu shows it.
    pub options: Option<OptionsShot>,
    /// What the keyboard's keys are, for the window to turn them into input.
    pub keys: crate::pad::players::KeyWants,
    /// Player 1 (or who picks a car in the lobby) plays with the keyboard: the prompts name its keys, not the controller's buttons.
    pub keyboard: bool,
    /// The window's own options, for the window to follow.
    pub host: crate::options::Host,
    /// The top bar's career texts: the current car, credits, day.
    pub top: crate::garage::TopBar,
    /// When the last autosave was asked (game time: the icon).
    pub saved_at: Option<f64>,
    /// The tick the long race was saved at last in this session.
    pub race_saved: Option<u64>,
    /// The menu sounds so far and the last one.
    pub cues: (u32, Option<menu::cue::Cue>),
    /// What was asked of the music (for the sound).
    pub music: audio::music::Asks,
}

impl Snapshot {
    /// The snapshot of `g` after its tick; `prev` is the one the tick before left (for the cuts).
    pub fn of(g: &Game, prev: Option<&Snapshot>) -> Snapshot {
        let race = g.race.as_ref().map(|s| {
            use physics::PhysicsModel;
            let cars: Vec<CarShot> = s
                .model
                .cars()
                .iter()
                .map(|c| CarShot {
                    pose: Pose {
                        position: c.draw_position,
                        rotation: c.draw_rotation,
                    },
                    wheels: c.wheels,
                    look: c.look,
                })
                .collect();
            let key = RaceKey {
                course_stem: s.course_stem.clone(),
                car: s.car,
                draw: s.draw.clone(),
            };
            let before = prev.and_then(|p| p.race.as_ref()).filter(|p| p.key == key);
            let views = views(&g.views, s, before);
            RaceShot {
                key,
                cars,
                views,
                hud: {
                    let mut h = s.hud(&g.session.controls);
                    if let Some(p) = &mut h.pause {
                        p.notice = g.input.lost.text();
                    }
                    h
                },
                others: (1..s.racing)
                    .map(|p| PlayerShot {
                        hud: s.hud_of(&g.session.controls, p),
                        sound: SoundShot::of_player(
                            &s.camera,
                            p,
                            before.and_then(|b| b.others.get(p - 1)).map(|o| &o.sound),
                        ),
                    })
                    .collect(),
                results: s.result_lines(g.session.controls.units),
                results_hint: match s.request.mode {
                    crate::race::RaceMode::License { demo: false, .. } => Some("[square]: try again     [cross]: back to the License Center"),
                    crate::race::RaceMode::License { demo: true, .. } => Some("[square]: watch again     [cross]: back to the License Center"),
                    crate::race::RaceMode::Machine(_) => Some("[square]: run again     [cross]: back to GT Auto"),
                    _ => None,
                },
                table: s.result_table(),
                standings: s.standings(),
                progress: Progress::of(&s.model),
                sound: SoundShot::of(&s.camera, before.map(|b| &b.sound)),
                to_go: s.model.world().race.countdown.fields.0 - race::timers::COUNTDOWN_PAST_HOLD.0,
                heard: crate::heard::HeardShot::of(&s.camera, s.racing, before.map(|b| &b.heard)),
                puffs: s.fx.shot(),
                ghost: s.ghost.shot(),
            }
        });
        Snapshot {
            tick: g.clock.tick(),
            rate: g.clock.rate(),
            state: g.state,
            menu: g.menu.menu.clone(),
            dealers: g.menu.dealers.is_open().then(|| DealersShot(g.menu.dealers.clone())),
            gtauto: (matches!(g.state, GameState::Menu | GameState::PreRace) && g.menu.gtauto.is_open())
                .then(|| GtAutoShot(g.menu.gtauto.clone())),
            events: (g.state == GameState::Menu && g.menu.events.is_open())
                .then(|| EventsShot(g.menu.events.clone())),
            pre_race: (g.state == GameState::PreRace && !g.menu.gtauto.is_open())
                .then(|| g.pre.as_ref().map(|p| PreRaceShot(p.page.clone())))
                .flatten(),
            race,
            arcade: match g.state {
                GameState::Arcade => g.arcade.as_ref().map(|a| a.shot_with(&g.session.controls)),
                // Arcade Mode's page shown with the focus in the left column: the page as it was left (its first
                // page before the first visit), without the row highlight
                GameState::Menu if g.menu.layout.view_of(g.menu.menu.page) == Some(menu::layout::ARCADE_VIEW) => {
                    match &g.arcade {
                        Some(a) => {
                            let mut s = a.shot();
                            s.focus = false;
                            Some(s)
                        }
                        None => g.arcade_idle.clone(),
                    }
                }
                _ => None,
            },
            garage: (g.state == GameState::Menu
                && !g.menu.dealers.is_open()
                && !g.menu.gtauto.is_open()
                && !g.menu.events.is_open()
                && g.menu.layout.view_of(g.menu.menu.page) == Some(menu::layout::GARAGE_VIEW))
            .then(|| GarageShot(g.menu.garage.clone())),
            options: (g.state == GameState::Menu
                && !g.menu.dealers.is_open()
                && !g.menu.gtauto.is_open()
                && !g.menu.events.is_open())
            .then(|| g.menu.rows_shown())
            .flatten()
            .map(|p| OptionsShot(g.menu.rows(p).clone(), p)),
            keys: g.key_wants(),
            keyboard: {
                let c = &g.session.controls;
                // (a player who picks his car in split screen's lobby: his)
                let p = g.arcade.as_ref().filter(|a| a.picker.is_some());
                let p = p.and_then(|a| a.lobby.as_ref()?.choosing).unwrap_or(0);
                c.players[p].on_keyboard() && c.slot_of(p, g.input.pads.map(|p| p.is_some())).is_none()
            },
            host: g.host,
            top: g.top.clone(),
            saved_at: g.saved_at,
            race_saved: g.saved.as_ref().map(|s| s.tick).filter(|t| *t > 0),
            cues: g.cues,
            music: g.music.asks,
        }
    }

    /// The draw time at `alpha` after this snapshot's tick, seconds.
    pub fn draw_seconds(&self, alpha: f64) -> f64 {
        engine_core::TickClock::at(self.tick, self.rate).draw_seconds(alpha)
    }
}

/// The views of a race: the players' from their chase cameras; a cut when the race is new to the snapshots or the
/// camera's mode changed.
fn views(v: &Views, s: &crate::race::RaceSession, before: Option<&RaceShot>) -> [ViewShot; PLAYERS] {
    core::array::from_fn(|i| {
        // (the state keeps two views' switches; split screen's are on while it races)
        let active = v.players.get(i).is_some_and(|p| p.active) || (s.racing > 1 && i < s.racing);
        let camera = if i < s.racing { s.camera_of(i) } else { None };
        let was = before.and_then(|b| b.views[i].camera);
        let cut = match (camera, was) {
            (Some(c), Some(w)) => c.mode != w.mode,
            (Some(_), None) => true,
            (None, _) => false,
        };
        ViewShot {
            active,
            camera,
            cut,
        }
    })
}

/// The last two snapshots the draw side keeps.
#[derive(Clone, Debug)]
pub struct Shots {
    pub prev: Option<Snapshot>,
    pub cur: Snapshot,
}

impl Shots {
    pub fn new(cur: Snapshot) -> Shots {
        Shots { prev: None, cur }
    }

    /// A tick's snapshot in: the newest becomes the one before.
    pub fn push(&mut self, s: Snapshot) {
        self.prev = Some(std::mem::replace(&mut self.cur, s));
    }

    /// The race's views and cars as drawn at `alpha` (None: no race in the newest snapshot).
    pub fn race_at(&self, alpha: f64) -> Option<RaceFrame> {
        let cur = self.cur.race.as_ref()?;
        let prev = self
            .prev
            .as_ref()
            .filter(|p| p.tick + 1 == self.cur.tick)
            .and_then(|p| p.race.as_ref())
            .filter(|p| p.key == cur.key);
        let mut f = RaceFrame::blend(prev, cur, alpha);
        let t = self.cur.draw_seconds(alpha);
        for v in f.views.iter_mut().flatten() {
            v.time_s = t;
        }
        Some(f)
    }
}

/// The race as one display frame draws it: per view, the camera and the cars, blended (or not, at a cut).
#[derive(Clone, Debug, PartialEq)]
pub struct RaceFrame {
    pub views: [Option<ViewFrame>; PLAYERS],
}

/// One view's camera and cars in a display frame.
#[derive(Clone, Debug, PartialEq)]
pub struct ViewFrame {
    pub camera: CameraShot,
    pub cars: Vec<CarShot>,
    /// The alpha used (0 when the view is not blended: a cut, or no tick before).
    pub alpha: f64,
    pub blended: bool,
    /// The draw time, seconds (the tick and the alpha: [`Snapshot::draw_seconds`]): what render-only eases run on
    /// (S6's shade ease), so they move with the game's clock, not the display's.
    pub time_s: f64,
    /// The wheels' puffs of the newest tick (WHEELFX: each holds its last two ticks; drawn at `alpha`).
    pub puffs: std::sync::Arc<[draw::wheelfx::Puff]>,
    /// The ghost (GHOST), blended like a car unless it cut (it appeared, or its lap started again).
    pub ghost: Option<CarShot>,
}

impl RaceFrame {
    fn blend(prev: Option<&RaceShot>, cur: &RaceShot, alpha: f64) -> RaceFrame {
        let a = alpha.clamp(0.0, 1.0);
        let views = core::array::from_fn(|i| {
            let v = &cur.views[i];
            let cam = v.camera?;
            let before = prev
                .filter(|_| !v.cut)
                .and_then(|p| p.views[i].camera.map(|c| (c, &p.cars)))
                .filter(|(_, cars)| cars.len() == cur.cars.len());
            Some(match before {
                Some((pc, pcars)) => ViewFrame {
                    camera: CameraShot::blend(&pc, &cam, a),
                    cars: pcars.iter().zip(&cur.cars).map(|(p, c)| blend_car(p, c, a)).collect(),
                    alpha: a,
                    blended: true,
                    time_s: 0.0,
                    puffs: cur.puffs.clone(),
                    ghost: cur.ghost.map(|g| match prev.and_then(|p| p.ghost).filter(|_| !g.cut) {
                        Some(pg) => blend_car(&pg.car, &g.car, a),
                        None => g.car,
                    }),
                },
                None => ViewFrame {
                    camera: cam,
                    cars: cur.cars.clone(),
                    alpha: 0.0,
                    blended: false,
                    time_s: 0.0,
                    puffs: cur.puffs.clone(),
                    ghost: cur.ghost.map(|g| g.car),
                },
            })
        });
        RaceFrame { views }
    }
}

fn blend_car(a: &CarShot, b: &CarShot, t: f64) -> CarShot {
    if t >= 1.0 {
        return *b;
    }
    if t <= 0.0 {
        return *a;
    }
    // the rows are the car's axes: as columns, a rotation (with a scale per axis)
    let (ra, rb) = (transpose(&a.pose.rotation), transpose(&b.pose.rotation));
    CarShot {
        pose: Pose {
            position: lerp3(a.pose.position, b.pose.position, t),
            rotation: transpose(&slerp_columns(&ra, &rb, t)),
        },
        wheels: core::array::from_fn(|w| {
            let (p, q) = (a.wheels[w], b.wheels[w]);
            physics::WheelPose {
                steer: lerp(p.steer, q.steer, t),
                spin: lerp_angle(p.spin, q.spin, t),
                stroke: lerp(p.stroke, q.stroke, t),
                place: lerp3(p.place, q.place, t),
                camber: lerp(p.camber, q.camber, t),
            }
        }),
        // the shine and the shadow's pose blended; the light row, the brake lamps and the tires are the newest
        // tick's (steps, not motion)
        look: physics::CarLook {
            shine: lerp(a.look.shine, b.look.shine, t),
            shadow_position: lerp3(a.look.shadow_position, b.look.shadow_position, t),
            shadow_rotation: transpose(&slerp_columns(
                &transpose(&a.look.shadow_rotation),
                &transpose(&b.look.shadow_rotation),
                t,
            )),
            ..b.look
        },
    }
}

#[cfg(test)]
mod tests;
