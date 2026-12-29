//! File writes off the caller's thread, and what they cost.
//!
//! **The writer.** One `writer` thread writes the caller's files (a log and its copy on stderr, where a Windows
//! console can hold a write for as long as it likes; a recording; settings). Which files there are is the caller's:
//! it gives each a [`Kind`] (a slot for the counts, and whether its lines may be dropped). A caller hands the writer
//! bytes for a [`Target`] ([`Target::append`]) or a job ([`run`]) and goes on: the queue is a list under a mutex held
//! only to push or to take the whole list, never during a write, so the caller never waits for the disk. Items are
//! written in the order they were handed in. The queue is bounded for the kinds made with [`Kind::bounded`] only:
//! past 16 MiB waiting, their lines are dropped and counted ([`Counts::dropped`]); the others are never dropped.
//! [`flush`] (and [`Target::flush`]) waits until everything handed in before it is written: at the end of a session
//! (the recording's `end` line, Quit, the program's exit). When the thread cannot start, every write happens on the
//! caller's thread.
//!
//! **The counts.** Every write, here or on the caller's thread, is timed by its file ([`Kind`]) and the thread that
//! made it ([`Role`]: the window's, the sim's, the writer's, another), and every hand-over's time on the handing
//! thread (the queue's lock included). Relaxed atomics only; the window reads them after each present
//! ([`Counts::now`], [`Counts::since`]). The most for one write is kept per file and thread until read
//! ([`take_max`]).

use std::collections::VecDeque;
use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

/// The most bytes waiting for the writer before the lines of bounded kinds are dropped (the other kinds still go
/// in).
const MAX_QUEUED: usize = 16 << 20;

/// The most kinds of file a caller can name.
const MAX_KINDS: usize = 8;

/// A kind of file, named by the caller: its slot in the counts, and whether its lines may be dropped when the
/// writer is far behind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Kind {
    slot: u8,
    bounded: bool,
}

impl Kind {
    /// A kind whose writes are never dropped. `slot`: below 8 (a larger one shares the last slot).
    pub const fn new(slot: u8) -> Kind {
        Kind {
            slot: if slot as usize >= MAX_KINDS { (MAX_KINDS - 1) as u8 } else { slot },
            bounded: false,
        }
    }

    /// A kind whose lines are dropped (and counted) while more than 16 MiB wait: a log.
    pub const fn bounded(slot: u8) -> Kind {
        Kind {
            bounded: true,
            ..Kind::new(slot)
        }
    }

    /// The kind's slot in [`Counts`] and [`Max`].
    pub const fn slot(self) -> usize {
        self.slot as usize
    }
}

/// Which thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// The process's main thread (a game's window).
    Window,
    /// The thread named `sim` (a game's tick).
    Sim,
    /// The writer.
    Writer,
    Other,
}

pub const ROLES: [Role; 4] = [Role::Window, Role::Sim, Role::Writer, Role::Other];

impl Role {
    pub fn name(self) -> &'static str {
        match self {
            Role::Window => "window",
            Role::Sim => "sim",
            Role::Writer => "writer",
            Role::Other => "other",
        }
    }

    /// The calling thread's role, by its name (`main`, `sim`, `writer`).
    pub(crate) fn current() -> Role {
        thread_local! {
            static ROLE: Role = match std::thread::current().name() {
                Some("main") => Role::Window,
                Some("sim") => Role::Sim,
                Some(WRITER) => Role::Writer,
                _ => Role::Other,
            };
        }
        ROLE.with(|r| *r)
    }
}

const WRITER: &str = "writer";
const NK: usize = MAX_KINDS;
const NR: usize = ROLES.len();

struct Stats {
    count: [[AtomicU64; NR]; NK],
    ns: [[AtomicU64; NR]; NK],
    max: [[AtomicU64; NR]; NK],
    queued: [AtomicU64; NR],
    queued_ns: [AtomicU64; NR],
    queued_max: [AtomicU64; NR],
    dropped: AtomicU64,
}

static S: Stats = Stats {
    count: [const { [const { AtomicU64::new(0) }; NR] }; NK],
    ns: [const { [const { AtomicU64::new(0) }; NR] }; NK],
    max: [const { [const { AtomicU64::new(0) }; NR] }; NK],
    queued: [const { AtomicU64::new(0) }; NR],
    queued_ns: [const { AtomicU64::new(0) }; NR],
    queued_max: [const { AtomicU64::new(0) }; NR],
    dropped: AtomicU64::new(0),
};

fn ns_since(t0: Instant) -> u64 {
    u64::try_from(t0.elapsed().as_nanos()).unwrap_or(u64::MAX)
}

/// A write of `kind` on this thread that took `ns`.
pub(crate) fn note(kind: Kind, ns: u64) {
    let (k, r) = (kind.slot(), Role::current() as usize);
    S.count[k][r].fetch_add(1, Relaxed);
    S.ns[k][r].fetch_add(ns, Relaxed);
    S.max[k][r].fetch_max(ns, Relaxed);
}

/// Runs `write` (a file write of `kind`) on this thread, timed.
pub fn timed<R>(kind: Kind, write: impl FnOnce() -> R) -> R {
    let t0 = Instant::now();
    let r = write();
    note(kind, ns_since(t0));
    r
}

fn note_queued(ns: u64) {
    let r = Role::current() as usize;
    S.queued[r].fetch_add(1, Relaxed);
    S.queued_ns[r].fetch_add(ns, Relaxed);
    S.queued_max[r].fetch_max(ns, Relaxed);
}

/// The counters now (sums; [`take_max`] for the most).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub count: [[u64; NR]; NK],
    pub ns: [[u64; NR]; NK],
    /// Hand-overs to the writer by the handing thread, and their time (the queue's lock included).
    pub queued: [u64; NR],
    pub queued_ns: [u64; NR],
    /// Bytes of bounded kinds dropped (the writer was 16 MiB behind).
    pub dropped: u64,
}

impl Counts {
    pub fn now() -> Counts {
        Counts {
            count: std::array::from_fn(|k| std::array::from_fn(|r| S.count[k][r].load(Relaxed))),
            ns: std::array::from_fn(|k| std::array::from_fn(|r| S.ns[k][r].load(Relaxed))),
            queued: std::array::from_fn(|r| S.queued[r].load(Relaxed)),
            queued_ns: std::array::from_fn(|r| S.queued_ns[r].load(Relaxed)),
            dropped: S.dropped.load(Relaxed),
        }
    }

    /// What changed from `earlier` to `self`.
    pub fn since(&self, earlier: &Counts) -> Counts {
        let d = |a: u64, b: u64| a.saturating_sub(b);
        Counts {
            count: std::array::from_fn(|k| std::array::from_fn(|r| d(self.count[k][r], earlier.count[k][r]))),
            ns: std::array::from_fn(|k| std::array::from_fn(|r| d(self.ns[k][r], earlier.ns[k][r]))),
            queued: std::array::from_fn(|r| d(self.queued[r], earlier.queued[r])),
            queued_ns: std::array::from_fn(|r| d(self.queued_ns[r], earlier.queued_ns[r])),
            dropped: d(self.dropped, earlier.dropped),
        }
    }

    /// Writes of `kind` on `role`: (count, ns).
    pub fn get(&self, kind: Kind, role: Role) -> (u64, u64) {
        (
            self.count[kind.slot()][role as usize],
            self.ns[kind.slot()][role as usize],
        )
    }

    /// The time `role` spent in writes of any file, ns.
    pub fn role_ns(&self, role: Role) -> u64 {
        (0..NK).map(|k| self.ns[k][role as usize]).sum()
    }
}

/// The most for one write per file and thread (`[the kind's slot][role]`), and for one hand-over per thread, ns.
pub type Max = ([[u64; NR]; NK], [u64; NR]);

/// The most for one write per file and thread, and for one hand-over per thread, since the last call (ns);
/// read and reset (one reader).
pub fn take_max() -> Max {
    (
        std::array::from_fn(|k| std::array::from_fn(|r| S.max[k][r].swap(0, Relaxed))),
        std::array::from_fn(|r| S.queued_max[r].swap(0, Relaxed)),
    )
}

// ---- the writer ----

#[derive(Clone)]
enum Dest {
    File(Arc<Mutex<File>>),
    Stderr,
}

/// A file the writer appends to.
#[derive(Clone)]
pub struct Target {
    kind: Kind,
    dest: Dest,
    /// The first write that failed (the caller has gone on: [`Target::error`] says it later).
    failed: Arc<Mutex<Option<String>>>,
}

type Job = Box<dyn FnOnce() + Send>;

enum Item {
    Bytes(Target, Vec<u8>),
    Job(Kind, Job),
    Done(Arc<(Mutex<bool>, Condvar)>),
}

#[derive(Default)]
struct Queue {
    items: VecDeque<Item>,
    bytes: usize,
}

struct Writer {
    queue: Mutex<Queue>,
    ready: Condvar,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The writer thread (started at the first use; None: it could not start, writes happen on the caller's thread).
fn writer() -> Option<&'static Writer> {
    static W: OnceLock<Option<&'static Writer>> = OnceLock::new();
    *W.get_or_init(|| {
        let w: &'static Writer = Box::leak(Box::new(Writer {
            queue: Mutex::new(Queue::default()),
            ready: Condvar::new(),
        }));
        std::thread::Builder::new()
            .name(WRITER.into())
            .spawn(move || writer_loop(w))
            .ok()
            .map(|_| w)
    })
}

fn writer_loop(w: &Writer) {
    loop {
        let items = {
            let mut q = lock(&w.queue);
            while q.items.is_empty() {
                q = w.ready.wait(q).unwrap_or_else(PoisonError::into_inner);
            }
            q.bytes = 0;
            std::mem::take(&mut q.items)
        };
        for it in items {
            write_item(it);
        }
    }
}

fn write_item(it: Item) {
    match it {
        Item::Bytes(t, b) => t.write_now(&b),
        Item::Job(kind, job) => timed(kind, job),
        Item::Done(d) => {
            *lock(&d.0) = true;
            d.1.notify_all();
        }
    }
}

/// Hands `it` to the writer (`bytes`: its size, for the bound); on this thread when there is no writer.
fn hand(it: Item, bytes: usize) {
    let Some(w) = writer() else {
        write_item(it);
        return;
    };
    let t0 = Instant::now();
    {
        let mut q = lock(&w.queue);
        if let Item::Bytes(t, b) = &it
            && t.kind.bounded
            && q.bytes + bytes > MAX_QUEUED
        {
            S.dropped.fetch_add(b.len() as u64, Relaxed);
            return;
        }
        q.bytes += bytes;
        // bytes for the same file as the last item join it (one write)
        match (q.items.back_mut(), it) {
            (Some(Item::Bytes(lt, lb)), Item::Bytes(t, b)) if lt.same(&t) => lb.extend_from_slice(&b),
            (_, it) => q.items.push_back(it),
        }
        w.ready.notify_one();
    }
    note_queued(ns_since(t0));
}

impl Target {
    /// `path` made (emptied if it is there) on this thread.
    pub fn create(path: &Path, kind: Kind) -> std::io::Result<Target> {
        Ok(Target::file(File::create(path)?, kind))
    }

    /// An open file.
    pub fn file(f: File, kind: Kind) -> Target {
        Target {
            kind,
            dest: Dest::File(Arc::new(Mutex::new(f))),
            failed: Arc::default(),
        }
    }

    /// stderr, counted as `kind`.
    pub fn stderr(kind: Kind) -> Target {
        Target {
            kind,
            dest: Dest::Stderr,
            failed: Arc::default(),
        }
    }

    /// The first write to this file that failed (None: none so far).
    pub fn error(&self) -> Option<String> {
        lock(&self.failed).clone()
    }

    fn same(&self, o: &Target) -> bool {
        match (&self.dest, &o.dest) {
            (Dest::File(a), Dest::File(b)) => Arc::ptr_eq(a, b),
            (Dest::Stderr, Dest::Stderr) => true,
            _ => false,
        }
    }

    /// `bytes` appended, by the writer (here when there is none).
    pub fn append(&self, bytes: Vec<u8>) {
        let n = bytes.len();
        hand(Item::Bytes(self.clone(), bytes), n);
    }

    /// Writes `bytes` on this thread, timed.
    fn write_now(&self, bytes: &[u8]) {
        let r = timed(self.kind, || match &self.dest {
            Dest::File(f) => lock(f).write_all(bytes),
            Dest::Stderr => std::io::stderr().write_all(bytes),
        });
        if let Err(e) = r {
            let mut f = lock(&self.failed);
            if f.is_none() {
                *f = Some(e.to_string());
            }
        }
    }

    /// Waits until everything handed to the writer before this call is written (at most `limit`); false: the limit
    /// passed first.
    pub fn flush(&self, limit: Duration) -> bool {
        flush(limit)
    }
}

/// `job` run by the writer after everything handed in before it (here when there is no writer); timed as `kind`.
pub fn run(kind: Kind, job: impl FnOnce() + Send + 'static) {
    hand(Item::Job(kind, Box::new(job)), 0);
}

/// Waits until everything handed to the writer before this call is written, at most `limit`; false: the limit
/// passed first. Blocks: for the end of a session, not for a frame.
pub fn flush(limit: Duration) -> bool {
    if writer().is_none() || Role::current() == Role::Writer {
        return true;
    }
    let done = Arc::new((Mutex::new(false), Condvar::new()));
    hand(Item::Done(done.clone()), 0);
    let end = Instant::now() + limit;
    let mut d = lock(&done.0);
    while !*d {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return false;
        }
        d = done.1.wait_timeout(d, left).unwrap_or_else(PoisonError::into_inner).0;
    }
    true
}

#[cfg(test)]
mod tests;
