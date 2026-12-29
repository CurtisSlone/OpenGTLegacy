#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//! game: the GT Legacy game. A thin binary: the window (or the headless script), the GPU and the
//! pads; the game itself is `systems/game`.
//!
//! ```text
//! game [--game DIR] [--layout JSON] [--ui2d-root DIR] [--ovol-root DIR]... [--bg PNG] [--art DIR] [--smooth-text] [--skip-title] [--record DIR | --no-record]
//!      [--drive COURSE[:DEMO | :car:ID]] [--garage SAVE]              a window (F11 / Alt+Enter: fullscreen); --drive
//!                                                                     starts a free drive (`-` for the demo's course),
//!                                                                     --garage with a GT2 save's current car (G2b)
//!      [--pad K] [--analog on|off] [--stick-shape gt2|off] [--stick-steer ..] [--stick-pedals ..] [--controller-setup gt2|garage]
//!                                                                     the controller options (G2b; apps/game/data/README.txt)
//! game --headless OUT_DIR [--script FILE] [--size WxH] [--display-hz N] [--title] [--record DIR] [--library] [the same]
//!                                                                     a scripted run, shots to PNGs, OUT_DIR/state-dump.txt
//! game --replay FILE.rec [--out DIR] [--ovol-root DIR]...              a recording played back headless (no renderer):
//!                                                                     EXACT or DIVERGED, DIR/state-dump.txt
//!      [--sound-wav OUT.wav --at A..B]                                and the race's sound for ticks A..B
//!      [--ear X,Y,Z]                                                  heard from that place, as in a GT2 replay
//!                                                                     (the window's mixer, 48 kHz stereo)
//! game --headless OUT_DIR --replay-shots FILE.rec --at A..B[:STEP][,T]... [--size WxH] [--ovol-root DIR]...
//!                                                                     the recording played back on a 30 Hz display,
//!                                                                     a picture OUT_DIR/tNNNNNN.png at each tick asked
//!                                                                     for, the hashes compared as --replay does
//! ```
//!
//! Recording: a window session is recorded into the folder of `--record DIR` or
//! a `record = DIR` cfg line (next to the executable), and not without one (`--no-record`: never):
//! `game-<stamp>.rec` (each tick's input and the state's hash every 30 ticks) and `game-<stamp>-start/` (the files
//! it started from). A headless run records with `--record DIR`. `--replay` rebuilds the game from the start copies
//! and the recorded OVol roots (`--ovol-root` given: those instead).
//!
//! The Library page installs from `--roms DIR` into `--content DIR` (else the lines `roms` and
//! `content` of `game.cfg`, else `ROMS` and `content` next to the executable); a headless run only with `--library`.
//!
//! `game install ...` is the installer (`installer`), not the game: no window, no settings, no
//! game.log. The Library page starts this program that way, and so does the installer for each disc.
//!
//! The game's own files (the menu layout, the background, the title's logo) are the `game` volume, `content/game` next
//! to the
//! executable (`--game DIR`); `--layout`, `--bg` and `--art` name others. Paths not given come from `game.cfg` next to the
//! executable (`ovol_root`, `saves`, `imports`, `ui2d_root`, `record`, `logs`), else the code's: `content/gt2`, `gt1`,
//! `gt3` and `gt4`, `saves` (also for imports), `logs`, no recording. No `game.cfg` is needed. The headless run starts
//! at the menu, `--title` starts it at the title screen. Every run writes `game.log` in the logs folder from its
//! first line on; the tool screens' own lines go to `game-tools.log`.
//!
//! The Windows release build is a windowed app (no console window, WINAPP): stdout and stderr go nowhere there, so
//! game.log is where its lines, errors and crashes are read. `--help` and `--replay` print nothing on that build.
//! The adapter comes from `GTL_RENDER_ADAPTER` / `GTL_RENDER_BACKEND` as in every GT Legacy tool.

#[cfg(feature = "window")]
mod graphics;
mod library;
mod machine;
#[cfg(feature = "window")]
mod quality;
mod songs;
#[cfg(feature = "window")]
mod sound;
mod sound_headless;
mod sound_rows;
#[cfg(feature = "window")]
mod window;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use engine_storage::writer::Target;

use game::garage::{cards, careers};
use game::record::{Recorder, Recording, replay, replay_each};
use game::script::{DEFAULT_SCRIPT, Gfx, Options, Run};
use game::{Game, Session};
use menu::MenuFiles;
use engine_ui::cfg::{flag, flags, read_lines};
use engine_ui::{Cfg, exe_dir};
use screens::Screens;

pub(crate) type Res<T> = Result<T, String>;

/// The tool screens over `roots` (shots into `shots`): the Showroom, CourseRunner and the OVol Explorer.
pub(crate) fn tool_screens(roots: Vec<PathBuf>, shots: PathBuf) -> Screens {
    Screens::new(roots, shots)
        .with_explorer(Box::new(|roots| Box::new(ovol_explorer::Explorer::new(roots))))
        .with_logger(log)
        .with_log_name("game-tools")
        .with_log_dir(logs().to_path_buf())
}

/// The folder of what the game writes by itself (`game.log` and the files about an error or an install): `logs` next to
/// the executable, or the folder a `logs = DIR` line of `game.cfg` names (`.`: beside the executable).
fn logs() -> &'static Path {
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| logs_in(&exe_dir()))
}

/// [`logs`] for a program in `dir`.
fn logs_in(dir: &Path) -> PathBuf {
    let named = Cfg::read(&dir.join("game.cfg")).lines.into_iter().find(|(k, _)| k == "logs").map(|(_, v)| v);
    let d = match named.as_deref() {
        Some(".") => dir.to_path_buf(),
        Some(v) => dir.join(v),
        None => dir.join("logs"),
    };
    // (a folder that cannot be made: beside the program)
    if std::fs::create_dir_all(&d).is_ok() { d } else { dir.to_path_buf() }
}

/// What a note calls the log.
fn log_place() -> &'static str {
    if logs() == exe_dir() { "game.log" } else { "game.log in the logs folder" }
}

/// The log file, opened (emptied) by [`log_start`], written by the writer thread ([`engine_storage::writer`]).
static LOG: std::sync::OnceLock<Target> = std::sync::OnceLock::new();

/// How long the end of a run waits for the writer to finish the log and the recording.
const END_WAIT: Duration = Duration::from_secs(30);

fn log_start(args: &[String]) {
    let path = logs().join("game.log");
    match Target::create(&path, game::files::LOG) {
        Ok(t) => {
            let _ = LOG.set(t);
        }
        Err(e) => eprintln!("game: cannot write {}: {e}", path.display()),
    }
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    log(&format!(
        "game {} started (unix time {secs}), arguments {args:?}, folder {}",
        env!("CARGO_PKG_VERSION"),
        exe_dir().display()
    ));
}

/// A line to stderr and to `game.log` ([`logs`]). HITCHLOG: both are written by the writer thread in
/// the order the lines came (the caller never waits for the disk or a console); [`end_writes`] waits for them.
pub(crate) fn log(msg: &str) {
    Target::stderr(game::files::CONSOLE).append(format!("game: {msg}\n").into_bytes());
    if let Some(t) = LOG.get() {
        t.append(format!("{msg}\n").into_bytes());
    }
}

/// Waits for the writer to write what it was handed (the log, the recording): the end of a run.
fn end_writes() {
    if !engine_storage::writer::flush(END_WAIT) {
        eprintln!(
            "game: the writer did not finish in {} s; the log may be cut short",
            END_WAIT.as_secs()
        );
    }
}

fn session(files: &MenuFiles, skip_title: bool, controls: game::pad::Controls) -> Session {
    let [editions, course_editions] = game::arcade::installed_editions(&files.ovol_roots);
    Session {
        roots: files.ovol_roots.clone(),
        titles: Vec::new(),
        editions,
        course_editions,
        skip_title,
        controls,
        ..Session::default()
    }
}

/// The garage the session starts with and the GT2 saves offered for import (GARAGE).
///
/// * The save folder: `--saves DIR`, else a `saves = DIR` cfg line, else `saves/` next to the executable (a window
///   session); a headless run uses one only when given (`--saves DIR`), so a script never reads or writes the
///   player's save. The garage is read from it (`career.gtls`, else its backup).
/// * `--test-garage ID,ID,...` (a dev option): the garage starts as those cars, stock, the first current; nothing
///   is read from the save folder (an autosave still writes there when there is one).
/// * The GT2 saves offered for import ([`cards`]): the memory cards and `.gt2s` files in the imports folder
///   (`--imports DIR`, an `imports = DIR` cfg line, else `saves/` next to the executable; a headless run only when
///   given), the `garage = SAVE` cfg line's file, and each `--import FILE`. Read only: never written or copied.
fn garage_session(s: &mut Session, args: &[String], window: bool) -> Res<()> {
    let cfg = Cfg::read(&exe_dir().join("game.cfg")).lines;
    let cfg_line = |k: &str| cfg.iter().find(|(x, _)| x == k).map(|(_, v)| v.clone());
    let dir_of = |flag_name: &str, key: &str, default: &str| -> Option<PathBuf> {
        flag(args, flag_name).map(PathBuf::from).or_else(|| {
            window.then(|| {
                cfg_line(key)
                    .map(|v| exe_dir().join(v))
                    .unwrap_or_else(|| exe_dir().join(default))
            })
        })
    };
    s.store = dir_of("--saves", "saves", "saves");
    if let Some(ids) = flag(args, "--test-garage") {
        let ids: Vec<&str> = ids.split(',').filter(|x| !x.is_empty()).collect();
        s.garage = game::garage::Garage::test(&ids);
        log(&format!("garage: the test garage, {} cars", s.garage.cars.len()));
    } else if let Some(dir) = s.store.clone() {
        // the career played last, in the list of all there are
        let slot = careers::last(&dir);
        match game::garage::load(&dir, slot) {
            Ok((Some(g), note)) => {
                log(&format!("garage: {} cars from {} in {}", g.cars.len(), careers::file_name(slot), dir.display()));
                s.garage = g;
                let race = game::saved::load(&dir, slot);
                if let Some(r) = &race.race {
                    log(&format!("saved race: {}, {}", r.name, r.said));
                }
                (s.saved, s.race_file) = (race.race, race.file);
                s.notice = note.or(race.note);
            }
            Ok((None, note)) => {
                log(&format!("garage: no save to go on from in {}: an empty garage", dir.display()));
                s.notice = note;
            }
            Err(e) => {
                // the files stay as they are: nothing is written over them in this session
                log(&format!("garage: {e}; starting with an empty garage, nothing is saved in this session"));
                s.notice = Some("Your save could not be read, so nothing is saved. Start the game again.".into());
                s.store = None;
            }
        }
        if s.store.is_some() {
            let list = careers::scan(&dir, &s.roots, slot);
            log(&format!("careers: {} in {}, {} is played", list.list.len(), dir.display(), careers::file_name(slot)));
            s.careers = Some(list);
        }
        if window
            && s.store.is_some()
            && let Err(e) = engine_storage::Store::new(&dir).check_writable()
        {
            log(&format!("save: the save folder cannot be written: {e}"));
            let why = format!("The save folder cannot be written, so nothing is kept. The reason is in {}.", log_place());
            s.notice = Some(s.notice.take().map_or(why.clone(), |n| format!("{n} {why}")));
        }
        if let Some(n) = &s.notice {
            log(&format!("garage: {n}"));
        }
    }
    // a new career's prize draws get their seed once, from the clock; a recording keeps the garage it started with, so
    // it keeps the seed too (a headless run stays at 0 unless its save has one)
    if window && s.garage.events.seed == 0 {
        s.garage.events.seed = prize_seed();
    }
    // the ghosts kept beside the save (not when the save could not be read: nothing is written then)
    if let Some(dir) = &s.store {
        let (ghosts, said) = game::ghost::chunk::load(dir);
        if let Some(x) = said {
            log(&format!("ghosts: {x}"));
        }
        s.ghosts = ghosts.map(game::ghost::KeptGhosts);
    }
    let dir = dir_of("--imports", "imports", "saves");
    if let Some(d) = &dir {
        s.import_hint = folder_name(d, s.store.as_deref());
    }
    let named = args.windows(2).filter(|w| w[0] == "--import").map(|w| PathBuf::from(&w[1]));
    let files: Vec<PathBuf> = cfg_line("garage").map(PathBuf::from).into_iter().chain(named).collect();
    if dir.is_some() || !files.is_empty() {
        let mut place = cards::Place { dir, files, roots: s.roots.clone(), listing: Vec::new() };
        place.listing = place.look();
        let offers = place.read(&place.listing, log);
        (s.imports, s.refused) = (offers.good, offers.bad);
        s.cards = Some(place);
    }
    Ok(())
}

/// A new career's prize seed, from the clock.
pub(crate) fn prize_seed() -> u64 {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    t.map_or(1, |d| d.as_nanos() as u64).max(1)
}

/// What the Garage calls the folder `d` a player puts memory cards in: no path, a player knows the folders by name.
fn folder_name(d: &Path, saves: Option<&Path>) -> String {
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    if saves.is_some_and(|s| real(s) == real(d)) {
        return "the saves folder".into();
    }
    d.file_name().map_or_else(|| "the imports folder".into(), |n| format!("the {} folder", n.to_string_lossy()))
}

/// What is wrong in `game.cfg`: each line to the log, the first on the menu. Such a line is left out, and the game
/// starts with what is right (a flag that is wrong still ends the start: it was typed for this run).
#[derive(Default)]
struct Wrong(Vec<String>);

impl Wrong {
    fn say(&mut self, what: String) {
        log(&format!("game.cfg: {what}; left out"));
        self.0.push(what);
    }

    /// The note for the window (None: all was right).
    fn note(&self) -> Option<String> {
        let first = self.0.first()?;
        let more = match self.0.len() - 1 {
            0 => String::new(),
            n => format!(" ({n} more in {})", log_place()),
        };
        Some(format!("game.cfg: {first}. Left out.{more}"))
    }
}

/// The settings of players and window: `game.cfg`'s lines, then the flags of the same names.
struct Settings {
    /// The controller options (G2b) and the players. With `controller-setup = garage`, player 1's set-up rows from
    /// the `--garage` save.
    controls: game::pad::Controls,
    /// The save to drive from: `--garage SAVE` or a `garage = SAVE` cfg line (read only; never written or copied).
    garage: Option<PathBuf>,
    /// The window's picture and sound options: `interp = on|off`, `present = vsync|immediate|mailbox`,
    /// `frame-rate = 30..1000|off`, `fullscreen =
    /// on|off`, `sound = on|off`, `volume = 0..100`, `menu-volume = 0..100`, `music = on|off`, `music-volume = 0..100`,
    /// `race-music = course|artists|game-music|my-music|everything`, `song-display = on|off` and `crt = on|off`. They change only how pictures are made
    /// and shown and what is heard, not the game (no recording needs them).
    host: game::options::Host,
    /// `playstation-pads = on|off` (on): DualSense and DualShock 4 read directly on Windows. Only in
    /// `game.cfg` and as a flag: a way out, not a choice.
    playstation: bool,
    /// The music volume of a `game.cfg` from before it stood on its own, to be written there ([`songs::music_volume`]).
    music_volume: Option<u8>,
    wrong: Wrong,
}

const PLAYSTATION: &str = "playstation-pads";

fn settings(args: &[String], cfg: &Path) -> Res<Settings> {
    let (cfg, bad) = read_lines(cfg);
    let mut wrong = Wrong::default();
    for l in bad {
        wrong.say(format!("\"{l}\" is no setting (NAME = VALUE)"));
    }
    let mut c = game::pad::Controls::default();
    let mut host = game::options::Host::default();
    let mut garage = None;
    let mut playstation = true;
    let keys = game::pad::keys();
    for (k, v) in &cfg {
        let k = k.replace('_', "-");
        if k == "garage" {
            garage = Some(PathBuf::from(v));
        } else if k == PLAYSTATION {
            match v.as_str() {
                "on" | "off" => playstation = v == "on",
                _ => wrong.say(format!("{PLAYSTATION} {v:?}: on or off")),
            }
        } else if keys.contains(&k) {
            if let Err(e) = c.set(&k, v) {
                wrong.say(e);
            }
        } else if game::options::Host::KEYS.contains(&k.as_str())
            && let Err(e) = host.set(&k, v)
        {
            wrong.say(e);
        }
    }
    let music_volume = songs::music_volume(&cfg);
    host.music_volume = music_volume.unwrap_or(host.music_volume);
    for k in &keys {
        if let Some(v) = flag(args, &format!("--{k}")) {
            c.set(k, &v).map_err(|e| format!("--{k}: {e}"))?;
        }
    }
    for k in game::options::Host::KEYS {
        if let Some(v) = flag(args, &format!("--{k}")) {
            host.set(k, &v).map_err(|e| format!("--{k}: {e}"))?;
        }
    }
    match flag(args, &format!("--{PLAYSTATION}")).as_deref() {
        None => {}
        Some(v @ ("on" | "off")) => playstation = v == "on",
        Some(v) => return Err(format!("--{PLAYSTATION} {v:?}: on or off")),
    }
    for x in c.tidy() {
        wrong.say(x);
    }
    let save = match flag(args, "--garage") {
        Some(g) => {
            let g = PathBuf::from(g);
            let read = garage_save(&g)?;
            Some((g, read))
        }
        None => garage.and_then(|g| match garage_save(&g) {
            Ok(read) => Some((g, read)),
            Err(e) => {
                wrong.say(format!("garage: {e}"));
                None
            }
        }),
    };
    if let Some((_, save)) = &save {
        if c.setup_source == game::pad::SetupSource::Garage {
            c.players[0].pad.setup = save.controls;
        }
        if c.camera_lag == game::pad::CameraLag::Save {
            // the byte GT2's lag spring reads (save +0xB0, the Chase View option)
            c.camera_lag = game::pad::CameraLag::Setting(save.chase_view);
        }
    } else if c.setup_source == game::pad::SetupSource::Garage {
        let e = "controller-setup = garage needs a save (--garage or a garage cfg line)";
        if flag(args, "--controller-setup").is_some() {
            return Err(e.into());
        }
        wrong.say(e.into());
        c.setup_source = game::pad::SetupSource::Gt2;
    }
    if c.camera_lag == game::pad::CameraLag::Save {
        // no save: GT2's new-game options (setting 0)
        c.camera_lag = game::pad::CameraLag::Setting(0);
    }
    log(&format!(
        "controls: {}",
        c.to_text().lines().skip(1).collect::<Vec<_>>().join("; ")
    ));
    Ok(Settings { controls: c, garage: save.map(|s| s.0), host, playstation, music_volume, wrong })
}

/// The save to drive from, its current car in the log.
fn garage_save(g: &Path) -> Res<game::garage::SaveGarage> {
    let save = game::garage::SaveGarage::read(g)?;
    let car = save.current_car().map_err(|e| format!("{}: {e}", g.display()))?;
    log(&format!(
        "garage {}: {} cars, current {} ({:#010x}, body {:#010x}, transmission {})",
        g.display(),
        save.cars.len(),
        game::garage::GarageCar::code_text(car.car),
        car.car,
        car.body,
        if car.transmission == 0 { "automatic" } else { "manual" }
    ));
    Ok(save)
}

/// The lines of an older `game.cfg` that named the game's own files (in the `game` volume now) or the installer (part
/// of the game now): a line of the log.
fn retired(cfg: &[(String, String)]) {
    let old: Vec<&str> =
        ["layout", "background", "art"].into_iter().filter(|k| cfg.iter().any(|(c, _)| c == k)).collect();
    if !old.is_empty() {
        log(&format!("game.cfg: {}: not read any more (these files are in {} now)", old.join(", "), menu::files::GAME));
    }
    if cfg.iter().any(|(c, _)| c == "installer") {
        log("game.cfg: installer: not read any more (the installer is part of the game now)");
    }
}

fn game_cfg() -> PathBuf {
    exe_dir().join("game.cfg")
}

fn headless(files: &MenuFiles, out: &Path, args: &[String]) -> Res<()> {
    let script = match flag(args, "--script") {
        Some(f) => std::fs::read_to_string(&f).map_err(|e| format!("{f}: {e}"))?,
        None => DEFAULT_SCRIPT.to_string(),
    };
    let size = match flag(args, "--size") {
        Some(s) => {
            let (a, b) = s.split_once('x').ok_or("--size WxH")?;
            (
                a.parse().map_err(|_| "--size WxH")?,
                b.parse().map_err(|_| "--size WxH")?,
            )
        }
        None => (1920u32, 1080u32),
    };
    let display_hz = match flag(args, "--display-hz") {
        Some(s) => s.parse().map_err(|_| "--display-hz N")?,
        None => 60,
    };
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    if let Some(f) = flag(args, "--replay-shots") {
        return replay_shots(&f, files, out, args, size);
    }
    // LOOKLOD measurement (GTL_LOAD_TIMES): the start-up phases
    let ph = game::loadtime::Phase::start();
    let screens = tool_screens(files.ovol_roots.clone(), out.join("tool-shots"));
    let (mut gfx, layout) = Gfx::new(files, screens, size, log)?;
    // (the whole picture, whatever game.cfg says; a level only when the command line names one)
    if let Some(q) = flag(args, "--quality").and_then(|q| engine_render::Quality::parse(&q)) {
        gfx.r.set_quality(q);
    }
    ph.done("boot: renderer, layout, Ui2d, menu art (Gfx::new)");
    let ph = game::loadtime::Phase::start();
    let skip_title = !args.iter().any(|a| a == "--title");
    let Settings { controls: c, host, .. } = settings(args, &game_cfg())?;
    let mut s = session(files, skip_title, c);
    garage_session(&mut s, args, false)?;
    let mut game = Game::new(s, layout);
    let text = gfx.front.layout_text.clone();
    let o = Options {
        display_hz,
        size,
        out: out.to_path_buf(),
    };
    #[cfg(feature = "window")]
    {
        game.host.drawn_on = window::drawn_on(&engine_render::Renderer::info(&gfx.r), &[]);
    }
    (game.host.race_music, game.host.song_display) = (host.race_music, host.song_display);
    // `--music-seed SEED`: the songs that number draws play unheard, for the pages that name them
    let seed = flag(args, "--music-seed").map(|t| t.parse::<u64>().map_err(|_| "--music-seed SEED: a number")).transpose()?;
    let songs = (seed.is_some() || flag(args, "--music-dir").is_some()).then(|| songs::read(args, &game.session.roots));
    let mut run = Run::new(game, Some(gfx), &o, log);
    if let Some((songs, said)) = songs {
        said.iter().for_each(|l| log(l));
        let songs = std::sync::Arc::new(songs);
        run.command(game::GameCommand::MySongs(songs.mine().map_or(0, <[_]>::len)));
        if let Some(g) = &mut run.gfx {
            g.front.songs = songs.clone();
        }
        if let Some(seed) = seed {
            let mut m = songs::Unheard::new(songs, seed);
            run.music = Some(Box::new(move |s| m.tick(s)));
        }
    }
    ph.done("boot: game state (session, menu)");
    if let Some(dir) = flag(args, "--record") {
        let r = Recorder::create(Path::new(&dir), &run.game.session, &text, args)?;
        log(&format!("recording to {}", r.path().display()));
        run.recorder = Some(r);
        // (another career gets its own)
        let args = args.to_vec();
        run.recorders = Some(Box::new(move |s| Recorder::create(Path::new(&dir), s, &text, &args)));
    }
    // the Library page's service, only when asked for: a script installs nothing by itself
    let mut service = None;
    if args.iter().any(|a| a == "--library")
        && let Some(g) = &run.gfx
    {
        service = library::Service::of_the_game(args, g.front.library.clone(), log);
        run.also.extend(service.iter().map(|x| Box::new(x.asker()) as _));
    }
    let done = run.script(&script);
    drop(service);
    done?;
    if let Some(mut r) = run.recorder.take() {
        r.end()?;
    }
    let p = run.write_dump()?;
    log(&format!(
        "{} display frames at {display_hz} Hz ({:.3} s), {} ticks; state dump {}",
        run.frames,
        run.display_seconds(),
        run.game.clock.tick(),
        p.display()
    ));
    Ok(())
}

/// `--headless OUT --replay-shots FILE.rec --at A..B[:STEP][,T]...`: the recording played back on a 30 Hz display with
/// pictures of the ticks asked for (measurement: what a recorded session drew at those ticks), from the recording's
/// start copy and roots (`--ovol-root` given: those).
fn replay_shots(file: &str, files: &MenuFiles, out: &Path, args: &[String], size: (u32, u32)) -> Res<()> {
    let rec = Recording::read(Path::new(file))?;
    let at = flag(args, "--at").ok_or("--replay-shots needs --at A..B[:STEP]")?;
    let num = |s: &str| s.parse::<u64>().map_err(|_| format!("--at: {s:?}"));
    let mut shots = std::collections::BTreeSet::new();
    for part in at.split(',') {
        let (range, step) = part.split_once(':').unwrap_or((part, "1"));
        let (a, b) = range.split_once("..").unwrap_or((range, range));
        let (a, b, step) = (num(a)?, num(b)?, num(step)?.max(1));
        shots.extend((a..=b).step_by(step as usize));
    }
    let mut files = files.clone();
    let given = args.iter().any(|a| a == "--ovol-root");
    let session = rec.session(given.then(|| files.ovol_roots.clone()));
    files.ovol_roots = session.roots.clone();
    for c in rec.changed_mods(&session.roots) {
        log(&format!("replay: {c}"));
    }
    has_its_cars(&rec, &session.roots)?;
    let screens = tool_screens(files.ovol_roots.clone(), out.join("tool-shots"));
    // the drawing's files are the run's; the game's layout is the recording's start copy (as `--replay`)
    let (gfx, _) = Gfx::new(&files, screens, size, log)?;
    let text = std::fs::read_to_string(&rec.layout).map_err(|e| format!("{}: {e}", rec.layout.display()))?;
    let layout = menu::Layout::from_json(&text)?;
    let o = Options {
        display_hz: 30,
        size,
        out: out.to_path_buf(),
    };
    let mut run = Run::new(Game::new(session, layout), Some(gfx), &o, log);
    let d = run.replay_shots(&rec, &shots)?;
    let p = run.write_dump()?;
    log(&format!(
        "replay shots: {} ticks, {}; state dump {}",
        run.game.clock.tick(),
        d.map_or("hashes matched".to_string(), |(t, h, w)| format!(
            "DIVERGED at tick {t} ({h:016x}, recorded {w:016x})"
        )),
        p.display()
    ));
    Ok(())
}

/// Where a window session is recorded: `--record DIR`, `--no-record`, else the cfg's `record` line; without one it is
/// not recorded.
pub(crate) fn record_dir(args: &[String]) -> Option<PathBuf> {
    if args.iter().any(|a| a == "--no-record") {
        return None;
    }
    if let Some(d) = flag(args, "--record") {
        return Some(PathBuf::from(d));
    }
    let dir = exe_dir();
    match Cfg::read(&dir.join("game.cfg")).lines.into_iter().find(|(k, _)| k == "record") {
        Some((_, v)) if v.eq_ignore_ascii_case("off") => None,
        Some((_, v)) => Some(dir.join(v)),
        None => None,
    }
}

/// A replay needs the cars its races were run with: an error naming those that are not installed.
fn has_its_cars(rec: &Recording, roots: &[PathBuf]) -> Res<()> {
    match rec.missing_cars(roots)[..] {
        [] => Ok(()),
        ref m => Err(format!("this recording's races have cars that are not installed: {}", m.join(", "))),
    }
}

/// `--replay FILE`: the recording played back headless; EXACT or DIVERGED, and the state dump.
fn replay_file(file: &str, args: &[String]) -> Res<()> {
    let path = Path::new(file);
    let rec = Recording::read(path)?;
    let given: Vec<PathBuf> = flags(args, "--ovol-root").into_iter().map(PathBuf::from).collect();
    let session = rec.session(if given.is_empty() { None } else { Some(given) });
    for c in rec.changed_roots(&session.roots) {
        log(&format!("replay: install changed since the recording: {c}"));
    }
    for c in rec.changed_mods(&session.roots) {
        log(&format!("replay: {c}"));
    }
    has_its_cars(&rec, &session.roots)?;
    let text = std::fs::read_to_string(&rec.layout).map_err(|e| format!("{}: {e}", rec.layout.display()))?;
    let layout = menu::Layout::from_json(&text)?;
    log(&format!(
        "replay {file}: recorded by game {}, {} ticks, {} with input, {} hashes",
        rec.version,
        rec.ticks(),
        rec.inputs.len(),
        rec.hashes.len() + usize::from(rec.end.is_some())
    ));
    let mut events = LogEvents;
    let wav = flag(args, "--sound-wav");
    let rep = match &wav {
        None => replay(&rec, Game::new(session, layout), &mut [&mut events]),
        Some(w) => {
            let at = flag(args, "--at").ok_or("--sound-wav needs --at A..B")?;
            let (a, b) = at.split_once("..").unwrap_or((&at, &at));
            let num = |s: &str| s.parse::<u64>().map_err(|_| format!("--at: {s:?}"));
            let ear = flag(args, "--ear").map(|t| sound_headless::place(&t)).transpose()?;
            let solo = flag(args, "--solo").unwrap_or_default().split(',').filter_map(|n| n.trim().parse().ok()).collect();
            // `--music SEED`: with the songs that number draws, at full music volume, and the player's own (`--music-dir`)
            let seed = flag(args, "--music").map(|t| num(&t)).transpose()?;
            let music = seed.map(|seed| {
                let (songs, said) = songs::read(args, &session.roots);
                said.iter().for_each(|l| log(l));
                audio::music::Music::new(songs.into(), sound_headless::RATE, 1.0, seed)
            });
            // (which songs the races play is no part of a recording: the flag says it)
            let mut game = Game::new(session.clone(), layout);
            if let Some(v) = flag(args, "--race-music") {
                game.host.set("race-music", &v).map_err(|e| format!("--race-music: {e}"))?;
            }
            let mute = args.iter().any(|a| a == "--mute-loops");
            let listen = audio::race::Listen { ear, mute_loops: mute, solo };
            let mut snd = sound_headless::WavSound::new(num(a)?, num(b)?, &session.roots.clone(), listen, music);
            let rep = replay_each(&rec, game, &mut [&mut events], &mut |g| {
                snd.tick(g.snapshot())
            });
            for l in snd.write(Path::new(w))? {
                log(&l);
            }
            rep
        }
    };
    let out = match flag(args, "--out") {
        Some(d) => PathBuf::from(d),
        None => path.with_extension("replay"),
    };
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let dump = out.join("state-dump.txt");
    std::fs::write(&dump, rep.dump()).map_err(|e| format!("{}: {e}", dump.display()))?;
    match rep.diverged {
        None => {
            log(&format!(
                "EXACT: {} ticks, {} hashes matched; state dump {}",
                rep.hashes.len(),
                rep.checked,
                dump.display()
            ));
            Ok(())
        }
        Some((t, got, want)) => Err(format!(
            "DIVERGED at tick {t}: hash {got:016x}, recorded {want:016x}; state dump {}",
            dump.display()
        )),
    }
}

/// The game's events to the log.
pub(crate) struct LogEvents;

impl engine_core::Observer<game::GameEvent> for LogEvents {
    fn observe(&mut self, e: &game::GameEvent) {
        match e {
            game::GameEvent::Said(s) => log(s),
            game::GameEvent::Cards => {}
            other => log(&format!("{other:?}")),
        }
    }
}

fn run() -> Res<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "game [--game DIR] [--layout JSON] [--ui2d-root DIR] [--ovol-root DIR]... [--bg PNG] [--art DIR] [--smooth-text] [--skip-title] [--record DIR | --no-record]\ngame --headless OUT_DIR [--script FILE] [--size WxH] [--display-hz N] [--title] [--record DIR] [--music-seed SEED [--music-dir DIR]] [...]\ngame --replay FILE.rec [--out DIR] [--ovol-root DIR]... [--sound-wav OUT.wav --at A..B [--ear X,Y,Z] [--mute-loops] [--solo N,N...] [--music SEED [--music-dir DIR] [--race-music GROUP]]]"
        );
        return Ok(());
    }
    if let Some(f) = flag(&args, "--replay") {
        // the log stays the recorded session's: the replay writes to stderr only
        menu::set_log(log);
        return replay_file(&f, &args);
    }
    log_start(&args);
    menu::set_log(log);
    // (the last run's installs take their places while nothing has the old files open)
    for l in installer::all::settle(&library::Paths::from_args(&args).content) {
        log(&format!("library: {l}"));
    }
    let files = MenuFiles::from_args(&args, "game.cfg");
    log(&format!(
        "own files {}{}, Ui2d {}, OVol roots {:?}, text {:?}",
        files.game.display(),
        files.layout.as_ref().map_or(String::new(), |l| format!(" (layout {})", l.display())),
        files.ui2d_root.display(),
        files.ovol_roots,
        files.text
    ));
    retired(&Cfg::read(&game_cfg()).lines);
    if let Some(out) = flag(&args, "--headless") {
        return headless(&files, Path::new(&out), &args);
    }
    #[cfg(feature = "window")]
    {
        let skip_title = args.iter().any(|a| a == "--skip-title");
        let Settings { controls: c, garage, host: display, playstation, music_volume, wrong } = settings(&args, &game_cfg())?;
        if let Some(n) = music_volume {
            // (once: from here on the two levels are apart)
            let set = |k: &str, v: &str| menu::files::set_cfg(&game_cfg(), k, v);
            match set("music-volume", &n.to_string()).and_then(|()| set(songs::OWN.0, songs::OWN.1)) {
                Ok(()) => log(&format!("game.cfg: the music has a volume of its own now: music-volume = {n}, as loud as before")),
                Err(e) => log(&format!("game.cfg: music-volume = {n} not written: {e}")),
            }
        }
        let mut args = args.clone();
        if let Some(g) = garage
            && flag(&args, "--garage").is_none()
        {
            // the cfg's save, as a flag for the window's --drive (and the recording's command line)
            args.extend(["--garage".to_string(), g.display().to_string()]);
        }
        let mut s = session(&files, skip_title, c);
        garage_session(&mut s, &args, true)?;
        if let Some(n) = wrong.note() {
            s.notice = Some(match s.notice.take() {
                Some(x) => format!("{x} {n}"),
                None => n,
            });
        }
        let again = window::run(
            files.clone(),
            s,
            record_dir(&args),
            args.clone(),
            display,
            playstation,
        )?;
        AGAIN.store(again, Ordering::Relaxed);
        Ok(())
    }
    #[cfg(not(feature = "window"))]
    {
        Err("built without the window feature: use --headless".into())
    }
}

/// A panic goes to `game.log` with its place and a backtrace before the process ends (on Windows the window
/// build has no console, and a panic inside the event loop aborts, so stderr alone loses it).
fn panic_to_log() {
    std::panic::set_hook(Box::new(|info| {
        let msg = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "(no message)".to_string());
        let at = info
            .location()
            .map_or_else(|| "unknown place".to_string(), |l| format!("{}:{}", l.file(), l.line()));
        let thread = std::thread::current().name().unwrap_or("unnamed").to_string();
        let bt = std::backtrace::Backtrace::force_capture();
        log(&format!("panic in thread {thread} at {at}: {msg}\nbacktrace:\n{bt}"));
        // the line written before the process ends (a short wait: the writer itself may be the one stuck)
        let _ = engine_storage::writer::flush(Duration::from_secs(2));
    }));
}

/// A window session that ended with error `e` says so: the Windows build has no console, so the reason goes to
/// `game-error.txt` in the logs folder ([`logs`]), and Notepad shows it; the session's log is kept as `game-error.log`.
/// Elsewhere stderr has it already.
fn show_error(e: &str) {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let window = !["--headless", "--replay"].iter().any(|f| args.iter().any(|a| a == f));
    if !cfg!(windows) || !window {
        return;
    }
    let dir = logs();
    let path = dir.join("game-error.txt");
    // (the next start begins game.log anew: this session's is kept beside the reason)
    let _ = engine_storage::writer::flush(Duration::from_secs(2));
    let kept = match std::fs::copy(dir.join("game.log"), dir.join("game-error.log")) {
        Ok(_) => "game-error.log",
        Err(_) => "game.log",
    };
    let text = format!(
        "GT Legacy had to close.\r\n\r\n{e}\r\n\r\nThe whole log of the session: {}\r\n",
        dir.join(kept).display()
    );
    let shown = std::fs::write(&path, text).and_then(|()| std::process::Command::new("notepad.exe").arg(&path).spawn());
    if let Err(e) = shown {
        log(&format!("{}: {e}", path.display()));
    }
}

/// The window closed so that the program starts again (games were installed: the Library page).
static AGAIN: AtomicBool = AtomicBool::new(false);

/// This program once more, as it was started, but from its title. The log of the run that ends is kept beside the new
/// one's: the install is in it.
fn start_again() {
    let dir = logs();
    let _ = std::fs::copy(dir.join("game.log"), dir.join("game-install.log"));
    let started = std::env::current_exe().and_then(|exe| {
        std::process::Command::new(exe).args(again_args(std::env::args_os().skip(1))).spawn()
    });
    if let Err(e) = started {
        // (the writer has ended its work: said here at once)
        let text = format!("the game could not start itself again ({e}); start it by hand\n");
        eprint!("game: {text}");
        let _ = std::fs::OpenOptions::new().append(true).open(dir.join("game.log")).and_then(|mut f| {
            use std::io::Write;
            f.write_all(text.as_bytes())
        });
    }
}

/// The arguments without those that open something else than the title.
fn again_args(args: impl Iterator<Item = std::ffi::OsString>) -> Vec<std::ffi::OsString> {
    let mut v = Vec::new();
    let mut args = args;
    while let Some(a) = args.next() {
        if a == "--drive" {
            args.next();
        } else if a != "--skip-title" {
            v.push(a);
        }
    }
    v
}

/// The words after `install` when that is the first of the program's arguments.
fn install_args(mut args: impl Iterator<Item = String>) -> Option<Vec<String>> {
    (args.next().as_deref() == Some(library::INSTALL)).then(|| args.collect())
}

fn main() -> ExitCode {
    // (before anything of the game: this process is only the installer, and who started it reads what it says)
    if let Some(args) = install_args(std::env::args().skip(1)) {
        return match installer::Program::this(&[library::INSTALL]) {
            Ok(p) => installer::main(&args, &p),
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        };
    }
    panic_to_log();
    engine_render::set_error_log(machine::render_error);
    machine::library_log();
    let code = match run() {
        Ok(()) => {
            log("game ended");
            ExitCode::SUCCESS
        }
        Err(e) => {
            log(&format!("error: {e}"));
            machine::last_look(Duration::from_secs(4));
            log("game ended with the error above");
            show_error(&e);
            ExitCode::FAILURE
        }
    };
    end_writes();
    if AGAIN.load(Ordering::Relaxed) {
        start_again();
    }
    code
}

#[cfg(test)]
mod tests;
