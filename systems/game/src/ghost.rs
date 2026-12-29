//! The session's best lap of a time trial, shown as a see-through car.
//!
//! A ghost is a recorded pose track ([`replay::Track`]): what the car's drawing was given at every tick of the
//! lap. Playing it runs no physics, so it shows exactly what was driven, under classic and modern physics and for
//! any title's car and course. Everything here only reads the race ([`GhostRun::step`] takes `&Physics`), and
//! nothing here is in the state's dump or its hash: with the ghost on or off the simulation is the same.
//!
//! **The one rule: the ghost runs on the lap clock.** A lap is what the race's lap table times: it begins when the
//! lap's clock begins and ends at the line that gives it its time. The ghost is the fastest valid lap driven this
//! session on this course with this car under this physics model, and while the player drives a lap the ghost is
//! where that lap's car was at the same lap time. From that:
//!
//! * *Line to line.* A time trial starts as GT2's does, rolling: the clock stands until the car first crosses
//!   the line and runs from there, so every lap, the first too, goes from the line to the line. A lap is recorded
//!   with the sample before its start and the one after its end, time zero at the crossing between samples (the
//!   first lap's at the last sample before the clock ran: GT2's clock gives no fraction there). A lap that is the
//!   new best is the ghost from the tick it ends, so the ghost starts its lap at the line in step with the player.
//! * *Standing first laps* (a race whose clock runs from the green light; no time trial is one today): the lap's
//!   clock runs from the start, so such a lap is recorded from the grid, and its ghost starts there, standing,
//!   when the player's lap clock starts. It is the same comparison the two lap times make. The ghost's time is
//!   always the lap table's time.
//! * *Point-to-point courses*: the run from the clock's start to the finish line is the lap.
//! * *Invalid laps* (GT2's lap penalty: a hard hit, a course cut): recorded like any lap, never a ghost (the lap
//!   table gives them no time). The ghost shown stays.
//! * *Resets* (the pause menu's Restart, the physics switch, quitting): the lap being recorded is dropped; the
//!   ghost shows again when the new drive's lap clock starts. A ghost from one physics model is never shown under
//!   the other.
//! * *The pause menu*: the lap clock stands still, so the ghost stands still and nothing is recorded.
//! * *After its lap time* the ghost has finished its lap: it is not shown until the player's next lap starts.
//! * *Before the lap clock runs* (the roll to the first line) and after the race's finish: no ghost.
//!
//! [`Ghosts`] holds them, in the game, keyed as the save's `BEST` laps are plus the physics model. They are kept
//! between sessions in their own file beside the save ([`chunk`]).

pub mod chunk;

use std::collections::BTreeMap;
use std::sync::Arc;

use race::resources::DrivePhase;
use replay::{CarFrame, Rate, Track, WheelFrame};

use crate::snapshot::{CarShot, Pose};

/// One sample a tick.
pub const RATE: Rate = Rate {
    num: classic_core::units::TICK_HZ as u32,
    den: 1,
};
/// The race clock's units a tick ([`race::resources::RaceClock`]).
const TICK_UNITS: u32 = classic_core::units::U_PER_TICK as u32;
/// The longest lap recorded: 20 minutes of samples. A longer lap is no ghost.
pub const MAX_LAP_SAMPLES: usize = 20 * 60 * classic_core::units::TICK_HZ as usize;

/// Which laps a ghost is the best of: the course and the car by content ID (as the save's `BEST` chunk keys best
/// laps), and the physics model.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct GhostKey {
    pub course: String,
    pub car: String,
    pub modern: bool,
}

/// A lap kept as a ghost.
#[derive(Clone, Debug, PartialEq)]
pub struct Ghost {
    /// The lap's time, ms (the lap table's).
    pub lap_ms: u32,
    /// The lap's sector times, ms from the lap's start (the lap table's splits; None: no such sector, or not timed).
    pub splits: [Option<u32>; 3],
    /// The poses: time zero is the lap's start.
    pub track: Track,
}

/// What the Ghost chip shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GhostShow {
    Off,
    #[default]
    BestLap,
}

impl GhostShow {
    pub fn label(self) -> &'static str {
        match self {
            GhostShow::Off => "Off",
            GhostShow::BestLap => "Best lap",
        }
    }

    /// The script's word (`arcade ghost off|best`).
    pub fn parse(w: &str) -> Option<GhostShow> {
        match w {
            "off" => Some(GhostShow::Off),
            "best" => Some(GhostShow::BestLap),
            _ => None,
        }
    }

    pub fn next(self) -> GhostShow {
        match self {
            GhostShow::Off => GhostShow::BestLap,
            GhostShow::BestLap => GhostShow::Off,
        }
    }
}

/// The session's ghosts and the Ghost chip's setting. Not part of the state's dump.
#[derive(Clone, Debug, Default)]
pub struct Ghosts {
    pub show: GhostShow,
    kept: BTreeMap<GhostKey, (u64, Arc<Ghost>)>,
    /// Counts up at every ghost kept or shown: the larger a ghost's stamp, the later it was used.
    stamp: u64,
}

/// The ghosts as an event hands them to the writer (sharing the tracks; the writer thread makes the bytes) and as
/// the session starts with them.
#[derive(Clone, Default)]
pub struct KeptGhosts(pub Ghosts);

impl PartialEq for KeptGhosts {
    fn eq(&self, o: &KeptGhosts) -> bool {
        let (a, b) = (self.0.by_use(), o.0.by_use());
        a.len() == b.len() && a.iter().zip(&b).all(|(a, b)| a.0 == b.0 && Arc::ptr_eq(a.1, b.1))
    }
}

impl std::fmt::Debug for KeptGhosts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "KeptGhosts({})", self.0.len())
    }
}

impl Ghosts {
    pub fn len(&self) -> usize {
        self.kept.len()
    }

    pub fn is_empty(&self) -> bool {
        self.kept.is_empty()
    }

    /// The ghost for `key`, marked as used now.
    pub fn take(&mut self, key: &GhostKey) -> Option<Arc<Ghost>> {
        self.stamp += 1;
        let e = self.kept.get_mut(key)?;
        e.0 = self.stamp;
        Some(e.1.clone())
    }

    pub fn get(&self, key: &GhostKey) -> Option<&Arc<Ghost>> {
        self.kept.get(key).map(|e| &e.1)
    }

    /// `g` kept for `key` when it is faster than the one kept (true: kept).
    pub fn keep(&mut self, key: GhostKey, g: Arc<Ghost>) -> bool {
        if self.kept.get(&key).is_some_and(|e| e.1.lap_ms <= g.lap_ms) {
            return false;
        }
        self.stamp += 1;
        self.kept.insert(key, (self.stamp, g));
        true
    }

    /// At most `limit` ghosts: the ones used longest ago go first.
    pub fn trim(&mut self, limit: usize) {
        while self.kept.len() > limit {
            let Some(oldest) = self.kept.iter().min_by_key(|(_, e)| e.0).map(|(k, _)| k.clone()) else {
                return;
            };
            self.kept.remove(&oldest);
        }
    }

    /// The ghosts, the last used first.
    pub fn by_use(&self) -> Vec<(&GhostKey, &Arc<Ghost>)> {
        let mut v: Vec<_> = self.kept.iter().collect();
        v.sort_by(|a, b| b.1.0.cmp(&a.1.0));
        v.into_iter().map(|(k, e)| (k, &e.1)).collect()
    }
}

/// The ghost in a snapshot: the car as the drawing takes it, and whether it may be blended with the tick before.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GhostShot {
    pub car: CarShot,
    /// Not blended with the snapshot before: the ghost appeared, started its lap again or is another lap.
    pub cut: bool,
}

/// What the race looked like at the last tick stepped.
#[derive(Clone, Copy, Debug)]
struct Seen {
    clock: u32,
    line: u32,
    frame: CarFrame,
}

/// The lap being recorded.
#[derive(Clone, Debug)]
struct Lap {
    /// The line time the lap's clock started at, ms.
    line: u32,
    track: Track,
    /// Something made the lap no ghost: a tick the clock did not move a tick's worth in, or too many samples.
    broken: bool,
}

/// A race's ghost: the one shown and the lap being recorded. Render only: it reads the race and is not in its dump.
#[derive(Clone, Debug, Default)]
pub struct GhostRun {
    /// None: this race keeps no ghosts (not a time trial, or no content IDs to key them by).
    key: Option<GhostKey>,
    show: GhostShow,
    best: Option<Arc<Ghost>>,
    /// `best` is new since [`GhostRun::take_new`].
    new: bool,
    lap: Option<Lap>,
    seen: Option<Seen>,
    shot: Option<GhostShot>,
    /// What the last tick showed: the ghost (by address), its lap time and the track's stretch.
    last: Option<(usize, f64, u32)>,
    /// Laps that ended here, for the log: (ms, valid, new best).
    pub laps: Vec<(u32, bool, bool)>,
    /// Ticks a ghost was shown in (for the tests).
    pub shown: u32,
}

/// A car's draw inputs as a track sample.
pub fn frame_of(c: &physics::CarState) -> CarFrame {
    CarFrame {
        position: c.draw_position,
        rotation: c.draw_rotation,
        wheels: c.wheels.map(|w| WheelFrame {
            steer: w.steer,
            spin: w.spin,
            place: w.place,
            camber: w.camber,
        }),
        light_row: c.look.light_row,
        braking: c.look.braking,
        shine: c.look.shine,
    }
}

/// A track sample as the drawing takes a car (the stroke is not kept: the wheel's place carries it; the shadow's
/// own pose is the body's: the shared car shadow stands on the wheels).
pub fn car_shot(f: &CarFrame, tires: &[[f32; 3]; 2]) -> CarShot {
    CarShot {
        pose: Pose {
            position: f.position,
            rotation: f.rotation,
        },
        wheels: f.wheels.map(|w| physics::WheelPose {
            steer: w.steer,
            spin: w.spin,
            stroke: 0.0,
            place: w.place,
            camber: w.camber,
        }),
        look: physics::CarLook {
            light_row: f.light_row,
            braking: f.braking,
            shine: f.shine,
            shadow_position: f.position,
            shadow_rotation: f.rotation,
            tires: tires.map(|t| physics::TireSize {
                radius: f64::from(t[0]),
                width: f64::from(t[1]),
                sidewall: f64::from(t[2]),
            }),
        },
    }
}

impl GhostRun {
    /// A time trial's ghost: `best` is the session's ghost for `key` (None: none yet).
    pub fn new(key: GhostKey, show: GhostShow, best: Option<Arc<Ghost>>) -> GhostRun {
        GhostRun {
            key: Some(key),
            show,
            best,
            ..GhostRun::default()
        }
    }

    /// The Ghost setting changed during the race (the script's `arcade ghost`): it holds from the next tick.
    pub fn set_show(&mut self, show: GhostShow) {
        self.show = show;
    }

    pub fn key(&self) -> Option<&GhostKey> {
        self.key.as_ref()
    }

    /// The ghost shown this tick.
    pub fn shot(&self) -> Option<GhostShot> {
        self.shot
    }

    /// The ghost this race plays.
    pub fn best(&self) -> Option<&Arc<Ghost>> {
        self.best.as_ref()
    }

    /// A best lap driven since the last call, for the session's store.
    pub fn take_new(&mut self) -> Option<(GhostKey, Arc<Ghost>)> {
        if !std::mem::take(&mut self.new) {
            return None;
        }
        Some((self.key.clone()?, self.best.clone()?))
    }

    /// One tick of the race went by (not called while the race is paused): records the player's car and places
    /// the ghost. Reads the race only.
    pub fn step(&mut self, model: &physics::Physics) {
        use physics::PhysicsModel;
        if self.key.is_none() {
            return;
        }
        let w = model.world();
        let (Some(lap), Some(car)) = (w.cars.laps.rows.first(), model.cars().first().copied()) else {
            return;
        };
        let entry = w.race.result.lap_tables.first().and_then(|t| t.entries.last());
        self.advance(&Tick {
            clock: w.race.clock.units.0,
            line: lap.line_time.0,
            frame: frame_of(&car),
            tires: car
                .look
                .tires
                .map(|t| [t.radius as f32, t.width as f32, t.sidewall as f32]),
            racing: w.race.phase == DrivePhase::Racing,
            finishing: w.race.phase == DrivePhase::Finishing,
            last_lap: entry.map(|e| (e.time.map(|t| t.0), e.splits.map(|s| s.map(|t| t.0)))),
        });
    }

    /// [`GhostRun::step`] on what a tick left.
    pub fn advance(&mut self, t: &Tick) {
        if self.key.is_none() {
            return;
        }
        let now = Seen {
            clock: t.clock,
            line: t.line,
            frame: t.frame,
        };
        let before = self.seen.replace(now);
        // the lap being recorded takes this tick's sample
        if let Some(l) = self.lap.as_mut() {
            let ticked = before.is_some_and(|b| now.clock.wrapping_sub(b.clock) == TICK_UNITS);
            if !ticked || l.track.len() >= MAX_LAP_SAMPLES || !l.track.push(&now.frame) {
                l.broken = true;
            }
        }
        // a timed line: the lap ends (its last sample is this tick's, just past the line)
        let line_moved = before.is_some_and(|b| b.line != now.line);
        if line_moved && let Some(l) = self.lap.take() {
            let ms = now.line.wrapping_sub(l.line);
            // the lap table's own time for it (None there: a penalized lap), and its poses reach the line
            let timed = t.last_lap.is_some_and(|(time, _)| time == Some(ms));
            let whole = l.track.end().is_some_and(|e| e + 1e-6 >= f64::from(ms) / 1000.0);
            // (a lap may end on the tick the race finishes: a point-to-point run's line is its finish)
            let valid = timed && whole && !l.broken && (t.racing || t.finishing);
            let best = valid && self.best.as_ref().is_none_or(|b| ms < b.lap_ms);
            if best {
                self.best = Some(Arc::new(Ghost {
                    lap_ms: ms,
                    splits: t.last_lap.map_or([None; 3], |(_, s)| s),
                    track: l.track,
                }));
                self.new = true;
            }
            self.laps.push((ms, valid, best));
        }
        // the lap clock starts: at the clock's first tick, or at a timed line
        let clock_started = before.is_some_and(|b| b.clock == 0 && now.clock > 0);
        if !t.racing {
            self.lap = None;
        } else if (line_moved || clock_started)
            && let Some(b) = before
        {
            // the sample before the start and this one, the lap's time zero between them
            let mut track = Track::new(RATE, t.tires);
            track.push(&b.frame);
            track.push(&now.frame);
            let into = (f64::from(now.clock) - 3.0 * f64::from(now.line)) / f64::from(TICK_UNITS);
            track.set_origin(1.0 - into.clamp(0.0, 1.0));
            self.lap = Some(Lap {
                line: now.line,
                track,
                // (the clock's first tick may be a part of one: the line was crossed inside it)
                broken: !clock_started && now.clock.wrapping_sub(b.clock) != TICK_UNITS,
            });
        }
        // the ghost at the player's lap time
        self.shot = None;
        let mut last = None;
        if self.show == GhostShow::BestLap
            && t.racing
            && now.clock > 0
            && let Some(g) = &self.best
        {
            let ms = f64::from(now.clock) / 3.0 - f64::from(now.line);
            if ms <= f64::from(g.lap_ms)
                && let Some(at) = g.track.at(ms / 1000.0)
            {
                let id = Arc::as_ptr(g) as usize;
                let cut = !self
                    .last
                    .is_some_and(|(was, t, seg)| was == id && t < ms && seg == at.segment);
                self.shot = Some(GhostShot {
                    car: car_shot(&at.frame, &g.track.tires),
                    cut,
                });
                last = Some((id, ms, at.segment));
                self.shown += 1;
            }
        }
        self.last = last;
    }
}

/// What a tick of the race left, as the ghost reads it.
#[derive(Clone, Copy, Debug)]
pub struct Tick {
    /// The race clock, 1/3000 s.
    pub clock: u32,
    /// The player's last line time, ms (the lap clock's zero).
    pub line: u32,
    /// The player's car as drawn, and its tires (front, rear: radius, width, sidewall).
    pub frame: CarFrame,
    pub tires: [[f32; 3]; 2],
    /// The race is on (not held, not past its finish); `finishing`: the player finished.
    pub racing: bool,
    pub finishing: bool,
    /// The lap table's newest lap: its time (None: penalized) and its sector times, ms.
    pub last_lap: Option<(Option<u32>, [Option<u32>; 3])>,
}

/// GT2's ghost display rule (ovl0 `800140A4` for a car of driver kind 1): the save's
/// ghost display option decides when the ghost is drawn in its see-through look. GT2's new-game value is
/// [`GhostDisplay::Always`]; the others draw the ghost as an ordinary car beyond a distance from the camera.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GhostDisplay {
    /// GT2's option 1 (and 0 in a race): the see-through look at every distance.
    #[default]
    Always,
    /// GT2's option 2: see-through within 3 m of the camera (octagonal distance `<= 0x2FFFF`), an ordinary car past it.
    Near3,
    /// GT2's option 3: within 5 m (`<= 0x4FFFF`).
    Near5,
}

impl GhostDisplay {
    /// The rule in use: GT2's new-game value; `GTL_GHOST_DISPLAY=2|3` (a measuring aid, not a setting) takes GT2's
    /// other options.
    pub fn current() -> GhostDisplay {
        static V: std::sync::OnceLock<GhostDisplay> = std::sync::OnceLock::new();
        *V.get_or_init(|| match std::env::var("GTL_GHOST_DISPLAY").as_deref() {
            Ok("2") => GhostDisplay::Near3,
            Ok("3") => GhostDisplay::Near5,
            _ => GhostDisplay::Always,
        })
    }

    /// Whether a ghost at `car` seen from `eye` (meters) is drawn see-through.
    pub fn see_through(self, eye: [f64; 3], car: [f64; 3]) -> bool {
        let limit = match self {
            GhostDisplay::Always => return true,
            GhostDisplay::Near3 => 0x2FFFF,
            GhostDisplay::Near5 => 0x4FFFF,
        };
        octagonal(core::array::from_fn(|a| car[a] - eye[a])) <= limit
    }
}

/// GT2's octagonal distance of an offset in meters, in its 1/65536 m units: the largest axis, half the middle one
/// and a quarter of the smallest.
fn octagonal(d: [f64; 3]) -> i64 {
    let mut v = d.map(|x| (x.abs() * 65536.0).min(1e15) as i64);
    v.sort_unstable_by(|a, b| b.cmp(a));
    v[0] + (v[1] >> 1) + (v[2] >> 2)
}

#[cfg(test)]
mod tests;
