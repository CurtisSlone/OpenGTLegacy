//! The machine's state in `game.log` around a freeze or a lost GPU.
//!
//! The game closed twice on a laptop with "device lost" after about a second's freeze and some seconds in which the
//! frames and the game's own ticks both ran many times slower. A `machine` thread takes a [`Sample`] each second:
//! the GPU from NVIDIA's management library (clocks, temperature, power, what holds the clocks back, charger or
//! battery), the CPU's load and the memory in use, and how long a fixed piece of work took. The last [`KEPT`] are held
//! and cost no log lines. [`trip`] (a freeze, a lost GPU) writes those and the [`AFTER`] that follow; a change of
//! power source, performance state or clock limit gets its line at once, and one sample a minute is written anyway,
//! to compare with.
//!
//! It also takes the log lines of wgpu and the other libraries ([`library_log`]), which went nowhere before.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use crate::log;

/// Samples held before a trip.
const KEPT: usize = 12;
/// Samples written after a trip.
const AFTER: u32 = 15;
/// A sample is written without a trip this often.
const EVERY: u32 = 60;
/// Lines for changed states in one session, at most (a GPU can change its state often).
const MAX_CHANGES: u32 = 200;
/// Lines from the libraries in one session, at most.
const MAX_LIBRARY: u32 = 500;
/// A frame this long in a race is a freeze.
pub(crate) const FREEZE: Duration = Duration::from_millis(250);

/// The time since the log began, for the lines that need a clock.
fn since_start() -> f64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64()
}

/// One look at the machine.
#[derive(Clone, Debug, Default, PartialEq)]
struct Sample {
    /// Seconds since the log began.
    at: f64,
    /// The GPU's state, or why there is none.
    gpu: String,
    /// What a change of gets its own line: the power source, the performance state and the clock limits.
    state: String,
    /// The CPU's load and the memory.
    cpu: String,
    /// What a fixed piece of work took, ms, and what it took at its fastest this session.
    work_ms: f64,
    best_ms: f64,
    /// How long the GPU's answers took, ms.
    asked_ms: f64,
}

impl Sample {
    fn line(&self) -> String {
        format!(
            "+{:.1} s: {}; {}; fixed work {:.2} ms (best {:.2}); GPU answers took {:.1} ms",
            self.at, self.gpu, self.cpu, self.work_ms, self.best_ms, self.asked_ms
        )
    }
}

/// The samples held and what is to be written.
#[derive(Debug, Default)]
struct Watch {
    kept: VecDeque<Sample>,
    /// Samples still to be written after the last trip.
    after: u32,
    /// Samples since one was last written.
    quiet: u32,
    changes: u32,
    last_state: Option<String>,
    /// Samples taken this session.
    taken: u64,
}

impl Watch {
    /// A new sample: the lines it gets.
    fn add(&mut self, s: Sample) -> Vec<String> {
        self.taken += 1;
        let changed = self.last_state.as_ref().is_some_and(|l| *l != s.state);
        let first = self.last_state.is_none();
        let old = self.last_state.replace(s.state.clone());
        self.quiet += 1;
        if self.after > 0 {
            self.after -= 1;
            self.quiet = 0;
            return vec![format!("machine: after {}", s.line())];
        }
        if changed && self.changes < MAX_CHANGES {
            self.changes += 1;
            self.quiet = 0;
            return vec![format!(
                "machine: changed from [{}] to [{}] at {}",
                old.unwrap_or_default(),
                s.state,
                s.line()
            )];
        }
        if first || self.quiet >= EVERY {
            self.quiet = 0;
            return vec![format!("machine: {}", s.line())];
        }
        self.kept.push_back(s);
        if self.kept.len() > KEPT {
            self.kept.pop_front();
        }
        Vec::new()
    }

    /// Something went wrong (`why`) at `at` seconds: the lines for it and the samples held.
    fn trip(&mut self, why: &str, at: f64) -> Vec<String> {
        let mut v = vec![format!("machine: {why} at +{at:.1} s")];
        v.extend(self.kept.drain(..).map(|s| format!("machine: before {}", s.line())));
        self.after = AFTER;
        v
    }
}

struct Shared {
    watch: Mutex<Watch>,
    /// Told at each sample.
    sampled: Condvar,
}

static SHARED: OnceLock<Shared> = OnceLock::new();

fn held(s: &Shared) -> MutexGuard<'_, Watch> {
    // (a panic with the lock held leaves at worst a sample out)
    s.watch.lock().unwrap_or_else(|e| e.into_inner())
}

/// Start the `machine` thread (a window session). Once.
pub(crate) fn start() {
    since_start();
    let s = Shared {
        watch: Mutex::new(Watch::default()),
        sampled: Condvar::new(),
    };
    if SHARED.set(s).is_err() {
        return;
    }
    if let Err(e) = std::thread::Builder::new().name("machine".into()).spawn(run) {
        log(&format!("machine: not watched: no thread: {e}"));
    }
}

/// Something went wrong: the samples before it go to the log now, the ones after it as they come.
pub(crate) fn trip(why: &str) {
    if let Some(s) = SHARED.get() {
        let lines = held(s).trip(why, since_start());
        for l in lines {
            log(&l);
        }
    }
}

/// Waits (at most `most`) for two more samples: the game is about to end with an error, and what the machine looks
/// like then belongs in the log. The second one was begun after the call.
pub(crate) fn last_look(most: Duration) {
    let Some(s) = SHARED.get() else {
        return;
    };
    let end = Instant::now() + most;
    let mut w = held(s);
    let want = w.taken + 2;
    while w.taken < want {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            drop(w);
            log(&format!("machine: no sample in the last {:.1} s", most.as_secs_f64()));
            return;
        }
        w = match s.sampled.wait_timeout(w, left) {
            Ok((g, _)) => g,
            Err(e) => e.into_inner().0,
        };
    }
}

/// The thread: a sample a second, for as long as the program runs.
fn run() {
    let mut probe = Probe::open();
    loop {
        let s = probe.sample();
        if let Some(sh) = SHARED.get() {
            let lines = held(sh).add(s);
            for l in lines {
                log(&l);
            }
            sh.sampled.notify_all();
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

/// The CPU's work between two samples.
#[derive(Default)]
struct CpuTimes {
    /// Windows: all cores' idle and whole time at the last sample, in the system's units.
    all: Option<(u64, u64)>,
    /// This program's CPU time at the last sample, ms, and when that was.
    own: Option<(u64, Instant)>,
}

/// The busy share of the time from `a` to `b` (each idle and whole), percent; None when no time passed.
#[cfg(any(windows, test))]
fn busy(a: (u64, u64), b: (u64, u64)) -> Option<f64> {
    let whole = b.1.checked_sub(a.1).filter(|w| *w > 0)?;
    let idle = b.0.saturating_sub(a.0).min(whole);
    Some(100.0 * (whole - idle) as f64 / whole as f64)
}

impl CpuTimes {
    /// All cores' load since the last sample, percent.
    #[cfg(windows)]
    fn load(&mut self, _sys: &mut sysinfo::System) -> Option<f64> {
        let n = |t: winsafe::FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
        let (idle, kernel, user) = winsafe::GetSystemTimes().ok()?;
        // (the kernel's time has the idle time in it)
        let now = (n(idle), n(kernel) + n(user));
        self.all.replace(now).and_then(|was| busy(was, now))
    }

    #[cfg(not(windows))]
    fn load(&mut self, sys: &mut sysinfo::System) -> Option<f64> {
        sys.refresh_cpu_usage();
        self.all.replace((0, 0)).map(|_| f64::from(sys.global_cpu_usage()))
    }

    /// How many cores' worth of work this program did since the last sample.
    fn own(&mut self, sys: &mut sysinfo::System) -> Option<f64> {
        use sysinfo::{ProcessRefreshKind, ProcessesToUpdate};
        let pid = sysinfo::get_current_pid().ok()?;
        sys.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[pid]),
            false,
            ProcessRefreshKind::nothing().with_cpu(),
        );
        let now = (sys.process(pid)?.accumulated_cpu_time(), Instant::now());
        let (ms, at) = self.own.replace(now)?;
        let wall = now.1.duration_since(at).as_secs_f64() * 1e3;
        (wall > 0.0).then(|| now.0.saturating_sub(ms) as f64 / wall)
    }

    fn text(&mut self, sys: &mut sysinfo::System) -> String {
        let all = self
            .load(sys)
            .map_or("load not known".to_string(), |p| format!("{p:.0}% busy"));
        let own = self
            .own(sys)
            .map_or("not known".to_string(), |c| format!("{c:.1} cores"));
        format!("{all}, this program {own}")
    }
}

/// What the samples are read from.
struct Probe {
    nvml: Result<nvml_wrapper::Nvml, String>,
    sys: sysinfo::System,
    cpu: CpuTimes,
    best_ms: f64,
}

impl Probe {
    fn open() -> Probe {
        Probe {
            nvml: nvml_wrapper::Nvml::init().map_err(|e| match e {
                // (no nvml.dll: not an NVIDIA GPU, or no NVIDIA driver; nothing is wrong)
                nvml_wrapper::error::NvmlError::LibloadingError(_) => "no NVIDIA driver, only NVIDIA GPUs are read".to_string(),
                e => e.to_string(),
            }),
            sys: sysinfo::System::new(),
            cpu: CpuTimes::default(),
            best_ms: f64::MAX,
        }
    }

    fn sample(&mut self) -> Sample {
        let at = since_start();
        let t = Instant::now();
        std::hint::black_box(fixed_work());
        let work_ms = t.elapsed().as_secs_f64() * 1e3;
        self.best_ms = self.best_ms.min(work_ms);
        self.sys.refresh_memory();
        let mb = |b: u64| b / (1 << 20);
        let cpu = format!(
            "CPU {}, memory {} of {} MB",
            self.cpu.text(&mut self.sys),
            mb(self.sys.used_memory()),
            mb(self.sys.total_memory()),
        );
        let t = Instant::now();
        let (gpu, state) = match &self.nvml {
            Ok(n) => gpu_text(n),
            Err(e) => (format!("GPU not read ({e})"), String::new()),
        };
        Sample {
            at,
            gpu,
            state,
            cpu,
            work_ms,
            best_ms: self.best_ms,
            asked_ms: t.elapsed().as_secs_f64() * 1e3,
        }
    }
}

/// A fixed number of steps of a small integer mix, about a millisecond: its time is the speed this thread got.
fn fixed_work() -> u64 {
    let mut x = 0x9E37_79B9_7F4A_7C15u64;
    for i in 0..500_000u64 {
        x = std::hint::black_box(x ^ (x << 13) ^ i);
        x ^= x >> 7;
        x ^= x << 17;
    }
    x
}

/// The first NVIDIA GPU as text: everything, and the part a change of gets a line.
fn gpu_text(n: &nvml_wrapper::Nvml) -> (String, String) {
    use nvml_wrapper::enum_wrappers::device::{Clock, TemperatureSensor};
    let d = match n.device_by_index(0) {
        Ok(d) => d,
        Err(e) => return (format!("GPU not read ({e})"), "not read".into()),
    };
    // (a value the driver refuses says why in its place: a lost GPU answers with its own error here)
    fn val<T, E: std::fmt::Display>(r: Result<T, E>, f: impl Fn(T) -> String) -> String {
        r.map_or_else(|e| format!("({e})"), f)
    }
    let source = val(d.power_source(), |s| format!("{s:?}"));
    let limits = val(d.current_throttle_reasons(), |r| {
        let names: Vec<&str> = r.iter_names().map(|(n, _)| n).collect();
        if names.is_empty() {
            "none".into()
        } else {
            names.join("+")
        }
    });
    let perf = val(d.performance_state(), |p| format!("{p:?}"));
    let gpu = format!(
        "GPU power {source}, state {perf}, clocks held by {limits}, {} core, {} memory, {}, {} of {} allowed, {} busy, video memory {}",
        val(d.clock_info(Clock::Graphics), |c| format!("{c} MHz")),
        val(d.clock_info(Clock::Memory), |c| format!("{c} MHz")),
        val(d.temperature(TemperatureSensor::Gpu), |t| format!("{t} C")),
        val(d.power_usage(), |p| format!("{:.1} W", f64::from(p) / 1e3)),
        val(d.enforced_power_limit(), |p| format!("{:.1} W", f64::from(p) / 1e3)),
        val(d.utilization_rates(), |u| format!("{}%", u.gpu)),
        val(d.memory_info(), |m| format!("{} of {} MB", m.used >> 20, m.total >> 20)),
    );
    // (P0 to P4 are all speeds under load, and a GPU at its power limit goes between them every second or two)
    let speed = match d.performance_state() {
        Ok(p) if (p as u32) < 5 => "at work".to_string(),
        _ => format!("in state {perf}"),
    };
    (gpu, format!("power {source}, {speed}, clocks held by {limits}"))
}

/// What the renderer reports as it happens (`engine_render::set_error_log`): to the log, and a lost GPU trips the
/// watch.
pub(crate) fn render_error(msg: &str) {
    log(&format!("{msg} (at +{:.1} s)", since_start()));
    if msg.contains("device lost") {
        trip("the GPU was lost");
    }
}

/// The libraries' log lines (wgpu, winit), warnings and errors, to `game.log`.
struct LibraryLog {
    said: AtomicU32,
}

impl log::Log for LibraryLog {
    fn enabled(&self, m: &log::Metadata<'_>) -> bool {
        // (what is wrong with a song of the player's has a line of its own, with its name: a folder of them must not use up
        // the lines of the graphics)
        m.level() <= log::Level::Warn && !m.target().starts_with("symphonia")
    }

    fn log(&self, r: &log::Record<'_>) {
        if !self.enabled(r.metadata()) {
            return;
        }
        match self.said.fetch_add(1, Ordering::Relaxed) {
            n if n < MAX_LIBRARY => log(&format!(
                "{} {} (at +{:.1} s): {}",
                r.target(),
                r.level().as_str().to_lowercase(),
                since_start(),
                r.args()
            )),
            MAX_LIBRARY => log("libraries: more lines, not shown"),
            _ => {}
        }
    }

    fn flush(&self) {}
}

/// Take the libraries' log lines. Once, before they run.
pub(crate) fn library_log() {
    static LOG: LibraryLog = LibraryLog {
        said: AtomicU32::new(0),
    };
    since_start();
    if log::set_logger(&LOG).is_ok() {
        log::set_max_level(log::LevelFilter::Warn);
    }
}

#[cfg(test)]
mod tests;
