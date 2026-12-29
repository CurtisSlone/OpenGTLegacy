//! The window: winit, resizable, the design space letterboxed; F11 or Alt+Enter toggles borderless fullscreen, which
//! is the Options page's setting and is kept in `game.cfg` (`fullscreen`): with it on the window opens full screen.
//!
//! The loop (THREADS): the game ticks on the sim thread ([`game::sim::Sim`]: it keeps the 30 Hz
//! pace, runs every tick due with the keys and mouse this thread pushed since the tick before and the pads the pad
//! thread read, records it, and sends each tick's draw snapshot here with the time the tick fell due). This thread
//! handles the window's events (pushed to the sim's inbox as they come), takes the snapshots in tick order (the last
//! two kept) and draws one picture from them at `alpha`, the time since the newest tick fell due over a tick's
//! length, taken after the window's image is acquired (the acquire waits as the present mode
//! does), just before the picture is built (camfix); the snapshots that came during the acquire's wait are taken
//! first. With `interp = off` each tick is drawn as is (alpha 1) and only once, when it comes (the sim thread wakes
//! the loop). While the race picture converts on its worker the ticks are held. When no sim thread can start, the
//! ticks run on this thread at each pass, as before. Keys and the mouse come as window events; the OS cursor is
//! hidden over the window (the game draws its own, after mouse input only).
//!
//! A tool screen takes the window while the game is in its `Screen` state: winit's events go to the tool's egui
//! (engine-ui's [`WindowHost`]), the OS cursor shows, it redraws on input and while the tool animates. Esc always
//! returns to the menu, as does B on a controller; F11 / Alt+Enter still toggle fullscreen.
//!
//! F12 (here and on a tool screen) saves the next picture presented, at the window's full size and in the colors
//! shown, as `screenshots/gtl-YYYYMMDD-HHMMSS-mmm.png` next to the executable (local time on Windows, UTC
//! elsewhere), written on its own thread; `game.log` gets a `screenshot: PATH` line or the error.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use engine_controller::feed::PadFeed;
use engine_render::{Backend, DeviceInfo, GpuOptions, Measured, Overlay, Present, Quality, Renderer, WgpuRenderer, WindowSurface};
use engine_ui::{Host, WindowHost};
use game::record::Recorder;
use game::sim::{FromSim, KICK_WAIT, Observers, Pace, Sim, Ticked};
use game::options::DrawnOn;
use game::{Front, Game, GameCommand, GameState, InputItem, Session, Shots, TickInput};
use input::{MenuAction, PointerButton, Source};
use menu::MenuFiles;
use menu::draw::View;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::window::{Fullscreen, Window, WindowId};

use crate::graphics::{self, Tries};
use crate::quality::{self, Auto};
use crate::{LogEvents, Res, log};

/// How long the player reads that the game starts again.
const AGAIN_AFTER: Duration = Duration::from_secs(6);

struct Shown {
    window: Arc<Window>,
    renderer: WgpuRenderer,
    surface: WindowSurface,
    front: Front,
    /// The game's tick, on the sim thread (it owns the game, the recording and the pads).
    sim: Sim,
    /// The last two draw snapshots (the picture reads only these), and when the newest one's tick fell due.
    shots: Shots,
    due: Instant,
    /// A tick that brings a tool screen, taken while a picture was being drawn: applied after it.
    held: Option<Box<Ticked>>,
    /// The race picture the pipeline cache was last written after (written once a race's first frame is drawn).
    pcache_saved: bool,
}

struct App {
    files: MenuFiles,
    /// Where the session is recorded, and the command line (written in the recording).
    record: Option<PathBuf>,
    args: Vec<String>,
    session: Option<Session>,
    shown: Option<Shown>,
    /// The controllers, read on the pad thread (on this one when it cannot start); the sim takes them at the start.
    pads: Option<PadFeed>,
    /// Sony's controllers are read directly (`playstation-pads`).
    playstation: bool,
    /// The Library page's service (from the window's opening on), and since when the program waits to start again for
    /// what it installed; `again`: the window closes for that.
    library: Option<crate::library::Service>,
    again_at: Option<Instant>,
    again: bool,
    /// Input before the window opened (the `--drive` command, a note): the first tick takes it.
    pending: TickInput,
    /// Wakes the loop from the sim thread (a tick done).
    proxy: Option<EventLoopProxy<()>>,
    /// The game asked to quit (its last tick taken).
    quit: bool,
    /// It did for another career.
    leave: Option<Box<game::garage::careers::Leave>>,
    /// What the Saves page's work on the files gives the next tick.
    careers: game::garage::careers::Done,
    /// The menu's layout as a game starts with it.
    layout: Option<menu::Layout>,
    layout_text: std::sync::Arc<str>,
    /// The pointer now, design units (the arrow drawn there between ticks).
    pointer: Option<(f32, f32)>,
    mods: ModifiersState,
    error: Option<String>,
    /// The tool screens' egui, on the game's renderer lent from the mark taken when the first screen opened.
    tool_host: Option<WindowHost>,
    /// A tool screen wants a frame (input, egui asked, animating).
    screen_redraw: bool,
    /// egui asked for a tool screen frame at this time.
    screen_due: Option<Instant>,
    /// Measurement only (camfeel): `GTL_FRAMELOG=FILE`, one line per race picture.
    frame_log: Option<FrameLog>,
    /// The race's first picture went to the log (a log that stops before it died in the load or the first draw).
    race_shown: bool,
    /// How pictures are made and shown (`interp`, `present`).
    display: Display,
    /// The frame rate limit (`frame-rate`), and the rate of the display it was worked out for.
    pace: game::pace::Pace,
    pace_told: bool,
    /// The display or the options changed: [`App::set_pace`] at the next pass.
    pace_due: bool,
    hz: Option<f64>,
    /// The window's full screen as the game was told, until a tick shows it.
    full_told: Option<bool>,
    /// The keys held, each with what it did when it went down.
    keys: game::pad::players::KeyDesk,
    /// The install roots, for the sound when it is turned on later.
    sound_roots: Vec<PathBuf>,
    /// The tick the last picture showed (interp off: one picture per tick).
    drawn_tick: Option<u64>,
    /// HITCH: the long-frame lines and race summaries, and the parts of the frame
    /// being made (the ticks run since the last present).
    hitch: game::hitch::Hitch,
    parts: game::hitch::Parts,
    /// HITCHLOG: the event loop's time in the game's handlers, in winit between them, and asleep or elsewhere.
    clock: LoopClock,
    /// THREADS: the newest tick's end, and the last tick a present showed (each new tick's time to its present).
    tick_done: Option<(u64, Instant)>,
    presented_tick: Option<u64>,
    /// Measurement only: `GTL_LATENCY_PROBE=MS` presses and lets go the throttle every MS ms in a race (an input
    /// whose wait to its tick and to its present is measured like a key's).
    probe: Option<Probe>,
    /// Measurement only: `GTL_WINDOW_SECONDS=N` closes the window N seconds after it opened (a scripted run ends
    /// as a closed window does: the race summary and the frame log written).
    close_at: Option<Instant>,
    /// The audio device and the race's sound (None: off in game.cfg, or no device: game.log says which; a device that goes away is looked for again).
    sound: Option<crate::sound::Sound>,
    /// The songs there are: the installs' and the player's own.
    songs: crate::songs::SongList,
    /// The graphics API being tried, until it showed pictures (None: it did).
    tries: Option<Tries>,
    /// The quality level Auto has (None: the window is not open yet).
    quality: Option<Auto>,
    /// The window is behind another (no controller vibrates then either), or covered.
    behind: bool,
    covered: bool,
}

/// HITCHLOG: where the window thread's time goes between presents. Each of the game's handlers (`new_events`,
/// `window_event`, `user_event`, `about_to_wait`) is timed from its start to its end; the time between the end of
/// one and the start of the next is winit's (dispatching the next event) unless the last one was `about_to_wait`,
/// after which the loop sleeps or waits for the OS (the `idle` time; the loop's own sleep is measured apart in
/// `new_events`). A handler called from inside another (Windows sends some events while a call is in progress) is
/// part of the outer one. [`LoopClock::cut`] at a present hands the sums to the frame's parts.
#[derive(Default)]
struct LoopClock {
    depth: u32,
    entered: Option<Instant>,
    /// The last handler's end, and whether it was `about_to_wait`.
    left: Option<(Instant, bool)>,
    handler_ns: u64,
    winit_ns: u64,
    idle_ns: u64,
}

impl LoopClock {
    fn enter(&mut self) {
        self.depth += 1;
        if self.depth > 1 {
            return;
        }
        let now = Instant::now();
        if let Some((t, idle)) = self.left.take() {
            let d = now.saturating_duration_since(t).as_nanos() as u64;
            if idle {
                self.idle_ns += d;
            } else {
                self.winit_ns += d;
            }
        }
        self.entered = Some(now);
    }

    fn leave(&mut self, idle: bool) {
        self.depth = self.depth.saturating_sub(1);
        if self.depth > 0 {
            return;
        }
        let now = Instant::now();
        if let Some(t) = self.entered.take() {
            self.handler_ns += now.saturating_duration_since(t).as_nanos() as u64;
        }
        self.left = Some((now, idle));
    }

    /// The sums up to `at` (a present inside a handler: the handler's time so far counted, the rest goes to the
    /// next frame), and zeroed.
    fn cut(&mut self, at: Instant) -> (u64, u64, u64) {
        if let Some(t) = self.entered.as_mut() {
            self.handler_ns += at.saturating_duration_since(*t).as_nanos() as u64;
            *t = at;
        }
        let r = (self.handler_ns, self.winit_ns, self.idle_ns);
        self.handler_ns = 0;
        self.winit_ns = 0;
        self.idle_ns = 0;
        r
    }
}

/// `GTL_LATENCY_PROBE` (a measuring aid, not a setting): the throttle toggled every `every`, as if its key were
/// pressed and let go.
struct Probe {
    every: Duration,
    next: Instant,
    down: bool,
}

impl Probe {
    fn from_env() -> Option<Probe> {
        let ms: u64 = std::env::var("GTL_LATENCY_PROBE").ok()?.trim().parse().ok()?;
        Some(Probe {
            every: Duration::from_millis(ms.max(1)),
            next: Instant::now(),
            down: false,
        })
    }
}

/// The window's monitor's refresh rate, Hz (None: unknown).
fn display_hz(w: &Window) -> Option<f64> {
    w.current_monitor()
        .and_then(|m| m.refresh_rate_millihertz())
        .map(|mhz| f64::from(mhz) / 1000.0)
}

/// The window's picture and sound options.
pub(crate) use game::options::Host as Display;

/// Measurement only (camfeel): per race picture the wall time at the draw's start, the time since the last picture,
/// the ticks the pass before it ran, the draw's start minus the time alpha was taken (negative since camfix: alpha is
/// taken after the image acquire, so this is minus the acquire's wait), the alpha used, the time the draw call took
/// (acquire and present included) and the drawn car's x and z; then (HITCH) the frame's parts: the ticks' time, the
/// acquire's wait, the build, the present call and the loop's sleeps since the last present; then (THREADS) the
/// inputs the ticks took since the last picture with their mean and most wait to their tick, and the newest tick's
/// time from its end to this present (-1: no new tick shown). Changes nothing in the game.
struct FrameLog {
    out: std::io::BufWriter<std::fs::File>,
    start: Instant,
    last_draw: Option<Instant>,
    /// The ticks the last pass ran.
    ticks: u32,
}

impl FrameLog {
    fn from_env() -> Option<FrameLog> {
        let p = std::env::var_os("GTL_FRAMELOG")?;
        let f = std::fs::File::create(&p).ok()?;
        let mut out = std::io::BufWriter::new(f);
        use std::io::Write;
        let _ = writeln!(
            out,
            "# wall_ms interval_ms ticks sample_age_ms alpha draw_ms tick car_x car_z sim_ms wait_ms build_ms present_ms sleep_ms inputs input_wait_ms input_wait_max_ms tick_to_present_ms"
        );
        Some(FrameLog {
            out,
            start: Instant::now(),
            last_draw: None,
            ticks: 0,
        })
    }
}

impl App {
    fn open(&mut self, el: &ActiveEventLoop) -> Res<()> {
        let mut loaded = Some(menu::load(&self.files)?);
        let mut measured = false;
        let attrs = Window::default_attributes()
            .with_title("GT Legacy")
            .with_inner_size(winit::dpi::LogicalSize::new(1600.0, 900.0))
            .with_min_inner_size(winit::dpi::LogicalSize::new(480.0, 270.0));
        let full = self.display.fullscreen;
        // full screen from the start: made unseen and shown once it fills the screen (winit on Windows shows a new
        // window before it makes it full screen). The size above is the one it goes back to
        let attrs = match full {
            true => attrs.with_visible(false).with_fullscreen(Some(Fullscreen::Borderless(None))),
            false => attrs,
        };
        let window = Arc::new(el.create_window(attrs).map_err(|e| format!("window: {e}"))?);
        if full {
            window.set_visible(true);
            log("window: full screen (game.cfg)");
        }
        window.set_cursor_visible(false);
        let size = window.inner_size();
        let mut gpu = draw::gpu::from_env().map_err(|e| e.to_string())?;
        gpu.present = self.display.present;
        gpu.pipeline_cache = engine_ui::cache_dir(&menu::files::CACHE).map(|d| d.join("pipelines.bin"));
        // (GTL_RENDER_BACKEND: that one or none, for measuring)
        let env = gpu.backend;
        let order = if env == Backend::Auto { graphics::order() } else { std::slice::from_ref(&env) };
        let file = crate::logs().join(graphics::FILE);
        self.tries = Some(Tries::new(file, graphics::cards(), order, self.display.graphics, log));
        // (more than once only when the card is lost while it is measured)
        let (renderer, surface, front, layout) = loop {
            let Some(tries) = self.tries.as_mut() else { return Err("no graphics".into()) };
            let (mut renderer, mut surface) = tries.open(&gpu.adapter, |backend, adapter, stage| {
                let o = GpuOptions { backend, adapter, ..gpu.clone() };
                let display = Box::new(el.owned_display_handle());
                WgpuRenderer::for_window_on(&o, display, window.clone(), (size.width, size.height), stage)
                    .map_err(|e| e.to_string())
            })?;
            let info = renderer.info();
            self.display.drawn_on = drawn_on(&info, &tries.left);
            if let (Some(t), Some(s)) = (tries.told.take(), self.session.as_mut()) {
                s.notice = Some(s.notice.take().map_or(t.clone(), |n| format!("{n} {t}")));
            }
            log(&format!(
                "adapter {} ({}, software {}, {})",
                info.name, info.backend, info.software, info.driver
            ));
            // CRTALL: one CRT over every frame the window shows (race, HUD, menus, title, Loading, tool screens)
            renderer.set_screen_crt(Some(game::tube::SCREEN_LINES));
            renderer.set_crt(self.display.crt);
            log(&format!(
                "screen CRT: {}",
                if renderer.screen_crt_active() {
                    "on (the whole screen through one tube)"
                } else if !self.display.crt {
                    "off (Options)"
                } else {
                    "off (the device runs no compute passes: drawn without it)"
                }
            ));
            log(&format!(
                "pipeline cache: {}",
                match (&gpu.pipeline_cache, renderer.pipeline_cache_in_use()) {
                    (Some(f), true) => f.display().to_string(),
                    (Some(_), false) => "none on this backend (the driver keeps its own)".into(),
                    (None, _) => "no cache folder".into(),
                }
            ));
            log(&format!(
                "present {:?} asked: using {}; interp {}",
                self.display.present,
                surface.present_mode(),
                if self.display.interp { "on" } else { "off" }
            ));
            let loaded = match loaded.take() {
                Some(l) => l,
                None => menu::load(&self.files)?,
            };
            let screens = crate::tool_screens(self.files.ovol_roots.clone(), engine_ui::exe_dir().join("shots"));
            let made = Front::new(&mut renderer, loaded, self.files.text, screens);
            if made.is_err() && renderer.is_lost() {
                self.tries.iter_mut().for_each(Tries::failed);
            }
            let (mut front, layout) = made?;
            let mut auto = Auto::new(crate::logs().join(quality::FILE), &card_of(&info), info.software, log);
            if let Some(size) = auto.wanted(surface.size()).filter(|_| !measured) {
                // (once a start, also when the card is lost)
                measured = true;
                auto.measure(size, |size| measure(&mut renderer, &mut surface, &mut front, size));
                if renderer.is_lost() {
                    log("quality: the graphics card was lost; it is opened again");
                    continue;
                }
            }
            set_quality(&mut renderer, &mut front, auto.level(self.display.quality));
            self.quality = Some(auto);
            break (renderer, surface, front, layout);
        };
        self.layout_text = front.layout_text.clone();
        let session = self.session.take().ok_or("opened twice")?;
        self.set_pace(display_hz(&window));
        self.hitch.set_vsync(self.display.present == Present::Vsync);
        log(&self.hitch.describe());
        self.library = crate::library::Service::of_the_game(&self.args, front.library.clone(), log);
        self.layout = Some(layout);
        let (sim, shots) = self.start_game(session, &front.saves)?;
        self.shown = Some(Shown {
            window,
            renderer,
            surface,
            front,
            sim,
            shots,
            due: Instant::now(),
            held: None,
            pcache_saved: false,
        });
        Ok(())
    }

    /// A game over `session` started: its recording, the controllers, who hears its events, its ticks.
    fn start_game(&mut self, session: Session, health: &game::garage::SaveHealth) -> Res<(Sim, Shots)> {
        let layout = self.layout.clone().ok_or("no menu layout")?;
        let mut game = Game::new(session, layout);
        game.host = self.display;
        let recorder = match &self.record {
            Some(dir) => match Recorder::create(dir, &game.session, &self.layout_text, &self.args) {
                Ok(r) => {
                    log(&format!("recording to {}", r.path().display()));
                    Some(r)
                }
                Err(e) => {
                    log(&format!("not recording: {e}"));
                    None
                }
            },
            None => {
                log("not recording (--no-record)");
                None
            }
        };
        let pads = self.pads.take().unwrap_or_else(|| PadFeed::start(self.playstation, log));
        match pads.error() {
            Some(e) => {
                log(e);
                self.pending.command(GameCommand::Note(e.to_string(), 8.0));
            }
            None => log("controllers: read on the pad thread; waiting for one"),
        }
        if let Some(n) = &game.session.notice {
            self.pending.command(GameCommand::Note(n.clone(), 20.0));
        }
        let shots = Shots::new(game.snapshot().clone());
        let mut observers: Observers = vec![Box::new(LogEvents), Box::new(SaveSettings)];
        // GARAGE: the autosaves into the save folder, and the careers' files (on the writer thread)
        if let Some((writer, desk)) = game.session.keepers(health, &self.careers, log) {
            observers.push(Box::new(writer));
            if let Some(d) = desk {
                observers.push(Box::new(d));
            }
        }
        if let Some(d) = game.session.card_desk(&self.careers, log) {
            observers.push(Box::new(d));
        }
        if let Some(l) = &self.library {
            observers.push(Box::new(l.asker()));
        }
        let wake: Box<dyn Fn() + Send> = match self.proxy.clone() {
            Some(p) => Box::new(move || {
                let _ = p.send_event(());
            }),
            None => Box::new(|| {}),
        };
        let pending = std::mem::take(&mut self.pending);
        let sim = Sim::start(game, recorder, pads, observers, pending, Pace::from_env(), wake);
        sim.behind(self.behind);
        match sim.note() {
            Some(n) => log(n),
            None => log(&format!("the game ticks on its own thread ({:?})", sim.pace())),
        }
        Ok((sim, shots))
    }

    /// The game ended for another career: a new game over its session in the same window, with a recording of its own.
    fn other_career(&mut self, l: game::garage::careers::Leave) -> Res<()> {
        let Some(s) = self.shown.as_mut() else { return Ok(()) };
        // the old game's thread is gone and its recording ended; then what it asked the disk for is written
        if let Err(e) = s.sim.stop() {
            log(&format!("game: {e}"));
        }
        let health = s.front.saves.clone();
        health.race_again();
        let saved = engine_storage::writer::flush(Duration::from_secs(30)) && !health.failing();
        let (session, first) = l.begin(saved, Some(crate::prize_seed()), log);
        self.pending = TickInput::default();
        if let Some(c) = first {
            self.pending.command(c);
        }
        self.careers.drop_all();
        // (the new game's Music page has the player's songs too)
        self.songs.told = false;
        let (sim, shots) = self.start_game(session, &health)?;
        if let Some(s) = self.shown.as_mut() {
            (s.sim, s.shots, s.due, s.held) = (sim, shots, Instant::now(), None);
        }
        self.keys = Default::default();
        (self.drawn_tick, self.presented_tick, self.tick_done, self.full_told) = (None, None, None, None);
        self.hitch.restart();
        self.parts = Default::default();
        Ok(())
    }

    fn view(&self) -> Option<View> {
        let s = self.shown.as_ref()?;
        let (w, h) = s.surface.size();
        Some(View::fit(s.front.layout.design, w, h))
    }

    /// The newest snapshot's state.
    fn state(&self) -> Option<GameState> {
        self.shown.as_ref().map(|s| s.shots.cur.state)
    }

    fn on_screen(&self) -> bool {
        matches!(self.state(), Some(GameState::Screen(_)))
    }

    /// An input item for the next tick (`at`: when a keyboard or mouse input arrived, for the latency figures).
    fn input(&mut self, item: InputItem, at: Option<Instant>) {
        match self.shown.as_ref() {
            Some(s) => s.sim.push(item, at),
            None => self.pending.items.push(item),
        }
    }

    fn command(&mut self, c: GameCommand) {
        self.input(InputItem::Command(c), None);
    }

    /// A keyboard or mouse action for the next tick (pointer positions from window pixels to design units).
    fn act(&mut self, a: MenuAction, src: Source) {
        let a = match a {
            MenuAction::PointerMove { x, y } => {
                let Some(v) = self.view() else { return };
                let (x, y) = v.to_design(x, y);
                self.pointer = Some((x, y));
                MenuAction::PointerMove { x, y }
            }
            MenuAction::PointerLeft => {
                self.pointer = None;
                a
            }
            other => other,
        };
        self.input(InputItem::Action(a, src), Some(Instant::now()));
    }

    /// The ticks due now asked for ([`Sim::kick`]: run on the sim thread and waited for; without a sim thread run
    /// here), then the ticks the sim sent applied in tick order. `in_draw`: taken while a picture is drawn, so a
    /// tick that brings a tool screen waits for the next look (the picture is the game's). Then the hold: the ticks
    /// wait while the race picture converts.
    fn take_ticks(&mut self, in_draw: bool) {
        let Some(s) = self.shown.as_mut() else { return };
        // the ticks due now, asked for and waited for (they run when they ran on one thread); none is due before
        // the newest one's due time plus a tick (unless held: then the ask lets the sim see the time pass)
        s.sim.hold(s.front.race_loading());
        let now = Instant::now();
        let tick = s.shots.cur.rate.tick();
        if !s.sim.threaded() || now >= s.due + tick || s.front.race_loading() {
            let waited = s.sim.kick(KICK_WAIT);
            let waited_ns = waited.as_nanos() as u64;
            self.parts.sim_wait_ns += waited_ns;
            if let Some(l) = self.hitch.sim_wait(Instant::now(), s.shots.cur.tick, waited_ns) {
                log(&l);
            }
        }
        if !in_draw && let Some(t) = s.held.take() {
            self.apply(t);
        }
        loop {
            let Some(s) = self.shown.as_mut() else { return };
            if s.held.is_some() {
                break;
            }
            match s.sim.next() {
                Ok(None) => break,
                Ok(Some(FromSim::Failed(e))) => log(&format!("game: {e}")),
                Ok(Some(FromSim::Ticked(t))) => {
                    let to_screen = matches!(t.snapshot.state, GameState::Screen(_))
                        && !matches!(s.shots.cur.state, GameState::Screen(_));
                    if in_draw && to_screen {
                        s.held = Some(t);
                        break;
                    }
                    self.apply(t);
                }
                Err(e) => {
                    self.error = Some(e);
                    self.quit = true;
                    break;
                }
            }
        }
        if let Some(s) = self.shown.as_ref() {
            // while the race picture converts on its worker the ticks are held (a draw that took that long on one
            // thread held them too): the time passes, no tick falls due for it
            s.sim.hold(s.front.race_loading());
        }
    }

    /// One tick's snapshot in: kept for the picture, the tool screens brought in line with its state (their
    /// commands to the next tick), its times added to the frame's parts.
    fn apply(&mut self, t: Box<Ticked>) {
        let Some(s) = self.shown.as_mut() else { return };
        let was_screen = matches!(s.shots.cur.state, GameState::Screen(_));
        let t = *t;
        // HITCHLOG: where player 1 is, a lap or sector line crossed in this tick, a long sim tick's line
        let course = t.snapshot.race.as_ref().map(|r| r.progress);
        if let (Some(now), Some(before)) = (course.as_ref(), s.shots.cur.race.as_ref().map(|r| r.progress))
            && let Some(what) = now.crossed(&before)
        {
            self.parts.crossed = Some((t.snapshot.tick, what));
        }
        self.parts.course = course;
        let st = game::hitch::SimTick {
            tick: t.snapshot.tick,
            total_ns: t.sim_ns,
            inbox_ns: t.inbox_ns,
            record_ns: t.record_ns,
            game_ns: t.game_ns,
            snapshot_ns: t.snapshot_ns,
            on_own: t.on_own,
        };
        if let Some(l) = self.hitch.sim_tick(Instant::now(), &st, course.as_ref()) {
            log(&l);
        }
        let raced = matches!(s.shots.cur.state, GameState::Race(_));
        s.shots.push(t.snapshot);
        // the Options page's picture and sound settings
        let host = s.shots.cur.host;
        let races = matches!(s.shots.cur.state, GameState::Race(_));
        if let Some(q) = self.quality.as_mut() {
            if raced && !races {
                q.race_over(self.display.quality, s.renderer.quality(), s.surface.size());
            }
            // a level changes between races only: the player's at once, the one Auto went down to with the next race
            if (races && !raced) || (!races && host.quality != self.display.quality) {
                set_quality(&mut s.renderer, &mut s.front, q.level(host.quality));
            }
        }
        if self.full_told == Some(host.fullscreen) {
            self.full_told = None;
        }
        if host != self.display {
            let was = std::mem::replace(&mut self.display, host);
            // (F11 acted on the window at once: the ticks that had not heard of it yet do not undo it)
            if was.fullscreen != host.fullscreen && self.full_told.is_none() {
                set_fullscreen(&s.window, host.fullscreen);
            }
            if was.present != host.present {
                s.renderer.set_present(&mut s.surface, host.present);
                self.hitch.set_vsync(host.present == Present::Vsync);
                log(&format!("present {:?} asked: using {}", host.present, s.surface.present_mode()));
            }
            self.pace_due |= (was.present, was.frame_rate) != (host.present, host.frame_rate);
            if was.crt != host.crt {
                s.renderer.set_crt(host.crt);
                log(&format!("screen CRT: {} (Options)", if host.crt { "on" } else { "off" }));
            }
            match (&mut self.sound, host.sound) {
                (Some(snd), true) => snd.set_levels(&host),
                (Some(_), false) => {
                    log("sound: off (Options)");
                    self.sound = None;
                }
                (None, true) if !was.sound => {
                    self.sound = crate::sound::Sound::open(&host, &self.sound_roots);
                    if let (Some(snd), Some(songs)) = (&mut self.sound, &self.songs.songs) {
                        snd.set_songs(songs.clone());
                    }
                }
                (None, _) => {}
            }
        }
        if let Some(songs) = self.songs.news() {
            s.front.songs = songs.clone();
            if let Some(snd) = &mut self.sound {
                snd.set_songs(songs);
            }
        }
        if let Some(n) = self.songs.mine() {
            s.sim.push(InputItem::Command(GameCommand::MySongs(n)), None);
        }
        if let Some(snd) = self.sound.as_mut() {
            let shown = s.front.race_shown(&s.shots.cur);
            snd.snapshot(&s.shots.cur, shown);
            s.front.playing = snd.playing();
        } else {
            s.front.playing = None;
        }
        s.due = t.due;
        self.tick_done = Some((s.shots.cur.tick, t.done));
        let p = &mut self.parts;
        p.ticks += 1;
        p.sim_ns += t.sim_ns;
        p.sim_thread = s.sim.threaded();
        p.pads_ns += t.pads_ns;
        p.pads_thread = s.sim.pads_threaded();
        p.inputs += t.inputs;
        p.input_wait_ns += t.input_wait_ns;
        p.input_wait_max_ns = p.input_wait_max_ns.max(t.input_wait_max_ns);
        if let Some(f) = self.frame_log.as_mut() {
            f.ticks += 1;
        }
        if t.quit {
            self.quit = true;
            self.leave = t.leave;
        }
        let (shown, cmds) = s.front.sync(&s.shots.cur, log);
        for c in cmds {
            s.sim.push(InputItem::Command(c), None);
        }
        if shown.is_some() && self.tool_host.is_none() {
            // everything the menu made so far stays through the tools' clears
            let mark = s.renderer.resource_mark();
            log(&format!("tool screens: renderer lent from {mark:?}"));
            self.tool_host = Some(WindowHost::new(&s.window, Host::lent(mark)));
        }
        let is_screen = matches!(s.shots.cur.state, GameState::Screen(_));
        if is_screen != was_screen {
            s.window.set_cursor_visible(is_screen);
            self.keys.clear();
            self.screen_redraw = true;
        }
    }

    /// The picture's alpha at `t`: the time since the newest tick fell due over a tick's length, 0..1.
    fn alpha_at(&self, t: Instant) -> f64 {
        match self.shown.as_ref() {
            Some(s) => s.shots.cur.rate.ticks_of(t.saturating_duration_since(s.due).as_secs_f64()).clamp(0.0, 1.0),
            None => 1.0,
        }
    }

    /// A tool screen's frame: the tool under the menu's top bar.
    fn draw_screen(&mut self) -> Res<()> {
        let view = self.view();
        let (Some(s), Some(h), Some(v)) = (self.shown.as_mut(), self.tool_host.as_mut(), view) else {
            return Ok(());
        };
        let bar_px = s.front.bar_px(&v);
        let Some((kind, tool)) = s.front.screens.tool() else {
            return Ok(());
        };
        // TOOLTEXT: through the screen CRT the tool's UI is scaled to the tube's 480 lines (text stays readable);
        // without it (software adapter, a failed tube) the window's own scale
        let tube = s.renderer.screen_crt_active();
        let height = s.window.inner_size().height;
        h.set_pixels_per_point(tube.then(|| engine_ui::tube_pixels_per_point(height, game::tube::SCREEN_LINES)));
        let mut back = false;
        let p = h.frame(&s.window, &mut s.renderer, |ui, gfx| {
            back = screens::host::screen_ui(ui, gfx, kind, tool, bar_px).back
        })?;
        let animating = tool.animating();
        s.front.tool_cleared(h.host().generation());
        s.front.set_tube(tube);
        let quads = s.front.top_bar(&mut s.renderer, &v)?;
        let ov = Overlay {
            scale: 1,
            origin: [0, 0],
            quads: &quads,
        };
        s.renderer.set_screen_crt(Some(game::tube::SCREEN_LINES));
        s.renderer
            .render_window_ui_overlay(&mut s.surface, engine_ui::CLEAR, &p.meshes, &ov)
            .map_err(|e| e.to_string())?;
        self.screen_redraw = p.repaint || animating;
        self.screen_due = p.repaint_after.map(|d| Instant::now() + d);
        if back {
            self.command(GameCommand::ScreenBack);
        }
        Ok(())
    }

    fn draw(&mut self) -> Res<()> {
        if self.on_screen() {
            self.hitch.restart();
            self.parts = Default::default();
            return self.draw_screen();
        }
        let view = self.view();
        let pointer = self.pointer;
        let Some(s) = self.shown.as_mut() else {
            return Ok(());
        };
        if let Some(h) = &self.tool_host {
            s.front.tool_cleared(h.host().generation());
        }
        let t0 = Instant::now();
        // the image first, then the time: the picture shows the moment it is built, after the acquire's wait
        let Some(img) = s.renderer.begin_window(&mut s.surface).map_err(|e| e.to_string())? else {
            return Ok(());
        };
        // the ticks that came during the wait, so the picture shows the newest
        self.take_ticks(true);
        let built = Instant::now();
        let alpha = if self.display.interp { self.alpha_at(built) } else { 1.0 };
        let (Some(s), Some(v)) = (self.shown.as_mut(), view) else {
            return Ok(());
        };
        self.drawn_tick = Some(s.shots.cur.tick);
        s.front.set_tube(s.renderer.screen_crt_active());
        let quads = match s.front.picture(&mut s.renderer, &s.shots, &v, alpha, pointer) {
            Ok(q) => q,
            // a race that cannot be shown is left for the menu; the Loading page shows until then
            Err(e) => match s.front.race_failed(&mut s.renderer, &s.shots.cur, &e) {
                Some(leave) => {
                    s.sim.push(InputItem::Command(leave), None);
                    s.front.picture(&mut s.renderer, &s.shots, &v, alpha, pointer)?
                }
                None => return Err(e),
            },
        };
        for l in s.front.newly_cut() {
            log(&format!("text cut at the page's side: {l}"));
        }
        let c = s.front.layout.clear;
        let f = |c: u8| f32::from(c) / 255.0;
        // the race scans 240 lines (as its picture is drawn), the other screens 480
        let racing = matches!(s.shots.cur.state, GameState::Race(_)) && s.front.race.is_some();
        s.renderer.set_screen_crt(Some(game::tube::screen_lines(racing)));
        let ov = Overlay {
            scale: 1,
            origin: [0, 0],
            quads: &quads,
        };
        let t_present = Instant::now();
        s.renderer
            .present_window_overlay(&mut s.surface, img, [f(c[0]), f(c[1]), f(c[2]), 1.0], &ov)
            .map_err(|e| e.to_string())?;
        if self.tries.as_mut().is_some_and(Tries::pictured) {
            self.tries = None;
        }
        let presented = Instant::now();
        let (handler_ns, winit_ns, idle_ns) = self.clock.cut(presented);
        // the race's pipelines are made at its first frame: kept for the next run (the write is timed as a file
        // write on this thread: the next frame's gap holds it)
        match (s.front.race.is_some(), s.pcache_saved) {
            (true, false) => {
                let saved =
                    engine_storage::writer::timed(game::files::OTHER, || s.renderer.save_pipeline_cache());
                if let Some(n) = saved {
                    log(&format!("pipeline cache: {} KB written", n / 1024));
                }
                s.pcache_saved = true;
            }
            (false, true) => s.pcache_saved = false,
            _ => {}
        }
        // the race picture itself (the Loading page shows while its worker converts it)
        let racing = s.front.race.is_some();
        if racing && !self.race_shown {
            log(&format!(
                "race: first picture shown ({:.0} ms to build and present)",
                t0.elapsed().as_secs_f64() * 1000.0
            ));
            self.hz = display_hz(&s.window);
            self.pace_due = true;
        }
        self.race_shown = racing;
        // HITCH: the frame's parts; a long frame gets its line (and a race's end its summary)
        let ns = |d: Duration| d.as_nanos() as u64;
        let tick_to_present_ns = match self.tick_done {
            Some((t, done)) if self.presented_tick != Some(t) && t == s.shots.cur.tick => {
                self.presented_tick = Some(t);
                Some(ns(presented.saturating_duration_since(done)))
            }
            _ => None,
        };
        let parts = game::hitch::Parts {
            wait_ns: ns(built - t0),
            tick_to_present_ns,
            build_ns: ns(t_present - built),
            present_ns: ns(presented - t_present),
            handler_ns,
            winit_ns,
            idle_ns,
            ..std::mem::take(&mut self.parts)
        };
        let in_race = matches!(s.shots.cur.state, GameState::Race(_));
        if let Some(q) = self.quality.as_mut() {
            let driven = s.shots.cur.state == GameState::Race(game::RaceStep::Racing);
            let counts = racing && driven && !self.behind && !self.covered;
            // (with interp off one picture a tick)
            let most = if self.display.interp { f64::INFINITY } else { s.shots.cur.rate.hz() as f64 };
            let rate = self.hitch.expected_ms().map_or(f64::INFINITY, |e| 1e3 / e);
            q.watch.shown(presented, counts, parts.sim_wait_ns as f64 / 1e9, rate.min(most));
        }
        // a freeze: the machine's state before and after it
        let shown = presented.saturating_duration_since(t0);
        if in_race && shown >= crate::machine::FREEZE {
            crate::machine::trip(&format!("a frame of {:.0} ms in a race", shown.as_secs_f64() * 1e3));
        }
        for l in self.hitch.presented(
            presented,
            s.shots.cur.tick,
            s.shots.cur.state.name(),
            in_race,
            parts.clone(),
        ) {
            log(&l);
        }
        if let Some(fl) = self.frame_log.as_mut()
            && let Some(rf) = s.shots.race_at(alpha)
            && let Some(v) = rf.views[0].as_ref()
            && let Some(car) = v.cars.first()
        {
            use std::io::Write;
            let t1 = Instant::now();
            let ms = |d: Duration| d.as_secs_f64() * 1000.0;
            let interval = fl.last_draw.map_or(0.0, |l| ms(t0 - l));
            fl.last_draw = Some(t0);
            let _ = writeln!(
                fl.out,
                "{:.3} {:.3} {} {:.3} {:.5} {:.3} {} {:.5} {:.5} {:.3} {:.3} {:.3} {:.3} {:.3} {} {:.3} {:.3} {:.3}",
                ms(t0 - fl.start),
                interval,
                fl.ticks,
                -ms(built - t0),
                v.alpha,
                ms(t1 - t0),
                s.shots.cur.tick,
                car.pose.position[0],
                car.pose.position[2],
                parts.sim_ns as f64 / 1e6,
                parts.wait_ns as f64 / 1e6,
                parts.build_ns as f64 / 1e6,
                parts.present_ns as f64 / 1e6,
                parts.sleep_ns as f64 / 1e6,
                parts.inputs,
                if parts.inputs > 0 {
                    parts.input_wait_ns as f64 / 1e6 / f64::from(parts.inputs)
                } else {
                    0.0
                },
                parts.input_wait_max_ns as f64 / 1e6,
                parts.tick_to_present_ns.map_or(-1.0, |n| n as f64 / 1e6),
            );
        }
        if let Some(fl) = self.frame_log.as_mut() {
            fl.ticks = 0;
        }
        Ok(())
    }

    fn fail(&mut self, el: &ActiveEventLoop, e: String) {
        self.error = Some(e);
        el.exit();
    }

    /// F11, Alt+Enter: the window at once, then the setting.
    fn toggle_fullscreen(&mut self) {
        if let Some(s) = &self.shown {
            set_fullscreen(&s.window, s.window.fullscreen().is_none());
        }
        self.tell_fullscreen();
    }

    /// The game hears how the window is when that is not its setting (F11, or the system changed it), so the Options
    /// page shows it and `game.cfg` keeps it.
    fn tell_fullscreen(&mut self) {
        let Some(s) = &self.shown else { return };
        let full = s.window.fullscreen().is_some();
        if full != self.full_told.unwrap_or(self.display.fullscreen) {
            self.full_told = Some(full);
            self.command(GameCommand::FullScreen(full));
        }
    }

    /// The frame rate limit for the display and the options now; a change goes to the log.
    fn set_pace(&mut self, hz: Option<f64>) {
        self.hz = hz;
        let was = self.pace.rate();
        self.pace
            .set(game::pace::period(self.display.frame_rate, self.display.present, hz));
        let rate = self.pace.rate();
        self.hitch.set_display(hz);
        self.hitch.set_limit(rate);
        if rate != was || !self.pace_told {
            self.pace_told = true;
            log(&format!(
                "frame rate: setting {}, display {}: {}",
                match self.display.frame_rate {
                    0 => "off".to_string(),
                    n => n.to_string(),
                },
                hz.map_or("unknown".to_string(), |h| format!("{h:.2} Hz")),
                rate.map_or("no limit of ours".to_string(), |r| format!(
                    "at most {r:.1} pictures a second"
                )),
            ));
        }
    }

    fn resize(&mut self, el: &ActiveEventLoop, w: u32, h: u32) {
        self.tell_fullscreen();
        self.drawn_tick = None;
        self.hitch.restart();
        if let Some(q) = self.quality.as_mut() {
            q.watch.shown(Instant::now(), false, 0.0, 0.0);
        }
        if let Some(s) = self.shown.as_mut()
            && let Err(e) = s.renderer.resize(&mut s.surface, w, h)
        {
            self.fail(el, e.to_string());
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.shown.is_some() {
            return;
        }
        if let Err(e) = self.open(el) {
            self.fail(el, e);
        }
    }

    /// HITCH: the loop's sleep since `about_to_wait` (asked, slept, late past its deadline), for the frame's parts.
    fn new_events(&mut self, _el: &ActiveEventLoop, cause: winit::event::StartCause) {
        self.clock.enter();
        self.loop_sleep(cause);
        self.clock.leave(false);
    }

    /// A tick the sim ran without an ask woke the loop (the ticks are taken in `about_to_wait`).
    fn user_event(&mut self, _el: &ActiveEventLoop, _e: ()) {
        self.clock.enter();
        self.clock.leave(false);
    }

    fn exiting(&mut self, _el: &ActiveEventLoop) {
        // (an install going on stops with the game)
        self.library = None;
        if let Some(l) = self.hitch.finish() {
            log(&l);
        }
        // the sim thread stopped and waited for: the recording ended
        if let Some(s) = self.shown.as_mut()
            && let Err(e) = s.sim.stop()
        {
            log(&format!("game: {e}"));
        }
        // (a saved race that could not be written: once more; the program's end waits for it)
        if let Some(s) = self.shown.as_ref() {
            s.front.saves.race_again();
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        self.clock.enter();
        self.loop_pass(el);
        self.clock.leave(true);
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        self.clock.enter();
        self.on_window_event(el, id, event);
        self.clock.leave(false);
    }
}

impl App {
    /// The loop's sleep that ended with `cause`, into the frame's parts.
    fn loop_sleep(&mut self, cause: winit::event::StartCause) {
        use winit::event::StartCause;
        let now = Instant::now();
        let ns = |d: Duration| d.as_nanos() as u64;
        let (start, asked) = match cause {
            StartCause::ResumeTimeReached {
                start,
                requested_resume,
            } => (start, requested_resume),
            StartCause::WaitCancelled {
                start,
                requested_resume: Some(r),
            } => (start, r),
            _ => return,
        };
        self.parts.sleep_ns += ns(now.saturating_duration_since(start));
        self.parts.sleep_asked_ns += ns(asked.saturating_duration_since(start));
        self.parts.sleep_late_ns = self.parts.sleep_late_ns.max(ns(now.saturating_duration_since(asked)));
    }

    /// One pass of the loop after its events: the ticks taken, a redraw asked for, the next wake set.
    fn loop_pass(&mut self, el: &ActiveEventLoop) {
        if self.close_at.is_some_and(|t| Instant::now() >= t) {
            log("GTL_WINDOW_SECONDS: closing the window");
            el.exit();
            return;
        }
        self.probe();
        self.take_ticks(false);
        self.save_news();
        self.installed_news();
        for c in self.careers.take() {
            self.command(c);
        }
        if self.quit
            && let Some(l) = self.leave.take()
        {
            self.quit = false;
            if let Err(e) = self.other_career(*l) {
                self.fail(el, e);
                return;
            }
        }
        if self.quit || self.again {
            el.exit();
            return;
        }
        let alpha = self.alpha_at(Instant::now());
        if let Some(s) = self.shown.as_mut() {
            let t = s.shots.cur.draw_seconds(alpha);
            s.front.turn(&s.shots.cur, t);
        }
        if std::mem::take(&mut self.pace_due) {
            self.set_pace(self.hz);
        }
        // (the frame rate limit holds a picture back here, before its wait for the window's image)
        let held = self.pace.wait(Instant::now());
        if !held.is_zero() {
            // not yet
        } else if self.on_screen() {
            let due = self.screen_due.is_some_and(|t| t <= Instant::now());
            if (self.screen_redraw || due)
                && let Some(s) = &self.shown
            {
                self.screen_redraw = false;
                self.screen_due = None;
                s.window.request_redraw();
            }
        } else if let Some(s) = &self.shown
            && (self.display.interp || self.drawn_tick != Some(s.shots.cur.tick) || s.front.race_loading())
        {
            // interp off: one picture per tick (and one a pass while the race picture's worker runs, to take it)
            s.window.request_redraw();
        }
        // the sim thread wakes the loop at each tick; without one the ticks run at each pass, so the loop wakes for
        // the next tick's time
        let wait = match self.shown.as_ref().filter(|s| !s.sim.threaded()) {
            Some(s) if !self.display.interp => s.sim.until_next().min(Duration::from_millis(4)),
            _ => Duration::from_millis(4),
        };
        let held = self.pace.wait(Instant::now());
        let wait = if held.is_zero() { wait } else { wait.min(held) };
        el.set_control_flow(ControlFlow::WaitUntil(Instant::now() + wait));
    }

    fn on_window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        // what the system did to the window, for a surface that fails later
        match &event {
            WindowEvent::Focused(on) => {
                log(&format!("window: {}", if *on { "in front" } else { "behind" }));
                self.behind = !*on;
                if let Some(s) = &self.shown {
                    s.sim.behind(self.behind);
                }
            }
            WindowEvent::Occluded(on) => {
                self.covered = *on;
                log(&format!("window: {}", if *on { "covered" } else { "in view" }));
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                log(&format!("window: display scale {scale_factor}"));
            }
            WindowEvent::Resized(z) => log(&format!("window: {} x {}", z.width, z.height)),
            _ => {}
        }
        if self.on_screen() {
            self.screen_event(el, event);
            return;
        }
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(sz) => self.resize(el, sz.width, sz.height),
            WindowEvent::RedrawRequested => {
                self.pace.drew(Instant::now());
                if let Err(e) = self.draw() {
                    self.tries.iter_mut().for_each(Tries::failed);
                    self.fail(el, e);
                }
                self.screenshot_done();
            }
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::KeyboardInput { event, .. } => {
                let PhysicalKey::Code(code) = event.physical_key else {
                    return;
                };
                let down = event.state == ElementState::Pressed;
                if down && (code == KeyCode::F11 || (code == KeyCode::Enter && self.mods.alt_key())) {
                    if !event.repeat {
                        self.toggle_fullscreen();
                    }
                    return;
                }
                if down && code == KeyCode::F12 {
                    if !event.repeat {
                        self.screenshot();
                    }
                    return;
                }
                // a drive key held or let go, in every state: one let go on Results must not stay held in the next
                // race, and one pressed while it loads counts. The menus' keys are the menus' whatever drives
                let wants = self.shown.as_ref().map(|s| s.shots.cur.keys).unwrap_or_default();
                if wants.text && down {
                    // a name is typed: the characters the keyboard's own layout gives (held keys repeat)
                    let typed: Vec<char> = match code {
                        KeyCode::Backspace => vec![game::saves::ERASE],
                        _ => event.text.iter().flat_map(|t| t.chars()).filter(|c| !c.is_control()).collect(),
                    };
                    if !typed.is_empty() {
                        for c in typed {
                            self.input(InputItem::Typed(c), Some(Instant::now()));
                        }
                        return;
                    }
                }
                for item in self.keys.event(&wants, &format!("{code:?}"), down, event.repeat) {
                    self.input(item, Some(Instant::now()));
                }
            }
            WindowEvent::CursorEntered { .. } => {
                if let Some(s) = &self.shown {
                    s.window.set_cursor_visible(false);
                }
            }
            WindowEvent::CursorLeft { .. } => {
                if let Some(s) = &self.shown {
                    s.window.set_cursor_visible(true);
                }
                self.act(MenuAction::PointerLeft, Source::Mouse);
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(s) = &self.shown {
                    s.window.set_cursor_visible(false);
                }
                self.act(
                    MenuAction::PointerMove {
                        x: position.x as f32,
                        y: position.y as f32,
                    },
                    Source::Mouse,
                );
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button,
                ..
            } => {
                let b = match button {
                    MouseButton::Left => PointerButton::Primary,
                    MouseButton::Right => PointerButton::Secondary,
                    _ => return,
                };
                self.act(MenuAction::PointerPress(b), Source::Mouse);
            }
            // (a slider let go: no other page asks for it)
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => {
                if self.shown.as_ref().is_some_and(|s| s.shots.cur.gtauto.is_some()) {
                    self.act(MenuAction::PointerRelease, Source::Mouse);
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let lines = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 100.0,
                };
                self.act(MenuAction::PointerWheel(lines), Source::Mouse);
            }
            _ => {}
        }
    }
}

impl App {
    /// A save that could not be written: why, as a note, once the menu that shows notes is up.
    fn save_news(&mut self) {
        let Some(s) = self.shown.as_ref() else { return };
        let g = &s.shots.cur;
        let covered = g.dealers.is_some() || g.gtauto.is_some() || g.events.is_some();
        if covered || !matches!(g.state, GameState::Menu | GameState::Arcade) {
            return;
        }
        if let Some(e) = s.front.saves.news() {
            self.command(GameCommand::Note(format!("Not saved: {e}"), 15.0));
        }
    }

    /// The Library installed games: the program starts again for them, [`AGAIN_AFTER`] after it said so, from the title
    /// or a page of the menu (from anywhere else once the player is back there).
    fn installed_news(&mut self) {
        let Some(s) = self.shown.as_ref() else { return };
        let g = &s.shots.cur;
        let covered = g.dealers.is_some() || g.gtauto.is_some() || g.events.is_some();
        let library = g.options.as_ref().is_some_and(|p| p.1 == game::options::RowPage::Library);
        if covered || !matches!(g.state, GameState::Title(_) | GameState::Menu) || !s.front.library.fresh(library) {
            self.again_at = None;
            return;
        }
        match self.again_at {
            None => {
                log("library: games were installed; the game starts again for them");
                self.again_at = Some(Instant::now() + AGAIN_AFTER);
                // (the Library page says it itself, the title shows no notes)
                if g.state == GameState::Menu && !library {
                    self.command(GameCommand::Note(game::library::AGAIN.into(), AGAIN_AFTER.as_secs_f64()));
                }
            }
            Some(t) => self.again |= Instant::now() >= t,
        }
    }

    /// `GTL_LATENCY_PROBE`: in a race, the throttle toggled when due, as a key's press or release would be.
    fn probe(&mut self) {
        let racing = matches!(self.state(), Some(GameState::Race(_)));
        let Some(p) = self.probe.as_mut() else { return };
        let now = Instant::now();
        if !racing || now < p.next {
            return;
        }
        p.down = !p.down;
        p.next = now + p.every;
        let down = p.down;
        self.input(InputItem::Key(game::DriveKey::Throttle, down), Some(now));
    }

    /// F12: the next picture presented is read back (written by [`App::screenshot_done`]).
    fn screenshot(&mut self) {
        if let Some(s) = self.shown.as_mut() {
            s.surface.request_capture();
            s.window.request_redraw();
            self.screen_redraw = true;
        }
    }

    /// After a draw: a picture read back is written as a PNG on its own thread (the game does not wait for it).
    fn screenshot_done(&mut self) {
        let Some(shot) = self.shown.as_mut().and_then(|s| s.surface.take_capture()) else {
            return;
        };
        let (w, h, rgba) = match shot {
            Ok(v) => v,
            Err(e) => {
                log(&format!("screenshot: failed: {e}"));
                return;
            }
        };
        let dir = engine_ui::exe_dir().join("screenshots");
        let path = dir.join(format!("gtl-{}.png", shot_stamp()));
        let write = move || {
            let done = std::fs::create_dir_all(&dir)
                .map_err(|e| format!("{}: {e}", dir.display()))
                .and_then(|()| engine_ui::shot::save_png_rgba(&path, w, h, &rgba));
            match done {
                Ok(()) => log(&format!("screenshot: {}", path.display())),
                Err(e) => log(&format!("screenshot: failed: {e}")),
            }
        };
        if let Err(e) = std::thread::Builder::new().name("screenshot".into()).spawn(write) {
            log(&format!("screenshot: failed: no thread: {e}"));
        }
    }

    /// A window event while a tool screen is up: Esc goes back (always, even while a text field has the keyboard),
    /// F11 / Alt+Enter toggle fullscreen, F12 takes a screenshot, the rest goes to the tool's egui.
    fn screen_event(&mut self, el: &ActiveEventLoop, event: WindowEvent) {
        if let (Some(h), Some(s)) = (self.tool_host.as_mut(), self.shown.as_ref())
            && h.on_window_event(&s.window, &event).repaint
        {
            self.screen_redraw = true;
        }
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(sz) => {
                self.resize(el, sz.width, sz.height);
                self.screen_redraw = true;
            }
            WindowEvent::RedrawRequested => {
                self.pace.drew(Instant::now());
                if let Err(e) = self.draw() {
                    self.fail(el, e);
                }
                self.screenshot_done();
            }
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed && !event.repeat => {
                let PhysicalKey::Code(code) = event.physical_key else {
                    return;
                };
                if code == KeyCode::Escape {
                    self.command(GameCommand::ScreenBack);
                } else if code == KeyCode::F11 || (code == KeyCode::Enter && self.mods.alt_key()) {
                    self.toggle_fullscreen();
                } else if code == KeyCode::F12 {
                    self.screenshot();
                }
            }
            _ => {}
        }
    }
}

/// What Options says about the graphics: the API, the card, the APIs `left` out. (Kept for good: once a start.)
pub(crate) fn drawn_on(i: &DeviceInfo, left: &[Backend]) -> DrawnOn {
    let api = [Backend::Dx12, Backend::Vulkan, Backend::Metal, Backend::Gl];
    let api = api.into_iter().find(|b| format!("{b:?}") == i.backend).map_or("-", Backend::name);
    let mut about = format!("{}.", i.name.trim_end_matches('.'));
    if !left.is_empty() {
        let names: Vec<&str> = left.iter().map(|b| b.name()).collect();
        about.push_str(&format!(" Left out, stopped the game: {}.", names.join(", ")));
    }
    DrawnOn { api, about: about.leak() }
}

/// Pictures are drawn at `q` from now on, and the Options page says so.
fn set_quality(r: &mut WgpuRenderer, f: &mut Front, q: Quality) {
    if f.quality != Some(q) {
        log(&format!("quality: drawing at {}", q.name()));
    }
    r.set_quality(q);
    f.quality = Some(q);
}

/// The card, the driver and the API in use, for the quality note.
fn card_of(i: &DeviceInfo) -> String {
    format!("{}; {}; {}; {}", i.backend, i.name, i.driver, graphics::cards())
}

/// The levels timed at `size`, the Loading page on the window meanwhile. The error: why it could not be done.
fn measure(r: &mut WgpuRenderer, ws: &mut WindowSurface, f: &mut Front, size: (u32, u32)) -> Result<Measured, String> {
    let (w, h) = ws.size();
    if let Some(img) = r.begin_window(ws).map_err(|e| e.to_string())? {
        let quads = f.loading_page(r, &View::fit(f.layout.design, w, h))?;
        let ov = Overlay { scale: 1, origin: [0, 0], quads: &quads };
        let c = f.layout.clear.map(|c| f32::from(c) / 255.0);
        r.present_window_overlay(ws, img, [c[0], c[1], c[2], 1.0], &ov).map_err(|e| e.to_string())?;
    }
    r.measure(size.0, size.1, quality::ENOUGH_MS).map_err(|e| e.to_string())
}

fn set_fullscreen(w: &Window, on: bool) {
    if w.fullscreen().is_some() != on {
        w.set_fullscreen(on.then_some(Fullscreen::Borderless(None)));
    }
}

/// `YYYYMMDD-HHMMSS-mmm` of now, local time (Windows' `GetLocalTime`).
#[cfg(windows)]
fn shot_stamp() -> String {
    #[repr(C)]
    #[derive(Default)]
    struct SystemTime {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        ms: u16,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetLocalTime(t: *mut SystemTime);
    }
    let mut t = SystemTime::default();
    // SAFETY: GetLocalTime only fills in the SYSTEMTIME it is given.
    unsafe { GetLocalTime(&mut t) };
    format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}-{:03}",
        t.year, t.month, t.day, t.hour, t.minute, t.second, t.ms
    )
}

/// `YYYYMMDD-HHMMSS-mmm` of now, UTC (off Windows: no time zone library here).
#[cfg(not(windows))]
fn shot_stamp() -> String {
    let now = || {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
    };
    let before = now();
    let stamp = game::record::stamp();
    // the milliseconds of the same second (0 if the second turned while the stamp was made)
    let ms = if now().as_secs() == before.as_secs() {
        before.subsec_millis()
    } else {
        0
    };
    format!("{stamp}-{ms:03}")
}

/// The window's whole run; true: it ended to start again ([`App::installed_news`]).
pub(crate) fn run(
    files: MenuFiles,
    session: Session,
    record: Option<PathBuf>,
    args: Vec<String>,
    display: Display,
    playstation: bool,
) -> Res<bool> {
    crate::machine::start();
    let el = EventLoop::new().map_err(|e| format!("event loop: {e}"))?;
    el.set_control_flow(ControlFlow::Poll);
    let proxy = el.create_proxy();
    let sound = if display.sound {
        crate::sound::Sound::open(&display, &session.roots)
    } else {
        log("sound: off (game.cfg)");
        None
    };
    let sound_roots = session.roots.clone();
    let songs = crate::songs::SongList::start(sound_roots.clone(), crate::songs::folder(&args));
    let mut app = App {
        sound_roots,
        files,
        record,
        args,
        session: Some(session),
        shown: None,
        pads: Some(PadFeed::start(playstation, log)),
        playstation,
        library: None,
        again_at: None,
        again: false,
        pending: TickInput::default(),
        proxy: Some(proxy),
        quit: false,
        leave: None,
        careers: Default::default(),
        layout: None,
        layout_text: "".into(),
        pointer: None,
        mods: ModifiersState::empty(),
        error: None,
        tool_host: None,
        screen_redraw: false,
        screen_due: None,
        frame_log: FrameLog::from_env(),
        race_shown: false,
        display,
        pace: Default::default(),
        pace_told: false,
        pace_due: false,
        hz: None,
        full_told: None,
        keys: Default::default(),
        drawn_tick: None,
        hitch: game::hitch::Hitch::new(None, !display.interp),
        parts: Default::default(),
        clock: LoopClock::default(),
        tick_done: None,
        presented_tick: None,
        probe: Probe::from_env(),
        close_at: std::env::var("GTL_WINDOW_SECONDS")
            .ok()
            .and_then(|v| v.trim().parse::<f64>().ok())
            .filter(|s| *s > 0.0)
            .map(|s| Instant::now() + Duration::from_secs_f64(s)),
        sound,
        songs,
        tries: None,
        quality: None,
        behind: false,
        covered: false,
    };
    if let Some(d) = engine_ui::cfg::flag(&app.args, "--drive") {
        let words: Vec<&str> = d.split(':').collect();
        if words.get(1) == Some(&"current") {
            // `--drive COURSE:current`: the garage's current car (GARAGE)
            app.pending.command(GameCommand::DriveCurrent(words[0].to_string()));
        } else {
            let req = match engine_ui::cfg::flag(&app.args, "--garage") {
                Some(g) => game::garage::drive_request(words[0], std::path::Path::new(&g))?,
                None => game::DriveRequest::parse(&words)?,
            };
            app.pending.command(GameCommand::Drive(Box::new(req)));
        }
    }
    el.run_app(&mut app).map_err(|e| format!("event loop: {e}"))?;
    match app.error {
        Some(e) => Err(e),
        None => Ok(app.again),
    }
}

/// A setting changed in the game (the pause menu's Settings) goes to `game.cfg` next to the executable, the file the
/// game reads its settings from at the start (its line replaced, or added). Window sessions only: replays and
/// headless runs never write it. HITCHLOG: the file's read and rewrite run on the writer thread (the tick that changed
/// the setting does not wait for the disk), in order with the log lines.
struct SaveSettings;

impl engine_core::Observer<game::GameEvent> for SaveSettings {
    fn observe(&mut self, e: &game::GameEvent) {
        if *e == game::GameEvent::GraphicsAgain {
            engine_storage::writer::run(game::files::CFG, || {
                match graphics::forget(&crate::logs().join(graphics::FILE)) {
                    Ok(()) => log("graphics: all APIs are tried again at the next start"),
                    Err(e) => log(&format!("graphics: {e}")),
                }
                match quality::forget(&crate::logs().join(quality::FILE)) {
                    Ok(()) => log("quality: measured again at the next start"),
                    Err(e) => log(&format!("quality: {e}")),
                }
            });
        }
        if let game::GameEvent::Setting(k, v) = e {
            let (k, v) = (k.clone(), v.clone());
            engine_storage::writer::run(game::files::CFG, move || {
                let path = engine_ui::exe_dir().join("game.cfg");
                // (a level written from here on is one of two that stand apart)
                let (own, yes) = crate::songs::OWN;
                if matches!(&*k, "volume" | "music-volume")
                    && let Err(e) = menu::files::set_cfg(&path, own, yes)
                {
                    log(&format!("game.cfg: {own} = {yes} not written: {e}"));
                }
                match menu::files::set_cfg(&path, &k, &v) {
                    Ok(()) => log(&format!("game.cfg: {k} = {v}")),
                    Err(e) => log(&format!("game.cfg: {k} = {v} not written: {e}")),
                }
            });
        }
    }
}
