//! The mixer: voices, their sources and ramps, and the commands that change them.

use std::sync::Arc;

use crate::reverb::{Preset, Resampled};
use crate::stream::{StreamCommand, Streams};
use crate::{FADE_S, UPDATE_RAMP_S};

/// How many voices play at once.
pub const VOICES: usize = 128;

/// What a voice plays.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// A made-up engine: a firing tone with falling harmonics, its pitch the firing rate in Hz.
    EngineTone,
    /// Mono 16-bit samples at `rate` Hz; the pitch is a playback ratio (1.0 = the sample's own rate). Looped from
    /// `loop_start` to the end, or played once (`None`) and then the voice ends.
    Samples {
        data: Arc<[i16]>,
        rate: u32,
        loop_start: Option<usize>,
    },
}

/// A change to the mix. Voice numbers at or past [`VOICES`] are ignored.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// Start a voice (a voice already playing is replaced, its sound fades out); it fades in to its levels.
    /// `reverb`: the voice also feeds the reverb unit (at its levels), fixed until the voice is started again, as a
    /// key-on's send is.
    Start {
        voice: usize,
        source: Source,
        pitch: f32,
        left: f32,
        right: f32,
        reverb: bool,
    },
    /// A playing voice's new pitch and levels, reached over 0.04 s.
    Set {
        voice: usize,
        pitch: f32,
        left: f32,
        right: f32,
    },
    /// Fade a voice out and free it.
    Stop { voice: usize },
    /// Let a voice go the way a key-off with a linear release does: its levels fall to zero over `seconds`
    /// (from wherever they are), then it is freed. A `seconds` of 0 or less is a [`Command::Stop`].
    Release { voice: usize, seconds: f32 },
    /// Fade every voice out.
    StopAll,
    /// The level of the mix without the music, which has its own (0..1), ramped.
    Master(f32),
    /// Set the reverb unit (None: off): its preset and output depth. The unit starts silent; the voices' sends feed
    /// it, and its output joins the mix before the master level.
    Reverb(Option<ReverbSetting>),
    /// The music's: no voice, and [`Command::StopAll`] leaves it playing.
    Stream(StreamCommand),
}

/// The reverb unit's setting: a preset and the output depth on each side (Q15: 0x7FFF is full).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReverbSetting {
    pub preset: Preset,
    pub depth: [i16; 2],
}

/// A value moving linearly to its target over a number of frames.
#[derive(Clone, Copy, Debug, Default)]
struct Ramp {
    cur: f32,
    target: f32,
    step: f32,
    left: u32,
}

impl Ramp {
    fn at(v: f32) -> Ramp {
        Ramp {
            cur: v,
            target: v,
            step: 0.0,
            left: 0,
        }
    }

    fn to(&mut self, target: f32, frames: u32) {
        self.target = target;
        if frames == 0 {
            self.cur = target;
            self.left = 0;
        } else {
            self.step = (target - self.cur) / frames as f32;
            self.left = frames;
        }
    }

    fn next(&mut self) -> f32 {
        if self.left > 0 {
            self.left -= 1;
            self.cur = if self.left == 0 {
                self.target
            } else {
                self.cur + self.step
            };
        }
        self.cur
    }

    fn settled_at_zero(&self) -> bool {
        self.left == 0 && self.cur == 0.0
    }
}

/// How long the limiter takes to come back from silence to the full level.
const LIMIT_RELEASE_S: f32 = 1.0;
/// What the music leaves the rest at the least, of full scale.
const LEAST_ROOM: f32 = 0.25;

/// Keeps the mix within full scale: a frame past it turns the whole mix down at once, which then comes back slowly. A
/// mix that never passes full scale is untouched. The music is not turned down with it (it would swell and sink with every
/// engine peak): the rest is kept within what the music leaves.
#[derive(Clone, Debug)]
struct Limiter {
    gain: f32,
    /// What a frame adds to a gain under 1.
    back: f32,
    /// The lowest gain so far.
    least: f32,
}

impl Limiter {
    fn new(rate: f32) -> Limiter {
        Limiter {
            gain: 1.0,
            back: 1.0 / (LIMIT_RELEASE_S * rate),
            least: 1.0,
        }
    }

    fn frame(&mut self, f: [f32; 2], music: [f32; 2]) -> [f32; 2] {
        let peak = f[0].abs().max(f[1].abs());
        let room = (1.0 - music[0].abs().max(music[1].abs())).max(LEAST_ROOM);
        if peak * self.gain > room {
            self.gain = room / peak;
            self.least = self.least.min(self.gain);
        }
        let g = self.gain;
        self.gain = (g + self.back).min(1.0);
        std::array::from_fn(|k| (f[k] * g + music[k]).clamp(-1.0, 1.0))
    }
}

/// The made-up engine's harmonics (relative levels of the firing tone's multiples).
const ENGINE_HARMONICS: [f32; 8] = [1.0, 0.62, 0.45, 0.32, 0.24, 0.17, 0.12, 0.08];

#[derive(Clone, Debug, Default)]
struct Voice {
    source: Option<Source>,
    /// Engine tone: the phase in cycles (0..1); samples: the read position in source frames.
    pos: f64,
    pitch: Ramp,
    left: Ramp,
    right: Ramp,
    /// Fading out: freed once both levels reach zero.
    stopping: bool,
    /// Feeds the reverb unit.
    reverb: bool,
}

impl Voice {
    /// The voice's next mono value (before its levels), or None when a one-shot sample has ended.
    fn next(&mut self, out_rate: f32) -> Option<f32> {
        let pitch = self.pitch.next();
        match self.source.as_ref()? {
            Source::EngineTone => {
                let f = pitch.max(0.0);
                let mut s = 0.0;
                for (k, a) in ENGINE_HARMONICS.iter().enumerate() {
                    // harmonics above the output's band are left out
                    if f * (k + 1) as f32 >= out_rate * 0.45 {
                        break;
                    }
                    s += a * (std::f64::consts::TAU * (k + 1) as f64 * self.pos).sin() as f32;
                }
                self.pos = (self.pos + f64::from(f / out_rate)).fract();
                Some(s * (1.0 / 3.0))
            }
            Source::Samples { data, rate, loop_start } => {
                let len = data.len();
                if len == 0 {
                    return None;
                }
                let i = self.pos as usize;
                if i >= len {
                    return None;
                }
                let frac = (self.pos - i as f64) as f32;
                let a = f32::from(data[i]) / 32768.0;
                let b_index = if i + 1 < len {
                    Some(i + 1)
                } else {
                    loop_start.filter(|l| *l < len)
                };
                let b = b_index.map_or(0.0, |j| f32::from(data[j]) / 32768.0);
                let v = a + (b - a) * frac;
                self.pos += f64::from(pitch.max(0.0)) * f64::from(*rate) / f64::from(out_rate);
                if self.pos >= len as f64 {
                    match loop_start.filter(|l| *l < len) {
                        Some(l) => {
                            let span = (len - l) as f64;
                            self.pos = l as f64 + (self.pos - len as f64) % span;
                        }
                        None => self.pos = len as f64,
                    }
                }
                Some(v)
            }
        }
    }
}

/// The mix: voices in, stereo frames out.
#[derive(Clone, Debug)]
pub struct Mixer {
    rate: f32,
    voices: Vec<Voice>,
    /// What a replaced voice was playing, fading out.
    tails: Vec<Voice>,
    streams: Streams,
    master: Ramp,
    limiter: Limiter,
    update_frames: u32,
    fade_frames: u32,
    reverb: Option<Resampled>,
    /// The frames' reverb input (the sends' sum), kept between renders to reuse its memory.
    wet: Vec<[f32; 2]>,
    /// The streams of one callback.
    music: Vec<[f32; 2]>,
}

impl Mixer {
    /// A silent mixer for an output of `rate` frames a second.
    pub fn new(rate: u32) -> Mixer {
        let rate = rate.max(1) as f32;
        Mixer {
            rate,
            voices: vec![Voice::default(); VOICES],
            tails: Vec::with_capacity(VOICES),
            streams: Streams::default(),
            master: Ramp::at(1.0),
            limiter: Limiter::new(rate),
            update_frames: (UPDATE_RAMP_S * rate) as u32,
            fade_frames: (FADE_S * rate) as u32,
            reverb: None,
            wet: Vec::new(),
            music: Vec::new(),
        }
    }

    /// The most the limiter had to turn the mix down so far (1: never).
    pub fn limited(&self) -> f32 {
        self.limiter.least
    }

    /// How many voices are playing (fading ones included).
    pub fn playing(&self) -> usize {
        self.voices.iter().filter(|v| v.source.is_some()).count()
    }

    pub fn apply(&mut self, c: Command) {
        let (update, fade) = (self.update_frames, self.fade_frames);
        match c {
            Command::Start {
                voice,
                source,
                pitch,
                left,
                right,
                reverb,
            } => {
                if let Some(v) = self.voices.get_mut(voice) {
                    let new = Voice {
                        source: Some(source),
                        pitch: Ramp::at(pitch),
                        reverb,
                        ..Voice::default()
                    };
                    let mut old = std::mem::replace(v, new);
                    if old.source.is_some() && self.tails.len() < VOICES {
                        Self::stop(&mut old, fade);
                        self.tails.push(old);
                    }
                    v.left.to(left.max(0.0), fade);
                    v.right.to(right.max(0.0), fade);
                }
            }
            Command::Set {
                voice,
                pitch,
                left,
                right,
            } => {
                if let Some(v) = self.voices.get_mut(voice).filter(|v| v.source.is_some() && !v.stopping) {
                    v.pitch.to(pitch, update);
                    v.left.to(left.max(0.0), update);
                    v.right.to(right.max(0.0), update);
                }
            }
            Command::Stop { voice } => {
                if let Some(v) = self.voices.get_mut(voice) {
                    Self::stop(v, fade);
                }
            }
            Command::Release { voice, seconds } => {
                let frames = if seconds.is_finite() && seconds > 0.0 {
                    ((seconds * self.rate) as u32).max(fade)
                } else {
                    fade
                };
                if let Some(v) = self.voices.get_mut(voice) {
                    Self::stop(v, frames);
                }
            }
            Command::StopAll => {
                for v in &mut self.voices {
                    Self::stop(v, fade);
                }
            }
            Command::Master(m) => self.master.to(m.clamp(0.0, 1.0), update),
            Command::Reverb(r) => {
                self.reverb = r.map(|r| Resampled::new(&r.preset, r.depth, self.rate as u32));
            }
            Command::Stream(c) => self.streams.apply(c, self.rate),
        }
    }

    fn stop(v: &mut Voice, fade: u32) {
        if v.source.is_some() {
            v.stopping = true;
            v.left.to(0.0, fade);
            v.right.to(0.0, fade);
        }
    }

    /// The next `out.len()` stereo frames (left, right), each within -1..1.
    pub fn render(&mut self, out: &mut [[f32; 2]]) {
        out.fill([0.0; 2]);
        let wet_on = self.reverb.is_some();
        if wet_on {
            self.wet.clear();
            self.wet.resize(out.len(), [0.0; 2]);
        }
        for v in self.voices.iter_mut().chain(&mut self.tails) {
            if v.source.is_none() {
                continue;
            }
            let send = wet_on && v.reverb;
            for (i, o) in out.iter_mut().enumerate() {
                let Some(s) = v.next(self.rate) else {
                    v.source = None;
                    break;
                };
                let (l, r) = (s * v.left.next(), s * v.right.next());
                o[0] += l;
                o[1] += r;
                if send {
                    self.wet[i][0] += l;
                    self.wet[i][1] += r;
                }
            }
            if v.stopping && v.left.settled_at_zero() && v.right.settled_at_zero() {
                v.source = None;
                v.stopping = false;
            }
        }
        self.tails.retain(|v| v.source.is_some());
        if let Some(r) = self.reverb.as_mut() {
            for (o, w) in out.iter_mut().zip(&self.wet) {
                let e = r.frame(*w);
                o[0] += e[0];
                o[1] += e[1];
            }
        }
        self.music.clear();
        self.music.resize(out.len(), [0.0; 2]);
        self.streams.render(&mut self.music, self.rate);
        for (o, s) in out.iter_mut().zip(&self.music) {
            let m = self.master.next();
            *o = self.limiter.frame(o.map(|v| v * m), *s);
        }
    }
}

#[cfg(test)]
mod tests;
