//! Frame timing for game.log. The window hands each presented
//! frame's parts (the ticks run since the last present, the acquire's wait, the picture's build, the present call)
//! and the time between presents; a frame is long when that gap passes 1.5 times the display's frame (25 ms when
//! the display's rate is unknown). A long frame gets one `hitch:` line: its tick and state, the gap split into its
//! parts, and what the frame did that can cost time (the renderer's [`engine_render::frame_stats`]: pipelines,
//! uploads, materials, targets; the race's [`crate::race_stats`]: course items shown and hidden, sun-shadow masks).
//! At most [`LINES_PER_SECOND`] lines a second; at the race's end a summary line. Observation only: nothing here
//! goes into the game's state or the recording.
//!
//! The rest of the gap (`other`) is split into the time inside the game's event handlers outside the named
//! parts, winit's own time between those handlers, and the time in no code of the game (the loop asleep past its
//! sleep, the OS); the file writes by file and thread ([`engine_storage::writer`]); in a race, where player 1's car is
//! on the course and the last lap or sector line it crossed. The sim thread's long ticks and the window's long waits
//! for the sim get lines of their own ([`Hitch::sim_tick`], [`Hitch::sim_wait`]), under the same limit.

use std::collections::BTreeMap;
use std::time::Instant;

use engine_render::frame_stats::Stat;
use engine_storage::writer::{self as writes, Role};

use crate::race_stats::{Counts, RaceStat};

use crate::snapshot::Progress;

/// The most long-frame lines written in one second (the rest are counted and said on the next line).
pub const LINES_PER_SECOND: u32 = 20;
/// A long frame's gap over the display's frame.
pub const LONG_FACTOR: f64 = 1.5;
/// The long-frame threshold when the display's rate is unknown, ms.
pub const UNKNOWN_LONG_MS: f64 = 25.0;
/// A sim tick this long, or a window's wait for the sim this long, gets its own line, ms (the window's
/// [`crate::sim::KICK_WAIT`]: past it the window draws without the ticks it asked for).
pub const SIM_LONG_MS: f64 = 4.0;

/// Where one presented frame's time went, ns (on the window's thread, but for the ticks and the controller reads
/// when they have threads of their own: THREADS).
#[derive(Clone, Debug, Default)]
pub struct Parts {
    /// The 30 Hz ticks run since the last present, and their time (the game's tick, the recorder, the snapshot,
    /// the front's sync).
    pub ticks: u32,
    pub sim_ns: u64,
    /// The ticks ran on the sim thread: their time is not part of the window thread's frame; the window's waits for
    /// the ticks it asked for are (`sim_wait_ns`: the ticks and the hand-over between the threads).
    pub sim_thread: bool,
    pub sim_wait_ns: u64,
    /// Controller reads (XInput) since the last present: each connected pad every millisecond and each empty slot
    /// every half second on the pad thread (on the window's thread without one: a connected pad every pass, an
    /// empty slot when a tick asks, about once a second).
    pub pads_ns: u64,
    /// The reads ran on the pad thread: their time is not part of the window thread's frame.
    pub pads_thread: bool,
    /// Waiting for the window's next image (the present mode's pacing: vsync, the driver, the GPU behind).
    pub wait_ns: u64,
    /// Building and submitting the picture (the race draw, the HUD, the 2D overlay).
    pub build_ns: u64,
    /// The present call.
    pub present_ns: u64,
    /// HITCHLOG: the window's event loop since the last present: time inside the game's handlers (the parts above that
    /// are on this thread are inside it), winit's time between the game's handlers in one wake, and the time from the
    /// loop's last handler before it slept to its next one (the sleep, winit, the OS).
    pub handler_ns: u64,
    pub winit_ns: u64,
    pub idle_ns: u64,
    /// HITCHLOG: player 1's place on the course at the newest tick (None outside a race), and the last lap or sector
    /// line crossed in the ticks taken since the last present (its tick and what).
    pub course: Option<Progress>,
    pub crossed: Option<(u64, String)>,
    /// The event loop's own sleeps since the last present (`WaitUntil`): asleep, asked, and the most it woke late
    /// past its deadline (a coarse OS timer shows here).
    pub sleep_ns: u64,
    pub sleep_asked_ns: u64,
    pub sleep_late_ns: u64,
    /// THREADS: the keyboard, mouse and controller input the ticks took since the last present: how many, and their
    /// wait from arriving (the window's event, the controller's change seen) to the start of the tick that took
    /// them (sum and most).
    pub inputs: u32,
    pub input_wait_ns: u64,
    pub input_wait_max_ns: u64,
    /// THREADS: when this present is the first to show a new tick, the time from that tick's end to the present.
    pub tick_to_present_ns: Option<u64>,
}

impl Parts {
    /// Adds an input that waited `ns` for its tick.
    pub fn input(&mut self, ns: u64) {
        self.inputs += 1;
        self.input_wait_ns += ns;
        self.input_wait_max_ns = self.input_wait_max_ns.max(ns);
    }
}

fn ms(ns: u64) -> f64 {
    ns as f64 / 1e6
}

/// The frame's work from the counters' change `d`, as text (empty when nothing counted), and the build's biggest
/// named cost.
pub fn detail(d: &Counts) -> (String, Option<&'static str>) {
    let mut v: Vec<String> = Vec::new();
    let g = |s: Stat| d.get(s);
    let r = |s: RaceStat| d.race(s);
    let mut costs: Vec<(&'static str, u64)> = Vec::new();
    if g(Stat::PipelineNew) > 0 {
        v.push(format!(
            "pipelines {} ({:.1} ms{})",
            g(Stat::PipelineNew),
            ms(g(Stat::PipelineNs)),
            match g(Stat::PipelineWarm) {
                0 => String::new(),
                w => format!(", {w} warmed ahead"),
            }
        ));
        costs.push(("pipelines", g(Stat::PipelineNs)));
    }
    let (tn, tb, tns) = d.textures();
    if tn > 0 {
        v.push(format!(
            "textures {tn} ({:.2} MB, {:.1} ms)",
            tb as f64 / 1048576.0,
            ms(tns)
        ));
        costs.push(("texture uploads", tns));
    }
    let (mn, mb, mns) = d.meshes();
    if mn > 0 {
        v.push(format!(
            "meshes {mn} ({:.2} MB, {:.1} ms)",
            mb as f64 / 1048576.0,
            ms(mns)
        ));
        costs.push(("mesh uploads", mns));
    }
    if g(Stat::TextureWrite) > 0 {
        v.push(format!(
            "texture writes {} ({:.2} MB)",
            g(Stat::TextureWrite),
            g(Stat::TextureWriteBytes) as f64 / 1048576.0
        ));
    }
    if g(Stat::MaterialNew) > 0 {
        v.push(format!("materials {}", g(Stat::MaterialNew)));
    }
    if g(Stat::TargetNew) > 0 {
        v.push(format!("targets made {}", g(Stat::TargetNew)));
    }
    if g(Stat::ItemBufferGrow) > 0 {
        v.push(format!(
            "item buffer grown to {:.2} MB",
            g(Stat::ItemBufferBytes) as f64 / 1048576.0
        ));
    }
    if g(Stat::UploadWait) > 0 {
        v.push(format!(
            "upload waits {} ({:.1} ms)",
            g(Stat::UploadWait),
            ms(g(Stat::UploadWaitNs))
        ));
        costs.push(("upload waits", g(Stat::UploadWaitNs)));
    }
    if r(RaceStat::CourseNs) > 0 || r(RaceStat::LookNs) > 0 {
        v.push(format!(
            "race: course {:.1} ms, items {} (+{} -{}), cars {:.1} ms, sun shadows {} ({:.1} ms), wheel fx {} puffs ({:.2} ms, step {:.2} ms), render {:.1} ms (post {:.1}, submit {:.1}, {} draws)",
            ms(r(RaceStat::CourseNs)),
            r(RaceStat::RaceItems),
            r(RaceStat::ItemsShown),
            r(RaceStat::ItemsHidden),
            ms(r(RaceStat::CarsNs)),
            r(RaceStat::SunShadow),
            ms(r(RaceStat::SunShadowNs)),
            r(RaceStat::WheelFx),
            ms(r(RaceStat::WheelFxNs)),
            ms(r(RaceStat::WheelFxStepNs)),
            ms(r(RaceStat::LookNs)),
            ms(g(Stat::PostNs)),
            ms(g(Stat::SubmitNs)),
            g(Stat::MeshDraw),
        ));
        costs.push(("course view", r(RaceStat::CourseNs)));
        costs.push(("cars", r(RaceStat::CarsNs)));
        costs.push(("sun shadows", r(RaceStat::SunShadowNs)));
        costs.push(("wheel fx", r(RaceStat::WheelFxNs) + r(RaceStat::WheelFxStepNs)));
        // the race render less what is named apart inside it
        costs.push((
            "race render",
            r(RaceStat::LookNs).saturating_sub(g(Stat::PipelineNs) + tns + mns),
        ));
    }
    if g(Stat::ScopeNs) > 1_000_000 {
        v.push(format!("error scopes {:.1} ms", ms(g(Stat::ScopeNs))));
    }
    let top = costs.into_iter().filter(|c| c.1 > 0).max_by_key(|c| c.1).map(|c| c.0);
    (v.join("; "), top)
}

/// A race's frames, for its summary line.
#[derive(Default)]
struct RaceRun {
    gaps: Vec<f32>,
    long: u64,
    causes: BTreeMap<String, u64>,
    not_shown: u64,
    /// The presents' waits for the window's image, ns (the share of the race's time the window waited).
    wait_ns: u64,
    /// The inputs the ticks took, their waits' sum and most, ns; each new tick's time to its present, ms.
    inputs: u64,
    input_wait_ns: u64,
    input_wait_max_ns: u64,
    tick_to_present: Vec<f32>,
}

/// The file writes since the last look, as text (empty when none): by file and thread, the hand-overs to the
/// writer by thread, the log bytes dropped. `max`: the most for one write and one hand-over ([`writes::take_max`]).
pub fn writes_text(d: &writes::Counts, max: &writes::Max) -> String {
    let mut v: Vec<String> = Vec::new();
    for (kind, name) in crate::files::KINDS.iter() {
        for (r, role) in writes::ROLES.iter().enumerate() {
            let (n, ns) = d.get(*kind, *role);
            if n > 0 {
                v.push(format!(
                    "{} {n} on {} ({:.2} ms, most {:.2})",
                    name,
                    role.name(),
                    ms(ns),
                    ms(max.0[kind.slot()][r])
                ));
            }
        }
    }
    let mut q: Vec<String> = Vec::new();
    for (r, role) in writes::ROLES.iter().enumerate() {
        if d.queued[r] > 0 {
            q.push(format!(
                "{} {} ({:.2} ms, most {:.2})",
                role.name(),
                d.queued[r],
                ms(d.queued_ns[r]),
                ms(max.1[r])
            ));
        }
    }
    let mut out = String::new();
    if !v.is_empty() {
        out = format!("writes: {}", v.join(", "));
    }
    if !q.is_empty() {
        if !out.is_empty() {
            out.push_str("; ");
        }
        out.push_str(&format!("handed to the writer: {}", q.join(", ")));
    }
    if d.dropped > 0 {
        if !out.is_empty() {
            out.push_str("; ");
        }
        out.push_str(&format!("log bytes dropped {} (the writer was behind)", d.dropped));
    }
    out
}

/// One sim tick's times, for its line when long ([`Hitch::sim_tick`]).
#[derive(Clone, Copy, Debug, Default)]
pub struct SimTick {
    pub tick: u64,
    /// The whole tick, ns: the inbox taken (its lock's wait), the recorder (the input lines, the state's hash, its
    /// writes), the game's tick, the snapshot.
    pub total_ns: u64,
    pub inbox_ns: u64,
    pub record_ns: u64,
    pub game_ns: u64,
    pub snapshot_ns: u64,
    /// The sim ran it without the window's ask (the window had not asked for a tick [`crate::sim::STALL`] overdue).
    pub on_own: bool,
}

/// The long-frame reporter (one per window).
pub struct Hitch {
    /// The display's frame, ms (None: unknown).
    frame_ms: Option<f64>,
    /// One picture per tick (interp off): a tick is the expected gap when it is longer than the display's frame.
    per_tick: bool,
    last: Option<Instant>,
    mark: Counts,
    /// The file writes' counters at the last present.
    wmark: writes::Counts,
    second: Option<Instant>,
    lines: u32,
    not_shown: u64,
    race: Option<RaceRun>,
    /// The window waits for the display's refresh (present = vsync): a race whose long frames mostly waited gets a
    /// word on the other present modes in its summary.
    vsync: bool,
    /// The frame rate limit's frame, ms ([`crate::pace`]).
    limit_ms: Option<f64>,
    /// The last lap or sector line crossed: its tick, what, and the presents since.
    last_cross: Option<(u64, String, u64)>,
}

impl Hitch {
    pub fn new(display_hz: Option<f64>, per_tick: bool) -> Hitch {
        Hitch {
            frame_ms: display_hz.filter(|h| *h > 1.0).map(|h| 1000.0 / h),
            per_tick,
            last: None,
            mark: Counts::now(),
            wmark: writes::Counts::now(),
            second: None,
            lines: 0,
            not_shown: 0,
            race: None,
            vsync: false,
            limit_ms: None,
            last_cross: None,
        }
    }

    /// The window waits for the display's refresh (present = vsync; THREADS).
    pub fn set_vsync(&mut self, vsync: bool) {
        self.vsync = vsync;
    }

    /// The display's rate (a monitor change).
    pub fn set_display(&mut self, display_hz: Option<f64>) {
        self.frame_ms = display_hz.filter(|h| *h > 1.0).map(|h| 1000.0 / h);
    }

    /// The frame rate limit, pictures a second (None: none).
    pub fn set_limit(&mut self, rate: Option<f64>) {
        self.limit_ms = rate.filter(|r| *r > 0.0).map(|r| 1000.0 / r);
    }

    /// The gap expected between presents, ms (None: unknown).
    pub fn expected_ms(&self) -> Option<f64> {
        let tick = 1000.0 / crate::TICK_RATE.hz() as f64;
        let frame = match (self.frame_ms, self.limit_ms) {
            (Some(f), Some(l)) => Some(f.max(l)),
            (f, l) => f.or(l),
        };
        match (frame, self.per_tick) {
            (Some(f), true) => Some(f.max(tick)),
            (Some(f), false) => Some(f),
            (None, true) => Some(tick),
            (None, false) => None,
        }
    }

    /// The long-frame threshold, ms.
    pub fn threshold_ms(&self) -> f64 {
        self.expected_ms().map_or(UNKNOWN_LONG_MS, |e| e * LONG_FACTOR)
    }

    /// The setup line (for the log at the window's start and at each race's start).
    pub fn describe(&self) -> String {
        match self.expected_ms() {
            Some(e) => format!(
                "hitch: {} frame {e:.2} ms; a frame is long past {:.2} ms (at most {LINES_PER_SECOND} lines a second)",
                if self.limit_ms.is_some_and(|l| l > self.frame_ms.unwrap_or(0.0)) {
                    "frame rate limit,"
                } else {
                    "display"
                },
                self.threshold_ms()
            ),
            None => format!(
                "hitch: display rate unknown; a frame is long past {UNKNOWN_LONG_MS:.0} ms (at most {LINES_PER_SECOND} lines a second)"
            ),
        }
    }

    /// Forget the last present (after a resize or a frame not shown): the next gap is not measured.
    pub fn restart(&mut self) {
        self.last = None;
        self.mark = Counts::now();
        self.wmark = writes::Counts::now();
    }

    /// Room for a line now (the rate limit: a fresh second, or room left in this one); counts the line.
    fn allow(&mut self, now: Instant) -> bool {
        if self.second.is_none_or(|s| now.duration_since(s).as_secs_f64() >= 1.0) {
            self.second = Some(now);
            self.lines = 0;
        }
        if self.lines >= LINES_PER_SECOND {
            self.not_shown += 1;
            if let Some(r) = self.race.as_mut() {
                r.not_shown += 1;
            }
            return false;
        }
        self.lines += 1;
        true
    }

    /// The lines not shown before this one, as a tail (and forgotten).
    fn not_shown_tail(&mut self) -> String {
        if self.not_shown == 0 {
            return String::new();
        }
        let t = format!("; {} long frames before this not shown", self.not_shown);
        self.not_shown = 0;
        t
    }

    /// Where player 1's car is and the last line it crossed, as a tail (empty outside a race).
    fn course_tail(&self, course: Option<&Progress>, tick: u64) -> String {
        let Some(c) = course else { return String::new() };
        let mut t = format!("; course: {}", c.text());
        match &self.last_cross {
            Some((at, what, 0)) => t.push_str(&format!("; crossed {what} at tick {at}, in this frame")),
            Some((at, what, n)) => t.push_str(&format!(
                "; last crossed {what} at tick {at} ({} ticks, {n} frames before this one)",
                tick.saturating_sub(*at)
            )),
            None => {}
        }
        t
    }

    /// A sim tick done: its line when it was long or ran without the window's ask (None: neither, or past the limit).
    pub fn sim_tick(&mut self, now: Instant, t: &SimTick, course: Option<&Progress>) -> Option<String> {
        let long = ms(t.total_ns) > SIM_LONG_MS;
        if !(long || t.on_own) || !self.allow(now) {
            return None;
        }
        let mut line = format!(
            "hitch: sim tick {} took {:.1} ms{}: inbox {:.2}, recorder {:.2}, game {:.2}, snapshot {:.2}",
            t.tick,
            ms(t.total_ns),
            if t.on_own {
                " (run by the sim without the window's ask: the window stalled)"
            } else {
                ""
            },
            ms(t.inbox_ns),
            ms(t.record_ns),
            ms(t.game_ns),
            ms(t.snapshot_ns),
        );
        line.push_str(&self.course_tail(course, t.tick));
        line.push_str(&self.not_shown_tail());
        Some(line)
    }

    /// The window waited `waited_ns` for the ticks it asked for: a line when that is long (None: not long, or past
    /// the limit).
    pub fn sim_wait(&mut self, now: Instant, tick: u64, waited_ns: u64) -> Option<String> {
        if ms(waited_ns) < SIM_LONG_MS || !self.allow(now) {
            return None;
        }
        let mut line = format!(
            "hitch: sim wait at tick {tick}: the window waited {:.1} ms for the ticks it asked for (then drew the \
             snapshots it had)",
            ms(waited_ns),
        );
        line.push_str(&self.not_shown_tail());
        Some(line)
    }

    /// A frame was presented at `now`: the lines to log (none, a long-frame line, a race's summary or setup).
    pub fn presented(&mut self, now: Instant, tick: u64, state: &str, racing: bool, p: Parts) -> Vec<String> {
        let mut out = Vec::new();
        let counts = Counts::now();
        let d = counts.since(&self.mark);
        self.mark = counts;
        let wcounts = writes::Counts::now();
        let wd = wcounts.since(&self.wmark);
        self.wmark = wcounts;
        let wmax = writes::take_max();
        match &p.crossed {
            Some((at, what)) => self.last_cross = Some((*at, what.clone(), 0)),
            None => {
                if let Some(c) = self.last_cross.as_mut() {
                    c.2 += 1;
                }
            }
        }
        if p.course.is_none() {
            self.last_cross = None;
        }
        match (racing, self.race.is_some()) {
            (true, false) => {
                self.race = Some(RaceRun::default());
                out.push(self.describe());
            }
            (false, true) => {
                if let Some(r) = self.race.take() {
                    out.push(self.summary(&r));
                }
            }
            _ => {}
        }
        let Some(last) = self.last.replace(now) else {
            return out;
        };
        let gap_ns = u64::try_from(now.duration_since(last).as_nanos()).unwrap_or(u64::MAX);
        let gap = ms(gap_ns);
        let long = gap > self.threshold_ms();
        if let Some(r) = self.race.as_mut() {
            r.gaps.push(gap as f32);
            r.wait_ns += p.wait_ns;
            r.inputs += u64::from(p.inputs);
            r.input_wait_ns += p.input_wait_ns;
            r.input_wait_max_ns = r.input_wait_max_ns.max(p.input_wait_max_ns);
            if let Some(t) = p.tick_to_present_ns {
                r.tick_to_present.push(ms(t) as f32);
            }
        }
        if !long {
            return out;
        }
        // the ticks and the reads on threads of their own are not part of this thread's gap (its waits for the
        // ticks are)
        let sim_here = if p.sim_thread { p.sim_wait_ns } else { p.sim_ns };
        let pads_here = if p.pads_thread { 0 } else { p.pads_ns };
        // this thread's file writes and hand-overs to the writer
        let io_ns = wd.role_ns(Role::Window) + wd.queued_ns[Role::Window as usize];
        let in_handlers = sim_here + p.wait_ns + p.build_ns + p.present_ns + io_ns + pads_here;
        let other = gap_ns.saturating_sub(in_handlers + p.sleep_ns);
        // the rest split: the game's handlers outside the named parts, winit between the game's handlers, no code of
        // the game's own (the loop's time between its last handler and its next one, less its own sleep)
        let ours = p.handler_ns.saturating_sub(in_handlers);
        let not_ours = p.idle_ns.saturating_sub(p.sleep_ns);
        let (work, top_build) = detail(&d);
        let parts = [
            ("present wait", p.wait_ns),
            ("sim ticks", sim_here),
            ("controller reads", pads_here),
            ("frame build", p.build_ns),
            ("present call", p.present_ns),
            ("file writes", io_ns),
            ("loop sleep", p.sleep_ns),
            ("outside the frame", other),
        ];
        let main = parts.iter().max_by_key(|x| x.1).map_or("?", |x| x.0);
        let cause = match (main, top_build) {
            ("frame build", Some(b)) => format!("frame build: {b}"),
            ("outside the frame", _) => {
                let split = [
                    ("our handlers", ours),
                    ("winit events", p.winit_ns),
                    ("not in our code", not_ours),
                ];
                match split.iter().filter(|x| x.1 > 0).max_by_key(|x| x.1) {
                    Some((w, _)) => format!("outside the frame: {w}"),
                    None => "outside the frame".to_string(),
                }
            }
            (m, _) => m.to_string(),
        };
        if let Some(r) = self.race.as_mut() {
            r.long += 1;
            *r.causes.entry(cause.clone()).or_default() += 1;
            if d.get(Stat::PipelineNew) > 0 {
                *r.causes.entry("(with new pipelines)".into()).or_default() += 1;
            }
            if d.textures().0 + d.meshes().0 > 0 {
                *r.causes.entry("(with uploads)".into()).or_default() += 1;
            }
            if p.ticks > 1 {
                *r.causes.entry("(with tick catch-up)".into()).or_default() += 1;
            }
            if self.last_cross.as_ref().is_some_and(|c| c.2 <= 1) {
                *r.causes.entry("(at a lap or sector line)".into()).or_default() += 1;
            }
            if wd.role_ns(Role::Writer) > gap_ns / 2 {
                *r.causes.entry("(with a slow write on the writer)".into()).or_default() += 1;
            }
        }
        if !self.allow(now) {
            return out;
        }
        let mut line = format!(
            "hitch: tick {tick} {state} gap {gap:.1} ms (expected {}): wait {:.1}, sim {:.1} ({} ticks{}), pads {:.1}{}, build {:.1}, present {:.1}{}, sleep {:.1} (asked {:.1}, late {:.1}), other {:.1} (our handlers {:.1}, winit {:.1}, not in our code {:.1}); main cost: {cause}",
            self.expected_ms().map_or("unknown".to_string(), |e| format!("{e:.1}")),
            ms(p.wait_ns),
            ms(p.sim_ns),
            p.ticks,
            if p.sim_thread {
                format!(", own thread, waited {:.1}", ms(p.sim_wait_ns))
            } else {
                String::new()
            },
            ms(p.pads_ns),
            if p.pads_thread { " (own thread)" } else { "" },
            ms(p.build_ns),
            ms(p.present_ns),
            if io_ns > 0 {
                format!(", file writes {:.1}", ms(io_ns))
            } else {
                String::new()
            },
            ms(p.sleep_ns),
            ms(p.sleep_asked_ns),
            ms(p.sleep_late_ns),
            ms(other),
            ms(ours),
            ms(p.winit_ns),
            ms(not_ours),
        );
        if !work.is_empty() {
            line.push_str("; ");
            line.push_str(&work);
        }
        let w = writes_text(&wd, &wmax);
        if !w.is_empty() {
            line.push_str("; ");
            line.push_str(&w);
        }
        line.push_str(&self.course_tail(p.course.as_ref(), tick));
        line.push_str(&self.not_shown_tail());
        out.push(line);
        out
    }

    /// The race's summary line.
    fn summary(&self, r: &RaceRun) -> String {
        let mut g = r.gaps.clone();
        g.sort_by(f32::total_cmp);
        let n = g.len();
        let mean = if n > 0 {
            g.iter().map(|v| f64::from(*v)).sum::<f64>() / n as f64
        } else {
            0.0
        };
        let at = |q: f64| {
            g.get(((n as f64 * q) as usize).min(n.saturating_sub(1)))
                .copied()
                .unwrap_or(0.0)
        };
        let mut causes: Vec<(&String, &u64)> = r.causes.iter().collect();
        causes.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        let top: Vec<String> = causes.iter().take(6).map(|(c, k)| format!("{c} {k}")).collect();
        let total_ms: f64 = g.iter().map(|v| f64::from(*v)).sum();
        let waited = if total_ms > 0.0 {
            ms(r.wait_ns) / total_ms * 100.0
        } else {
            0.0
        };
        let mut t2p = r.tick_to_present.clone();
        t2p.sort_by(f32::total_cmp);
        let t2p_mean = if t2p.is_empty() {
            0.0
        } else {
            t2p.iter().map(|v| f64::from(*v)).sum::<f64>() / t2p.len() as f64
        };
        let latency = format!(
            "; latency: input to tick mean {:.1} ms, max {:.1} ({} inputs), tick to present mean {t2p_mean:.1} ms, p99 {:.1}, max {:.1}; present wait {waited:.0}% of the time",
            if r.inputs > 0 {
                ms(r.input_wait_ns) / r.inputs as f64
            } else {
                0.0
            },
            ms(r.input_wait_max_ns),
            r.inputs,
            t2p.get(((t2p.len() as f64 * 0.99) as usize).min(t2p.len().saturating_sub(1)))
                .copied()
                .unwrap_or(0.0),
            t2p.last().copied().unwrap_or(0.0),
        );
        // the long frames mostly waited for the display: the modes that do not wait for the refresh
        let waits = r.causes.get("present wait").copied().unwrap_or(0);
        let hint = if self.vsync && r.long >= 5 && waits * 2 >= r.long {
            "; the long frames mostly waited for the display: `present = mailbox` in game.cfg draws without waiting \
             for the refresh (`present = immediate` on a VRR display)"
        } else {
            ""
        };
        format!(
            "hitch: race summary: {} frames, gap mean {mean:.2} ms, median {:.2}, p99 {:.2}, max {:.2}; {} long (past {:.2} ms){}; top causes: {}{latency}{hint}",
            n + 1,
            at(0.5),
            at(0.99),
            g.last().copied().unwrap_or(0.0),
            r.long,
            self.threshold_ms(),
            if r.not_shown > 0 {
                format!(", {} of them not shown", r.not_shown)
            } else {
                String::new()
            },
            if top.is_empty() {
                "none".to_string()
            } else {
                top.join(", ")
            },
        )
    }

    /// The summary of a race still running (the window closed during it).
    pub fn finish(&mut self) -> Option<String> {
        self.race.take().map(|r| self.summary(&r))
    }
}

#[cfg(test)]
mod tests;
