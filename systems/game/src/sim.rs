//! The game's tick on its own thread (THREADS): [`Sim`].
//!
//! The sim thread owns the [`Game`], its recording and the controllers' feed. A tick takes the input the window
//! gathered since the tick before (keyboard, mouse and commands in the order they came, from the shared inbox) and
//! the pads the game asks for (from the pad thread's [`PadFeed`]), is recorded, runs, and sends its [`Snapshot`] to
//! the window with the time the tick fell due. The window never touches the game: it pushes input, reads snapshots
//! and holds the ticks while the race picture converts on its worker. Every snapshot
//! goes over the channel in tick order (not just the newest), so the draw side always has the last two consecutive
//! ones to blend and sees every state change.
//!
//! **When the ticks run ([`Pace`]).** `Aligned` (the default): the window asks for the ticks due at each pass of
//! its loop and again just before it builds a picture ([`Sim::kick`]), and waits for the answer (a few tenths of a
//! millisecond; at most [`KICK_WAIT`], then it draws the snapshots it has): the ticks run when they ran on one
//! thread, so a key's wait to its tick and a tick's wait to its picture stay as they were. When the window stops
//! asking (a long frame, a stall, Windows' modal loop while the window is dragged), the sim thread runs the ticks
//! itself once they are [`STALL`] overdue, so the game does not stop with the window. `Free`
//! (`GTL_SIM_PACE=free`, a measuring aid): the sim thread runs each tick at its due time and the window only takes
//! the snapshots; on time, but a tick then waits for the next picture (a frame longer than a tick adds up to a
//! frame of latency).
//!
//! Determinism is the recording's: each tick's input is written before the tick runs, from the same items the tick
//! takes, so a replay runs the same ticks whichever thread ran them and whenever. When no thread can start,
//! [`Sim::kick`] runs the same ticks on the caller's thread (the loop as it was).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use engine_controller::feed::{PadFeed, Taken};
use engine_core::{MAX_TICKS_PER_FRAME, Observer, Pacer, Span};

use crate::record::Recorder;
use crate::{Game, GameEvent, InputItem, PadRead, Snapshot, TickInput};

/// The longest the window waits for the ticks it asked for (then it draws the snapshots it has; the ticks' results
/// come with the next look).
pub const KICK_WAIT: Duration = Duration::from_millis(4);
/// How far overdue a tick gets before the sim thread runs it without the window asking (`Aligned`).
pub const STALL: Duration = Duration::from_millis(100);

/// When the ticks run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pace {
    /// When the window asks (each pass of its loop, and just before a picture), or on their own past [`STALL`].
    Aligned,
    /// Each at its due time on the sim thread.
    Free,
}

impl Pace {
    /// `GTL_SIM_PACE=free|aligned` (a measuring aid; aligned when unset).
    pub fn from_env() -> Pace {
        match std::env::var("GTL_SIM_PACE").as_deref().map(str::trim) {
            Ok("free") => Pace::Free,
            _ => Pace::Aligned,
        }
    }
}

/// The input for the next tick, in the order it came, and when each keyboard or mouse item arrived.
#[derive(Default)]
struct Inbox {
    input: TickInput,
    at: Vec<Instant>,
}

/// The window's asks for the ticks due, and the sim's answers (numbered).
#[derive(Default)]
struct Kick {
    asked: u64,
    done: u64,
}

/// What the window and the sim thread share.
#[derive(Default)]
struct Shared {
    inbox: Mutex<Inbox>,
    /// The ticks are held (the race picture converts on its worker): the time passes, no tick falls due for it.
    hold: AtomicBool,
    /// The window is not in front: no controller vibrates.
    behind: AtomicBool,
    stop: AtomicBool,
    kick: Mutex<Kick>,
    /// Signals the sim thread (an ask, a stop).
    kicked: Condvar,
    /// Signals the window (an answer).
    answered: Condvar,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One tick, for the draw side.
pub struct Ticked {
    pub snapshot: Snapshot,
    /// When the tick fell due on the pacer's clock: a picture built at `t` shows `alpha = (t - due) / tick`.
    pub due: Instant,
    /// When the tick ended (its snapshot ready).
    pub done: Instant,
    /// The tick's time (the game's tick, the recorder, the snapshot) and its controller reads' (on the pad thread
    /// since the tick before), ns.
    pub sim_ns: u64,
    pub pads_ns: u64,
    /// The keyboard, mouse and controller input the tick took, and their waits from arriving to the tick's start
    /// (sum and most), ns.
    pub inputs: u32,
    pub input_wait_ns: u64,
    pub input_wait_max_ns: u64,
    /// The game asked to quit in this tick (the last one).
    pub quit: bool,
    /// It did for another career: which, and the session as it ended.
    pub leave: Option<Box<crate::garage::careers::Leave>>,
    /// HITCHLOG: the tick's time in parts, ns: taking the inbox (its lock's wait), the recorder (the input lines,
    /// the state's hash, its writes), the game's tick, the snapshot; and whether the sim ran it without the window's
    /// ask (a stall).
    pub inbox_ns: u64,
    pub record_ns: u64,
    pub game_ns: u64,
    pub snapshot_ns: u64,
    pub on_own: bool,
}

/// What the sim sends the window.
pub enum FromSim {
    Ticked(Box<Ticked>),
    /// The sim stopped with an error (the recording could not be ended).
    Failed(String),
}

/// The tick's observers (they run where the tick runs).
pub type Observers = Vec<Box<dyn Observer<GameEvent> + Send>>;

/// The tick's side: the game, its recording, the pads, the pace.
pub struct Core {
    game: Game,
    recorder: Option<Recorder>,
    pads: PadFeed,
    observers: Observers,
    pacer: Pacer,
    last: Instant,
    shared: Arc<Shared>,
}

impl Core {
    /// Runs the ticks due at `now` (at most [`MAX_TICKS_PER_FRAME`]; a stall is dropped, not raced), each one's
    /// result to `out`. False: the game quit.
    fn run_due(&mut self, now: Instant, on_own: bool, out: &mut dyn FnMut(Ticked)) -> bool {
        self.pads.poll();
        if self.shared.hold.load(Ordering::Acquire) {
            self.last = now;
            return true;
        }
        self.pacer
            .add(Span::from_duration(now.saturating_duration_since(self.last)));
        self.last = now;
        let tick = self.pacer.rate().tick();
        let mut n = 0;
        while n < MAX_TICKS_PER_FRAME && self.pacer.take() {
            n += 1;
            let t_tick = Instant::now();
            // the tick fell due when the time handed in passed it: now less what is left over
            let due = now.checked_sub(tick.mul_f64(self.pacer.pending())).unwrap_or(now);
            let (mut input, at) = {
                let mut b = lock(&self.shared.inbox);
                (std::mem::take(&mut b.input), std::mem::take(&mut b.at))
            };
            let ns = |a: Instant, b: Instant| b.saturating_duration_since(a).as_nanos() as u64;
            let t_inbox = Instant::now();
            let mut changed = Vec::new();
            for i in 0..4 {
                if self.game.pad_due(i) {
                    // the states seen since the last tick, the last one the state now
                    input.pads[i] = match self.pads.take(i, &mut changed) {
                        Taken::Unknown => PadRead::NotRead,
                        Taken::Empty => PadRead::Empty,
                        Taken::States(v) => PadRead::States(v),
                    };
                }
            }
            let (mut inputs, mut wait, mut wait_max) = (0u32, 0u64, 0u64);
            for a in at.iter().chain(&changed) {
                let ns = t_tick.saturating_duration_since(*a).as_nanos() as u64;
                inputs += 1;
                wait += ns;
                wait_max = wait_max.max(ns);
            }
            let t_rec = Instant::now();
            if let Some(r) = self.recorder.as_mut() {
                r.input(&self.game, &input);
            }
            let t_game = Instant::now();
            {
                let mut obs: Vec<&mut dyn Observer<GameEvent>> = self
                    .observers
                    .iter_mut()
                    .map(|o| o.as_mut() as &mut dyn Observer<GameEvent>)
                    .collect();
                self.game.tick(input, &mut obs);
            }
            let t_after = Instant::now();
            // (a word to the pad thread, which does the rest; held ticks and a game that ends are silence, and rest)
            let behind = self.shared.behind.load(Ordering::Acquire);
            self.pads.shake(if behind { Default::default() } else { self.game.motors() });
            self.game.shakes = self.pads.shakes();
            if let Some(r) = self.recorder.as_mut() {
                r.after(&self.game);
            }
            let t_snap = Instant::now();
            let snapshot = self.game.snapshot().clone();
            let quit = self.game.quit();
            let done = Instant::now();
            out(Ticked {
                snapshot,
                due,
                done,
                sim_ns: done.duration_since(t_tick).as_nanos() as u64,
                pads_ns: self.pads.read_ns(),
                inputs,
                input_wait_ns: wait,
                input_wait_max_ns: wait_max,
                quit,
                leave: self.game.leaving(),
                inbox_ns: ns(t_tick, t_inbox),
                record_ns: ns(t_rec, t_game) + ns(t_after, t_snap),
                game_ns: ns(t_game, t_after),
                snapshot_ns: ns(t_snap, done),
                on_own,
            });
            if quit {
                return false;
            }
        }
        true
    }

    /// The time until the sim thread looks again on its own: while held, 2 ms (the hold is a flag); `Free`: to the
    /// next tick's due time, at most 4 ms; `Aligned`: to the next tick being [`STALL`] overdue (the window asks
    /// before that, unless it stalls).
    fn wait(&self, pace: Pace, now: Instant) -> Duration {
        if self.shared.hold.load(Ordering::Acquire) {
            return Duration::from_millis(2);
        }
        // ticks' worth of time not yet handed in, plus what is: the next tick falls due at 1
        let rate = self.pacer.rate();
        let behind = self.pacer.pending() + rate.ticks_of(now.saturating_duration_since(self.last).as_secs_f64());
        let to_due = Duration::from_secs_f64(rate.seconds_of((1.0 - behind).max(0.0)));
        match pace {
            Pace::Free => to_due.min(Duration::from_millis(4)),
            Pace::Aligned => to_due + STALL,
        }
    }

    /// `Aligned`: a tick is [`STALL`] overdue (the window has not asked for it).
    fn stalled(&self, now: Instant) -> bool {
        if self.shared.hold.load(Ordering::Acquire) {
            return false;
        }
        let rate = self.pacer.rate();
        let behind = self.pacer.pending() + rate.ticks_of(now.saturating_duration_since(self.last).as_secs_f64());
        behind >= 1.0 + rate.ticks_of(STALL.as_secs_f64())
    }

    /// Ends the recording (its `end` line).
    fn end(&mut self) -> Result<(), String> {
        match self.recorder.as_mut() {
            Some(r) => r.end(),
            None => Ok(()),
        }
    }
}

enum Run {
    Thread(std::thread::JoinHandle<()>),
    /// No thread: the caller runs the ticks ([`Sim::kick`]).
    Inline(Box<Core>, mpsc::Sender<FromSim>),
    Stopped,
}

/// The game's tick, on the sim thread (or the caller's when no thread can start).
pub struct Sim {
    shared: Arc<Shared>,
    rx: mpsc::Receiver<FromSim>,
    run: Run,
    pace: Pace,
    /// Why the ticks run on the caller's thread (None: on their own).
    note: Option<String>,
    /// The controllers are read on the pad thread.
    pads_threaded: bool,
}

impl Sim {
    /// The tick started on its own thread over `game`: `pending` the input gathered before (the first tick takes
    /// it), `wake` called after each tick the window did not ask for (its event loop is woken to take it).
    pub fn start(
        game: Game,
        recorder: Option<Recorder>,
        pads: PadFeed,
        observers: Observers,
        pending: TickInput,
        pace: Pace,
        wake: Box<dyn Fn() + Send>,
    ) -> Sim {
        let shared = Arc::new(Shared::default());
        lock(&shared.inbox).input = pending;
        let pads_threaded = pads.threaded();
        let (tx, rx) = mpsc::channel();
        let core = Core {
            pacer: Pacer::new(game.clock.rate()),
            game,
            recorder,
            pads,
            observers,
            last: Instant::now(),
            shared: shared.clone(),
        };
        // the core goes to the thread through a slot of its own, so it comes back when the thread cannot start
        let slot = Arc::new(Mutex::new(Some(core)));
        let theirs = slot.clone();
        let their_tx = tx.clone();
        let spawned = std::thread::Builder::new().name("sim".into()).spawn(move || {
            let core = lock(&theirs).take();
            if let Some(c) = core {
                run(c, pace, &their_tx, wake.as_ref());
            }
        });
        let (run, note) = match spawned {
            Ok(h) => (Run::Thread(h), None),
            Err(e) => match lock(&slot).take() {
                Some(c) => (
                    Run::Inline(Box::new(c), tx),
                    Some(format!(
                        "no thread for the game's tick ({e}): it runs on the window's thread"
                    )),
                ),
                None => (Run::Stopped, Some(format!("the game's tick did not start: {e}"))),
            },
        };
        Sim {
            shared,
            rx,
            run,
            pace,
            note,
            pads_threaded,
        }
    }

    /// Why the tick runs on the caller's thread, or did not start (None: on its own thread).
    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    /// Whether the tick runs on its own thread.
    pub fn threaded(&self) -> bool {
        matches!(self.run, Run::Thread(_))
    }

    /// When the ticks run.
    pub fn pace(&self) -> Pace {
        self.pace
    }

    /// Whether the controllers are read on the pad thread.
    pub fn pads_threaded(&self) -> bool {
        self.pads_threaded
    }

    /// Without a thread: the time until the next tick falls due (zero with a thread: it keeps its own time).
    pub fn until_next(&self) -> Duration {
        match &self.run {
            Run::Inline(core, _) => core.pacer.until_next(),
            _ => Duration::ZERO,
        }
    }

    /// An input item for the next tick; `at`: when it arrived (keyboard and mouse: its wait to the tick is
    /// measured).
    pub fn push(&self, item: InputItem, at: Option<Instant>) {
        let mut b = lock(&self.shared.inbox);
        b.input.items.push(item);
        if let Some(t) = at {
            b.at.push(t);
        }
    }

    /// Holds the ticks (true) or lets them run again.
    pub fn hold(&self, on: bool) {
        self.shared.hold.store(on, Ordering::Release);
    }

    /// The window went behind others (true), where no controller vibrates, or came to the front.
    pub fn behind(&self, is: bool) {
        self.shared.behind.store(is, Ordering::Release);
    }

    /// The ticks due now: run on the sim thread, waited for up to `wait` (`Aligned`; `Free` runs them on time by
    /// itself), or run here when there is no thread. Their results come through [`Sim::next`]. Returns the time
    /// spent waiting.
    pub fn kick(&mut self, wait: Duration) -> Duration {
        let t0 = Instant::now();
        match &mut self.run {
            Run::Inline(core, tx) => {
                let go_on = core.run_due(t0, false, &mut |t| {
                    let _ = tx.send(FromSim::Ticked(Box::new(t)));
                });
                if !go_on {
                    if let Err(e) = core.end() {
                        let _ = tx.send(FromSim::Failed(format!("recording: {e}")));
                    }
                    self.run = Run::Stopped;
                }
                Duration::ZERO
            }
            Run::Thread(_) if self.pace == Pace::Aligned => {
                let mut k = lock(&self.shared.kick);
                k.asked += 1;
                let want = k.asked;
                self.shared.kicked.notify_one();
                let deadline = t0 + wait;
                while k.done < want {
                    let left = deadline.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        break;
                    }
                    k = self
                        .shared
                        .answered
                        .wait_timeout(k, left)
                        .unwrap_or_else(PoisonError::into_inner)
                        .0;
                }
                t0.elapsed()
            }
            _ => Duration::ZERO,
        }
    }

    /// The next result waiting (None: none yet). Err: the sim thread is gone without a word (it panicked).
    pub fn next(&self) -> Result<Option<FromSim>, String> {
        match self.rx.try_recv() {
            Ok(m) => Ok(Some(m)),
            Err(mpsc::TryRecvError::Empty) => Ok(None),
            Err(mpsc::TryRecvError::Disconnected) => match self.run {
                Run::Thread(_) => Err("the game's thread stopped (see the panic above)".into()),
                _ => Ok(None),
            },
        }
    }

    /// Stops the tick and waits for it: the recording ended. Done once; also on drop.
    pub fn stop(&mut self) -> Result<(), String> {
        self.shared.stop.store(true, Ordering::Release);
        {
            let _k = lock(&self.shared.kick);
            self.shared.kicked.notify_all();
        }
        match std::mem::replace(&mut self.run, Run::Stopped) {
            Run::Thread(h) => h
                .join()
                .map_err(|_| "the game's thread stopped (see the panic above)".to_string()),
            Run::Inline(mut core, _) => core.end(),
            Run::Stopped => Ok(()),
        }
    }
}

impl Drop for Sim {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

/// The sim thread, until stopped or the game quits: `Aligned`, the ticks due at each ask (answered), or on its own
/// once a tick is [`STALL`] overdue; `Free`, the ticks due at each look, then a sleep to the next. The recording is
/// ended before the thread ends.
fn run(mut core: Core, pace: Pace, tx: &mpsc::Sender<FromSim>, wake: &dyn Fn()) {
    let shared = core.shared.clone();
    let mut k = lock(&shared.kick);
    while !shared.stop.load(Ordering::Acquire) {
        let now = Instant::now();
        let asked = k.asked;
        let kicked = asked > k.done;
        let on_own = match pace {
            Pace::Free => true,
            Pace::Aligned => core.stalled(now),
        };
        if kicked || on_own {
            drop(k);
            let go_on = core.run_due(now, !kicked && pace == Pace::Aligned, &mut |t| {
                let _ = tx.send(FromSim::Ticked(Box::new(t)));
                if !kicked {
                    // nobody asked: the window is woken to take it
                    wake();
                }
            });
            k = lock(&shared.kick);
            if kicked {
                k.done = asked;
                shared.answered.notify_all();
            }
            if !go_on {
                break;
            }
            if pace == Pace::Free {
                // a precise sleep to the next tick (a condvar's timeout can be a whole OS timer period late)
                drop(k);
                std::thread::sleep(core.wait(pace, Instant::now()));
                k = lock(&shared.kick);
            }
            continue;
        }
        let wait = core.wait(pace, now);
        k = shared
            .kicked
            .wait_timeout(k, wait)
            .unwrap_or_else(PoisonError::into_inner)
            .0;
    }
    // answer any ask still waiting (the window does not wait past KICK_WAIT anyway)
    k.done = k.asked;
    shared.answered.notify_all();
    drop(k);
    if let Err(e) = core.end() {
        let _ = tx.send(FromSim::Failed(format!("recording: {e}")));
        wake();
    }
}

#[cfg(test)]
mod tests;
