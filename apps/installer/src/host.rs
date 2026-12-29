//! The installer run by a host program (the game) as a process of its own, so a crash, its memory and a stop never
//! reach the host.
//!
//! [`Host`] knows the installer's words. A long run ([`Host::install`], [`Host::add_mod`], [`Host::remove_mod`]) is
//! a [`Job`]: its lines ([`crate::report`]) come to the host as [`Event`]s from a thread of their own, and it stops
//! when its standard input closes, which is how [`Job::stop`] works and what happens by itself when the host is
//! gone. A short run ([`Host::export`], [`Host::check`], [`Host::pack`]) is waited for and gives its last sentence.

use std::ffi::{OsStr, OsString};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::time::{Duration, Instant};

use crate::Program;

/// How long a stopped run may take to end by itself before [`Job::end_if_late`] ends it.
pub const PATIENCE: Duration = Duration::from_secs(8);

/// How long [`Job::leave`] waits for the run to end by itself.
const LEAVE: Duration = Duration::from_secs(3);

/// The installer as the host starts it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Host {
    /// The program that holds the installer.
    pub program: Program,
    /// The content folder every run works in.
    pub content: PathBuf,
    /// How many threads an install or an added mod uses.
    pub threads: usize,
}

/// What a [`Job`] tells the host, in order: every line of its standard output, then its end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Line(String),
    Ended,
}

/// What a short run said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    /// Its last sentence (None: it wrote none).
    pub line: Option<String>,
    /// Whether it ended well.
    pub ok: bool,
}

/// `c` with no console window, and behind the host when both want the processor.
#[cfg(windows)]
fn quiet(c: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
    c.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
}

#[cfg(not(windows))]
fn quiet(_: &mut Command) {}

impl Host {
    /// The installer's `what` (`all`, `mod`) on the content folder; its other arguments go after.
    fn command(&self, what: &str) -> Command {
        let mut c = self.program.command();
        c.arg(what).arg(&self.content);
        c
    }

    fn threads(&self) -> [OsString; 2] {
        ["threads".into(), self.threads.to_string().into()]
    }

    /// Installs each title of `picks` (the title's folder name and its disc image) anew. `on` takes the run's
    /// events on another thread. Err: the run did not start.
    pub fn install(&self, picks: &[(&str, &Path)], on: impl FnMut(Event) + Send + 'static) -> Result<Job, String> {
        let mut c = self.command("all");
        c.args(self.threads()).arg("again");
        for (title, image) in picks {
            let mut word = OsString::from(format!("{title}="));
            word.push(image);
            c.arg(word);
        }
        Job::start(c, on)
    }

    /// Adds the mod `file` (a disc image, a mod folder or a mod file) to the installed `title`.
    pub fn add_mod(&self, title: &str, file: &Path, on: impl FnMut(Event) + Send + 'static) -> Result<Job, String> {
        let mut c = self.command("mod");
        c.args([title, "add"]).arg(file).args(self.threads());
        Job::start(c, on)
    }

    /// Takes the mod `tag` out of the installed `title`.
    pub fn remove_mod(&self, title: &str, tag: &str, on: impl FnMut(Event) + Send + 'static) -> Result<Job, String> {
        let mut c = self.command("mod");
        c.args([title, "remove", tag]);
        Job::start(c, on)
    }

    /// Writes the car or course `id` of `title` into the mod folder `folder`, named `name`.
    pub fn export(&self, title: &str, id: &str, folder: &Path, name: &str) -> Result<Said, String> {
        let words = [title, "export", id, "to"].map(OsStr::new);
        let named = ["name", name].map(OsStr::new);
        self.short(&[&words[..], &[folder.as_os_str()], &named[..]].concat())
    }

    /// Checks the mod folder or mod file `folder` against the installed `title`; its `check.txt` is written.
    pub fn check(&self, title: &str, folder: &Path) -> Result<Said, String> {
        self.short(&[title.as_ref(), "check".as_ref(), folder.as_ref()])
    }

    /// Writes the changes of the mod folder `folder` as one mod file beside it.
    pub fn pack(&self, title: &str, folder: &Path) -> Result<Said, String> {
        self.short(&[title.as_ref(), "pack".as_ref(), folder.as_ref()])
    }

    /// A short run of the installer's `mod` words, waited for. Err: it did not start.
    fn short(&self, args: &[&OsStr]) -> Result<Said, String> {
        let mut c = self.command("mod");
        c.args(args);
        c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
        quiet(&mut c);
        let o = c.output().map_err(|e| e.to_string())?;
        let text = String::from_utf8_lossy(&o.stdout);
        // (lines of words and tabs are the installer's log: the sentence is the one to show)
        let line = text.lines().rev().find(|l| !l.trim().is_empty() && !l.contains('\t'));
        Ok(Said { line: line.map(|l| l.trim().to_string()), ok: o.status.success() })
    }
}

/// A long run of the installer.
pub struct Job {
    child: Child,
    /// Its standard input: it stops when this closes (None: it was told to).
    hold: Option<ChildStdin>,
    stop_by: Option<Instant>,
}

impl Job {
    /// Starts `c` with `report watch`, its lines read on a thread of their own into `on`.
    fn start(mut c: Command, mut on: impl FnMut(Event) + Send + 'static) -> Result<Job, String> {
        c.args(["report", "watch"]);
        c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        quiet(&mut c);
        let mut child = c.spawn().map_err(|e| e.to_string())?;
        let (hold, lines) = (child.stdin.take(), child.stdout.take());
        let read = move || {
            if let Some(o) = lines {
                for l in BufReader::new(o).lines().map_while(Result::ok) {
                    on(Event::Line(l));
                }
            }
            on(Event::Ended);
        };
        match std::thread::Builder::new().name("library-read".into()).spawn(read) {
            Ok(_) => Ok(Job { child, hold, stop_by: None }),
            Err(e) => {
                let _ = child.kill();
                Err(e.to_string())
            }
        }
    }

    /// Tells the run to stop: it ends by itself, and [`Job::end_if_late`] ends it after [`PATIENCE`]. False: it
    /// was told already.
    pub fn stop(&mut self) -> bool {
        let told = self.hold.take().is_some();
        if told {
            self.stop_by = Some(Instant::now() + PATIENCE);
        }
        told
    }

    /// Whether the run was told to stop.
    pub fn stopped(&self) -> bool {
        self.hold.is_none()
    }

    /// Ends a stopped run that has not ended in time. True: it was ended now.
    pub fn end_if_late(&mut self) -> bool {
        let late = self.stop_by.is_some_and(|t| Instant::now() > t);
        if late {
            let _ = self.child.kill();
            self.stop_by = None;
        }
        late
    }

    /// Waits for the run's end, after its [`Event::Ended`].
    pub fn wait(&mut self) {
        // (its input is kept open until it has ended: it would take the closing for a stop)
        let _ = self.child.wait();
    }

    /// The host ends: the run is told to stop, waited for a moment, then ended.
    pub fn leave(mut self) {
        drop(self.hold.take());
        let until = Instant::now() + LEAVE;
        while Instant::now() < until {
            if !matches!(self.child.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
