//! The other cars of a race: GT2's rules, in real units, for how a car is heard from a camera, with each car's own
//! recordings where GT2 has one engine for all.
//!
//! * Level by distance: an opponent `6 / (m + 1)`, at most full (within 5 m), silent past 95 m. In a replay every
//!   car has the players' scale, `32 / (m + 1)`.
//! * Pan: equal power, from how far the car is to the camera's right.
//! * Doppler: `(c + the camera's speed toward the car) / (c + the car's speed away)`, GT2's c (170 m/s: half of the
//!   real one); none while the camera is faster than half of c.
//! * Mix: the intake at a half, the exhaust full, the turbo whine at 0.3; an opponent's engine times 0.8.
//! * Order: by distance. The [`NEAR`] nearest cars play both engine layers, their blow-off, road and wind, the others the exhaust
//!   alone (as every GT2 opponent does). Car `k` plays on player `k`'s voices ([`split::voice`]): a car is a player's
//!   or the field's, never both.
//!
//! In split screen a car is heard at the level of the view it is nearest to, from the middle and with no Doppler
//! effect: the players share the speakers, and left and right, near and gone are another thing for each.

use std::path::{Path, PathBuf};

use engine_audio::Command;
use ovol::io::Ovol;
use ovol::models::records::engine_sound::{self, BankRole, BankSource, EngineBank};

use crate::CarInput;
use crate::bank::{self, CarBanks, Shelf};
use crate::disc::{self, Part};
use crate::effects;
use crate::engine::{At, EnginePlayer};
use crate::split;
use crate::tires::{Skid, View};

/// How many cars have voices: GT2's grid.
pub const CARS: usize = 6;
/// How many cars play both engine layers.
pub const NEAR: usize = 3;

/// The distance scales (`800140A4`: 0x18000 and 0x80000 of a full 0x4000).
const OPPONENT_SCALE: f64 = 6.0;
const PLAYER_SCALE: f64 = 32.0;
/// An opponent below this level is not heard (0x400 of 0x4000).
const CUT: f64 = 1.0 / 16.0;
/// GT2's speed of sound in its races, m/s (ctx+0x5D2C: 371,370 / 65536 m a frame, 30 frames a second).
pub const SOUND_SPEED: f64 = 371_370.0 / 65_536.0 * 30.0;
/// The mix of a car the view does not ride on (`800146D8`: 0x2000, 0x4000, 0x1333 of 0x4000), and an opponent's engine.
const ENGINE: f32 = 0.5;
const EXHAUST: f32 = 1.0;
const WHINE: f32 = 0x1333 as f32 / 16384.0;
const OPPONENT: f32 = 0.8;
/// The share of its full level a car gains a tick when it comes into range, and an intake when its car comes near.
const EASE: f32 = 1.0 / 8.0;

/// One car's sound inputs after a tick.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FieldCar {
    /// The engine, the blow-off, the whine, the wheels' slides (the other tire sounds, `inside` and `paused` are not read).
    pub engine: CarInput,
    /// A player's car (a replay's).
    pub player: bool,
    /// The tarmac, kerb and dirt loops' levels, 0..1 and more (x 3 and capped here), and pitch scales.
    pub loops: [(f32, f32); 3],
    /// Where it is, m, and its speed, m/s.
    pub place: [f64; 3],
    pub velocity: [f64; 3],
}

/// A view's camera as a listener: the eye, m, the direction of its right, its speed, m/s.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ear {
    pub place: [f64; 3],
    pub right: [f64; 3],
    pub velocity: [f64; 3],
}

/// How a car is heard.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Heard {
    /// GT2's distance (the longest side, half the middle one, a quarter of the shortest), m.
    pub distance: f64,
    /// 0..1.
    pub level: f64,
    /// -1 left, 1 right.
    pub pan: f64,
    /// The pitch ratio.
    pub doppler: f64,
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Car at `place` with `velocity` as `ear` hears it.
pub fn hear(ear: &Ear, place: [f64; 3], velocity: [f64; 3], player: bool, replay: bool) -> Heard {
    let off: [f64; 3] = core::array::from_fn(|i| place[i] - ear.place[i]);
    let mut sides = off.map(f64::abs);
    sides.sort_by(f64::total_cmp);
    let distance = sides[2] + sides[1] / 2.0 + sides[0] / 4.0;
    let scale = if player || replay { PLAYER_SCALE } else { OPPONENT_SCALE };
    let level = (scale / (distance + 1.0)).min(1.0);
    let level = if !player && level < CUT { 0.0 } else { level };
    let length = dot(off, off).sqrt();
    let u = if length > 0.0 { off.map(|c| c / length) } else { [0.0; 3] };
    let doppler = if dot(ear.velocity, ear.velocity).sqrt() < SOUND_SPEED / 2.0 {
        let away = (SOUND_SPEED + dot(velocity, u)).max(SOUND_SPEED / 4.0);
        // (a car put somewhere else has no real speed)
        ((SOUND_SPEED + dot(ear.velocity, u)) / away).clamp(0.5, 2.0)
    } else {
        1.0
    };
    Heard { distance, level, pan: dot(u, ear.right).clamp(-1.0, 1.0), doppler }
}

/// The pan's equal-power levels (left, right).
pub fn pan_levels(pan: f64) -> [f32; 2] {
    let a = (pan.clamp(-1.0, 1.0) + 1.0) / 2.0 * std::f64::consts::FRAC_PI_2;
    [a.cos() as f32, a.sin() as f32]
}

/// A car as all the views hear it: one view's own ear, or split screen's nearest ([module docs](self)).
pub fn hear_all(ears: &[Ear], c: &FieldCar, replay: bool) -> Option<Heard> {
    let all = ears.iter().map(|e| hear(e, c.place, c.velocity, c.player, replay));
    let h = all.min_by(|a, b| a.distance.total_cmp(&b.distance))?;
    Some(if ears.len() > 1 { Heard { pan: 0.0, doppler: 1.0, ..h } } else { h })
}

/// Loads the sounds of a race's cars (on a thread of the caller's).
#[derive(Default)]
pub struct Loader {
    shelf: Shelf,
    /// The installs, for the generic engines of the first GT2 among them.
    roots: Vec<PathBuf>,
    /// Those engines, read once: without a turbo, with one (Some(None): no GT2 install).
    generic: [Option<Option<CarBanks>>; 2],
}

impl Loader {
    /// `shelf`: the race's, so a set two cars have is read once.
    pub fn new(shelf: Shelf, roots: Vec<PathBuf>) -> Loader {
        Loader { shelf, roots, generic: [None, None] }
    }

    /// Car `id`'s sounds from the install at `root`. A car with no set of its own has GT2's engine for opponents, the
    /// one for a `turbo` or the other, from the GT2 install (Ok(None): there is none, and the car is silent).
    pub fn load(&mut self, root: &Path, id: &str, variant: u8, turbo: bool) -> Result<Option<CarBanks>, String> {
        if let Some(b) = self.shelf.load(root, id, variant)? {
            return Ok(Some(b));
        }
        let Some(b) = self.generic(turbo)? else { return Ok(None) };
        if self.shelf.loops(root)?.is_some() {
            return Ok(Some(b));
        }
        // (another title's car has the engine alone, with its title's own effects)
        let mut b = CarBanks { blow_off: None, squeal: None, skid: Skid::Still, loops: None, ..b };
        self.shelf.tires(root)?.onto(&mut b);
        Ok(Some(b))
    }

    /// GT2's engine for every opponent, `ene_n` or with a turbo `ene_t`: one layer.
    fn generic(&mut self, turbo: bool) -> Result<Option<CarBanks>, String> {
        if let Some(b) = &self.generic[usize::from(turbo)] {
            return Ok(b.clone());
        }
        let name = if turbo { "engine/ene_t.es" } else { "engine/ene_n.es" };
        let mut found = None;
        for root in &self.roots {
            // (a title that is not installed is no error here)
            let Ok(o) = Ovol::shared(root) else { continue };
            let Some((source, bytes)) = disc::stored(&o, Part::Gt2("engine"), name)? else { continue };
            let (data, layers) = engine_sound::from_engn(&bytes).map_err(|e| format!("{name}: {e}"))?;
            let role = BankRole::Normal0;
            let bank = EngineBank { role, source: BankSource { data, ..source }, layers };
            let (blow_off, squeal) = effects::blow_off_and_squeal(&o)?.unzip();
            let exhaust = Some(bank::decode(&o, &bank)?);
            found = Some(CarBanks {
                id: name.into(),
                boost_db: bank::boost_db(None, exhaust.as_ref()),
                engine: None,
                exhaust,
                exhaust_role: Some(role),
                blow_off,
                squeal,
                skid: Skid::Still,
                loops: self.shelf.loops(root)?,
                own: None,
                crash: None,
                loops_error: None,
            });
            break;
        }
        self.generic[usize::from(turbo)] = Some(found.clone());
        Ok(found)
    }

    /// The bytes of the samples loaded, and how many sets they are.
    pub fn size(&self) -> (usize, usize) {
        let (sets, bytes) = self.shelf.size();
        let generic: Vec<_> = self.generic.iter().flatten().flatten().collect();
        (sets + generic.len(), bytes + generic.iter().map(|b| b.bytes()).sum::<usize>())
    }
}

/// One car's voices.
#[derive(Default)]
struct Slot {
    sounds: Option<EnginePlayer>,
    /// How far it came into range, and near.
    here: f32,
    near: f32,
}

/// The cars of a race that are not the players' own.
#[derive(Default)]
pub struct Field {
    slots: [Slot; CARS],
}

impl Field {
    /// Car `k` (its number in the race) plays `sounds`.
    pub fn set(&mut self, k: usize, sounds: CarBanks) {
        if let Some(s) = self.slots.get_mut(k) {
            *s = Slot { sounds: Some(EnginePlayer::new(sounds)), ..Slot::default() };
        }
    }

    /// Every car gone, and what stops its voices.
    pub fn clear(&mut self) -> Vec<Command> {
        let cs = self.frame(&[], &[], false, 1.0);
        *self = Field::default();
        cs
    }

    /// One tick: the race's cars by number (None: not heard as one of the field), the views' ears, GT2's replay rules or a
    /// race's, and the level of the whole field. Nothing in `cars`: every voice stops (a pause).
    pub fn frame(&mut self, cars: &[Option<FieldCar>], ears: &[Ear], replay: bool, level: f32) -> Vec<Command> {
        let heard: [Option<(FieldCar, Heard)>; CARS] = core::array::from_fn(|k| {
            let c = cars.get(k).copied().flatten().filter(|_| self.slots[k].sounds.is_some())?;
            hear_all(ears, &c, replay).filter(|h| h.level > 0.0).map(|h| (c, h))
        });
        let mut order: Vec<usize> = (0..CARS).filter(|&k| heard[k].is_some()).collect();
        let distance = |k: usize| heard[k].map_or(f64::MAX, |h| h.1.distance);
        order.sort_by(|&a, &b| distance(a).total_cmp(&distance(b)));
        let mut out = Vec::new();
        for (k, (slot, h)) in self.slots.iter_mut().zip(heard).enumerate() {
            let near = order.iter().take(NEAR).any(|&o| o == k);
            let mut cs = slot.frame(h.as_ref(), near, replay, level);
            split::onto(&mut cs, |v| split::voice(v, k));
            out.extend(cs);
        }
        out
    }
}

impl Slot {
    fn frame(&mut self, heard: Option<&(FieldCar, Heard)>, near: bool, replay: bool, level: f32) -> Vec<Command> {
        let Some(engine) = &mut self.sounds else { return Vec::new() };
        let Some((c, h)) = heard else {
            (self.here, self.near) = (0.0, 0.0);
            return engine.frame(None);
        };
        let to = |from: f32, on: bool| if on { (from + EASE).min(1.0) } else { (from - EASE).max(0.0) };
        // (a car heard for the first time that is near already has its intake from the start)
        self.near = if self.here == 0.0 { f32::from(u8::from(near)) } else { to(self.near, near) };
        self.here = to(self.here, true);
        let gain = pan_levels(h.pan).map(|p| p * h.level as f32 * self.here * level);
        let own = if c.player { 1.0 } else { OPPONENT };
        let view = if replay { View::Outside } else { View::Other };
        // (with one bank only, that one is the car's one layer)
        let intake = if engine.banks().exhaust.is_some() { self.near } else { 1.0 };
        let at = At { gain, pitch: h.doppler as f32, mix: [ENGINE * own * intake, EXHAUST * own, WHINE], view };
        let triple = if replay || c.player { 3.0 } else { 1.0 };
        let tire = |k: usize| (c.loops[k].0 * triple).clamp(0.0, 1.0);
        let input = CarInput {
            paused: false,
            squeal: tire(0),
            kerb: (tire(1), c.loops[1].1),
            dirt: (tire(2), c.loops[2].1),
            blow_off: c.engine.blow_off.filter(|_| near || c.player),
            rush: c.engine.rush.filter(|_| near || c.player),
            ..c.engine
        };
        engine.frame_at(Some(&input), &at)
    }
}

#[cfg(test)]
mod tests;
