//! The Library page's service: it runs the installer (`installer::host`) from a thread of its own and keeps what
//! the installer says in [`Status`] for the drawing. The installer is this same program, started again with the
//! word [`INSTALL`].
//!
//! * The service asks the installer what is in the ROMS folder and what is installed (`installer::found`): at the
//!   start, when the page opens, after an install, and when the folder's files have changed and then been still
//!   for [`STILL`].
//! * The files chosen for the titles are kept here, by path.
//! * Install installs the chosen ones. The page's Stop stops the run, and the run stops by itself when the game
//!   ends.
//! * A mod is added and taken out the same way, one at a time, into a copy that waits for the game's next start
//!   like a new install.
//! * A player's own mod is a folder of the MODS folder next to ROMS. Export car writes one, Check mod checks the
//!   one chosen and Share mod packs it, each a short run waited for here. The Mod file row goes through those
//!   folders after the disc images.
//!
//! Nothing here reaches the game's state or a recording.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use game::library::{Ask, Chosen, Doing, Is, Last, MOD_TITLES, Mod, Status, TITLES};
use engine_ui::cfg::flag;
use engine_ui::{Cfg, exe_dir};
use installer::found::{self, MODS, Watch};
use installer::host::{Event, Host, Job, Said};
use installer::report::Report;
use installer::{Program, all, folder};

/// The game's first argument when it is started as the installer.
pub const INSTALL: &str = "install";

/// How long the ROMS folder's files must have been the same before they are looked at.
const STILL: Duration = Duration::from_secs(2);
/// How often the folder's list is read.
const EVERY: Duration = Duration::from_millis(1000);
/// How many threads an install uses.
const THREADS: usize = 4;

/// The two folders.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paths {
    pub roms: PathBuf,
    pub content: PathBuf,
}

impl Paths {
    /// `--roms` and `--content`, else the lines of those names in `game.cfg`, else the folders `ROMS` and `content` next
    /// to the game.
    pub fn from_args(args: &[String]) -> Paths {
        let dir = exe_dir();
        let cfg = Cfg::read(&dir.join("game.cfg")).lines;
        let pick = |key: &str, default: &str| {
            let line = || cfg.iter().find(|(k, _)| k == key).map(|(_, v)| dir.join(v));
            flag(args, &format!("--{key}")).map(PathBuf::from).or_else(line).unwrap_or_else(|| dir.join(default))
        };
        Paths { roms: pick("roms", "ROMS"), content: pick("content", "content") }
    }
}

/// Where a run's events go: the worker's own messages.
type Lines = Box<dyn FnMut(Event) + Send>;

enum Msg {
    Ask(Ask),
    /// The car and the course last driven (the Library page opened).
    Last(Option<Last>, Option<Last>),
    /// A line of run `.0`, and its end.
    Line(u64, String),
    Ended(u64),
    Quit,
}

/// The service; it stops, with what it runs, when dropped.
pub struct Service {
    tx: Sender<Msg>,
    thread: Option<JoinHandle<()>>,
}

impl Service {
    /// `installer`: what is started ([`Service::of_the_game`]: this program).
    fn start(paths: Paths, installer: Program, status: Status, log: fn(&str)) -> Service {
        let (tx, rx) = channel();
        let mut w = Worker {
            host: Host { program: installer, content: paths.content.clone(), threads: THREADS },
            paths,
            status,
            log,
            tx: tx.clone(),
            run: None,
            runs: 0,
            watch: Watch::default(),
            images: Vec::new(),
            picks: Default::default(),
            installed: [false; 4],
            told_replace: false,
            mod_pick: None,
            mod_game: 0,
            mods: Vec::new(),
            mod_shown: 0,
            told_remove: false,
            folders: Vec::new(),
            last: None,
            last_course: None,
        };
        let thread = std::thread::Builder::new().name("library".into()).spawn(move || w.work(&rx));
        if let Err(e) = &thread {
            log(&format!("library: no thread: {e}"));
        }
        Service { tx, thread: thread.ok() }
    }

    /// The service with this program as the installer (None: it cannot tell where it is; told in the log).
    pub fn of_the_game(args: &[String], status: Status, log: fn(&str)) -> Option<Service> {
        match Program::this(&[INSTALL]) {
            Ok(p) => Some(Service::start(Paths::from_args(args), p, status, log)),
            Err(e) => {
                log(&format!("library: {e}"));
                status.change(|s| s.said = Some("Nothing can be installed: the game cannot find its own program.".into()));
                None
            }
        }
    }

    /// Passes the page's asks on (one of the game's observers).
    pub fn asker(&self) -> Asker {
        Asker(self.tx.clone())
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        let _ = self.tx.send(Msg::Quit);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

pub struct Asker(Sender<Msg>);

impl engine_core::Observer<game::GameEvent> for Asker {
    fn observe(&mut self, e: &game::GameEvent) {
        match e {
            game::GameEvent::Library(a) => drop(self.0.send(Msg::Ask(*a))),
            game::GameEvent::LibraryLast(car, course) => drop(self.0.send(Msg::Last(car.clone(), course.clone()))),
            _ => {}
        }
    }
}

/// The installer running.
struct Run {
    id: u64,
    job: Job,
    /// An install wrote a title whole.
    wrote: bool,
    /// What its `end` line said (None: it has not come).
    end: Option<Result<(), String>>,
    /// It adds or removes a mod.
    mods: bool,
}

struct Worker {
    paths: Paths,
    host: Host,
    status: Status,
    log: fn(&str),
    tx: Sender<Msg>,
    run: Option<Run>,
    runs: u64,
    /// The ROMS folder's files as last looked at.
    watch: Watch,
    /// The disc images in the ROMS folder, by name.
    images: Vec<PathBuf>,
    /// The file chosen for each title.
    picks: [Option<PathBuf>; 4],
    /// The titles installed whole, as last looked at.
    installed: [bool; 4],
    /// Install was asked once while it would replace an installed title, and the page said so.
    told_replace: bool,
    /// The mod's file chosen, the game it goes into (a place in [`MOD_TITLES`]), the installed mods, the one shown.
    mod_pick: Option<PathBuf>,
    mod_game: usize,
    mods: Vec<Mod>,
    mod_shown: usize,
    /// Remove was asked once, and the page said what it does.
    told_remove: bool,
    /// The mod folders in the MODS folder, by name, and the car last driven.
    folders: Vec<PathBuf>,
    last: Option<Last>,
    last_course: Option<Last>,
}

/// The image after `now` (None: no file chosen), or the one before: none, then `images` by name, round and round.
fn next_image(images: &[PathBuf], now: Option<&PathBuf>, step: i8) -> Option<PathBuf> {
    let at = now.and_then(|p| images.iter().position(|i| i == p)).map_or(0, |k| k + 1);
    let n = images.len() + 1;
    let to = if step < 0 { (at + n - 1) % n } else { (at + 1) % n };
    to.checked_sub(1).and_then(|k| images.get(k).cloned())
}

impl Worker {
    fn work(&mut self, rx: &Receiver<Msg>) {
        if let Err(e) = std::fs::create_dir_all(&self.paths.roms) {
            (self.log)(&format!("library: {}: {e}", self.paths.roms.display()));
        }
        self.make_mods_dir();
        self.look();
        let mut next = Instant::now() + EVERY;
        loop {
            match rx.recv_timeout(next.saturating_duration_since(Instant::now())) {
                Ok(Msg::Quit) | Err(RecvTimeoutError::Disconnected) => return self.end(),
                Ok(Msg::Ask(Ask::Look)) if self.run.is_none() => self.look(),
                Ok(Msg::Ask(Ask::Look)) => {}
                Ok(Msg::Ask(Ask::Main)) => self.main(),
                Ok(Msg::Ask(Ask::Pick { title, step })) => self.pick(title, step),
                Ok(Msg::Ask(Ask::ModAdd)) => self.add_mod(),
                Ok(Msg::Ask(Ask::ModRemove)) => self.remove_mod(),
                Ok(Msg::Ask(Ask::ExportCar)) => self.export(false),
                Ok(Msg::Ask(Ask::ExportTrack)) => self.export(true),
                Ok(Msg::Ask(Ask::ModCheck)) => self.check_mod(),
                Ok(Msg::Ask(Ask::ShareMod)) => self.share_mod(),
                Ok(Msg::Last(car, course)) => {
                    (self.last, self.last_course) = (car, course);
                    let names = [&self.last, &self.last_course].map(|l| l.as_ref().map(|l| l.name.clone()));
                    self.status.change(|s| [s.mods.last_car, s.mods.last_course] = names);
                }
                Ok(Msg::Ask(a @ (Ask::ModFile(_) | Ask::ModGame(_) | Ask::ModList(_)))) => self.pick_mod(a),
                Ok(Msg::Line(id, l)) if self.is(id) => self.line(&l),
                Ok(Msg::Ended(id)) if self.is(id) => self.ended(),
                Ok(Msg::Line(..) | Msg::Ended(_)) => {}
                Err(RecvTimeoutError::Timeout) => {
                    next = Instant::now() + EVERY;
                    self.tick();
                }
            }
        }
    }

    fn is(&self, id: u64) -> bool {
        self.run.as_ref().is_some_and(|r| r.id == id)
    }

    /// Now and then: a stopped installer that does not end, the ROMS folder's files.
    fn tick(&mut self) {
        if let Some(r) = &mut self.run {
            if r.job.end_if_late() {
                (self.log)("library: the installer did not stop by itself; ended");
            }
            return;
        }
        if self.watch.changed(&self.paths.roms, STILL) {
            (self.log)("library: the files in the ROMS folder changed");
            self.status.change(|s| {
                s.said = None;
                s.mods.said = None;
            });
            self.look();
        }
    }

    /// The page's first row.
    fn main(&mut self) {
        match &mut self.run {
            None => {
                let chosen = TITLES.iter().zip(&self.picks).zip(self.installed);
                let replaced: Vec<&str> =
                    chosen.filter(|((_, p), is)| p.is_some() && *is).map(|((t, _), _)| t.1).collect();
                if !replaced.is_empty() && !self.told_replace {
                    // (what a file is, is never looked at: a mod chosen for a game takes that game's place)
                    self.told_replace = true;
                    let what = match replaced[..] {
                        [one] => format!("the installed {one}"),
                        _ => format!("{} installed games", replaced.len()),
                    };
                    let said = format!("Replaces {what}. Install again to go on.");
                    self.status.change(|s| s.said = Some(said));
                    return;
                }
                self.install();
            }
            Some(_) => self.stop(),
        }
    }

    fn stop(&mut self) {
        if let Some(r) = &mut self.run
            && r.job.stop()
        {
            (self.log)("library: stopped by the player");
            self.status.change(|s| s.doing = Doing::Stopping);
        }
    }

    /// The Mods tab's Install mod: the chosen file's cars into the chosen game.
    fn add_mod(&mut self) {
        if self.run.is_some() {
            return self.stop();
        }
        let Some(file) = self.mod_pick.clone() else { return };
        self.said_more(None);
        let title = MOD_TITLES[self.mod_title().0];
        if !self.installed[title] {
            // (the row says what is needed first)
            return;
        }
        self.start_mod(Doing::Adding { at: title, percent: 0 }, |h, on| h.add_mod(TITLES[title].0, &file, on));
    }

    /// The installed mod shown taken out: asked twice.
    fn remove_mod(&mut self) {
        let Some(m) = self.mods.get(self.mod_shown).cloned().filter(|_| self.run.is_none()) else { return };
        if !self.told_remove {
            self.told_remove = true;
            let said = format!("Takes {} out of {}. Choose again to remove it.", m.name, TITLES[m.title].1);
            self.status.change(|s| s.mods.said = Some(said));
            return;
        }
        self.start_mod(Doing::Removing { at: m.title }, |h, on| h.remove_mod(TITLES[m.title].0, &m.tag, on));
    }

    fn start_mod(&mut self, doing: Doing, start: impl FnOnce(&Host, Lines) -> Result<Job, String>) {
        self.told_remove = false;
        self.status.change(|s| {
            s.said = None;
            s.mods.said = None;
        });
        self.begin(true, doing, start);
    }

    /// The game the chosen mod goes into (a place in [`MOD_TITLES`]), and for a folder what it says of itself: its
    /// game, which is that one, and its name.
    #[allow(clippy::type_complexity)]
    fn mod_title(&self) -> (usize, Option<(&PathBuf, Result<[String; 3], String>)>) {
        let folder = self.folder_picked().map(|f| (f, folder::named(f)));
        let own = match &folder {
            Some((_, Ok([game, ..]))) => MOD_TITLES.iter().position(|t| TITLES[*t].0 == game),
            _ => None,
        };
        (own.unwrap_or(self.mod_game), folder)
    }

    fn mods_dir(&self) -> PathBuf {
        found::mods_dir(&self.paths.roms)
    }

    /// The mod folder chosen on the Mod file row (None: a disc image, or nothing).
    fn folder_picked(&self) -> Option<&PathBuf> {
        self.mod_pick.as_ref().filter(|p| self.folders.contains(p))
    }

    /// What the rows of the player's own mods say: `to` on row `.0`, nothing on the other.
    fn said_more(&self, to: Option<(usize, String)>) {
        self.status.change(|s| {
            s.mods.more = Default::default();
            if let Some((k, line)) = to {
                s.mods.more[k] = Some(line);
            }
        });
    }

    /// What a short run of the installer said: its last line, and whether it went well.
    fn short_run(&self, said: Result<Said, String>) -> (String, bool) {
        match said {
            Ok(s) => {
                let line = s.line.unwrap_or_else(|| "The installer said nothing.".to_string());
                (self.log)(&format!("library: mod: {line}"));
                (line, s.ok)
            }
            Err(e) => (format!("The installer did not start: {e}"), false),
        }
    }

    /// The Mods tab's Export car and (`track`) Export track: the car or the course last driven written into a
    /// folder of its own in the MODS folder.
    fn export(&mut self, track: bool) {
        if self.run.is_some() {
            return;
        }
        let (row, what) = if track { (3, "track") } else { (0, "car") };
        let Some(car) = (if track { self.last_course.clone() } else { self.last.clone() }) else { return };
        if !found::exportable(&car.id) {
            return self.said_more(Some((row, format!("This {what} cannot be exported."))));
        }
        let dir = self.mods_dir();
        self.make_mods_dir();
        let folder = dir.join(&car.id);
        let (line, ok) = self.short_run(self.host.export(&car.title, &car.id, &folder, &car.name));
        self.folders = found::mod_folders(&dir);
        if ok && self.folders.contains(&folder) {
            self.mod_pick = Some(folder);
        }
        self.told_remove = false;
        self.show_picks();
        let line = if ok { format!("In {MODS}/{}. {line}", car.id) } else { line };
        self.said_more(Some((row, line)));
    }

    /// The Mods tab's Check mod: the folder chosen compared with the installed game, its `check.txt` written.
    fn check_mod(&mut self) {
        if self.run.is_some() {
            return;
        }
        let Some(folder) = self.folder_picked().cloned() else { return };
        let line = match folder::named(&folder) {
            Ok([game, ..]) => self.short_run(self.host.check(&game, &folder)).0,
            // (its mod.txt cannot be read: check.txt says so too, not what an earlier check found)
            Err(_) => folder::manifest_faults(&folder),
        };
        self.said_more(Some((1, line)));
    }

    /// The Mods tab's Share mod: the changes of the folder chosen written as one mod file beside it.
    fn share_mod(&mut self) {
        if self.run.is_some() {
            return;
        }
        let Some(folder) = self.folder_picked().filter(|f| !folder::is_pack(f)).cloned() else { return };
        let line = match folder::named(&folder) {
            Ok([game, ..]) => self.short_run(self.host.pack(&game, &folder)).0,
            Err(_) => folder::manifest_faults(&folder),
        };
        self.folders = found::mod_folders(&self.mods_dir());
        self.said_more(Some((2, line)));
    }

    /// The MODS folder, with its README, when it is not there.
    fn make_mods_dir(&self) {
        let dir = self.mods_dir();
        if let Err(e) = found::make_mods_dir(&dir) {
            (self.log)(&format!("library: {}: {e}", dir.display()));
        }
    }

    /// The file for the mod, the game it goes into or the installed mod shown: the next one or the one before.
    fn pick_mod(&mut self, a: Ask) {
        if self.run.is_some() {
            return;
        }
        let round = |at: usize, n: usize, step: i8| if step < 0 { (at + n - 1) % n } else { (at + 1) % n };
        match a {
            Ask::ModFile(step) => {
                // (the MODS folder as it is now: a mod file copied in while the page is open is offered)
                self.folders = found::mod_folders(&self.mods_dir());
                let all: Vec<PathBuf> = self.images.iter().chain(&self.folders).cloned().collect();
                self.mod_pick = next_image(&all, self.mod_pick.as_ref(), step);
                self.said_more(None);
            }
            // (a folder's game is the one it was exported from)
            Ask::ModGame(_) if self.folder_picked().is_some() => {}
            Ask::ModGame(step) => self.mod_game = round(self.mod_game, MOD_TITLES.len(), step),
            Ask::ModList(step) if !self.mods.is_empty() => {
                self.mod_shown = round(self.mod_shown, self.mods.len(), step);
            }
            _ => {}
        }
        self.told_remove = false;
        self.status.change(|s| s.mods.said = None);
        self.show_picks();
    }

    /// What is in the folders now.
    fn look(&mut self) {
        self.watch.look(&self.paths.roms);
        let found = found::look(&self.paths.roms, &self.paths.content);
        if let Some(e) = &found.unread {
            (self.log)(&format!("library: {e}"));
        }
        self.images = found.images;
        for p in &mut self.picks {
            *p = p.take().filter(|f| self.images.contains(f));
        }
        let is = found.titles.map(|how| match how {
            all::How::Missing => Is::Missing,
            all::How::Installed(f) => Is::Installed(f),
            all::How::Outdated(_) => Is::Old,
        });
        self.installed = std::array::from_fn(|i| matches!(is[i], Is::Installed(_)));
        self.told_replace = false;
        self.told_remove = false;
        self.folders = found.folders;
        self.mod_pick = self.mod_pick.take().filter(|f| self.images.contains(f) || self.folders.contains(f));
        let of = |t: usize| found.mods[t].iter().cloned().map(move |(tag, name)| Mod { title: t, tag, name });
        self.mods = MOD_TITLES.into_iter().flat_map(of).collect();
        self.mod_shown = self.mod_shown.min(self.mods.len().saturating_sub(1));
        let images = self.images.len();
        self.status.change(|s| {
            s.images = images;
            for (t, is) in s.titles.iter_mut().zip(is) {
                t.is = is;
            }
        });
        self.show_picks();
    }

    /// The chosen files as the page shows them: by name, with the folder where two have the same name.
    fn show_picks(&self) {
        let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let shown = |p: &PathBuf| {
            let n = name(p);
            match p.parent() {
                Some(d) if self.images.iter().filter(|i| name(i) == n).count() > 1 => format!("{}/{n}", name(d)),
                _ => n,
            }
        };
        let (mod_game, folder) = self.mod_title();
        let game = TITLES[MOD_TITLES[mod_game]].0;
        let label = |p: &PathBuf| match &folder {
            Some((_, Ok([_, tag, name]))) => (name.clone(), tag.clone()),
            Some((f, Err(_))) => (name(f), String::new()),
            None => {
                let ed = all::mod_name(game, p);
                (ed.label, ed.tag)
            }
        };
        let shown = |p: &PathBuf| if folder.is_some() { format!("{MODS}/{}", name(p)) } else { shown(p) };
        self.status.change(|s| {
            for (t, p) in s.titles.iter_mut().zip(&self.picks) {
                t.pick = p.as_ref().map(shown);
            }
            s.mods.pick = self.mod_pick.as_ref().map(|p| {
                let (name, tag) = label(p);
                Chosen { file: shown(p), name, tag }
            });
            s.mods.folder = folder.is_some();
            s.mods.game = mod_game;
            s.mods.installed = self.mods.clone();
            s.mods.shown = self.mod_shown;
        });
    }

    /// The next file for title `t`, or the one before: none, then the images by name, round and round.
    fn pick(&mut self, t: usize, step: i8) {
        if self.run.is_some() || t >= TITLES.len() {
            return;
        }
        self.picks[t] = next_image(&self.images, self.picks[t].as_ref(), step);
        self.told_replace = false;
        self.status.change(|s| {
            s.said = None;
            s.titles[t].failed = None;
        });
        self.show_picks();
    }

    /// The titles with a file chosen installed from it.
    fn install(&mut self) {
        if self.picks.iter().all(Option::is_none) {
            return;
        }
        self.told_replace = false;
        self.status.change(|s| {
            s.said = None;
            s.titles.iter_mut().for_each(|t| t.failed = None);
        });
        let picks = self.picks.clone();
        let chosen = move |h: &Host, on: Lines| {
            let picks = TITLES.iter().zip(&picks).filter_map(|(t, p)| p.as_deref().map(|p| (t.0, p)));
            h.install(&picks.collect::<Vec<_>>(), on)
        };
        self.begin(false, Doing::Installing { at: None, files: 0 }, chosen);
    }

    /// The installer started by `start`: whether it changes mods (`mods`), and what the page says meanwhile.
    fn begin(&mut self, mods: bool, doing: Doing, start: impl FnOnce(&Host, Lines) -> Result<Job, String>) {
        self.runs += 1;
        let (id, tx) = (self.runs, self.tx.clone());
        let on = move |e: Event| {
            let _ = tx.send(match e {
                Event::Line(l) => Msg::Line(id, l),
                Event::Ended => Msg::Ended(id),
            });
        };
        match start(&self.host, Box::new(on)) {
            Ok(job) => {
                self.run = Some(Run { id, job, wrote: false, end: None, mods });
                self.status.change(|s| s.doing = doing);
            }
            Err(e) => {
                (self.log)(&format!("library: {}: {e}", self.host.program.file.display()));
                self.status.change(|s| {
                    s.doing = Doing::Nothing;
                    let said = Some(format!("The installer did not start: {e}"));
                    let mods = matches!(doing, Doing::Adding { .. } | Doing::Removing { .. });
                    *(if mods { &mut s.mods.said } else { &mut s.said }) = said;
                });
            }
        }
    }

    fn line(&mut self, l: &str) {
        let Some(run) = self.run.as_mut() else { return };
        if !Report::is_progress(l) {
            (self.log)(&format!("library: {}", l.replace('\t', " ")));
        }
        let going = !run.job.stopped();
        // (a title's place in the installer's list is its place on the page)
        match Report::read(l) {
            Some(Report::Start(_) | Report::Failed { .. }) if run.mods => {}
            Some(Report::Part { title: at, done, of }) if going => {
                let percent = (done * 100 / of.max(1)).min(99);
                self.status.change(|s| s.doing = Doing::Adding { at, percent });
            }
            Some(Report::Added { cars, tracks }) => {
                run.wrote = true;
                let name = self.status.get().mods.pick.map(|p| p.name).unwrap_or_default();
                self.mod_pick = None;
                let said = match counted(cars, tracks) {
                    n if n.is_empty() => format!("{name} is added, but Arcade Mode has no place for its tracks."),
                    n => format!("{name}: {n} added."),
                };
                self.status.change(|s| s.mods.said = Some(said));
            }
            Some(Report::Removed) => {
                run.wrote = true;
                self.status.change(|s| s.mods.said = Some("The mod is removed.".into()));
            }
            Some(Report::Start(at)) if going => {
                self.status.change(|s| s.doing = Doing::Installing { at: Some(at), files: 0 });
            }
            Some(Report::Files(at, files)) if going => {
                self.status.change(|s| s.doing = Doing::Installing { at: Some(at), files });
            }
            Some(Report::Done { title: t, missing: partly }) => {
                run.wrote = true;
                self.picks[t] = None;
                // (what is on the disk is looked at when the run is over: until then, what it said)
                self.status.change(|s| {
                    let t = &mut s.titles[t];
                    (t.is, t.partly) = (Is::Installed(t.pick.take()), partly);
                });
                self.show_picks();
            }
            // (the file stays chosen: another one is a step away, and the same one may only have been copying still)
            Some(Report::Failed { title: t, why }) => self.status.change(|s| s.titles[t].failed = Some(why)),
            Some(Report::End(end)) => run.end = Some(end),
            _ => {}
        }
    }

    /// The run is over.
    fn ended(&mut self) {
        let Some(mut run) = self.run.take() else { return };
        run.job.wait();
        let stopped = run.job.stopped();
        let (end, wrote, mods) = (run.end, run.wrote, run.mods);
        // what is there now
        self.look();
        self.status.change(|s| {
            s.fresh |= wrote;
            s.doing = Doing::Nothing;
            if mods {
                s.mods.said = match end {
                    _ if stopped && !wrote => Some("Stopped. Nothing was changed.".to_string()),
                    Some(Ok(())) => s.mods.said.take(),
                    Some(Err(e)) => Some(e),
                    None => Some("The installer stopped before its end. Nothing was changed.".into()),
                };
                return;
            }
            let failed: Vec<&str> =
                TITLES.iter().zip(&s.titles).filter(|(_, f)| f.failed.is_some()).map(|(t, _)| t.1).collect();
            s.said = match end {
                _ if stopped => Some("Stopped. Install goes on with the game it was at.".to_string()),
                Some(Ok(())) => None,
                _ if !failed.is_empty() => Some(format!("Not installed: {}.", failed.join(", "))),
                Some(Err(e)) => Some(e),
                None => Some("The installer stopped before its end. Try again.".into()),
            };
        });
    }

    /// The game ends: the installer is told, and waited for a moment.
    fn end(&mut self) {
        if let Some(run) = self.run.take() {
            run.job.leave();
        }
    }
}

/// What a mod brought, as the page says it: so many cars and so many tracks, the ones there are none of left out.
fn counted(cars: u32, tracks: u32) -> String {
    let of = |n: u32, what: &str| match n {
        0 => None,
        1 => Some(format!("1 {what}")),
        n => Some(format!("{n} {what}s")),
    };
    [of(cars, "car"), of(tracks, "track")].into_iter().flatten().collect::<Vec<_>>().join(" and ")
}

#[cfg(all(test, unix))]
mod tests;
