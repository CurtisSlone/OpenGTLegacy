//! The game's sound rules: what a race and the menus sound like, as engine-audio [`Command`]s made from read-only
//! values of each tick. Nothing here reads or writes the game's state, so sound cannot move a hash or a replay.
//!
//! * [`race`]: a race's sound for one tick. It puts the parts below together: each player's car, the start's beeps
//!   ([`start`]) and the other cars ([`field`]).
//! * [`engine::EnginePlayer`]: a car's own engine recordings, loaded by [`bank`] from the car's `EngineSound`
//!   record. [`tires`], [`own`] and [`effects`] read the tire and road sounds each title has.
//! * [`RaceSound`]: the made-up firing tone ([`Source::EngineTone`]) of a car with no recordings. Its pitch follows
//!   the rpm and its level the physics' two engine mix levels (GT2's intake "load" and exhaust "throttle").
//! * [`menu`], [`music`], [`songs`], [`mine`]: the menus' effects and the music.
//! * [`reverb`], [`split`]: GT2's reverb preset, and which mixer voices each car has.

pub mod bank;
mod disc;
pub mod effects;
pub mod engine;
pub mod field;
mod le;
pub mod menu;
pub mod mine;
pub mod music;
pub mod own;
pub mod race;
pub mod reverb;
pub mod songs;
pub mod split;
pub mod start;
pub mod tires;

use engine_audio::{Command, Source};

pub use crate::tires::Slide;

/// The voice the player's engine plays on.
pub const ENGINE_VOICE: usize = 0;

/// The made-up engine's firing rate for an rpm: a six-cylinder four-stroke fires three times a revolution.
pub const FIRINGS_PER_REV: f32 = 3.0;
/// The lowest rpm the tone plays at (a stalled or launching engine still idles in the sound).
pub const IDLE_RPM: f32 = 700.0;
/// The engine's level in the mix at full load and throttle (0..1), before the master level.
pub const ENGINE_LEVEL: f32 = 0.55;

/// A hit of the car's.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hit {
    /// Against another car (false: a wall).
    pub car: bool,
    /// GT2's impact, 0..1 (car+0x76C / 4096).
    pub impact: f32,
    /// The impulse, N s.
    pub push: f32,
}

/// What the road's roar and the wind follow (GT3's and GT4's cars).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rush {
    /// m/s.
    pub speed: f32,
    /// How much of the air the car ahead keeps from it, 0..1.
    pub draft: f32,
    /// Front and rear, m.
    pub tire_width: [f32; 2],
}

/// One car's sound inputs after a tick (read only).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CarInput {
    /// Engine speed, rpm.
    pub rpm: f32,
    /// The intake layer's level, 0..1 (GT2's car+0x783: how far the throttle is from 3/8, louder in low gears).
    pub load: f32,
    /// The exhaust layer's level, 0..1 (GT2's car+0x784: about 1/4 closed, 1 full throttle).
    pub throttle: f32,
    /// The race is paused: the engine is silent.
    pub paused: bool,
    /// A blow-off since the last frame: its strength, 0..1 (GT2's car+0x770 / 4096). None: none.
    pub blow_off: Option<f32>,
    /// The turbo's load as it blew off, 1 at full throttle with no boost (GT3's and GT4's blow-off follow it).
    pub blow_load: f32,
    /// The car hit something since the last frame.
    pub hit: Option<Hit>,
    /// The tarmac squeal level, 0..1 (GT2's o+0x1C / 16384).
    pub squeal: f32,
    /// How each wheel slides: FL, FR, RL, RR (GT3's and GT4's squeal follow it, GT2's follows `squeal`).
    pub slides: [Slide; 4],
    /// The car's own way through the air and over the road (None: neither is heard).
    pub rush: Option<Rush>,
    /// The turbo whine's level (GT2's car+0x785 / 128: past 1 at high boost) and pitch scale (the boost state / 6144).
    pub whine: (f32, f32),
    /// The kerb and the dirt loop's levels, 0..1 (GT2's o+0x1E and o+0x20 / 16384), and pitch scales.
    pub kerb: (f32, f32),
    pub dirt: (f32, f32),
    /// The camera is an inside view of this car (GT2's view+0x10A set and +0x10B clear, the camera's target this
    /// car: the in-car view, on-board rows 0 and 7): the engine layers play GT2's inside mix.
    pub inside: bool,
}

/// What the race last sent to the mixer.
#[derive(Clone, Debug, Default)]
pub struct RaceSound {
    /// The engine voice is playing: its last pitch and level.
    engine: Option<(f32, f32)>,
}

impl RaceSound {
    pub fn new() -> RaceSound {
        RaceSound::default()
    }

    /// The commands for one tick: `car` is the player's car (None: no race, or no car).
    pub fn frame(&mut self, car: Option<&CarInput>) -> Vec<Command> {
        let mut out = Vec::new();
        match car.filter(|c| !c.paused) {
            Some(c) => {
                let (pitch, level) = engine_tone(c);
                match self.engine {
                    None => out.push(Command::Start {
                        voice: ENGINE_VOICE,
                        source: Source::EngineTone,
                        pitch,
                        left: level,
                        right: level,
                        // the stand-in for the engine: an engine voice, so it feeds the reverb as GT2's do
                        reverb: reverb::ENGINE_SENDS,
                    }),
                    Some(last) if last != (pitch, level) => out.push(Command::Set {
                        voice: ENGINE_VOICE,
                        pitch,
                        left: level,
                        right: level,
                    }),
                    Some(_) => {}
                }
                self.engine = Some((pitch, level));
            }
            None => {
                if self.engine.take().is_some() {
                    out.push(Command::Stop { voice: ENGINE_VOICE });
                }
            }
        }
        out
    }
}

/// The made-up engine's pitch (firing rate, Hz) and level for a car: the pitch is linear in the rpm, as GT2's
/// recordings are resampled; the level mixes the two layers' levels over a floor
/// (an idling engine is still heard).
pub fn engine_tone(c: &CarInput) -> (f32, f32) {
    let rpm = if c.rpm.is_finite() {
        c.rpm.max(IDLE_RPM)
    } else {
        IDLE_RPM
    };
    let pitch = rpm / 60.0 * FIRINGS_PER_REV;
    let mix = 0.35 + 0.45 * c.throttle.clamp(0.0, 1.0) + 0.20 * c.load.clamp(0.0, 1.0);
    (pitch, ENGINE_LEVEL * mix.min(1.0))
}

#[cfg(test)]
mod tests;
