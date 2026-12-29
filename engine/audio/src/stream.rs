//! Streamed sound: music decoded a little at a time on a thread of its own and played by the mixer beside its voices.
//!
//! * [`Feed`]: a ring of stereo frames at the output's rate between one writer (the decoding thread) and one reader (the
//!   mixer). Every slot is an atomic, so neither side ever waits for the other: the reader takes what is there, the writer
//!   puts in what fits. A feed that runs dry before its end plays silence and comes back with a short fade.
//! * [`Resampler`]: turns a song's rate into the output's (a windowed sinc), a piece at a time, on the writer's thread.
//! * [`StreamCommand`]: what the mixer is told. One stream plays at a time; the one before fades out under it.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

/// A song on its way to the mixer.
#[derive(Debug)]
pub struct Feed {
    /// One frame a slot: the left sample in the low half, the right one in the high half.
    ring: Box<[AtomicU32]>,
    /// Frames written and read since the start (they wrap; their difference is what is in the ring).
    written: AtomicUsize,
    read: AtomicUsize,
    /// The writer has put in all there is.
    complete: AtomicBool,
    /// The reader will take no more (played out, or let go).
    closed: AtomicBool,
    /// How often it ran dry before its end.
    dry: AtomicU32,
    /// The song's own gain (its `f32` bits), over the level the mixer is told.
    gain: AtomicU32,
}

impl Feed {
    /// A feed with room for at least `frames` frames.
    pub fn new(frames: usize) -> Arc<Feed> {
        // (a power of two, so the counters can wrap)
        let n = frames.max(2).next_power_of_two();
        Arc::new(Feed {
            ring: (0..n).map(|_| AtomicU32::new(0)).collect(),
            written: AtomicUsize::new(0),
            read: AtomicUsize::new(0),
            complete: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            dry: AtomicU32::new(0),
            gain: AtomicU32::new(1.0f32.to_bits()),
        })
    }

    /// The song's own gain (1 unless set), set before its first frame goes in: it is not smoothed.
    pub fn set_gain(&self, gain: f32) {
        self.gain.store(gain.to_bits(), Ordering::Release);
    }

    /// Frames waiting to be played.
    fn waiting(&self) -> usize {
        self.written.load(Ordering::Acquire).wrapping_sub(self.read.load(Ordering::Acquire))
    }

    /// Frames that fit in now.
    fn room(&self) -> usize {
        self.ring.len().saturating_sub(self.waiting())
    }

    /// Puts in as many of `frames` as fit; how many did. One thread writes.
    pub fn write(&self, frames: &[[i16; 2]]) -> usize {
        let n = frames.len().min(self.room());
        let at = self.written.load(Ordering::Relaxed);
        for (k, f) in frames[..n].iter().enumerate() {
            let v = u32::from(f[0] as u16) | u32::from(f[1] as u16) << 16;
            self.ring[at.wrapping_add(k) & (self.ring.len() - 1)].store(v, Ordering::Relaxed);
        }
        self.written.store(at.wrapping_add(n), Ordering::Release);
        n
    }

    /// `frames` are waiting, or all that is left of the song.
    pub fn ready(&self, frames: usize) -> bool {
        self.complete.load(Ordering::Acquire) || self.waiting() >= frames.min(self.ring.len())
    }

    /// Everything was written.
    pub fn finish(&self) {
        self.complete.store(true, Ordering::Release);
    }

    /// The next frame. One thread reads.
    fn next(&self) -> Option<[i16; 2]> {
        let at = self.read.load(Ordering::Relaxed);
        if self.written.load(Ordering::Acquire) == at {
            return None;
        }
        let v = self.ring[at & (self.ring.len() - 1)].load(Ordering::Relaxed);
        self.read.store(at.wrapping_add(1), Ordering::Release);
        Some([v as u16 as i16, (v >> 16) as u16 as i16])
    }

    /// Frames played so far.
    pub fn played(&self) -> usize {
        self.read.load(Ordering::Acquire)
    }

    /// Nobody will read on: the writer stops.
    pub fn close(&self) {
        self.closed.store(true, Ordering::Release);
    }

    /// It played out, or was let go.
    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    /// How often it ran dry before its end.
    #[cfg(test)]
    fn ran_dry(&self) -> u32 {
        self.dry.load(Ordering::Relaxed)
    }
}

/// What the mixer is told about the stream.
#[derive(Clone, Debug)]
pub enum StreamCommand {
    /// Play this one at `level`, faded in over `fade` seconds; the one that played fades out over as long.
    Play { feed: Arc<Feed>, level: f32, fade: f32 },
    /// The level, reached over `fade` seconds.
    Level { level: f32, fade: f32 },
    /// Hold it where it is (after a fade), or go on.
    Hold { on: bool, fade: f32 },
    /// Fade it out and let it go.
    Stop { fade: f32 },
}

impl PartialEq for StreamCommand {
    /// (a feed is the same only when it is the same one)
    fn eq(&self, o: &StreamCommand) -> bool {
        use StreamCommand::{Hold, Level, Play, Stop};
        match (self, o) {
            (Play { feed: a, level: l, fade: f }, Play { feed: b, level: m, fade: g }) => {
                Arc::ptr_eq(a, b) && l == m && f == g
            }
            (Level { level: l, fade: f }, Level { level: m, fade: g }) => l == m && f == g,
            (Hold { on: a, fade: f }, Hold { on: b, fade: g }) => a == b && f == g,
            (Stop { fade: f }, Stop { fade: g }) => f == g,
            _ => false,
        }
    }
}

/// How long a feed that ran dry takes to come back, seconds.
const BACK_S: f32 = 0.05;

/// A gain moving linearly to its target.
#[derive(Clone, Copy, Debug)]
struct Gain {
    at: f32,
    to: f32,
    step: f32,
}

impl Gain {
    fn new(at: f32) -> Gain {
        Gain { at, to: at, step: 0.0 }
    }

    fn go(&mut self, to: f32, frames: f32) {
        self.to = to;
        self.step = (to - self.at).abs() / frames.max(1.0);
    }

    fn next(&mut self) -> f32 {
        self.at = if self.at < self.to { (self.at + self.step).min(self.to) } else { (self.at - self.step).max(self.to) };
        self.at
    }

    fn rests_at(&self, v: f32) -> bool {
        self.at == v && self.to == v
    }
}

#[derive(Clone, Debug)]
struct Playing {
    feed: Arc<Feed>,
    level: Gain,
    /// 0 to 1 over the level: holding, coming back from a dry feed.
    open: Gain,
    held: bool,
    leaving: bool,
    /// It has been heard (a feed that is still filling did not run dry).
    begun: bool,
}

impl Playing {
    /// Its next frame (None: it is over).
    fn next(&mut self, rate: f32) -> Option<[f32; 2]> {
        if self.held && self.open.rests_at(0.0) {
            return if self.leaving { None } else { Some([0.0; 2]) };
        }
        // (the end is read before the ring: what was written before it is then there)
        let complete = self.feed.complete.load(Ordering::Acquire);
        let Some(f) = self.feed.next() else {
            if complete || self.leaving {
                return None;
            }
            if std::mem::take(&mut self.begun) {
                self.feed.dry.fetch_add(1, Ordering::Relaxed);
            }
            let to = self.open.to;
            self.open = Gain::new(0.0);
            self.open.go(to, BACK_S * rate);
            return Some([0.0; 2]);
        };
        self.begun = true;
        let g = self.level.next() * self.open.next() * f32::from_bits(self.feed.gain.load(Ordering::Relaxed));
        if self.leaving && self.level.rests_at(0.0) {
            return None;
        }
        Some(f.map(|s| f32::from(s) / 32768.0 * g))
    }
}

/// The mixer's streams: the one that plays and those fading out.
#[derive(Clone, Debug, Default)]
pub(crate) struct Streams {
    playing: Vec<Playing>,
}

impl Streams {
    pub(crate) fn apply(&mut self, c: StreamCommand, rate: f32) {
        let frames = |s: f32| if s.is_finite() { s.max(0.0) * rate } else { 0.0 };
        match c {
            StreamCommand::Play { feed, level, fade } => {
                self.leave(frames(fade));
                let mut l = Gain::new(0.0);
                l.go(level.max(0.0), frames(fade));
                self.playing.push(Playing { feed, level: l, open: Gain::new(1.0), held: false, leaving: false, begun: false });
            }
            StreamCommand::Level { level, fade } => {
                for p in self.playing.iter_mut().filter(|p| !p.leaving) {
                    p.level.go(level.max(0.0), frames(fade));
                }
            }
            StreamCommand::Hold { on, fade } => {
                for p in self.playing.iter_mut().filter(|p| !p.leaving) {
                    p.held = on;
                    p.open.go(if on { 0.0 } else { 1.0 }, frames(fade));
                }
            }
            StreamCommand::Stop { fade } => self.leave(frames(fade)),
        }
    }

    fn leave(&mut self, frames: f32) {
        for p in self.playing.iter_mut().filter(|p| !p.leaving) {
            p.leaving = true;
            p.level.go(0.0, frames);
        }
    }

    /// Adds the streams to `out`.
    pub(crate) fn render(&mut self, out: &mut [[f32; 2]], rate: f32) {
        self.playing.retain_mut(|p| {
            for o in out.iter_mut() {
                let Some(f) = p.next(rate) else {
                    p.feed.close();
                    return false;
                };
                o[0] += f[0];
                o[1] += f[1];
            }
            true
        });
    }
}

/// Input frames on each side of an output frame that make it.
const HALF: usize = 16;
/// The kernel's places between two input frames.
const PLACES: usize = 256;

/// A stereo stream at one rate turned into another, a piece at a time: a sinc under a Blackman window, cut off under the
/// lower of the two rates' bands.
#[derive(Clone, Debug)]
pub struct Resampler {
    /// The two rates.
    from: usize,
    to: usize,
    /// The next output frame's place in `kept`, and the `to`ths of a frame past it (whole numbers: it never drifts).
    at: usize,
    part: usize,
    kept: Vec<[i16; 2]>,
    /// [`PLACES`] + 1 rows of 2 x [`HALF`] weights.
    kernel: Vec<f32>,
}

impl Resampler {
    pub fn new(from: u32, to: u32) -> Resampler {
        let (from, to) = (from.max(1), to.max(1));
        let cut = (f64::from(to) / f64::from(from)).min(1.0) * 0.95;
        let mut kernel = Vec::with_capacity((PLACES + 1) * 2 * HALF);
        for p in 0..=PLACES {
            let part = p as f64 / PLACES as f64;
            let row = (0..2 * HALF).map(|k| {
                // (the input frame k's distance from the output frame, which is `part` past frame HALF - 1)
                let x = k as f64 - (HALF - 1) as f64 - part;
                let w = (x / HALF as f64).clamp(-1.0, 1.0) * std::f64::consts::PI;
                let window = 0.42 + 0.5 * w.cos() + 0.08 * (2.0 * w).cos();
                let s = x * cut * std::f64::consts::PI;
                let sinc = if s.abs() < 1e-9 { 1.0 } else { s.sin() / s };
                cut * sinc * window
            });
            let row: Vec<f64> = row.collect();
            let sum: f64 = row.iter().sum();
            kernel.extend(row.iter().map(|w| (w / sum) as f32));
        }
        // (silence before the first frame)
        Resampler { from: from as usize, to: to as usize, at: HALF - 1, part: 0, kept: vec![[0; 2]; HALF - 1], kernel }
    }

    /// Takes `input` and adds what it makes to `out`.
    pub fn push(&mut self, input: &[[i16; 2]], out: &mut Vec<[i16; 2]>) {
        self.kept.extend_from_slice(input);
        while let Some(near) = self.kept.get(self.at + 1 - HALF..self.at + 1 + HALF) {
            let p = self.part as f64 / self.to as f64 * PLACES as f64;
            let (row, part) = (p as usize, p.fract() as f32);
            let weights = |r: usize| &self.kernel[r * 2 * HALF..(r + 1) * 2 * HALF];
            let mut sum = [0.0f32; 2];
            for ((f, a), b) in near.iter().zip(weights(row)).zip(weights((row + 1).min(PLACES))) {
                let w = a + (b - a) * part;
                sum[0] += f32::from(f[0]) * w;
                sum[1] += f32::from(f[1]) * w;
            }
            out.push(sum.map(|v| v.round().clamp(-32768.0, 32767.0) as i16));
            self.part += self.from;
            self.at += self.part / self.to;
            self.part %= self.to;
        }
        let done = (self.at + 1 - HALF).min(self.kept.len());
        self.kept.drain(..done);
        self.at -= done;
    }

    /// The last frames, with silence after them.
    pub fn finish(&mut self, out: &mut Vec<[i16; 2]>) {
        self.push(&[[0; 2]; HALF], out);
    }
}

#[cfg(test)]
mod tests;
