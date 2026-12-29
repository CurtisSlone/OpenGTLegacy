//! The player's engine from its recordings ("Engine
//! pitch", "Engine crossfade volume", "Engine layer volumes"), GT2's rules in real units:
//!
//! * two layers: the engine bank at the intake level (GT2's car+0x783) and the exhaust bank at the exhaust level
//!   (car+0x784), each scaled by GT2's chase-view mix (0x2199 and 0x2B33 of 0x4000), or its inside-view mix (0x3000
//!   and 0x1800) when the camera is an inside view of the car, and the centered pan's equal-power level (11657 of
//!   16384);
//! * the layers' voices feed the reverb (GT2's engine key-ons all carry the reverb flag; [`crate::reverb`]); the
//!   blow-off and the squeal do not (their tones' flags are clear);
//! * per layer at most two recordings: the one whose range holds the rpm alone, else the two around it, crossfaded
//!   with an equal-power (sine) law, each times its own level; a recording keeps its voice as the rpm crosses;
//! * pitch `pitch x rpm / ref_rpm` (rpm at least 200), 4096 = 44.1 kHz; no Doppler (the camera rides the car).
//!
//! Each car's engine then plays louder than in its own game, a quiet one more than a loud one
//! ([`crate::bank::boost_db`]).
//!
//! GT2 limits a frame's pitch change to an octave and a level change to a quarter of full scale; the mixer's ramps
//! (a tick long) smooth both. Voices [`FIRST_VOICE`]..+4: two per layer.
//!
//! The blow-off (`800181F8` one-shot 4): once per blow-off of
//! the turbo step, on [`BLOW_OFF_VOICE`], at `strength x 4 / 16384 x pan level x the tone's level` (the options'
//! effects volume at full), at the tone's own pitch; a new one restarts it. GT2 plays it for the player's car only.
//!
//! The tarmac squeal (`800181F8` loop 1, `800784B8`): a loop on [`SQUEAL_VOICE`] at `squeal x pan level x`
//! [`LOOP_SFX`] (the squeal level is GT2's sum of the tarmac wheels' squeal bytes, from the slip; the tone's own
//! level is not applied, as in GT2's loop update), at the tone's own pitch (the player's car in the chase view has
//! no Doppler: the pitch scale is 1). Level 0 is GT2's key-off: the loop fades out over the tone's linear release
//! ([`SQUEAL_RELEASE_S`]) and starts again from the top at the next slide.
//!
//! The crash ([`crate::own::Crash`]): once per hit on [`CRASH_VOICE`], a new one restarts it; a player's car's only.
//!
//! GT3's and GT4's cars have a squeal for each wheel instead ([`SKID_VOICES`]), each at its wheel's side of the car, with
//! its title's own volume and pitch by how the wheel slides ([`crate::tires::Skid`]). Off the tarmac the same voice plays
//! what is under the wheel ([`crate::own`]).
//!
//! The turbo whine, the kerb and the dirt ([`LOOP_VOICES`]; `800181F8` loops 0, 2 and 3) are loops as the squeal is:
//! the whine at the turbo byte times its mix ([`view_mix`]), its pitch by the boost, the other two at the sums of
//! their wheels, their pitches by the wheels' pitch bytes.

use engine_audio::{Command, Source};

use crate::CarInput;
use crate::bank::{Bank, CarBanks, PITCH_RATE};
use crate::own::{RELEASE_S, Wheel};
use crate::tires::{Skid, View};

/// The first of the four voices the engine's recordings play on.
pub const FIRST_VOICE: usize = 1;
/// GT2's chase-view layer mix (`800146D8`: m0, m1 of 0x4000).
pub const ENGINE_MIX: f32 = 0x2199 as f32 / 16384.0;
pub const EXHAUST_MIX: f32 = 0x2B33 as f32 / 16384.0;
/// GT2's inside-view layer mix (`800146D8`: m0, m1 when the camera rides the car with view+0x10A set: the in-car
/// view and on-board rows 0 and 7). The intake comes up, the exhaust goes down.
pub const INSIDE_ENGINE_MIX: f32 = 0x3000 as f32 / 16384.0;
pub const INSIDE_EXHAUST_MIX: f32 = 0x1800 as f32 / 16384.0;

/// The two layers' and the turbo whine's mix for a view (intake, exhaust, whine): the whine has the intake's
/// (`800146D8`: m2 is m0 in both views).
pub fn view_mix(inside: bool) -> [f32; 3] {
    if inside {
        [INSIDE_ENGINE_MIX, INSIDE_EXHAUST_MIX, INSIDE_ENGINE_MIX]
    } else {
        [ENGINE_MIX, EXHAUST_MIX, ENGINE_MIX]
    }
}
/// The centered pan's level on each side (`8008FEFC[64]` of 16384).
pub const CENTER_PAN: f32 = 11657.0 / 16384.0;
/// The blow-off's voice.
pub const BLOW_OFF_VOICE: usize = FIRST_VOICE + 4;
/// The squeal loop's voice.
pub const SQUEAL_VOICE: usize = FIRST_VOICE + 5;
/// The voices of the whine, the kerb and the dirt loop.
pub const LOOP_VOICES: [usize; 3] = [SQUEAL_VOICE + 1, SQUEAL_VOICE + 2, SQUEAL_VOICE + 3];
/// The voices of the wheels' own squeals (GT3's and GT4's cars: FL, FR, RL, RR); the first is GT2's squeal's.
pub const SKID_VOICES: [usize; 4] = [SQUEAL_VOICE, LOOP_VOICES[2] + 1, LOOP_VOICES[2] + 2, LOOP_VOICES[2] + 3];
/// The crash's voice.
pub const CRASH_VOICE: usize = SKID_VOICES[3] + 1;
/// The voices of the road's roar, the wind (two, as an engine layer) and the rush in the cabin.
pub const ROAD_VOICE: usize = CRASH_VOICE + 1;
pub const WIND_VOICES: [usize; 2] = [ROAD_VOICE + 1, ROAD_VOICE + 2];
pub const CABIN_VOICE: usize = WIND_VOICES[1] + 1;
/// A car's last voice.
pub const LAST_VOICE: usize = CABIN_VOICE;
/// How far to its side a wheel is heard (1: there alone) from behind the car and from inside it: half a track's
/// width, 0.75 m, against about 5 m to the eye, and about 1.3 m.
const BESIDE: f32 = 0.15;
const BESIDE_INSIDE: f32 = 0.5;
/// The first tick of a right wheel's squeal plays this much lower, so that a pair that starts together is not one
/// sound twice as loud (GT4's rule).
const LATE: f32 = 0.75;
/// GT2's SFX Volume option at its default (save +0xB4, set to 192 for a new game) as
/// a share of full. GT2 scales every car sound by it once (`800181F8`'s pan and master level) and the loops a
/// second time inside the loop update (`800784B8`: `sfx x L / 255`).
/// The first factor is common to the engine, the blow-off and the loops, so here it is the mix's overall level and is
/// left out; the second is applied to the loops only, which keeps GT2's balance of each to the engine.
pub const LOOP_SFX: f32 = 192.0 / 255.0;
/// The squeal tone's release after its key-off: tone 11 of `sound/se01.ins` has ADSR2 0x5FCD, a linear release at
/// shift 13 (8 envelope steps every 4 SPU samples: 0x7FFF to 0 in 16384 samples at 44.1 kHz).
pub const SQUEAL_RELEASE_S: f32 = 16384.0 / 44_100.0;
/// The lowest rpm the pick and pitch use (`80078B98`).
pub const MIN_RPM: f32 = 200.0;

/// The recordings to play for `rpm`: (slot 0, slot 1), indexes into the bank (`80078B98`). None: no range or gap
/// holds the rpm (keep the last frame's).
pub fn pick(bank: &Bank, rpm: f32) -> Option<(Option<usize>, Option<usize>)> {
    let r = &bank.recordings;
    for (j, e) in r.iter().enumerate() {
        if f32::from(e.lo_rpm) <= rpm && rpm <= f32::from(e.hi_rpm) {
            return Some((Some(j), None));
        }
        if j > 0 && f32::from(r[j - 1].hi_rpm) < rpm && rpm < f32::from(e.lo_rpm) {
            return Some((Some(j - 1), Some(j)));
        }
    }
    None
}

/// Recording `e`'s crossfade level against its partner `o` at `rpm` (`80078A10`), times its own level: 0..1.
pub fn crossfade(bank: &Bank, e: usize, o: Option<usize>, rpm: f32) -> f32 {
    let r = &bank.recordings;
    let me = &r[e];
    let own = f32::from(me.volume.max(0)) / 16384.0;
    let Some(o) = o.map(|o| &r[o]) else { return own };
    let (lo, hi) = (f32::from(me.lo_rpm), f32::from(me.hi_rpm));
    let w = if rpm < lo {
        (rpm - f32::from(o.hi_rpm)) / (lo - f32::from(o.hi_rpm))
    } else if hi < rpm {
        (f32::from(o.lo_rpm) - rpm) / (f32::from(o.lo_rpm) - hi)
    } else {
        1.0
    };
    let w = if w.is_finite() { w.clamp(0.0, 1.0) } else { 1.0 };
    (w * std::f32::consts::FRAC_PI_2).sin() * own
}

/// Recording `e`'s playback ratio at `rpm` (1.0 = its samples at [`PITCH_RATE`]).
pub fn pitch(bank: &Bank, e: usize, rpm: f32) -> f32 {
    let me = &bank.recordings[e];
    if me.ref_rpm == 0 {
        return 0.0;
    }
    me.pitch as f32 * rpm / f32::from(me.ref_rpm) / 4096.0
}

/// Where a car is heard from: its level on each side (the pan's included), its Doppler ratio and its mix
/// (intake, exhaust, turbo whine; a layer at 0 does not play).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct At {
    pub gain: [f32; 2],
    pub pitch: f32,
    pub mix: [f32; 3],
    pub view: View,
}

impl At {
    /// The car the view rides on: full level, centered, no Doppler.
    pub fn ridden(inside: bool) -> At {
        At {
            gain: [CENTER_PAN; 2],
            pitch: 1.0,
            mix: view_mix(inside),
            view: if inside { View::Inside } else { View::Behind },
        }
    }
}

/// One layer's voices: which recording each of its two voices plays.
#[derive(Clone, Debug, Default)]
struct Layer {
    slots: [Option<usize>; 2],
}

/// The engine's recordings playing for one car.
#[derive(Clone, Debug)]
pub struct EnginePlayer {
    banks: CarBanks,
    layers: [Layer; 2],
    /// The loops that play: the squeal, the whine, the kerb, the dirt.
    looping: [bool; 4],
    /// What each wheel of its own plays (0 the squeal, then [`crate::own::Own::wheel`]'s).
    skidding: [Option<u8>; 4],
    /// The wind's recordings, the road and the cabin.
    wind: Layer,
    rushing: [bool; 2],
}

impl EnginePlayer {
    pub fn new(banks: CarBanks) -> EnginePlayer {
        EnginePlayer {
            banks,
            layers: Default::default(),
            looping: [false; 4],
            skidding: [None; 4],
            wind: Layer::default(),
            rushing: [false; 2],
        }
    }

    pub fn banks(&self) -> &CarBanks {
        &self.banks
    }

    /// The commands for one tick of the car the view rides on (None: the car is gone or paused: every voice stops).
    pub fn frame(&mut self, car: Option<&CarInput>) -> Vec<Command> {
        self.frame_at(car, &At::ridden(car.is_some_and(|c| c.inside)))
    }

    /// [`EnginePlayer::frame`] for a car heard from anywhere.
    pub fn frame_at(&mut self, car: Option<&CarInput>, at: &At) -> Vec<Command> {
        let mut out = Vec::new();
        let Some(c) = car.filter(|c| !c.paused) else {
            for (l, layer) in self.layers.iter_mut().enumerate() {
                for (s, slot) in layer.slots.iter_mut().enumerate() {
                    if slot.take().is_some() {
                        out.push(Command::Stop {
                            voice: FIRST_VOICE + 2 * l + s,
                        });
                    }
                }
            }
            for (on, voice) in self.looping.iter_mut().zip([SQUEAL_VOICE].into_iter().chain(LOOP_VOICES)) {
                if std::mem::take(on) {
                    out.push(Command::Stop { voice });
                }
            }
            for (slot, voice) in self.wind.slots.iter_mut().zip(WIND_VOICES) {
                if slot.take().is_some() {
                    out.push(Command::Stop { voice });
                }
            }
            for (on, voice) in self.rushing.iter_mut().zip([ROAD_VOICE, CABIN_VOICE]) {
                if std::mem::take(on) {
                    out.push(Command::Stop { voice });
                }
            }
            for (on, voice) in self.skidding.iter_mut().zip(SKID_VOICES) {
                if on.take().is_some() {
                    out.push(Command::Stop { voice });
                }
            }
            return out;
        };
        self.loops(c, at, &mut out);
        self.skids(c, at, &mut out);
        self.rush(c, at, &mut out);
        if let (Some(k), Some(e)) = (c.blow_off, &self.banks.blow_off) {
            // (GT3's and GT4's count the load their own way)
            let k = if self.banks.own.is_none() { k.clamp(0.0, 1.0) } else { crate::own::blow_off_level(c.blow_load) };
            let [left, right] = at.gain.map(|g| k * g * f32::from(e.volume.max(0)) / 16384.0);
            out.push(Command::Start {
                voice: BLOW_OFF_VOICE,
                source: Source::Samples {
                    data: e.samples.clone(),
                    rate: PITCH_RATE,
                    loop_start: e.loop_start,
                },
                pitch: e.pitch as f32 / 4096.0,
                left,
                right,
                reverb: crate::reverb::EFFECT_SENDS,
            });
        }
        if let (Some(h), Some(crash)) = (&c.hit, &self.banks.crash) {
            let (e, level) = crash.of(h, at.view, at.mix[0].max(at.mix[1]));
            let [left, right] = at.gain.map(|g| (g * level).min(1.0));
            out.push(Command::Start {
                voice: CRASH_VOICE,
                source: Source::Samples { data: e.samples.clone(), rate: PITCH_RATE, loop_start: None },
                pitch: e.pitch as f32 / 4096.0,
                left,
                right,
                reverb: crate::reverb::EFFECT_SENDS,
            });
        }
        let rpm = if c.rpm.is_finite() { c.rpm.max(MIN_RPM) } else { MIN_RPM };
        let [m0, m1, _] = at.mix;
        // (the engine alone: the whine, the tires and the blow-off keep their levels; the mixer's limiter holds the sum)
        let boost = 10f32.powf(self.banks.boost_db / 20.0);
        let levels = [
            at.gain.map(|g| m0 * c.load.clamp(0.0, 1.0) * g * boost),
            at.gain.map(|g| m1 * c.throttle.clamp(0.0, 1.0) * g * boost),
        ];
        let banks = [self.banks.engine.as_ref(), self.banks.exhaust.as_ref()];
        for (l, (bank, level)) in banks.into_iter().zip(levels).enumerate() {
            let Some(bank) = bank else { continue };
            let layer = &mut self.layers[l];
            if [m0, m1][l] <= 0.0 {
                for (s, slot) in layer.slots.iter_mut().enumerate() {
                    if slot.take().is_some() {
                        out.push(Command::Stop {
                            voice: FIRST_VOICE + 2 * l + s,
                        });
                    }
                }
                continue;
            }
            let Some((mut a, mut b)) = pick(bank, rpm) else {
                continue;
            };
            // a recording keeps its voice as the rpm crosses
            let prev = layer.slots;
            if (a.is_some() && a == prev[1]) || (b.is_some() && b == prev[0]) {
                std::mem::swap(&mut a, &mut b);
            }
            let new = [a, b];
            for s in 0..2 {
                let voice = FIRST_VOICE + 2 * l + s;
                match new[s] {
                    Some(e) => {
                        let partner = new[1 - s];
                        let fade = crossfade(bank, e, partner, rpm);
                        let [left, right] = level.map(|v| v * fade);
                        let p = pitch(bank, e, rpm) * at.pitch;
                        if prev[s] == Some(e) {
                            out.push(Command::Set {
                                voice,
                                pitch: p,
                                left,
                                right,
                            });
                        } else {
                            let r = &bank.recordings[e];
                            out.push(Command::Start {
                                voice,
                                source: Source::Samples {
                                    data: r.samples.clone(),
                                    rate: PITCH_RATE,
                                    loop_start: Some(r.loop_start),
                                },
                                pitch: p,
                                left,
                                right,
                                reverb: crate::reverb::ENGINE_SENDS,
                            });
                        }
                    }
                    None => {
                        if prev[s].is_some() {
                            out.push(Command::Stop { voice });
                        }
                    }
                }
            }
            layer.slots = new;
        }
        out
    }

    /// The four loops' commands (`800784B8`): at level 0 a loop is let go and falls silent by its tone's release.
    fn loops(&mut self, c: &CarInput, at: &At, out: &mut Vec<Command>) {
        let one = |level: f32| level.clamp(0.0, 1.0);
        let whole = self.banks.squeal.as_ref().filter(|_| self.banks.skid == Skid::Still);
        let squeal = whole.map(|e| (e, SQUEAL_RELEASE_S, one(c.squeal), 1.0));
        // (the whine's level is not capped before the pan: GT2's byte goes to twice its mix)
        let more = [(at.mix[2] * c.whine.0.max(0.0), c.whine.1), (one(c.kerb.0), c.kerb.1), (one(c.dirt.0), c.dirt.1)];
        let tones = self.banks.loops.as_deref();
        let loops: [_; 4] = std::array::from_fn(|k| match k.checked_sub(1) {
            None => squeal,
            Some(k) => tones.and_then(|t| t[k].as_ref()).map(|t| (&t.effect, t.release_s, more[k].0, more[k].1)),
        });
        let voices = [SQUEAL_VOICE].into_iter().chain(LOOP_VOICES);
        for ((on, voice), l) in self.looping.iter_mut().zip(voices).zip(loops) {
            let Some((e, seconds, level, scale)) = l else { continue };
            let [left, right] = at.gain.map(|g| (level * g * LOOP_SFX).min(1.0));
            let pitch = e.pitch as f32 / 4096.0 * scale * at.pitch;
            if left <= 0.0 && right <= 0.0 {
                if std::mem::take(on) {
                    out.push(Command::Release { voice, seconds });
                }
            } else if std::mem::replace(on, true) {
                out.push(Command::Set { voice, pitch, left, right });
            } else {
                out.push(Command::Start {
                    voice,
                    source: Source::Samples {
                        data: e.samples.clone(),
                        rate: PITCH_RATE,
                        loop_start: Some(e.loop_start.unwrap_or(0)),
                    },
                    pitch,
                    left,
                    right,
                    reverb: crate::reverb::EFFECT_SENDS,
                });
            }
        }
    }
}

/// Below this a loop of the road or the wind does not play.
const SILENT: f32 = 1.0 / 1024.0;

impl EnginePlayer {
    /// The road's roar, the wind and the rush in the cabin (GT3's and GT4's cars).
    fn rush(&mut self, c: &CarInput, at: &At, out: &mut Vec<Command>) {
        let Some(own) = &self.banks.own else { return };
        let full = at.mix[0].max(at.mix[1]);
        let r = c.rush.unwrap_or_default();
        let on = |l: (f32, f32)| if c.rush.is_some() { (l.0 * full, l.1) } else { (0.0, l.1) };
        let one = [(&own.road, ROAD_VOICE, on(own.road(&c.slides, &r, at.view))), (&own.cabin, CABIN_VOICE, on(own.cabin(&r, at.view)))];
        for (playing, (e, voice, (level, pitch))) in self.rushing.iter_mut().zip(one) {
            let Some(e) = e else { continue };
            if level < SILENT {
                if std::mem::take(playing) {
                    out.push(Command::Release { voice, seconds: RELEASE_S });
                }
                continue;
            }
            let [left, right] = at.gain.map(|g| (level * g * f32::from(e.volume.max(0)) / 16384.0).min(1.0));
            let pitch = e.pitch as f32 / 4096.0 * pitch * at.pitch;
            if std::mem::replace(playing, true) {
                out.push(Command::Set { voice, pitch, left, right });
            } else {
                let source = Source::Samples { data: e.samples.clone(), rate: PITCH_RATE, loop_start: Some(e.loop_start.unwrap_or(0)) };
                out.push(Command::Start { voice, source, pitch, left, right, reverb: crate::reverb::EFFECT_SENDS });
            }
        }
        let Some(bank) = &own.wind else { return };
        let (level, rpm) = on(own.wind(&r, at.view));
        let mut new = pick(bank, rpm).filter(|_| level >= SILENT).map_or([None; 2], |(a, b)| [a, b]);
        // (a recording keeps its voice, as an engine's does)
        let prev = self.wind.slots;
        if (new[0].is_some() && new[0] == prev[1]) || (new[1].is_some() && new[1] == prev[0]) {
            new.swap(0, 1);
        }
        for (s, voice) in WIND_VOICES.into_iter().enumerate() {
            let Some(e) = new[s] else {
                if prev[s].is_some() {
                    out.push(Command::Stop { voice });
                }
                continue;
            };
            let fade = crossfade(bank, e, new[1 - s], rpm);
            let [left, right] = at.gain.map(|g| (level * g * fade).min(1.0));
            let pitch = pitch(bank, e, rpm) * at.pitch;
            if prev[s] == Some(e) {
                out.push(Command::Set { voice, pitch, left, right });
            } else {
                let r = &bank.recordings[e];
                let source = Source::Samples { data: r.samples.clone(), rate: PITCH_RATE, loop_start: Some(r.loop_start) };
                out.push(Command::Start { voice, source, pitch, left, right, reverb: crate::reverb::EFFECT_SENDS });
            }
        }
        self.wind.slots = new;
    }

    /// The wheels' own sounds (GT3's and GT4's cars): the squeal on the tarmac, what is under each off it.
    fn skids(&mut self, c: &CarInput, at: &At, out: &mut Vec<Command>) {
        let skid = self.banks.skid;
        if skid == Skid::Still && self.banks.own.is_none() {
            return;
        }
        // the titles' full scale is the louder engine layer at full throttle
        let full = at.mix[0].max(at.mix[1]);
        let beside = match at.view {
            View::Behind => BESIDE,
            View::Inside => BESIDE_INSIDE,
            View::Other | View::Outside => 0.0,
        };
        let squeal = self.banks.squeal.as_ref().filter(|_| skid != Skid::Still);
        for (w, (on, voice)) in self.skidding.iter_mut().zip(SKID_VOICES).enumerate() {
            let s = &c.slides[w];
            let squeals = squeal.map(|e| Wheel {
                kind: 0,
                effect: e,
                level: skid.level(s, at.view, f32::from(e.volume.max(0)) / 16384.0),
                pitch: skid.pitch(s),
            });
            let plays = squeals.filter(|p| p.level > 0.0);
            let plays = plays.or_else(|| self.banks.own.as_ref()?.wheel(s, at.view));
            let Some(Wheel { kind, effect: e, level, pitch }) = plays else {
                if let Some(was) = on.take() {
                    let seconds = if was == 0 { SQUEAL_RELEASE_S } else { RELEASE_S };
                    out.push(Command::Release { voice, seconds });
                }
                continue;
            };
            let level = full * level;
            let right = w % 2 == 1;
            let angle = std::f32::consts::FRAC_PI_4 * if right { 1.0 + beside } else { 1.0 - beside };
            let pan = [angle.cos(), angle.sin()].map(|p| p * std::f32::consts::SQRT_2);
            let [left, right_level] = [0, 1].map(|k| (level * at.gain[k] * pan[k]).min(1.0));
            let pitch = e.pitch as f32 / 4096.0 * pitch * at.pitch;
            if on.replace(kind) == Some(kind) {
                out.push(Command::Set { voice, pitch, left, right: right_level });
            } else {
                out.push(Command::Start {
                    voice,
                    source: Source::Samples {
                        data: e.samples.clone(),
                        rate: PITCH_RATE,
                        loop_start: Some(e.loop_start.unwrap_or(0)),
                    },
                    pitch: pitch * if right { LATE } else { 1.0 },
                    left,
                    right: right_level,
                    reverb: crate::reverb::EFFECT_SENDS,
                });
            }
        }
    }
}

#[cfg(test)]
mod tests;
