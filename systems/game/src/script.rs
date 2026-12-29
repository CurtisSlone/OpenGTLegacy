//! The headless run: a script of inputs on a simulated display, the game on its 30 Hz tick, shots drawn offscreen to
//! PNGs, and the state dump. The script format:
//!
//! ```text
//! wait SECONDS              advance the display (frame by frame, at the display rate; default 60 Hz)
//! key up|down|left|right|enter|space|escape|backspace|q|e|page_up|page_down|tab|f
//! type TEXT                 TEXT typed on the keyboard (a career's name while it is changed)
//! erase N                   Backspace N times, in the same place
//! pad a|b|x|y|lb|rb|start|up|down|left|right|next|previous [SECONDS]   a controller button held SECONDS
//!                           (default 0.1; next, previous: Select with R1 or L1)
//! stick X Y SECONDS         the left stick held at raw X, Y for SECONDS, then released
//! connect N                 controller slot N appears (the note)
//! move X Y                  the mouse to design point X, Y
//! click | rclick            a mouse button
//! wheel LINES               the wheel (negative: toward the player, next page)
//! shot NAME                 draw the picture to OUT_DIR/NAME.png
//! bench FRAMES              draw FRAMES display frames (the clock moves), read back once, print the time per frame
//! hitch FRAMES              as bench, each frame timed (ticks, picture) with its work counted:
//!                           OUT_DIR/hitch-frames-TICK.txt, one row a frame; the log, the spikes
//! screen STEP               a step for the open screen (a tool's own script words; Dealerships: `dealer ID`, `car ID`)
//! frames N                  N tool screen frames
//! drive [COURSE|-] [DEMO]   a free drive: GT2 course COURSE with license demo DEMO's car (0..59)
//! drive COURSE|- garage SAVE a free drive with the current garage car of a GT2 save (.gt2s or .mcd; G2b, read only)
//! drive COURSE|- car ID     a free drive with any title's car by content ID on any title's course (as Arcade)
//! drive ... split LAPS RIVALS LEVEL 0 SEED with - car ID [with ...]   a split screen race (G6b): one `with` for each
//!                           further player (the 0: the catch-up of old recordings)
//! arcade lobby STEP         split screen's lobby (opened by `arcade mode split`): car P ID, laps N, rivals N,
//!                           level WORD, ready P, go
//! arcade STEP               Arcade Mode's race card (ARCADE2): car ID, course ID, mode WORD, laps N,
//!                           open course|car, tab WORD, sort WORD, search TEXT, view grid|list, close, start (a
//!                           Single Race: its grid with the rivals), go, last
//!                           ghost off|best (GHOST: the Ghost chip's setting; works without the card open)
//! drive COURSE|- current    a free drive with the garage's current car (GARAGE)
//! garage STEP               a Garage page step: car ID, current ID, sort WORD, maker ID|all, title T|all, import K,
//!                           sell ID
//! garage part STEP          GT2's parts shop on the current car: list, buy KIND STAGE [only] [body N],
//!                           fit KIND STAGE, stock KIND (kinds and stages: garage/shop.rs)
//! garage buy-used ROW       buys the car at ROW (from 1) of the career day's used-car lot
//! garage buy ID [PAINT]     buys a car at a dealer's price (PAINT: its paint's number from 1; C2); garage get-in: the
//!                           newest car becomes the current car
//! expect credits N | cars N | current ID|- | last ID VALUE DAY   checks the career (else the script fails; C2)
//! autopilot on|off          the classic AI drives the players' cars (a race driven to its end; G6)
//! results [SECONDS]         waits until the race's results (at most SECONDS, default 900), Enter pressed after the
//!                           finish as GT2 waits for it
//! drive-key KEY down|up     a drive key of player 1 (throttle, brake, left, right, shift-up, shift-down, handbrake,
//!                           reverse, hud, view, look-back), past the keyboard
//! key-down ID, key-up ID    a key of the keyboard by winit's name (KeyW, Numpad8, ArrowUp): what it does is what the
//!                           players' keys and the menus make of it, as in the window
//! slot N                    the controller in slot N (1 to 4; 1 at first) is the one the pad lines after this are for
//! unplug                    that controller is gone (any pad line brings it back)
//! padset SPEC               it is held as SPEC (padstate's words; `-`: at rest) until the next pad line; no time passes
//! fullscreen on|off         the window said it fills the screen, or not
//! tube on|off               the pictures as they are drawn for the screen CRT (on by itself where the CRT runs)
//! library done [SECONDS]    waits (this computer's time) until the Library page's installer has nothing to do (default
//!                           3600), `library at TITLE N`: until it is at title gt1..gt4 with N files written, `library
//!                           expect TITLE STATE`: missing, installed, old or failed, else it fails, `library chosen
//!                           TITLE FILE|none`: the file on its row, `library mods TITLE TAG...`: its installed mods
//! expect cue NAME|none      the last menu sound since the line before of this kind (refuse, confirm, back, start,
//!                           cursor, scroll), else the script fails; `?`: the log says which it was
//! padstate SPEC SECONDS     the pad held as SPEC for SECONDS, then released: comma-separated buttons (a, b, x, y,
//!                           lb, rb, start, up, down, left, right, back, l3, r3) and values (lx=N, ly=N, lt=N,
//!                           rt=N, rx=N, ry=N)
//! ```
//!
//! How the display and the tick meet: each display frame hands its time to the pacer; the ticks it makes due run
//! when the frame is finished, which is just before the next frame, a draw or a step that needs the state. Input
//! lines go to the next tick to run, so an input written right after a `wait` acts at that moment's tick. A tool screen step that needs a pending input acted on (a screen to open) first lets the display run
//! until that tick has run (at most one tick later).
//!
//! The pad is the script's device: the states it took frame by frame since the last tick go to the next tick in order,
//! so a press shorter than a tick, or a release and press between two ticks, still reaches the game.

use std::path::PathBuf;

use engine_controller::PadSnapshot;
use engine_core::{Observer, Pacer, Span};
use engine_render::{Frame, Overlay, Renderer, TargetId, WgpuRenderer};
use engine_ui::Host;
use input::{MenuAction, MenuKey, PointerButton, Source, key_action};
use menu::draw::View;

use crate::pad::players::KeyDesk;
use crate::record::{Recorder, state_dump, state_hash};
use crate::snapshot::{Shots, Snapshot};
use crate::{Front, Game, GameCommand, GameEvent, GameState, InputItem, PadRead, TickInput};

pub type Res<T> = Result<T, String>;

/// The script the PNG check uses when none is given.
pub const DEFAULT_SCRIPT: &str = "\
# GT Mode at rest
wait 0.5
shot 01-gt-mode
# Go Race on the controller (a quick tap), caught mid-slide
connect 0
pad a 0.02
wait 0.03
shot 02-mid-slide
wait 0.6
shot 03-leagues
# down to the Legacy Races with the keyboard
key down
key down
key down
key down
key down
key enter
wait 0.6
shot 04-legacy-races
# back twice
pad b
wait 0.6
pad b
wait 0.6
# the mouse over Buy Cars
move 1140 300
wait 0.1
shot 05-hover
# click it: its page
click
wait 0.6
shot 06-buy-cars
key escape
wait 0.6
# the stick to GT Auto
stick 30000 0 0.1
wait 0.5
shot 07-gt-auto
";

/// The longest wait for the save folder's writes.
const WRITES: std::time::Duration = std::time::Duration::from_secs(60);

/// A run's settings.
#[derive(Clone, Debug)]
pub struct Options {
    /// The simulated display's rate, frames a second.
    pub display_hz: u64,
    pub size: (u32, u32),
    /// Where shots and the dump go.
    pub out: PathBuf,
}

/// The pad as the script holds it: its states seen frame by frame, handed to the next tick.
#[derive(Clone, Debug, Default)]
struct Latch {
    /// The script's pad (None: no controller).
    now: Option<PadSnapshot>,
    /// The states seen since the last tick (a change appends).
    seen: Vec<PadSnapshot>,
    /// The last state handed to a tick.
    given: Option<PadSnapshot>,
    /// The state at the last frame (a script line may have changed `now` since; that change is the next frame's).
    frame: Option<PadSnapshot>,
}

impl Latch {
    /// The frame's state seen: appended when it changed (from the last one seen, or the last one handed over).
    fn see(&mut self) {
        self.frame = self.now;
        if let Some(s) = self.now
            && self.seen.last().or(self.given.as_ref()) != Some(&s)
        {
            self.seen.push(s);
        }
    }

    fn sample(&mut self) -> PadRead {
        let mut v = std::mem::take(&mut self.seen);
        if v.is_empty()
            && let Some(s) = self.frame
        {
            v.push(s);
        }
        self.given = v.last().copied();
        if v.is_empty() {
            PadRead::Empty
        } else {
            PadRead::States(v)
        }
    }
}

/// The game's events to the log, and a running list of the state's hashes, tick by tick.
struct Trace {
    log: fn(&str),
}

/// Whether the Saves page asked for something in a tick, or a page for the memory cards.
struct Asked(bool);

impl Observer<GameEvent> for Asked {
    fn observe(&mut self, e: &GameEvent) {
        self.0 |= matches!(e, GameEvent::Career(_) | GameEvent::Cards);
    }
}

impl Observer<GameEvent> for Trace {
    fn observe(&mut self, e: &GameEvent) {
        match e {
            GameEvent::Said(s) => (self.log)(s),
            GameEvent::Cards => {}
            other => (self.log)(&format!("{other:?}")),
        }
    }
}

/// The drawing side of a run with a renderer.
pub struct Gfx {
    pub r: WgpuRenderer,
    pub front: Front,
    host: Option<Host>,
    target: TargetId,
    view: View,
    events: Vec<egui::Event>,
    pointer: egui::Pos2,
    /// Drawn for the screen CRT also where it does not run (script `tube on`).
    tube: bool,
}

impl Gfx {
    /// TOOLTEXT: as the window, a tool screen's pixels per point: its UI scaled to the tube's lines while the
    /// screen CRT runs, 1 without it.
    fn tool_ppp(&self) -> f32 {
        if self.r.screen_crt_active() {
            engine_ui::tube_pixels_per_point(self.view.size[1] as u32, crate::tube::SCREEN_LINES)
        } else {
            1.0
        }
    }

    /// A software (or `GTL_RENDER_*`) renderer with a target of `size`, and the front on it.
    pub fn new(
        files: &menu::MenuFiles,
        screens: screens::Screens,
        size: (u32, u32),
        log: fn(&str),
    ) -> Res<(Gfx, menu::Layout)> {
        let loaded = menu::load(files)?;
        let mut r =
            WgpuRenderer::new(&draw::gpu::from_env().map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        let info = r.info();
        log(&format!("adapter {} (software {})", info.name, info.software));
        let (mut front, layout) = Front::new(&mut r, loaded, files.text, screens)?;
        // every picture as before: the first race picture waits for its worker
        front.wait_loads = true;
        let view = View::fit(layout.design, size.0, size.1);
        let target = r.create_target(size.0, size.1).map_err(|e| e.to_string())?;
        // CRTALL: the shots as the window shows them, through the screen CRT (a software adapter has none)
        r.set_screen_crt(Some(crate::tube::SCREEN_LINES));
        Ok((
            Gfx {
                r,
                front,
                host: None,
                target,
                view,
                events: Vec::new(),
                pointer: egui::Pos2::ZERO,
                tube: false,
            },
            layout,
        ))
    }
}

/// Makes the recording of a session that goes on from another ([`Run::recorders`]).
pub type Recorders = Box<dyn Fn(&crate::Session) -> Res<Recorder>>;

/// Music mixed for nobody: one tick of it, and the song that plays after it.
pub type Unheard = Box<dyn FnMut(&Snapshot) -> Option<audio::music::Now>>;

/// A headless run: the game, the simulated display, and (with a renderer) the drawing.
pub struct Run {
    pub game: Game,
    pub gfx: Option<Gfx>,
    pacer: Pacer,
    hz: u64,
    /// Display frames so far.
    pub frames: u64,
    /// The last frame's ticks have not run yet.
    open: bool,
    /// Input for the next tick.
    pending: TickInput,
    pads: [Latch; 4],
    /// The slot the script's pad lines are for.
    slot: usize,
    /// The keyboard's keys, as the window keeps them.
    desk: KeyDesk,
    /// How many menu sounds the last `expect cue` saw.
    cues: u32,
    /// The number of input items queued before the pad changed since the last tick.
    pad_after: Option<usize>,
    /// The open frame's display work was done.
    turned: bool,
    /// The state's hash after every tick.
    pub hashes: Vec<u64>,
    /// Commands the draw side handed back, for the next tick.
    back: Vec<GameCommand>,
    log: fn(&str),
    out: PathBuf,
    size: (u32, u32),
    /// The session's recording (the script's ticks, as the window records them).
    pub recorder: Option<Recorder>,
    /// The next one, when another career goes on (each career has its own recording).
    pub recorders: Option<Recorders>,
    /// The menu's layout as the game starts with it.
    layout: menu::Layout,
    /// What the Saves page's work on the files gives the next tick.
    done: crate::garage::careers::Done,
    health: crate::garage::SaveHealth,
    /// Who else hears the game's events (the Library page's service).
    pub also: Vec<Box<dyn Observer<GameEvent>>>,
    /// The run's music: which song plays after a tick, for the drawing.
    pub music: Option<Unheard>,
    /// The last two draw snapshots (the drawing reads only these).
    pub shots: Shots,
    /// A recording's inputs by tick ([`Run::replay_shots`]): every tick takes its recorded input instead of the
    /// script's, and the draw side's commands are dropped (the recording has them).
    replay: Option<std::collections::BTreeMap<u64, TickInput>>,
}

impl Run {
    pub fn new(game: Game, gfx: Option<Gfx>, o: &Options, log: fn(&str)) -> Run {
        Run {
            shots: Shots::new(game.snapshot().clone()),
            layout: game.menu.layout.clone(),
            recorders: None,
            done: Default::default(),
            health: gfx.as_ref().map(|g| g.front.saves.clone()).unwrap_or_default(),
            pacer: Pacer::new(game.clock.rate()),
            game,
            gfx,
            hz: o.display_hz.max(1),
            frames: 0,
            open: false,
            pending: TickInput::default(),
            pads: Default::default(),
            slot: 0,
            desk: KeyDesk::default(),
            cues: 0,
            turned: false,
            pad_after: None,
            hashes: Vec::new(),
            back: Vec::new(),
            log,
            out: o.out.clone(),
            size: o.size,
            recorder: None,
            also: Vec::new(),
            music: None,
            replay: None,
        }
    }

    /// The display's time, seconds.
    pub fn display_seconds(&self) -> f64 {
        self.frames as f64 / self.hz as f64
    }

    /// The draw time: the last tick's time plus the fraction toward the next.
    fn draw_time(&self) -> f64 {
        self.shots.cur.draw_seconds(self.pacer.alpha())
    }

    /// How far the display is past the last tick run, 0..1 of a tick.
    pub fn alpha(&self) -> f64 {
        self.pacer.alpha()
    }

    /// A command for the next tick.
    pub fn command(&mut self, c: GameCommand) {
        self.pending.command(c);
    }

    /// Runs the ticks due (each with the input gathered for it), then the frame's display work.
    fn finish(&mut self) -> Res<()> {
        if !self.open {
            return Ok(());
        }
        self.open = false;
        while self.pacer.take() {
            if let Some(rec) = self.replay.as_ref() {
                let input = rec.get(&(self.game.clock.tick() + 1)).cloned().unwrap_or_default();
                let mut trace = Trace { log: self.log };
                self.game.tick(input, &mut [&mut trace]);
                self.hashes.push(state_hash(&self.game));
                self.shots.push(self.game.snapshot().clone());
                self.sync_screens()?;
                self.back.clear();
        self.done.drop_all();
                continue;
            }
            let mut input = std::mem::take(&mut self.pending);
            input.pads_after = self.pad_after.take().unwrap_or(0);
            for c in self.back.drain(..) {
                input.command(c);
            }
            for i in 0..4 {
                if self.game.pad_due(i) {
                    // no controller in the script: slot 0 is not read, so one that connects is
                    // seen at the next tick, not after the empty slot's one-second wait
                    let l = &mut self.pads[i];
                    input.pads[i] = match i {
                        0 if l.frame.is_none() && l.given.is_none() => PadRead::NotRead,
                        _ => l.sample(),
                    };
                }
            }
            if let Some(r) = self.recorder.as_mut() {
                r.input(&self.game, &input);
            }
            let mut trace = Trace { log: self.log };
            // GARAGE: the autosaves into the run's save folder, when it has one (`--saves DIR`)
            let (mut writer, mut desk) = match self.game.session.keepers(&self.health, &self.done, self.log) {
                Some((w, d)) => (Some(w), d),
                None => (None, None),
            };
            let mut cards = self.game.session.card_desk(&self.done, self.log);
            let mut hear: Vec<&mut dyn Observer<GameEvent>> = vec![&mut trace];
            if let Some(w) = writer.as_mut() {
                hear.push(w);
            }
            let mut ask = Asked(false);
            if let Some(d) = desk.as_mut() {
                hear.push(d);
            }
            if let Some(d) = cards.as_mut() {
                hear.push(d);
            }
            hear.push(&mut ask);
            for o in &mut self.also {
                hear.push(o.as_mut());
            }
            self.game.tick(input, &mut hear);
            if let Some(r) = self.recorder.as_mut() {
                r.after(&self.game);
            }
            self.hashes.push(state_hash(&self.game));
            self.shots.push(self.game.snapshot().clone());
            if let (Some(m), Some(g)) = (&mut self.music, &mut self.gfx) {
                g.front.playing = m(&self.shots.cur);
            }
            self.sync_screens()?;
            if ask.0 {
                // (the window gets it when it is done; here the next tick has it)
                engine_storage::writer::flush(WRITES);
                self.back.extend(self.done.take());
            }
            if let Some(l) = self.game.leaving() {
                self.other_career(*l)?;
            }
        }
        self.turn();
        Ok(())
    }

    /// The game ended for another career: a new game over its session, with a recording of its own, as in the window.
    fn other_career(&mut self, l: crate::garage::careers::Leave) -> Res<()> {
        if let Some(mut r) = self.recorder.take() {
            r.end()?;
        }
        self.health.race_again();
        let saved = engine_storage::writer::flush(WRITES) && !self.health.failing();
        let (session, first) = l.begin(saved, None, self.log);
        let mut next = TickInput::default();
        if let Some(n) = &session.notice {
            next.command(GameCommand::Note(n.clone(), 20.0));
        }
        if let Some(c) = first {
            next.command(c);
        }
        if let Some(make) = &self.recorders {
            let r = make(&session)?;
            (self.log)(&format!("recording to {}", r.path().display()));
            self.recorder = Some(r);
        }
        self.game = Game::new(session, self.layout.clone());
        self.shots = Shots::new(self.game.snapshot().clone());
        self.pending = next;
        self.pad_after = None;
        self.back.clear();
        self.desk = KeyDesk::default();
        self.cues = 0;
        for p in &mut self.pads {
            (p.seen, p.given) = (Vec::new(), None);
        }
        Ok(())
    }

    /// The frame's display work (the turntables turn to the draw time), once a frame.
    fn turn(&mut self) {
        if self.turned {
            return;
        }
        self.turned = true;
        let t = self.draw_time();
        if let Some(g) = self.gfx.as_mut() {
            g.front.turn(&self.shots.cur, t);
        }
    }

    /// Whether the open frame's ticks can wait past a picture: no input for them, the pad at rest, no race and no
    /// loading (both move without input). Such a tick changes nothing on screen, and input written after the picture still
    /// reaches it (the picture and the input after it are at the same moment).
    fn idle_frame(&self) -> bool {
        !matches!(self.game.state, GameState::Race(_) | GameState::Loading(_))
            && self.pending.items.is_empty()
            && self.back.is_empty()
            && self.pads.iter().all(|l| {
                l.frame.iter().chain(&l.seen).all(|p| *p == PadSnapshot::default())
                    && l.frame.is_some() == l.given.is_some()
            })
    }

    /// A `library` line: the service's work waited for in this computer's time, the display standing still.
    fn library(&mut self, words: &[&str], line: &str) -> Res<()> {
        use crate::library::{Doing, Is, TITLES};
        let status = self.gfx.as_ref().ok_or("script: library needs the drawing")?.front.library.clone();
        let title = |w: Option<&&str>| {
            let at = w.and_then(|w| TITLES.iter().position(|t| t.0 == *w));
            at.ok_or(format!("script: {line}: a title is gt1, gt2, gt3 or gt4"))
        };
        let wait = |secs: u64, done: &dyn Fn(&crate::library::State) -> bool| -> Res<()> {
            let t = std::time::Instant::now();
            // (what was asked for just now reaches the service's thread first)
            std::thread::sleep(std::time::Duration::from_millis(200));
            while !done(&status.get()) {
                if t.elapsed().as_secs() >= secs {
                    return Err(format!("script: {line}: not after {secs} s: {:?}", status.get()));
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Ok(())
        };
        match words.get(1).copied() {
            Some("done") => {
                wait(words.get(2).and_then(|s| s.parse().ok()).unwrap_or(3600), &|s| s.doing == Doing::Nothing)?;
            }
            Some("at") => {
                let t = title(words.get(2))?;
                let n: u32 = num(words.get(3), line)?;
                wait(3600, &|s| matches!(s.doing, Doing::Installing { at: Some(a), files } if a == t && files >= n))?;
            }
            Some("expect") => {
                let t = &status.get().titles[title(words.get(2))?];
                let is = match t.is {
                    _ if t.failed.is_some() => "failed",
                    Is::Missing => "missing",
                    Is::Installed(_) => "installed",
                    Is::Old => "old",
                };
                if words.get(3) != Some(&is) {
                    return Err(format!("script: {line}: it is {is}"));
                }
            }
            // `library chosen gt2 FILE` (or `none`): the file on its row
            Some("chosen") => {
                let t = title(words.get(2))?;
                let want = words.get(3).map(|w| w.to_string()).filter(|w| w != "none");
                wait(5, &|s| s.titles[t].pick == want)?;
            }
            // `library mods gt4 specii ...`: the mods installed in a title, by tag (none: `library mods gt4`)
            Some("mods") => {
                let t = title(words.get(2))?;
                let want = words.get(3..).unwrap_or_default();
                wait(5, &|s| s.mods.installed.iter().filter(|m| m.title == t).map(|m| m.tag.as_str()).eq(want.iter().copied()))?;
            }
            // `library modfile MODS/gt2-nr34n` (or `none`): the file or folder on the Mod file row
            Some("modfile") => {
                let want = words.get(2).map(|w| w.to_string()).filter(|w| w != "none");
                wait(5, &|s| s.mods.pick.as_ref().map(|p| p.file.clone()) == want)?;
            }
            // `library said export|check|share|export-track TEXT`: what the Export car, Check mod, Share mod or Export
            // track row says has TEXT in it
            Some("said") => {
                let k = match words.get(2).copied() {
                    Some("export") => 0,
                    Some("check") => 1,
                    Some("share") => 2,
                    Some("export-track") => 3,
                    _ => return Err(format!("script: {line}: library said export|check|share|export-track TEXT")),
                };
                let want = words.get(3..).unwrap_or_default().join(" ");
                wait(60, &|s| s.mods.more[k].as_ref().is_some_and(|t| t.contains(&want)))?;
            }
            _ => return Err("script: library done|at|expect|chosen|mods|modfile|said".into()),
        }
        (self.log)(&format!("script: {line}: {:?}", status.get()));
        Ok(())
    }

    /// Before a picture: the frame finished, unless its ticks can wait ([`Run::idle_frame`]); then only the
    /// frame's display work is done.
    fn ready_to_draw(&mut self) -> Res<()> {
        if self.open && self.idle_frame() {
            self.turn();
            Ok(())
        } else {
            self.finish()
        }
    }

    /// One display frame: the previous one finished, the time moves, the pad is seen.
    fn step(&mut self) -> Res<()> {
        self.finish()?;
        self.frames += 1;
        self.pacer.add(Span::frame(self.hz));
        let before = self.pads.iter().all(|l| l.seen.is_empty());
        self.pads.iter_mut().for_each(Latch::see);
        if before && self.pads.iter().any(|l| !l.seen.is_empty()) && self.pad_after.is_none() {
            // the pad changed: the input written before this goes before the pad's actions
            self.pad_after = Some(self.pending.items.len());
        }
        self.open = true;
        self.turned = false;
        Ok(())
    }

    fn wait(&mut self, s: f64) -> Res<()> {
        let n = (s * self.hz as f64).round().max(0.0) as u64;
        for _ in 0..n {
            self.step()?;
        }
        Ok(())
    }

    /// The pad held as `s` for `secs`, then released (one frame).
    fn hold(&mut self, s: PadSnapshot, secs: f64) -> Res<()> {
        self.pads[self.slot].now = Some(s);
        self.wait(secs.max(1.0 / self.hz as f64))?;
        self.pads[self.slot].now = Some(PadSnapshot::default());
        self.step()
    }

    /// Runs the display until no input waits for a tick (a step that needs its effect, such as a screen to open).
    fn settle(&mut self) -> Res<()> {
        self.finish()?;
        let mut guard = 0;
        while !self.pending.items.is_empty() || !self.back.is_empty() {
            self.step()?;
            self.finish()?;
            guard += 1;
            if guard > 10 * self.hz {
                return Err("script: input not taken by the game".into());
            }
        }
        Ok(())
    }

    fn on_screen(&self) -> bool {
        matches!(self.game.state, GameState::Screen(_))
    }

    /// The tool screens follow the game's state; a newly shown one gets two frames (its panels get their sizes).
    fn sync_screens(&mut self) -> Res<()> {
        let Some(g) = self.gfx.as_mut() else {
            return Ok(());
        };
        let (shown, cmds) = g.front.sync(&self.shots.cur, self.log);
        self.back.extend(cmds);
        if let Some(k) = shown {
            if g.host.is_none() {
                g.host = Some(Host::lent(g.r.resource_mark()));
            }
            for _ in 0..2 {
                self.screen_frame()?;
            }
            (self.log)(&format!("screen {} open", k.title()));
        }
        Ok(())
    }

    /// One tool screen frame (with the queued egui events) into the target, the menu's top bar over it.
    fn screen_frame(&mut self) -> Res<usize> {
        let g = self.gfx.as_mut().ok_or("no renderer")?;
        let view = g.view;
        let bar_px = g.front.bar_px(&view);
        let ppp = g.tool_ppp();
        let (Some(h), Some((kind, tool))) = (g.host.as_mut(), g.front.screens.tool()) else {
            return Err("no tool screen is open".into());
        };
        let size = (view.size[0] as u32, view.size[1] as u32);
        let input = h.offscreen_input(size, ppp, std::mem::take(&mut g.events));
        let mut back = false;
        let p = h.frame(&mut g.r, input, |ui, gfx| {
            back = screens::host::screen_ui(ui, gfx, kind, tool, bar_px).back
        })?;
        let generation = h.generation();
        g.front.tool_cleared(generation);
        g.front.set_tube(g.tube || g.r.screen_crt_active());
        let quads = g.front.top_bar(&mut g.r, &view)?;
        engine_ui::paint_target(&mut g.r, g.target, engine_ui::CLEAR, &p.meshes)?;
        let ov = Overlay {
            scale: 1,
            origin: [0, 0],
            quads: &quads,
        };
        g.r.render_overlay(g.target, &ov).map_err(|e| e.to_string())?;
        g.r.set_screen_crt(Some(crate::tube::SCREEN_LINES));
        g.r.crt_target(g.target).map_err(|e| e.to_string())?;
        if back {
            self.back.push(GameCommand::ScreenBack);
        }
        Ok(p.meshes.len())
    }

    /// The picture (title, menu or Dealerships) into the target; the quads drawn.
    fn picture(&mut self) -> Res<usize> {
        let alpha = self.pacer.alpha();
        let g = self.gfx.as_mut().ok_or("no renderer")?;
        let view = g.view;
        g.front.set_tube(g.tube || g.r.screen_crt_active());
        let quads = g.front.picture(&mut g.r, &self.shots, &view, alpha, None)?;
        for l in g.front.newly_cut() {
            (self.log)(&format!("text cut at the page's side: {l}"));
        }
        clear(&mut g.r, g.target, self.game.menu.layout.clear)?;
        let ov = Overlay {
            scale: 1,
            origin: [0, 0],
            quads: &quads,
        };
        g.r.render_overlay(g.target, &ov).map_err(|e| e.to_string())?;
        let racing = matches!(self.game.state, GameState::Race(_)) && g.front.race.is_some();
        g.r.set_screen_crt(Some(crate::tube::screen_lines(racing)));
        g.r.crt_target(g.target).map_err(|e| e.to_string())?;
        Ok(quads.len())
    }

    fn shot(&mut self, name: &str) -> Res<()> {
        self.ready_to_draw()?;
        let what = if self.on_screen() {
            format!("{} UI meshes", self.screen_frame()?)
        } else {
            let t0 = std::time::Instant::now();
            let n = self.picture()?;
            format!("{n} quads, built in {:.1} ms", t0.elapsed().as_secs_f64() * 1000.0)
        };
        let g = self.gfx.as_mut().ok_or("shot: no renderer")?;
        let px = g.r.read_rgba(g.target).map_err(|e| e.to_string())?;
        let path = self.out.join(format!("{name}.png"));
        engine_ui::shot::save_png_rgba(&path, self.size.0, self.size.1, &px)?;
        (self.log)(&format!(
            "{} (display {:.3} s, tick {}, state {}, page {}{}, scroll {:.0}, {what})",
            path.display(),
            self.display_seconds(),
            self.game.clock.tick(),
            self.game.state.name(),
            self.game.menu.menu.page,
            if self.game.menu.dealers.is_open() {
                if self.game.menu.dealers.is_used() { ", Used Cars" } else { ", Dealerships" }
            } else if self.game.menu.gtauto.is_open() {
                ", GT Auto"
            } else if self.game.menu.events.is_open() {
                ", events"
            } else {
                ""
            },
            self.game.menu.menu.scroll(self.draw_time()),
        ));
        if let Some(line) = self.race_line() {
            (self.log)(&line);
        }
        if let Some(note) = self
            .gfx
            .as_ref()
            .and_then(|g| g.front.race.as_ref())
            .and_then(|d| d.last.as_ref())
        {
            (self.log)(&format!("  car draw: {note}"));
        }
        Ok(())
    }

    /// The race as the last picture drew it: the alpha, blended or not, the car's and the camera's places drawn and
    /// at the two ticks (meters).
    fn race_line(&self) -> Option<String> {
        let f = self.gfx.as_ref()?.front.last_race.as_ref()?;
        let v = f.views[0].as_ref()?;
        let cur = self.shots.cur.race.as_ref()?;
        let prev = self.shots.prev.as_ref().and_then(|p| p.race.as_ref());
        let p3 = |p: [f64; 3]| format!("({:.3}, {:.3}, {:.3})", p[0], p[1], p[2]);
        let car = |r: &crate::snapshot::RaceShot| r.cars.first().map(|c| p3(c.pose.position)).unwrap_or_default();
        let eye = |r: &crate::snapshot::RaceShot| r.views[0].camera.map(|c| p3(c.eye)).unwrap_or_default();
        Some(format!(
            "  race picture: ticks {} and {}, alpha {:.3}, {}{}; car {} | drawn {} | {}; eye {} | drawn {} | {}",
            self.shots.prev.as_ref().map_or(0, |p| p.tick),
            self.shots.cur.tick,
            self.pacer.alpha(),
            if v.blended { "blended" } else { "not blended" },
            if cur.views[0].cut { " (cut)" } else { "" },
            prev.map(car).unwrap_or_default(),
            v.cars.first().map(|c| p3(c.pose.position)).unwrap_or_default(),
            car(cur),
            prev.map(eye).unwrap_or_default(),
            p3(v.camera.eye),
            eye(cur),
        ))
    }

    /// A recording played back on a 30 Hz display with pictures (`game --headless OUT --replay-shots FILE.rec
    /// --at A..B[:STEP]`): one tick per frame with the recorded input, a shot `t<TICK>` after each tick of
    /// `shots`; the hashes compared as `game --replay` does (the first mismatch, if any, returned).
    pub fn replay_shots(
        &mut self,
        rec: &crate::record::Recording,
        shots: &std::collections::BTreeSet<u64>,
    ) -> Res<Option<(u64, u64, u64)>> {
        if self.hz != 30 {
            return Err("replay shots: the display must be 30 Hz (one tick a frame)".into());
        }
        self.replay = Some(rec.inputs.clone());
        self.game.recorded_fields = Some(rec.fields.clone());
        self.game.recorded_styles = Some(rec.styles.clone());
        let want: std::collections::BTreeMap<u64, u64> = rec.hashes.iter().copied().chain(rec.end).collect();
        let last = shots.iter().next_back().copied().unwrap_or(0).min(rec.ticks());
        let mut diverged = None;
        while self.game.clock.tick() < last {
            self.step()?;
            self.finish()?;
            let t = self.game.clock.tick();
            if let (Some(&w), Some(&h)) = (want.get(&t), self.hashes.last())
                && h != w
                && diverged.is_none()
            {
                (self.log)(&format!(
                    "replay shots: DIVERGED at tick {t}: {h:016x}, recorded {w:016x}"
                ));
                diverged = Some((t, h, w));
            }
            if shots.contains(&t) {
                self.shot(&format!("t{t:06}"))?;
            }
        }
        Ok(diverged)
    }

    /// One script line.
    pub fn line(&mut self, line: &str) -> Res<()> {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            return Ok(());
        }
        let words: Vec<&str> = line.split_whitespace().collect();
        match words[0] {
            "wait" => self.wait(num(words.get(1), line)?)?,
            "key" => {
                let k = words.get(1).copied().unwrap_or("");
                if self.on_screen() && k != "escape" {
                    return Err(format!("script: key {k} on a tool screen (escape only)"));
                }
                self.pending.action(key_action(key(k)?), Source::Keyboard);
            }
            "type" | "erase" => {
                // (what the last tick showed says whether text is wanted, as in the window)
                self.settle()?;
                if !self.shots.cur.keys.text {
                    return Err(format!("script: {line}: nothing takes text here"));
                }
                if words[0] == "type" {
                    let text = line.split_once(' ').map_or("", |x| x.1);
                    self.pending.items.extend(text.chars().map(InputItem::Typed));
                } else {
                    let n: usize = num(words.get(1), line)?;
                    self.pending.items.extend((0..n).map(|_| InputItem::Typed(crate::saves::ERASE)));
                }
            }
            "results" => {
                let most = words.get(1).map_or(Ok(900.0), |_| num(words.get(1), line))?;
                let mut left = most;
                while self.game.state != GameState::Results {
                    if left <= 0.0 {
                        return Err(format!("script: no results after {most} s: {:?}", self.game.state));
                    }
                    if self.game.state == GameState::Race(crate::state::RaceStep::Finishing) {
                        self.pending.action(MenuAction::Select, Source::Keyboard);
                    }
                    self.wait(0.5)?;
                    left -= 0.5;
                }
            }
            "autopilot" => {
                // `autopilot on|off`: the classic AI drives player 1's car (a race driven to its end; G6)
                let on = match words.get(1) {
                    Some(&"on") => true,
                    Some(&"off") => false,
                    _ => return Err("script: autopilot on|off".into()),
                };
                self.settle()?;
                let r = self.game.race.as_mut().ok_or("script: autopilot: no race")?;
                r.model.set_autopilot(on);
            }
            "drive" if words.get(2) == Some(&"current") => {
                // `drive COURSE current`: the garage's current car (GARAGE)
                self.pending.command(GameCommand::DriveCurrent(words[1].to_string()));
            }
            "career" => {
                // `career credits N | day N | earn N | spend N | advance N`
                let (_, step) = line.split_once(' ').ok_or("script: career STEP")?;
                self.pending.command(GameCommand::Career(step.to_string()));
            }
            "events" => {
                // `events open HALL | show ID | enter ID`
                let (_, step) = line.split_once(' ').ok_or("script: events STEP")?;
                self.pending.command(GameCommand::Events(step.to_string()));
            }
            "expect" if words.get(1) == Some(&"cue") => {
                // (a key's tick and the one its action is taken in)
                self.settle()?;
                let (n, last) = self.game.cues;
                let heard = match last {
                    Some(c) if n != self.cues => format!("{c:?}").to_lowercase(),
                    _ => "none".into(),
                };
                self.cues = n;
                if words.get(2) == Some(&"?") {
                    (self.log)(&format!("script: {line} heard {heard}"));
                    return Ok(());
                }
                if words.get(2) != Some(&heard.as_str()) {
                    return Err(format!("script: {line}: heard {heard}"));
                }
            }
            "expect" => {
                // the career checked once the input before it has been acted on
                self.settle()?;
                let (_, what) = line.split_once(' ').ok_or("script: expect WHAT")?;
                let said = self.game.garage.expect(what).map_err(|e| format!("script: {e}"))?;
                (self.log)(&said);
            }
            "garage" => {
                let (_, step) = line.split_once(' ').ok_or("script: garage STEP")?;
                self.pending.command(GameCommand::Garage(step.to_string()));
            }
            "drive" => {
                // `drive COURSE garage SAVEFILE`: the save's current car (G2b; read only)
                let req = match words.get(2..) {
                    Some(["garage", save]) => crate::garage::drive_request(words[1], std::path::Path::new(save)),
                    _ => crate::DriveRequest::parse(&words[1..]),
                }
                .map_err(|e| format!("script: {e}"))?;
                self.pending.command(GameCommand::Drive(Box::new(req)));
            }
            "drive-key" => {
                let k = words
                    .get(1)
                    .and_then(|w| crate::DriveKey::parse(w))
                    .ok_or_else(|| format!("script: {line}: a drive key"))?;
                let down = match words.get(2).copied() {
                    Some("down") => true,
                    Some("up") => false,
                    _ => return Err(format!("script: {line}: down or up")),
                };
                self.pending.items.push(crate::InputItem::Key(k, down));
            }
            "key-down" | "key-up" => {
                let id = words.get(1).copied().unwrap_or("");
                if engine_controller::keys::Key::parse(id).is_none() && input::menu_key(id).is_none() {
                    return Err(format!("script: {line}: a key (KeyW, Numpad8, ArrowUp)"));
                }
                // (what the last tick showed, as the window has it)
                self.settle()?;
                let wants = self.shots.cur.keys;
                let items = self.desk.event(&wants, id, words[0] == "key-down", false);
                self.pending.items.extend(items);
            }
            "slot" => {
                let n: usize = num(words.get(1), line)?;
                if !(1..=4).contains(&n) {
                    return Err(format!("script: {line}: 1 to 4"));
                }
                self.slot = n - 1;
            }
            "unplug" => self.pads[self.slot].now = None,
            "padset" => {
                let s = match words.get(1).copied() {
                    Some("-") => PadSnapshot::default(),
                    w => pad_state(w.unwrap_or(""))?,
                };
                self.pads[self.slot].now = Some(s);
            }
            "library" => {
                self.settle()?;
                self.library(&words, line)?;
            }
            "fullscreen" => {
                let on = match words.get(1).copied() {
                    Some("on") => true,
                    Some("off") => false,
                    _ => return Err("script: fullscreen on|off".into()),
                };
                self.pending.command(GameCommand::FullScreen(on));
            }
            "tube" => {
                let on = match words.get(1).copied() {
                    Some("on") => true,
                    Some("off") => false,
                    _ => return Err("script: tube on|off".into()),
                };
                if let Some(g) = self.gfx.as_mut() {
                    g.tube = on;
                }
            }
            "padstate" => {
                let ps = pad_state(words.get(1).copied().unwrap_or(""))?;
                self.hold(ps, num(words.get(2), line)?)?;
            }
            "arcade" => {
                let (_, step) = line.split_once(' ').ok_or("script: arcade STEP")?;
                self.pending.command(GameCommand::Arcade(step.to_string()));
            }
            "screen" if self.game.menu.dealers.is_open() => {
                let (_, step) = line.split_once(' ').ok_or("script: screen STEP")?;
                self.pending.command(GameCommand::Dealers(step.to_string()));
            }
            "screen" => {
                self.settle()?;
                let (_, step) = line.split_once(' ').ok_or("script: screen STEP")?;
                let g = self.gfx.as_mut().ok_or("script: screen: no renderer")?;
                let (_, tool) = g.front.screens.tool().ok_or("script: screen: no tool screen is open")?;
                tool.script(step).map_err(|e| format!("script: {line}: {e}"))?;
                self.screen_frame()?;
            }
            "frames" => {
                self.settle()?;
                let n: u32 = num(words.get(1), line)?;
                for _ in 0..n {
                    self.screen_frame()?;
                }
            }
            "move" if self.on_screen() => {
                let (x, y): (f32, f32) = (num(words.get(1), line)?, num(words.get(2), line)?);
                let g = self.gfx.as_mut().ok_or("no renderer")?;
                // egui's events are in points (the window's pixels over the tool's pixels per point)
                let ppp = g.tool_ppp();
                g.pointer = egui::pos2(
                    (g.view.origin[0] + x * g.view.scale) / ppp,
                    (g.view.origin[1] + y * g.view.scale) / ppp,
                );
                g.events.push(egui::Event::PointerMoved(g.pointer));
                self.screen_frame()?;
            }
            "click" if self.on_screen() => {
                for pressed in [true, false] {
                    let g = self.gfx.as_mut().ok_or("no renderer")?;
                    g.events.push(egui::Event::PointerButton {
                        pos: g.pointer,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    });
                    self.screen_frame()?;
                }
            }
            "connect" => {
                let n: usize = num(words.get(1), line)?;
                let l = self.pads.get_mut(n).ok_or("script: connect 0 to 3")?;
                l.now = Some(PadSnapshot::default());
                self.step()?;
            }
            "pad" => {
                let b = words.get(1).copied().unwrap_or("");
                let secs: f64 = words.get(2).and_then(|x| x.parse().ok()).unwrap_or(0.1);
                let mut ps = PadSnapshot::default();
                match b {
                    "a" => ps.a = true,
                    "b" => ps.b = true,
                    "x" => ps.x = true,
                    "y" => ps.y = true,
                    "lb" => ps.lb = true,
                    "rb" => ps.rb = true,
                    "start" => ps.start = true,
                    "up" => ps.up = true,
                    "down" => ps.down = true,
                    "left" => ps.left = true,
                    "right" => ps.right = true,
                    "next" => (ps.back, ps.rb) = (true, true),
                    "previous" => (ps.back, ps.lb) = (true, true),
                    other => return Err(format!("script: pad {other:?}")),
                }
                self.hold(ps, secs)?;
            }
            "stick" => {
                let ps = PadSnapshot {
                    lx: num(words.get(1), line)?,
                    ly: num(words.get(2), line)?,
                    ..Default::default()
                };
                self.hold(ps, num(words.get(3), line)?)?;
            }
            "move" => {
                let (x, y) = (num(words.get(1), line)?, num(words.get(2), line)?);
                self.pending.action(MenuAction::PointerMove { x, y }, Source::Mouse);
            }
            "click" => self
                .pending
                .action(MenuAction::PointerPress(PointerButton::Primary), Source::Mouse),
            "rclick" => self
                .pending
                .action(MenuAction::PointerPress(PointerButton::Secondary), Source::Mouse),
            // (the button down: "click" again, with GT Auto's slider held until this)
            "release" => self.pending.action(MenuAction::PointerRelease, Source::Mouse),
            "wheel" => {
                let n = num(words.get(1), line)?;
                self.pending.action(MenuAction::PointerWheel(n), Source::Mouse);
            }
            "bench" => {
                let n: u32 = num(words.get(1), line)?;
                let t0 = std::time::Instant::now();
                for _ in 0..n.max(1) {
                    self.step()?;
                    self.finish()?;
                    self.picture()?;
                }
                let g = self.gfx.as_mut().ok_or("bench: no renderer")?;
                g.r.read_rgba(g.target).map_err(|e| e.to_string())?;
                let ms = t0.elapsed().as_secs_f64() * 1000.0 / f64::from(n.max(1));
                (self.log)(&format!(
                    "bench {n} frames on page {}: {ms:.2} ms a frame ({} x {})",
                    self.game.menu.menu.page, self.size.0, self.size.1
                ));
            }
            "hitch" => {
                let n: u32 = num(words.get(1), line)?;
                self.hitch_frames(n.max(1))?;
            }
            "shot" => {
                let name = words.get(1).ok_or("script: shot NAME")?.to_string();
                if self.gfx.is_some() {
                    self.shot(&name)?;
                } else {
                    self.ready_to_draw()?;
                }
            }
            other => return Err(format!("script: unknown command {other:?}")),
        }
        Ok(())
    }

    /// `hitch FRAMES`: frames as `bench`, each timed and its work counted; a row a frame in OUT_DIR/hitch-frames-TICK.txt (TICK: the first frame's),
    /// and in the log the frame times' spread and each frame past twice the median with what it did.
    fn hitch_frames(&mut self, n: u32) -> Res<()> {
        use crate::race_stats::{Counts, RaceStat};
        use engine_render::frame_stats::Stat;
        use std::fmt::Write as _;
        let ms = |d: std::time::Duration| d.as_secs_f64() * 1000.0;
        let mut rows = String::from(
            "# frame tick ticks sim_ms build_ms total_ms pipelines pipe_ms textures meshes materials items shown hidden sun_shadows sun_ms course_ms cars_ms render_ms post_ms submit_ms scope_ms fx_puffs fx_ms fx_step_ms\n",
        );
        let mut frames: Vec<(u64, u32, f64, f64, Counts)> = Vec::new();
        for _ in 0..n {
            let mark = Counts::now();
            let t0 = std::time::Instant::now();
            let tick0 = self.game.clock.tick();
            self.step()?;
            self.finish()?;
            let t1 = std::time::Instant::now();
            self.picture()?;
            let t2 = std::time::Instant::now();
            let d = Counts::now().since(&mark);
            let ticks = (self.game.clock.tick() - tick0) as u32;
            frames.push((self.game.clock.tick(), ticks, ms(t1 - t0), ms(t2 - t1), d));
        }
        let g = self.gfx.as_mut().ok_or("hitch: no renderer")?;
        g.r.read_rgba(g.target).map_err(|e| e.to_string())?;
        let f = |ns: u64| ns as f64 / 1e6;
        for (k, (tick, ticks, sim, build, d)) in frames.iter().enumerate() {
            let _ = writeln!(
                rows,
                "{k} {tick} {ticks} {sim:.3} {build:.3} {:.3} {} {:.3} {} {} {} {} {} {} {} {:.3} {:.3} {:.3} {:.3} {:.3} {:.3} {:.3} {} {:.3} {:.3}",
                sim + build,
                d.get(Stat::PipelineNew),
                f(d.get(Stat::PipelineNs)),
                d.textures().0,
                d.meshes().0,
                d.get(Stat::MaterialNew),
                d.race(RaceStat::RaceItems),
                d.race(RaceStat::ItemsShown),
                d.race(RaceStat::ItemsHidden),
                d.race(RaceStat::SunShadow),
                f(d.race(RaceStat::SunShadowNs)),
                f(d.race(RaceStat::CourseNs)),
                f(d.race(RaceStat::CarsNs)),
                f(d.race(RaceStat::LookNs)),
                f(d.get(Stat::PostNs)),
                f(d.get(Stat::SubmitNs)),
                f(d.get(Stat::ScopeNs)),
                d.race(RaceStat::WheelFx),
                f(d.race(RaceStat::WheelFxNs)),
                f(d.race(RaceStat::WheelFxStepNs)),
            );
        }
        let first = frames.first().map_or(0, |x| x.0);
        let path = self.out.join(format!("hitch-frames-{first}.txt"));
        std::fs::write(&path, rows).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut tot: Vec<f64> = frames.iter().map(|x| x.2 + x.3).collect();
        tot.sort_by(f64::total_cmp);
        let at = |q: f64| tot[((tot.len() as f64 * q) as usize).min(tot.len() - 1)];
        let (med, p99, max) = (at(0.5), at(0.99), tot[tot.len() - 1]);
        let sim: Vec<f64> = frames
            .iter()
            .filter(|x| x.1 > 0)
            .map(|x| x.2 / f64::from(x.1))
            .collect();
        let sim_mean = if sim.is_empty() {
            0.0
        } else {
            sim.iter().sum::<f64>() / sim.len() as f64
        };
        (self.log)(&format!(
            "hitch: {n} frames on {}: frame (ticks + picture) median {med:.2} ms, p99 {p99:.2}, max {max:.2}; a tick {sim_mean:.2} ms on average; {}",
            self.game.state.name(),
            path.display()
        ));
        let mut spikes = 0;
        for (k, (tick, ticks, sim, build, d)) in frames.iter().enumerate() {
            if sim + build > 2.0 * med {
                spikes += 1;
                if spikes <= 40 {
                    let (work, top) = crate::hitch::detail(d);
                    (self.log)(&format!(
                        "hitch: frame {k} tick {tick}: {:.2} ms (sim {sim:.2}, {ticks} ticks; picture {build:.2}; main build cost {}); {work}",
                        sim + build,
                        top.unwrap_or("-")
                    ));
                }
            }
        }
        (self.log)(&format!("hitch: {spikes} frames past twice the median"));
        Ok(())
    }

    /// Every line of `script`, then the last frame finished.
    pub fn script(&mut self, script: &str) -> Res<()> {
        for l in script.lines() {
            self.line(l)?;
        }
        self.finish()
    }

    /// The state dump: the final state, one hash per tick, then the display's line (the part before it is what a
    /// replay of this run's recording writes).
    pub fn dump(&self) -> String {
        let mut s = state_dump(&self.game, &self.hashes);
        s.push_str(&format!(
            "display {} frames at {} Hz = {:.3} s\n",
            self.frames,
            self.hz,
            self.display_seconds(),
        ));
        s
    }

    /// Writes the dump to `OUT/state-dump.txt`.
    pub fn write_dump(&self) -> Res<PathBuf> {
        let p = self.out.join("state-dump.txt");
        std::fs::write(&p, self.dump()).map_err(|e| format!("{}: {e}", p.display()))?;
        Ok(p)
    }
}

fn key(name: &str) -> Res<MenuKey> {
    Ok(match name {
        "up" => MenuKey::Up,
        "down" => MenuKey::Down,
        "left" => MenuKey::Left,
        "right" => MenuKey::Right,
        "enter" => MenuKey::Enter,
        "space" => MenuKey::Space,
        "escape" => MenuKey::Escape,
        "backspace" => MenuKey::Backspace,
        "q" => MenuKey::Q,
        "e" => MenuKey::E,
        "page_up" => MenuKey::PageUp,
        "page_down" => MenuKey::PageDown,
        "tab" => MenuKey::Tab,
        "f" => MenuKey::F,
        other => return Err(format!("script: key {other:?}")),
    })
}

fn num<T: std::str::FromStr>(w: Option<&&str>, line: &str) -> Res<T> {
    w.and_then(|s| s.parse().ok())
        .ok_or_else(|| format!("script: a number missing in {line:?}"))
}

fn clear(r: &mut WgpuRenderer, t: TargetId, c: [u8; 3]) -> Res<()> {
    let f = |v: u8| f32::from(v) / 255.0;
    let frame = Frame::empty([f(c[0]), f(c[1]), f(c[2]), 1.0]);
    r.render(t, &frame).map_err(|e| e.to_string())
}

/// A pad state from `a,rt=255,lx=-20000` (the script's `padstate`).
fn pad_state(spec: &str) -> Res<PadSnapshot> {
    let mut p = PadSnapshot::default();
    for part in spec.split(',').filter(|w| !w.is_empty()) {
        let bad = || format!("script: padstate {part:?}");
        if let Some((k, v)) = part.split_once('=') {
            match k {
                "lx" => p.lx = v.parse().map_err(|_| bad())?,
                "ly" => p.ly = v.parse().map_err(|_| bad())?,
                "lt" => p.lt = v.parse().map_err(|_| bad())?,
                "rt" => p.rt = v.parse().map_err(|_| bad())?,
                "rx" => p.rx = v.parse().map_err(|_| bad())?,
                "ry" => p.ry = v.parse().map_err(|_| bad())?,
                _ => return Err(bad()),
            }
            continue;
        }
        match part {
            "a" => p.a = true,
            "b" => p.b = true,
            "x" => p.x = true,
            "y" => p.y = true,
            "lb" => p.lb = true,
            "rb" => p.rb = true,
            "start" => p.start = true,
            "up" => p.up = true,
            "down" => p.down = true,
            "left" => p.left = true,
            "right" => p.right = true,
            "back" => p.back = true,
            "l3" => p.l3 = true,
            "r3" => p.r3 = true,
            _ => return Err(bad()),
        }
    }
    Ok(p)
}
