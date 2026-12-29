//! The controllers read on their own thread: [`PadFeed`].
//!
//! An empty XInput slot's read is slow on some systems, so no read happens on the window's thread. The pad thread
//! reads each slot with a controller every millisecond and an empty slot every half second, and keeps per slot the
//! latest state and the states seen since the last take. A tick takes, for each slot the game asks for, the states
//! seen since the last tick (a press and release between two ticks gives both), oldest first, ending with the state
//! now; or the slot empty. When the thread cannot start, or XInput is not loaded, the reads happen on the caller's
//! thread ([`PadFeed::poll`] every pass, [`PadFeed::take`] at the tick).
//!
//! The other way go the motors: the tick leaves what each slot's should do ([`PadFeed::shake`]) and waits for
//! nothing; the pad thread sends it, and tells every controller to rest when it ends, however it ends.

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::PadSnapshot;
use crate::pads::Pads;
use crate::rumble::{Motors, SILENT, Shaker};

/// How often a slot with a controller is read.
const POLL: Duration = Duration::from_millis(1);
/// How often an empty slot is checked (XInput's guidance: an empty slot's read is slow on some systems).
pub(crate) const EMPTY_EVERY: Duration = Duration::from_millis(500);

/// Where controller states come from: the system's controllers, or a test's.
pub trait PadSource: Send {
    /// Slot `i`'s state now (None: nothing there).
    fn read(&self, i: usize) -> Option<PadSnapshot>;
    /// Why no controller can be read (None: they can).
    fn error(&self) -> Option<String>;
    /// Slot `i`'s motors from now on; false: not taken.
    fn shake(&self, _i: usize, _m: Motors) -> bool {
        false
    }
    /// Whether slot `i`'s controller has motors (None: not known, or nothing there).
    fn shakes(&self, _i: usize) -> Option<bool> {
        None
    }
    /// How often an empty slot is read (half a second unless the source says otherwise).
    fn empty_every(&self) -> Duration {
        EMPTY_EVERY
    }
}

impl PadSource for Pads {
    fn read(&self, i: usize) -> Option<PadSnapshot> {
        Pads::read(self, i)
    }

    fn error(&self) -> Option<String> {
        Pads::error(self).map(str::to_string)
    }

    fn shake(&self, i: usize, m: Motors) -> bool {
        Pads::shake(self, i, m)
    }

    fn shakes(&self, i: usize) -> Option<bool> {
        Pads::shakes(self, i)
    }
}

/// What a slot gave a tick.
#[derive(Clone, Debug, PartialEq)]
pub enum Taken {
    /// Not read yet (the pad thread has not checked the slot since it started).
    Unknown,
    /// Nothing in the slot.
    Empty,
    /// The states since the last take, oldest first, the last one the state now.
    States(Vec<PadSnapshot>),
}

/// One slot's reads since the last take.
#[derive(Debug, Default)]
struct Slot {
    checked: bool,
    now: Option<PadSnapshot>,
    seen: Vec<PadSnapshot>,
    /// When each change in `seen` was first read (for the input's wait to its tick).
    changed: Vec<Instant>,
}

impl Slot {
    /// A read at `at`: `state` the slot's state (None: empty).
    fn read(&mut self, state: Option<PadSnapshot>, at: Instant) {
        self.checked = true;
        if let Some(p) = state {
            if self.seen.last() != Some(&p) {
                self.seen.push(p);
            }
            if self.now != Some(p) {
                self.changed.push(at);
            }
        }
        self.now = state;
    }

    /// The slot's list for a tick (the times its changes were read into `changed`).
    fn take(&mut self, changed: &mut Vec<Instant>) -> Taken {
        changed.append(&mut self.changed);
        if !self.checked {
            return Taken::Unknown;
        }
        let mut v = std::mem::take(&mut self.seen);
        match self.now {
            Some(p) => {
                if v.last() != Some(&p) {
                    v.push(p);
                }
                Taken::States(v)
            }
            None => Taken::Empty,
        }
    }
}

/// What the pad thread and its owner share.
struct Shared {
    /// The motors the game wants, 16 bits a slot ([`Motors::pack`]), and when it said so, ms from `start`.
    motors: AtomicU64,
    said_ms: AtomicU64,
    start: Instant,
    /// Whether each slot's controller has motors: 0 not known, 1 no, 2 yes.
    shakes: [AtomicU8; 4],
    slots: Mutex<[Slot; 4]>,
    stop: AtomicBool,
    /// The pad thread's time in reads, ns, since the last [`PadFeed::read_ns`].
    read_ns: AtomicU64,
}

impl Default for Shared {
    fn default() -> Self {
        Shared {
            motors: AtomicU64::new(0),
            said_ms: AtomicU64::new(0),
            start: Instant::now(),
            shakes: Default::default(),
            slots: Default::default(),
            stop: AtomicBool::new(false),
            read_ns: AtomicU64::new(0),
        }
    }
}

impl Shared {
    /// What slot `i`'s motors are to do at `now`: rest, when the game has been silent.
    fn motors(&self, i: usize, now: Instant) -> Motors {
        let said = self.start + Duration::from_millis(self.said_ms.load(Ordering::Acquire));
        if now.saturating_duration_since(said) > SILENT {
            return Motors::OFF;
        }
        Motors::unpack((self.motors.load(Ordering::Acquire) >> (16 * i)) as u16)
    }

    fn slots(&self) -> std::sync::MutexGuard<'_, [Slot; 4]> {
        self.slots.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The controllers' states for the ticks: read on the pad thread, or on the caller's when it cannot run.
pub struct PadFeed {
    shared: Arc<Shared>,
    thread: Option<std::thread::JoinHandle<()>>,
    /// Read on the caller's thread: no pad thread (it could not start, or there is nothing to read).
    inline: Option<Box<dyn PadSource>>,
    /// The source reads controllers (false: no XInput; every slot is empty).
    readable: bool,
    error: Option<String>,
    /// The caller's own reads' time, ns (inline).
    inline_ns: u64,
    /// What the controllers were told, when the caller's thread tells them.
    shakers: [Shaker; 4],
}

impl PadFeed {
    /// The system's controllers, on the pad thread: on Windows XInput's and, with `playstation`, Sony's own beside
    /// them. What happens with those goes to `log`.
    pub fn start(playstation: bool, log: fn(&str)) -> PadFeed {
        let pads = Pads::new();
        #[cfg(windows)]
        if playstation {
            use crate::playstation::{hid::System, pads::PlayStation};
            match PlayStation::start(System::open, log) {
                Ok(sony) => {
                    if let Some(e) = pads.error() {
                        log(e);
                    }
                    return PadFeed::start_with(Box::new(crate::same::Together::new(Box::new(pads), Box::new(sony), log)));
                }
                Err(e) => log(&format!("controllers: DualSense and DualShock 4 are not read directly: {e}")),
            }
        } else {
            log("controllers: DualSense and DualShock 4 are not read directly (playstation-pads = off)");
        }
        // (elsewhere the system's own drivers read them)
        let _ = (playstation, log);
        PadFeed::start_with(Box::new(pads))
    }

    /// `source`'s controllers, on the pad thread (none when the source reads nothing: its error says why).
    pub fn start_with(source: Box<dyn PadSource>) -> PadFeed {
        let error = source.error();
        let shared = Arc::new(Shared::default());
        let mut feed = PadFeed {
            shared: shared.clone(),
            thread: None,
            inline: None,
            readable: error.is_none(),
            error,
            inline_ns: 0,
            shakers: Default::default(),
        };
        if !feed.readable {
            // nothing to read: no thread; every take says the slot is empty
            feed.inline = Some(source);
            return feed;
        }
        // the source goes to the thread through a slot of its own, so it comes back when the thread cannot start
        let handoff = Arc::new(Mutex::new(Some(source)));
        let theirs = handoff.clone();
        let spawned = std::thread::Builder::new().name("pads".into()).spawn(move || {
            let source = theirs.lock().unwrap_or_else(PoisonError::into_inner).take();
            if let Some(s) = source {
                run(s.as_ref(), &shared);
            }
        });
        match spawned {
            Ok(h) => feed.thread = Some(h),
            Err(e) => {
                feed.error = Some(format!(
                    "no controller thread ({e}): controllers read on the window's thread"
                ));
                feed.inline = handoff.lock().unwrap_or_else(PoisonError::into_inner).take();
            }
        }
        feed
    }

    /// Why controllers are not read, or not on their own thread (None: they are).
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Whether the reads run on the pad thread.
    pub fn threaded(&self) -> bool {
        self.thread.is_some()
    }

    /// Once a pass of the caller's loop, for the reads on the caller's thread: the slots with a controller read (a
    /// change waits for the next tick, so no press is lost between ticks); an empty slot is read only when a tick
    /// takes it. Does nothing when the pad thread reads.
    pub fn poll(&mut self) {
        let Some(src) = self.inline.as_ref().filter(|_| self.readable) else {
            return;
        };
        let mut slots = self.shared.slots();
        for (i, s) in slots.iter_mut().enumerate() {
            if s.now.is_some() {
                let t0 = Instant::now();
                let state = src.read(i);
                let at = Instant::now();
                self.inline_ns += at.duration_since(t0).as_nanos() as u64;
                s.read(state, at);
            }
        }
    }

    /// Slot `i`'s list for a tick that reads it; the times its changes were first read go into `changed`.
    pub fn take(&mut self, i: usize, changed: &mut Vec<Instant>) -> Taken {
        if !self.readable {
            return Taken::Empty;
        }
        if let Some(src) = self.inline.as_ref() {
            // read on the caller's thread: the state now, as the window read it at the tick
            let t0 = Instant::now();
            let state = src.read(i);
            let at = Instant::now();
            self.inline_ns += at.duration_since(t0).as_nanos() as u64;
            if let Some(s) = self.shared.slots().get_mut(i) {
                s.read(state, at);
            }
        }
        self.shared.slots().get_mut(i).map_or(Taken::Empty, |s| s.take(changed))
    }

    /// What each slot's motors do from now on, until the next word or a quarter second without one. Waits for
    /// nothing.
    pub fn shake(&mut self, motors: [Motors; 4]) {
        let all = motors.iter().rev().fold(0u64, |n, m| n << 16 | u64::from(m.pack()));
        let now = Instant::now();
        self.shared.motors.store(all, Ordering::Release);
        self.shared.said_ms.store(now.duration_since(self.shared.start).as_millis() as u64, Ordering::Release);
        if let Some(src) = self.inline.as_ref().filter(|_| self.readable) {
            for (i, (s, m)) in self.shakers.iter_mut().zip(motors).enumerate() {
                send(src.as_ref(), i, s, m, now);
            }
        }
    }

    /// Whether each slot's controller has motors (None: not known, or nothing there).
    pub fn shakes(&self) -> [Option<bool>; 4] {
        std::array::from_fn(|i| match self.shared.shakes[i].load(Ordering::Relaxed) {
            0 => None,
            n => Some(n == 2),
        })
    }

    /// The time spent reading controllers since the last call, ns (on the pad thread, or the caller's).
    pub fn read_ns(&mut self) -> u64 {
        std::mem::take(&mut self.inline_ns) + self.shared.read_ns.swap(0, Ordering::Relaxed)
    }
}

impl Drop for PadFeed {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
        if let Some(src) = self.inline.as_ref().filter(|_| self.readable) {
            rest(src.as_ref(), &self.shakers);
        }
    }
}

/// Slot `i`'s motors sent, if it is time.
fn send(src: &dyn PadSource, i: usize, s: &mut Shaker, want: Motors, now: Instant) {
    if s.due(want, now) {
        let taken = src.shake(i, want);
        s.sent(want, taken, now);
    }
}

/// Every controller that was not told to rest last is told so.
fn rest(src: &dyn PadSource, shakers: &[Shaker; 4]) {
    let late = Instant::now() + Duration::from_secs(1);
    for (i, s) in shakers.iter().enumerate() {
        if s.due(Motors::OFF, late) {
            let _ = src.shake(i, Motors::OFF);
        }
    }
}

/// The pad thread's controllers: at its end, also by a panic, their motors rest.
struct Told<'a>(&'a dyn PadSource, [Shaker; 4]);

impl Drop for Told<'_> {
    fn drop(&mut self) {
        rest(self.0, &self.1);
    }
}

/// The pad thread: each slot with a controller every [`POLL`], each empty slot every [`EMPTY_EVERY`], until stopped.
fn run(src: &dyn PadSource, shared: &Shared) {
    let mut next_empty: [Option<Instant>; 4] = [None; 4];
    let mut has = [false; 4];
    let mut told = Told(src, Default::default());
    while !shared.stop.load(Ordering::Relaxed) {
        let now = Instant::now();
        for i in 0..4 {
            if !has[i] && next_empty[i].is_some_and(|t| now < t) {
                continue;
            }
            let t0 = Instant::now();
            let state = src.read(i);
            let at = Instant::now();
            shared
                .read_ns
                .fetch_add(at.duration_since(t0).as_nanos() as u64, Ordering::Relaxed);
            if has[i] != state.is_some() {
                has[i] = state.is_some();
                shared.shakes[i].store(src.shakes(i).map_or(0, |y| 1 + u8::from(y)), Ordering::Relaxed);
                if !has[i] {
                    told.1[i].gone();
                }
            }
            if state.is_none() {
                next_empty[i] = Some(at + src.empty_every());
            } else {
                send(src, i, &mut told.1[i], shared.motors(i, at), at);
            }
            if let Some(s) = shared.slots().get_mut(i) {
                s.read(state, at);
            }
        }
        // with no controller, sleep to the next empty-slot check (at most 20 ms, to stop promptly)
        let wait = if has.iter().any(|h| *h) {
            POLL
        } else {
            next_empty
                .iter()
                .flatten()
                .min()
                .map_or(POLL, |t| t.saturating_duration_since(Instant::now()))
                .clamp(POLL, Duration::from_millis(20))
        };
        std::thread::sleep(wait);
    }
}

#[cfg(test)]
mod tests;
