//! Which graphics API the window opens on. A driver that crashes ends the program where no error can
//! be caught, so what is tried is written down first: the next start finds the try unfinished and leaves that API out.
//!
//! * The note is `graphics.txt` in the logs folder: the graphics cards and drivers it was written for, and a line an API.
//!   Before an API's adapters are listed, before its device is opened and before the first picture, its line says so;
//!   once [`PROVEN`] pictures were shown it says `good`.
//! * An API is left out at [`LIMIT`] points. A start that ended while the adapters were listed or the device was opened
//!   gives two where the API never worked here: that takes a moment, and nothing but a driver ends the game in it. Any
//!   other unfinished start gives one (the menu loads before the first picture, long enough to be ended by hand; and what
//!   worked yesterday gets a second chance), so it takes two in a row. A picture shown takes all points away.
//! * An error that came back, a window closed and any other orderly end are no crash: [`Tries`] puts the line back as it
//!   was when it is dropped. (Not in a panic: that is one.)
//! * Each API is tried alone, so a crash in one is written on its own line; hardware on all of them first, then software.
//! * With every API left out all are tried again. Another graphics card or driver forgets the note, as does the row in
//!   Options. The one the player chose (`graphics = `) is always tried first.

use std::path::{Path, PathBuf};

use engine_render::{AdapterChoice, Backend, OpenStage};

/// The note's file, in the logs folder.
pub(crate) const FILE: &str = "graphics.txt";
/// The points at which an API is left out.
const LIMIT: u8 = 2;
/// Pictures shown before the API is good: the first is on the screen for sure once the window gives the image for the third
/// (two may be on their way).
const PROVEN: u32 = 3;

/// The APIs of this system in the order they are tried.
pub(crate) fn order() -> &'static [Backend] {
    if cfg!(windows) {
        &[Backend::Dx12, Backend::Vulkan, Backend::Gl]
    } else if cfg!(target_os = "macos") {
        &[Backend::Metal]
    } else {
        &[Backend::Vulkan, Backend::Gl]
    }
}

/// An API's word in the note and in `game.cfg`.
fn word(b: Backend) -> &'static str {
    match b {
        Backend::Auto => "auto",
        Backend::Vulkan => "vulkan",
        Backend::Dx12 => "dx12",
        Backend::Metal => "metal",
        Backend::Gl => "gl",
    }
}

const ALL: [Backend; 4] = [Backend::Dx12, Backend::Vulkan, Backend::Metal, Backend::Gl];

/// What a try was doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Listing,
    Device,
    Picture,
}

impl Stage {
    const ALL: [Stage; 3] = [Stage::Listing, Stage::Device, Stage::Picture];

    fn word(self) -> &'static str {
        match self {
            Stage::Listing => "listing",
            Stage::Device => "device",
            Stage::Picture => "picture",
        }
    }

    /// In words, for the log.
    fn said(self) -> &'static str {
        match self {
            Stage::Listing => "while its graphics cards were listed",
            Stage::Device => "while the graphics card was opened",
            Stage::Picture => "before the first picture was shown",
        }
    }
}

/// An API's line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Line {
    /// It showed pictures on this machine.
    good: bool,
    /// The points of the tries since that did not end.
    points: u8,
    /// A try going on (in a note just read: one that never ended).
    trying: Option<Stage>,
}

impl Line {
    fn text(&self) -> String {
        let mut v = vec![if self.good { "good" } else { "new" }.to_string(), self.points.to_string()];
        v.extend(self.trying.map(|s| format!("trying {}", s.word())));
        v.join(" ")
    }

    /// None: not a line of the game's own (left out, as if the API was never tried).
    fn parse(s: &str) -> Option<Line> {
        let w: Vec<&str> = s.split_whitespace().collect();
        let (good, points, rest) = match w[..] {
            ["good", n, ref rest @ ..] => (true, n, rest),
            ["new", n, ref rest @ ..] => (false, n, rest),
            _ => return None,
        };
        let trying = match rest {
            [] => None,
            ["trying", s] => Some(Stage::ALL.into_iter().find(|x| x.word() == *s)?),
            _ => return None,
        };
        Some(Line { good, points: points.parse().ok()?, trying })
    }
}

/// The note as it is on the disk.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Note {
    /// The graphics cards and drivers it is about.
    cards: String,
    lines: Vec<(Backend, Line)>,
}

impl Note {
    fn read(file: &Path) -> Note {
        let mut n = Note::default();
        for l in std::fs::read_to_string(file).unwrap_or_default().lines().filter(|l| !l.starts_with('#')) {
            let Some((k, v)) = l.split_once('=').map(|(k, v)| (k.trim(), v.trim())) else { continue };
            if k == "cards" {
                n.cards = v.into();
            } else if let (Some(b), Some(l)) = (ALL.into_iter().find(|b| word(*b) == k), Line::parse(v)) {
                n.put(b, l);
            }
        }
        n
    }

    fn of(&self, b: Backend) -> Line {
        self.lines.iter().find(|l| l.0 == b).map_or(Line::default(), |l| l.1)
    }

    fn put(&mut self, b: Backend, l: Line) {
        match self.lines.iter_mut().find(|x| x.0 == b) {
            Some(x) => x.1 = l,
            None => self.lines.push((b, l)),
        }
    }

    /// On the disk when this returns: the next thing done may end the program.
    fn write(&self, file: &Path) -> std::io::Result<()> {
        let mut t = String::from("# Which graphics APIs work on this computer. Delete this file to try all of them again.\n");
        t.push_str(&format!("cards = {}\n", self.cards));
        for (b, l) in &self.lines {
            t.push_str(&format!("{} = {}\n", word(*b), l.text()));
        }
        engine_storage::replace(file, t.as_bytes())
    }
}

/// The tries of one start.
pub(crate) struct Tries {
    file: PathBuf,
    cards: String,
    log: fn(&str),
    /// The APIs to try, in order.
    pub(crate) go: Vec<Backend>,
    /// Those left out.
    pub(crate) left: Vec<Backend>,
    /// What the player is told once the menu shows (None: nothing new).
    pub(crate) told: Option<String>,
    /// The try going on, and its line before it.
    now: Option<(Backend, Line)>,
    /// Pictures shown by it.
    shown: u32,
    /// A write failed (said once).
    unwritten: bool,
}

impl Tries {
    /// What the note `file` says about a machine with `cards` (empty: not known, so the note counts), and which of the APIs
    /// `order` to try. `chosen`: the player's.
    pub(crate) fn new(file: PathBuf, cards: String, order: &[Backend], chosen: Backend, log: fn(&str)) -> Tries {
        let mut note = Note::read(&file);
        let mut t = Tries { file, cards, log, go: Vec::new(), left: Vec::new(), told: None, now: None, shown: 0, unwritten: false };
        if !note.lines.is_empty() && !t.cards.is_empty() && note.cards != t.cards {
            log("graphics: another graphics card or driver than last time; what was noted is forgotten");
            note = Note::default();
        }
        note.cards = t.cards.clone();
        let before = note.clone();
        let mut new = None;
        for b in order {
            let mut l = note.of(*b);
            if let Some(stage) = l.trying.take() {
                l.points = l.points.saturating_add(if !l.good && stage != Stage::Picture { LIMIT } else { 1 });
                log(&format!("graphics: the last start with {} ended {}", b.name(), stage.said()));
                note.put(*b, l);
                if l.points >= LIMIT {
                    new = Some(*b);
                }
            }
        }
        let out = |b: &Backend| note.of(*b).points >= LIMIT;
        let (mut left, mut go): (Vec<Backend>, Vec<Backend>) = order.iter().partition(|b| out(b));
        if go.is_empty() {
            log("graphics: no graphics API worked the last times; all are tried again");
            t.told = Some("No graphics API worked the last times, so all were tried again.".into());
            for b in order {
                note.put(*b, Line { points: 0, ..note.of(*b) });
            }
            (go, left) = (order.to_vec(), Vec::new());
        } else {
            for b in &left {
                log(&format!(
                    "graphics: {} is left out: it ended the game before it showed a picture ({FILE}; Options, Display tries it again)",
                    b.name()
                ));
            }
        }
        if chosen != Backend::Auto {
            log(&format!("graphics: {} first (game.cfg)", chosen.name()));
            go.retain(|b| *b != chosen);
            go.insert(0, chosen);
            left.retain(|b| *b != chosen);
        }
        if let Some(b) = new.filter(|b| !go.contains(b)) {
            t.told = Some(format!("{} stopped the game, so it is left out now. Options, Display tries it again.", b.name()));
        }
        (t.go, t.left) = (go, left);
        if note != before {
            t.keep(&note);
        }
        t
    }

    fn keep(&mut self, n: &Note) {
        if let Err(e) = n.write(&self.file)
            && !std::mem::replace(&mut self.unwritten, true)
        {
            (self.log)(&format!("graphics: {}: {e}; a crash would not be remembered", self.file.display()));
        }
    }

    /// `b`'s line alone: another start of the game at the same time has its own in the file.
    fn put(&mut self, b: Backend, l: Line) {
        let mut n = Note::read(&self.file);
        n.cards = self.cards.clone();
        n.put(b, l);
        self.keep(&n);
    }

    fn at(&mut self, b: Backend, stage: Stage) {
        let was = match self.now {
            Some((x, l)) if x == b => l,
            _ => {
                let l = Line { trying: None, ..Note::read(&self.file).of(b) };
                self.now = Some((b, l));
                l
            }
        };
        self.put(b, Line { trying: Some(stage), ..was });
        (self.log)(&format!("graphics: {}: {}", b.name(), stage.word()));
        // (a crash takes the lines the writer still holds with it)
        let _ = engine_storage::writer::flush(std::time::Duration::from_secs(2));
    }

    /// The try going on ended without a crash and without a picture: its line as it was.
    fn undo(&mut self) {
        if let Some((b, l)) = self.now.take() {
            self.put(b, l);
        }
    }

    /// Opens the first API that gives a device: `open` with an API, which adapters of it, and what to call before its device
    /// is opened. With `adapter` Auto every API's hardware comes before any software. The error: why none did.
    pub(crate) fn open<T>(
        &mut self,
        adapter: &AdapterChoice,
        mut open: impl FnMut(Backend, AdapterChoice, &mut dyn FnMut(OpenStage)) -> Result<T, String>,
    ) -> Result<T, String> {
        let passes = match adapter {
            AdapterChoice::Auto => vec![AdapterChoice::Hardware, AdapterChoice::Software],
            a => vec![a.clone()],
        };
        let mut why = Vec::new();
        for pass in passes {
            for b in self.go.clone() {
                self.at(b, Stage::Listing);
                let got = open(b, pass.clone(), &mut |s| match s {
                    OpenStage::Device => self.at(b, Stage::Device),
                });
                match got {
                    Ok(t) => {
                        self.at(b, Stage::Picture);
                        return Ok(t);
                    }
                    Err(e) => {
                        self.undo();
                        (self.log)(&format!("graphics: {} not used: {e}", b.name()));
                        why.push(format!("{}: {e}", b.name()));
                    }
                }
            }
        }
        Err(format!("no graphics API could be used. {}", why.join("; ")))
    }

    /// A picture was shown; the API is good after [`PROVEN`]. True: just now.
    pub(crate) fn pictured(&mut self) -> bool {
        let Some((b, _)) = self.now else { return false };
        self.shown += 1;
        if self.shown < PROVEN {
            return false;
        }
        self.now = None;
        self.put(b, Line { good: true, points: 0, trying: None });
        (self.log)(&format!("graphics: {} is good", b.name()));
        true
    }

    /// The graphics card was lost, or drawing failed, before the API was good: as a crash, for the next start.
    pub(crate) fn failed(&mut self) {
        if self.now.take().is_some() {
            (self.log)("graphics: it failed before the first picture; the next start counts that");
        }
    }
}

impl Drop for Tries {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            self.undo();
        }
    }
}

/// Options' "Try all again": the note is forgotten, so the next start begins with the first API.
pub(crate) fn forget(file: &Path) -> Result<(), String> {
    match std::fs::remove_file(file) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("{}: {e}", file.display())),
        _ => Ok(()),
    }
}

/// The graphics cards and their drivers in one line, found without loading a driver (empty: not known).
#[cfg(windows)]
pub(crate) fn cards() -> String {
    use winsafe::{HKEY, RegistryValue, co};
    // (Windows' list of display adapters: a key each with its name and its driver's version)
    const CLASS: &str = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";
    let open = |k: &str| HKEY::LOCAL_MACHINE.RegOpenKeyEx(Some(k), co::REG_OPTION::default(), co::KEY::READ);
    let mut v = Vec::new();
    for k in 0..32 {
        let Ok(key) = open(&format!(r"{CLASS}\{k:04}")) else { continue };
        let text = |name: &str| match key.RegQueryValueEx(Some(name)) {
            Ok(RegistryValue::Sz(s)) => s,
            _ => String::new(),
        };
        v.push(format!("{} {}", text("DriverDesc"), text("DriverVersion")));
    }
    one_line(v)
}

/// The graphics cards and their drivers in one line, found without loading a driver (empty: not known).
#[cfg(not(windows))]
pub(crate) fn cards() -> String {
    let read = |p: PathBuf| std::fs::read_to_string(p).map(|s| s.trim().to_string()).ok();
    let files = |d: &str| -> Vec<PathBuf> {
        std::fs::read_dir(d).map(|r| r.flatten().map(|e| e.path()).collect()).unwrap_or_default()
    };
    let mut v: Vec<String> = files("/sys/class/drm")
        .into_iter()
        .filter_map(|d| Some(format!("{}:{}", read(d.join("device/vendor"))?, read(d.join("device/device"))?)))
        .collect();
    v.extend(read("/sys/module/nvidia/version".into()).map(|s| format!("nvidia {s}")));
    // (the Vulkan drivers' own files: an update writes them anew)
    for f in files("/usr/share/vulkan/icd.d").into_iter().chain(files("/etc/vulkan/icd.d")) {
        let time = std::fs::metadata(&f).and_then(|m| m.modified()).ok();
        let secs = time.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
        v.push(format!("{} {secs}", f.file_name().unwrap_or_default().to_string_lossy()));
    }
    one_line(v)
}

fn one_line(mut v: Vec<String>) -> String {
    v.sort();
    v.dedup();
    v.join("; ").replace(['\n', '\r'], " ").trim().to_string()
}

#[cfg(test)]
mod tests;
