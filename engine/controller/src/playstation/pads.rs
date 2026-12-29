//! Sony's controllers as threads: one that looks for them every [`LOOK`], and one for each controller, which waits for its
//! reports and runs its motors. A controller that answers slowly holds up nothing but itself.
//!
//! The devices come from a [`Hub`] (Windows' is `super::hid`, the tests have their own).

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::report::{self, Kind, Link, Model};
use crate::PadSnapshot;
use crate::rumble::{Motors, Shaker};

/// How often new controllers are looked for.
const LOOK: Duration = Duration::from_secs(3);
/// The longest wait for a report (the motors and the end are looked at between two).
const WAIT: Duration = Duration::from_millis(4);
/// A controller that sent long reports and then nothing for this long is gone: what it held is let go.
const QUIET: Duration = Duration::from_secs(1);
/// This many bad reports with no good one between, and it is not read any more until it is connected again.
const HOPELESS: u32 = 250;
/// How long the end waits for the motors to be told to rest.
const END: Duration = Duration::from_millis(1200);

/// Where a line for the log goes.
pub(crate) type Log = fn(&str);

/// A controller the system has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Found {
    /// The system's name for it: the same as long as it is connected.
    pub(crate) path: String,
    pub(crate) name: String,
    pub(crate) vendor: u16,
    pub(crate) product: u16,
    pub(crate) model: Model,
    /// None: the system does not say.
    pub(crate) link: Option<Link>,
    pub(crate) serial: String,
}

/// An open controller.
pub(crate) trait Wire: Send {
    /// The next report into `buf`, its length; 0 when none came in `wait`.
    fn read(&mut self, buf: &mut [u8], wait: Duration) -> Result<usize, String>;
    fn write(&mut self, report: &[u8]) -> Result<(), String>;
    /// Feature report `buf[0]` into `buf`, its length.
    fn feature(&mut self, buf: &mut [u8]) -> Result<usize, String>;
}

/// The system's controllers.
pub(crate) trait Hub: Send {
    /// Those that are there now.
    fn list(&mut self) -> Result<Vec<Found>, String>;
    fn open(&mut self, f: &Found) -> Result<Box<dyn Wire>, String>;
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What a controller's thread and the rest share.
struct Pad {
    id: u32,
    address: Option<[u8; 6]>,
    state: Mutex<Option<PadSnapshot>>,
    motors: AtomicU16,
    /// Its thread ended.
    over: AtomicBool,
    /// It sent nothing but nonsense.
    hopeless: AtomicBool,
    /// It sent a good report.
    heard: AtomicBool,
}

/// What became of a controller the system lists.
enum Known {
    Read(Arc<Pad>),
    /// It is another one's second connection.
    Twin([u8; 6]),
    /// It could not be opened (tried again at each look).
    Shut,
}

#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    pads: Mutex<Vec<(Arc<Pad>, JoinHandle<()>)>>,
}

/// The controllers being read. Dropped, their motors rest and the threads end.
pub(crate) struct PlayStation {
    shared: Arc<Shared>,
    finder: Option<JoinHandle<()>>,
}

impl PlayStation {
    /// The looking started over the hub `open` makes (on the thread that looks).
    pub(crate) fn start(
        open: impl FnOnce() -> Result<Box<dyn Hub>, String> + Send + 'static,
        log: Log,
    ) -> Result<PlayStation, String> {
        let shared = Arc::new(Shared::default());
        let theirs = shared.clone();
        let finder = std::thread::Builder::new()
            .name("pads-sony".into())
            .spawn(move || match open() {
                Ok(hub) => look(hub, &theirs, log),
                Err(e) => log(&format!("controllers: DualSense and DualShock 4 are not read directly: {e}")),
            })
            .map_err(|e| e.to_string())?;
        Ok(PlayStation { shared, finder: Some(finder) })
    }

    /// Each controller's number (a new one each time it connects) and its state now.
    pub(crate) fn states(&self) -> Vec<(u32, PadSnapshot)> {
        lock(&self.shared.pads).iter().filter(|p| !p.0.over.load(Ordering::Acquire)).filter_map(|(p, _)| Some((p.id, (*lock(&p.state))?))).collect()
    }

    /// Controller `id`'s motors from now on; its own thread tells it.
    pub(crate) fn shake(&self, id: u32, m: Motors) {
        if let Some((p, _)) = lock(&self.shared.pads).iter().find(|p| p.0.id == id) {
            p.motors.store(m.pack(), Ordering::Release);
        }
    }
}

impl Drop for PlayStation {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        // (not for ever: a system call that does not come back must not keep the game open)
        let until = Instant::now() + END;
        let done = |h: &JoinHandle<()>| {
            while !h.is_finished() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        self.finder.iter().for_each(done);
        std::mem::take(&mut *lock(&self.shared.pads)).iter().for_each(|p| done(&p.1));
    }
}

fn describe(f: &Found) -> String {
    let link = f.link.map_or("connection not known", Link::name);
    format!("{} ({:?}, {:04x}:{:04x}, {link})", f.model.name(), f.name, f.vendor, f.product)
}

/// The thread that looks for controllers, until stopped.
fn look(mut hub: Box<dyn Hub>, shared: &Arc<Shared>, log: Log) {
    let mut known: BTreeMap<String, Known> = BTreeMap::new();
    let (mut next_id, mut failed) = (0, false);
    while !shared.stop.load(Ordering::Acquire) {
        match hub.list() {
            Ok(found) => {
                failed = false;
                known.retain(|path, _| found.iter().any(|f| f.path == *path));
                lock(&shared.pads).retain(|p| !p.1.is_finished());
                for f in found {
                    if shared.stop.load(Ordering::Acquire) {
                        return;
                    }
                    meet(hub.as_mut(), f, &mut known, &mut next_id, shared, log);
                }
            }
            Err(e) if !failed => {
                failed = true;
                log(&format!("controllers: the system's list could not be read: {e}"));
            }
            Err(_) => {}
        }
        let until = Instant::now() + LOOK;
        while Instant::now() < until && !shared.stop.load(Ordering::Acquire) {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// A controller the system lists: opened and read, if it is not yet.
fn meet(hub: &mut dyn Hub, f: Found, known: &mut BTreeMap<String, Known>, next_id: &mut u32, shared: &Arc<Shared>, log: Log) {
    let live = |a: [u8; 6]| lock(&shared.pads).iter().any(|p| p.0.address == Some(a) && !p.0.over.load(Ordering::Acquire));
    // (one that opens and then gives nothing is told of once, not at each look)
    let mute = matches!(known.get(&f.path), Some(Known::Read(p)) if !p.heard.load(Ordering::Acquire));
    let (was_shut, was_read) = match known.get(&f.path) {
        Some(Known::Read(p)) if !p.over.load(Ordering::Acquire) || p.hopeless.load(Ordering::Acquire) => return,
        Some(Known::Twin(a)) if live(*a) => return,
        k => (matches!(k, Some(Known::Shut)), matches!(k, Some(Known::Read(_)))),
    };
    let mut wire = match hub.open(&f) {
        Ok(w) => w,
        Err(e) => {
            if !was_shut {
                log(&format!("controllers: {} could not be opened ({e}): another program may have it", describe(&f)));
            }
            known.insert(f.path, Known::Shut);
            return;
        }
    };
    let mut buf = [0u8; 64];
    let mut ask = |id: u8| {
        buf = [0; 64];
        buf[0] = id;
        wire.feature(&mut buf).map(|n| buf[..n.min(64)].to_vec())
    };
    let address = report::address_in(&f.serial).or_else(|| ask(f.model.pairing()).ok().and_then(|r| report::address(&r)));
    if let Some(a) = address.filter(|a| live(*a)) {
        log(&format!("controllers: {} is one that is read already: its other connection is used", describe(&f)));
        known.insert(f.path, Known::Twin(a));
        return;
    }
    // by Bluetooth this turns the long reports on; by cable it changes nothing
    let long = ask(Model::CALIBRATION);
    let firmware = (f.model == Model::DualSense).then(|| ask(Model::FIRMWARE).ok()).flatten();
    let newer = f.model.newer_motors(firmware.as_deref());
    if !was_read {
        let said = match (f.link, long) {
            (Some(Link::Usb), _) => String::new(),
            (_, Ok(n)) => format!(", asked for its long reports ({} bytes of calibration)", n.len()),
            (_, Err(e)) => format!(", its long reports could not be asked for ({e})"),
        };
        let way = if newer { ", motors the newer way" } else { "" };
        log(&format!("controllers: {} found{said}{way}", describe(&f)));
    }
    *next_id += 1;
    let pad = Arc::new(Pad {
        id: *next_id,
        address,
        state: Mutex::new(None),
        motors: AtomicU16::new(0),
        over: AtomicBool::new(false),
        hopeless: AtomicBool::new(false),
        heard: AtomicBool::new(false),
    });
    let (path, theirs, all) = (f.path.clone(), pad.clone(), shared.clone());
    let spawned = std::thread::Builder::new().name("pad-sony".into()).spawn(move || {
        // (over also when it panics)
        struct Over(Arc<Pad>);
        impl Drop for Over {
            fn drop(&mut self) {
                self.0.over.store(true, Ordering::Release);
            }
        }
        let over = Over(theirs);
        serve(wire, &f, newer, &over.0, &all.stop, mute, log);
    });
    match spawned {
        Ok(h) => {
            lock(&shared.pads).push((pad.clone(), h));
            known.insert(path, Known::Read(pad));
        }
        Err(e) => {
            log(&format!("controllers: no thread for it ({e})"));
            known.insert(path, Known::Shut);
        }
    }
}

/// One controller's thread: its reports into its state, its motors to it, until it goes or the end.
fn serve(mut wire: Box<dyn Wire>, f: &Found, newer: bool, pad: &Pad, stop: &AtomicBool, mute: bool, log: Log) {
    // (a Bluetooth one may have reports with sound that are longer still: only the start is read)
    let mut buf = [0u8; 1024];
    let mut told: Option<Kind> = None;
    let (mut bad, mut row) = (0u32, 0u32);
    let mut heard = Instant::now();
    let mut shaker = Shaker::default();
    let mut count = 0u8;
    let (mut link, mut write_failed) = (f.link, false);
    let why = loop {
        if stop.load(Ordering::Acquire) {
            break "the game ends".to_string();
        }
        let n = match wire.read(&mut buf, WAIT) {
            Ok(n) => n,
            Err(e) => break e,
        };
        let now = Instant::now();
        if n > 0 {
            // (the system did not say how it is connected: the cable's reports are 64 bytes)
            let by = *link.get_or_insert(if n > 64 { Link::Bluetooth } else { Link::Usb });
            match report::read(f.model, by, &buf[..n]) {
                Ok(Some((s, kind))) => {
                    (row, heard) = (0, now);
                    *lock(&pad.state) = Some(s);
                    pad.heard.store(true, Ordering::Release);
                    if told != Some(kind) {
                        told = Some(kind);
                        let what = match kind {
                            Kind::Full => "full reports",
                            Kind::Short => "short reports",
                        };
                        log(&format!("controllers: {} by {} sends {what} ({:02x}, {n} bytes)", f.model.name(), by.name(), buf[0]));
                    }
                }
                Ok(None) => {}
                Err(e) => {
                    (bad, row) = (bad + 1, row + 1);
                    if bad == 1 {
                        let head: Vec<String> = buf[..n.min(12)].iter().map(|b| format!("{b:02x}")).collect();
                        log(&format!("controllers: {} sent {e} ({n} bytes: {}); left out", f.model.name(), head.join(" ")));
                    }
                    if row >= HOPELESS {
                        pad.hopeless.store(true, Ordering::Release);
                        break format!("{HOPELESS} bad reports in a row: not read until it is connected again");
                    }
                }
            }
        }
        if told == Some(Kind::Full) && now.duration_since(heard) > QUIET {
            *lock(&pad.state) = None;
        }
        let want = Motors::unpack(pad.motors.load(Ordering::Acquire));
        if let Some(by) = link.filter(|_| shaker.due(want, now)) {
            let r = wire.write(&report::motors(f.model, by, newer, want, count));
            count = count.wrapping_add(1);
            shaker.sent(want, r.is_ok(), now);
            if let Err(e) = r {
                if !write_failed {
                    log(&format!("controllers: {}'s motors could not be told: {e}", f.model.name()));
                }
                // (a write that did not end may still hold the device: it is opened again)
                if write_failed {
                    break "its motors cannot be told".into();
                }
                write_failed = true;
            } else {
                write_failed = false;
            }
        }
    };
    *lock(&pad.state) = None;
    if let Some(by) = link.filter(|_| shaker.due(Motors::OFF, Instant::now() + Duration::from_secs(1))) {
        let _ = wire.write(&report::motors(f.model, by, newer, Motors::OFF, count));
    }
    if mute && told.is_none() {
        return;
    }
    log(&format!("controllers: {} closed: {why}{}", f.model.name(), if bad > 0 { format!(" ({bad} bad reports)") } else { String::new() }));
}

#[cfg(test)]
mod tests;
