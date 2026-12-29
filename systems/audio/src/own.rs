//! GT3's and GT4's own race effects besides the squeal, read from the bank the squeal comes from
//! ([`crate::tires`]). The names are the titles' own (their `GTSE` tables); both have the same ones. The rules and the
//! numbers marked as a title's are those titles' own; the code is the game's.
//!
//! * The turbo: `b_off` alone; `turbine`, the whine, is not read. The titles play it from the inside
//!   view alone and far under the engine, so its level here is the game's own: [`blow_off_level`].

//! * The tires off the tarmac: each wheel plays what is under it, `rumble` on a curb, `off_skill` on grass, gravel and
//!   sand, `off_roadnoiz` on dirt ([`Own::wheel`]), at its title's volume and pitch by how it rolls and slides. GT4 has
//!   recordings of its own for pebbles, sand and two more curbs; the installed courses do not tell those from the others.
//! * The crash ([`Crash`]): `clash` against a wall, `clash2` against a car.
//! * The road's roar ([`Own::road`]): `on_road` by the rims' speeds and the tires' widths, while the wheels are on the
//!   tarmac. One voice for the car, as loud as its four wheels' together (each has its own in the titles).
//! * The wind ([`Own::wind`]): an engine's bank whose rpm is made from the speed, and in the inside view also the rush in
//!   the cabin, `in_car` ([`Own::cabin`]). Both go by the drag coefficient; every car has the titles' default here.

use std::path::PathBuf;

use ovol::io::Ovol;
use ovol::models::records::engine_sound::{self, BankRole, BankSource, EngineBank};

use crate::bank::{self, Bank, Effect};
use crate::disc::{Part, stored};
use crate::effects;
use crate::engine::LOOP_SFX;
use crate::{Hit, Rush};
use crate::tires::{self, PLACES, Place, RACE_BANK, RATIO, Skid, Slide, Table, VOLUME, View, curve};

/// A title's effect table and race bank, as its install keeps them.
pub(crate) struct Files {
    pub place: &'static Place,
    table: Vec<u8>,
    bank: (BankSource, Vec<u8>),
}

/// The race effects' files of install `o` (Ok(None): its title has none known here, or an install without them).
pub(crate) fn files(o: &Ovol) -> Result<Option<Files>, String> {
    for place in &PLACES {
        let part = Part::Ending(place.part);
        let (Some(table), Some(bank)) = (stored(o, part, place.table)?, stored(o, part, place.bank)?) else { continue };
        return Ok(Some(Files { place, table: table.1, bank }));
    }
    Ok(None)
}

impl Files {
    /// The code of effect `name`.
    pub fn code(&self, name: &str) -> Result<u32, String> {
        tires::code(&self.table, name)
    }

    /// File `name` of the same disc part.
    pub fn stored(&self, o: &Ovol, name: &str) -> Result<(BankSource, Vec<u8>), String> {
        stored(o, Part::Ending(self.place.part), name)?.ok_or_else(|| format!("{name}: not installed"))
    }

    /// The wind's bank.
    pub fn wind(&self, o: &Ovol) -> Result<Bank, String> {
        let name = if self.place.skid == Skid::Gt3 { "sound/rn_01.es" } else { "GT4.VOL/sound/roadnoiz.es" };
        let (source, b) = self.stored(o, name)?;
        let (data, layers) = engine_sound::from_engn(&b).map_err(|e| format!("{name}: {e}"))?;
        bank::decode(o, &EngineBank { role: BankRole::Normal0, source: BankSource { data, ..source }, layers })
    }

    /// The two tones of GT3's effect `name` (its code's bits 12 to 23 are the first, 0 to 11 the last).
    pub fn pair(&self, o: &Ovol, name: &str) -> Result<[Effect; 2], String> {
        let one = |n: u32| {
            let e = tires::tone(&self.bank.1, n as usize, self.bank.0.clone()).and_then(|e| bank::effect(o, &e));
            e.map_err(|e| format!("{}: {name}: {e}", self.place.bank))
        };
        let c = self.code(name)?;
        Ok([one(c >> 12 & 0xFFF)?, one(c & 0xFFF)?])
    }

    /// Effect `name` of the race's bank.
    pub fn effect(&self, o: &Ovol, name: &str) -> Result<Effect, String> {
        self.code(name)
            .and_then(|c| if c >> 24 == RACE_BANK { Ok(c) } else { Err(format!("{name}: in bank {}", c >> 24)) })
            .and_then(|c| (self.place.read)(&self.bank.1, c, self.bank.0.clone()))
            .and_then(|e| bank::effect(o, &e))
            .map_err(|e| format!("{}: {e}", self.place.bank))
    }
}

/// How long a loop of these takes to fall silent (the game's own: the banks' own envelopes are not modeled).
pub(crate) const RELEASE_S: f32 = 0.1;

/// The blow-off's level, 0..1, for the turbo's load when the throttle closed (1: full throttle with no boost). Both
/// titles count it from 0.8; the slope is the game's own (GT3's own is 1/13 of it in the car and 0 behind it).
pub fn blow_off_level(load: f32) -> f32 {
    const FROM: f32 = 0.8;
    const SLOPE: f32 = 0.5;
    ((load - FROM) * SLOPE).clamp(0.0, 1.0)
}

/// A crash is this much louder than by the titles' rules, up to full: the 6 dB the middle car's engine gained (the
/// game's own).
const CRASH_LIFT: f32 = 2.0;

/// A title's crash sounds (GT2's is one for both).
#[derive(Clone, Debug)]
pub struct Crash {
    pub wall: Effect,
    pub car: Effect,
    /// Whose rule they follow.
    title: Skid,
}

/// The crash of install `o`'s cars: GT3's and GT4's own, else the first GT2's among it and `roots`.
pub(crate) fn crash(o: &Ovol, roots: &[PathBuf]) -> Result<Option<Crash>, String> {
    if let Some(f) = files(o)? {
        return Ok(Some(Crash { wall: f.effect(o, "clash")?, car: f.effect(o, "clash2")?, title: f.place.skid }));
    }
    let both = |e: Effect| Crash { wall: e.clone(), car: e, title: Skid::Still };
    if let Some(e) = effects::crash(o)? {
        return Ok(Some(both(e)));
    }
    for root in roots {
        // (a title that is not installed is no error here)
        let Ok(o) = Ovol::shared(root) else { continue };
        if let Some(e) = effects::crash(&o)? {
            return Ok(Some(both(e)));
        }
    }
    Ok(None)
}

impl Crash {
    /// What hit `h` plays and its level on each side before the pan; `full`: the louder engine layer's.
    pub(crate) fn of(&self, h: &Hit, view: View, full: f32) -> (&Effect, f32) {
        let effect = if h.car { &self.car } else { &self.wall };
        // GT2's: full from an eighth of its impact's scale on (12.5 m/s into a wall), at its effects option
        let gt2 = (h.impact * 8.0).clamp(0.0, 1.0) * LOOP_SFX;
        // GT3's: full at 50,000 N s against a wall and 7,500 against a car (GT4's the same), nothing under a fifth of it;
        // the gain by the view (0.5, 0.3) x 0.6 x 32 / the distance, 5 m behind the car and 1 m in it. GT4's own gains
        // would leave every hit under the engine, so its cars have GT3's
        let s = (h.push / if h.car { 7_500.0 } else { 50_000.0 }).min(1.0);
        let s = if self.title == Skid::Still || s < 0.2 { 0.0 } else { s };
        let gain = if view == View::Inside { 5.76 } else { 1.92 };
        let own = (gain * s).min(1.0) * full;
        (effect, (gt2.max(own) * CRASH_LIFT).min(1.0) * f32::from(effect.volume.max(0)) / 16384.0)
    }
}

/// A title's own race effects.
#[derive(Clone, Debug, Default)]
pub struct Own {
    pub title: Skid,
    /// What a wheel plays on a curb, on grass, gravel and sand, and on dirt.
    pub rumble: Option<Effect>,
    pub loose: Option<Effect>,
    pub dirt: Option<Effect>,
    /// The road's roar, the rush in the cabin and the wind.
    pub road: Option<Effect>,
    pub cabin: Option<Effect>,
    pub wind: Option<Bank>,
}

/// The loose ground's rows of the two titles' tables (the dirt's too): by m/s / 9 to the side, along by the slip ratio /
/// 255. They differ in what a slide along is worth.
const GT3_LOOSE: Table = Table {
    side: curve([14, 30, 118, 127], [0, 40, 232, 255], 4),
    locked: curve([12, 28, 60, 68], [0, 52, 224, 255], 2),
    spinning: curve([12, 32, 112, 128], [0, 32, 224, 255], 2),
};
const GT4_LOOSE: Table = Table {
    side: curve([14, 30, 118, 127], [0, 40, 232, 255], 4),
    locked: curve([12, 28, 60, 68], [0, 52, 224, 255], 3),
    spinning: curve([12, 32, 112, 128], [0, 32, 224, 255], 3),
};
const LOOSE_PITCH: Table = Table {
    side: curve([10, 62, 162, 255], [0, 60, 196, 203], 20),
    locked: curve([12, 20, 48, 72], [0, 52, 224, 255], 8),
    spinning: curve([12, 28, 76, 88], [0, 32, 224, 255], 8),
};

/// GT3's wheels are this much louder here than in their own game: the 6 dB its middle car's engine gains (the game's
/// own). GT4's come out as loud without. In GT4 they go to twice full, here to full, so that four wheels on dirt are
/// not louder than the engine.
const GT3_LIFT: f32 = 2.0;

/// The road's roar is this much louder here than in its own game (the game's own): the 6 dB the middle car's engine
/// gained, and for GT4, where it is the fainter, 6 more.
const GT3_ROAD: f32 = 2.0;
const GT4_ROAD: f32 = 4.0;
/// Both titles' drag coefficient of a car with none of its own.
const DRAG: f32 = 0.35;
/// The most the wind and the cabin's rush play at, of an engine at full throttle (before their recordings' levels, which
/// are 15 to 20 dB under full scale; the game's own: GT4's go past any engine at 250 km/h).
const WIND_MOST: f32 = 1.5;
/// GT4's exhaust at full throttle by the view, as its gains add up: its wind is measured against it.
const GT4_FULL: [f32; 4] = [1.22, 1.31, 0.79, 2.81];
const KMH: f32 = 1.0 / 3.6;

/// Linear from `a` to `b` (speed, value), flat past both.
fn ramp(v: f32, a: (f32, f32), b: (f32, f32)) -> f32 {
    a.1 + (b.1 - a.1) * ((v - a.0) / (b.0 - a.0)).clamp(0.0, 1.0)
}

/// How much of full speed (50 m/s) a wheel goes: both titles' ramp.
fn speed(s: &Slide) -> f32 {
    (0.02 * s.hub).min(1.0)
}

/// A wheel's volume on a curb, 0..0.5: by its rim's speed and its load (both titles).
fn curb_volume(s: &Slide) -> f32 {
    ((s.rim - 1.389) * 0.144).clamp(0.0, 1.0) * (s.load / 2450.0 - 0.25).clamp(0.0, 1.0) * 0.5
}

fn loose_volume(table: &Table, s: &Slide) -> f32 {
    const FROM: f32 = 1.0 / 180.0;
    let m = table.of(s.side, s.ratio, RATIO) + (speed(s) - FROM).max(0.0) * 0.5455;
    if m > 0.0 { m + 0.07 } else { 0.0 }
}

fn loose_pitch(s: &Slide) -> f32 {
    const FROM: f32 = 1.0 / 18.0;
    0.5 + LOOSE_PITCH.of(s.side, s.ratio, RATIO) + (speed(s) - FROM).max(0.0) * 0.2
}

/// What a wheel plays: which of its sounds, the recording, its level on each side straight ahead (1: an engine at full
/// throttle) and its pitch.
pub(crate) struct Wheel<'a> {
    pub kind: u8,
    pub effect: &'a Effect,
    pub level: f32,
    pub pitch: f32,
}

fn by(view: View, gains: [f32; 4]) -> f32 {
    match view {
        View::Behind => gains[0],
        View::Inside => gains[1],
        View::Other => gains[2],
        View::Outside => gains[3],
    }
}

impl Own {
    /// The road's roar under the wheels `slides`: its level on each side and its pitch.
    pub(crate) fn road(&self, slides: &[Slide; 4], r: &Rush, view: View) -> (f32, f32) {
        let gt3 = self.title == Skid::Gt3;
        let (mut power, mut pitch, mut n) = (0.0, 0.0, 0.0);
        for (w, s) in slides.iter().enumerate().filter(|(_, s)| s.down && s.surface == 0) {
            let width = ramp(r.tire_width[w / 2], (0.135, 0.5), (0.355, 1.0));
            let v = (s.rim / 100.0).powi(2) * width;
            power += if gt3 { (2.55 * v).min(0.3) } else { v.min(1.0) }.powi(2);
            let full = if gt3 { 150.0 * KMH } else { 250.0 * KMH };
            pitch += ramp(s.rim, (30.0 * KMH, 0.5), (full, 1.0));
            n += 1.0;
        }
        if n == 0.0 {
            return (0.0, 1.0);
        }
        let gain = if gt3 { by(view, [0.6, 0.9, 0.3, 0.9]) * GT3_ROAD } else { by(view, [1.0, 1.0, 0.3, 0.3]) * VOLUME * GT4_ROAD };
        ((std::f32::consts::FRAC_1_SQRT_2 * gain * power.sqrt()).min(1.0), pitch / n)
    }

    /// The wind's level and its bank's rpm.
    pub(crate) fn wind(&self, r: &Rush, view: View) -> (f32, f32) {
        let v = DRAG * r.speed * r.speed * (1.0 - r.draft);
        let (level, rpm) = if self.title == Skid::Gt3 {
            let rpm = ramp(r.speed, (10.0 * KMH, 2500.0), (450.0 * KMH, 7500.0));
            ((0.001 * v).min(0.5) * by(view, [1.4, 0.0, 0.3, 0.8]), rpm)
        } else {
            let rpm = ramp(r.speed, (120.0 * KMH, 2500.0), (650.0 * KMH, 7500.0));
            ((0.000_343 * v).min(6.0) * by(view, [5.0, 10.0, 0.5, 60.0]) / by(view, GT4_FULL), rpm)
        };
        (level.min(WIND_MOST), rpm)
    }

    /// The rush in the cabin: its level on each side and its pitch.
    pub(crate) fn cabin(&self, r: &Rush, view: View) -> (f32, f32) {
        if view != View::Inside {
            return (0.0, 1.0);
        }
        let v = DRAG * r.speed * r.speed * (1.0 - r.draft);
        let (level, pitch) = if self.title == Skid::Gt3 {
            (0.6 * (0.004 * v).min(2.0), ramp(r.speed, (10.0 * KMH, 0.9), (320.0 * KMH, 1.5)))
        } else {
            (2.0 * (0.0028 * v).min(2.8) / GT4_FULL[1], ramp(r.speed, (10.0 * KMH, 0.6), (620.0 * KMH, 1.5)))
        };
        ((std::f32::consts::FRAC_1_SQRT_2 * level).min(WIND_MOST), pitch)
    }

    /// What a wheel off the tarmac plays (None: nothing).
    pub(crate) fn wheel(&self, s: &Slide, view: View) -> Option<Wheel<'_>> {
        let gt3 = self.title == Skid::Gt3;
        let (kind, effect, gain) = match s.surface {
            1 => (1, &self.rumble, by(view, if gt3 { [1.0, 1.4, 0.2, 0.2] } else { [4.5, 13.0, 0.2, 2.0] })),
            2..=4 => (2, &self.loose, by(view, if gt3 { [0.6, 0.8, 0.6, 0.3] } else { [2.4, 3.2, 1.6, 1.2] })),
            5 => (3, &self.dirt, by(view, if gt3 { [1.0, 1.4, 1.0, 1.0] } else { [7.0, 7.0, 7.0, 11.0] })),
            _ => return None,
        };
        let effect = effect.as_ref().filter(|_| s.down)?;
        let (volume, pitch) = if kind == 1 {
            (curb_volume(s), ramp(s.rim, (2.778, 0.5), (55.56, 4.3)))
        } else {
            (loose_volume(if gt3 { &GT3_LOOSE } else { &GT4_LOOSE }, s), loose_pitch(s))
        };
        let tone = f32::from(effect.volume.max(0)) / 16384.0;
        let level = std::f32::consts::FRAC_1_SQRT_2 * gain * volume;
        let level = (level * if gt3 { GT3_LIFT } else { VOLUME }).min(1.0) * tone;
        (level > 0.0).then_some(Wheel { kind, effect, level, pitch })
    }
}

#[cfg(test)]
mod tests;
