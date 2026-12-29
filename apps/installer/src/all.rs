//! `ovol-install all <content folder> gt2=<image> gt1=<image> ...`: the disc images the player chose, each installed as
//! the title they said it is, into a folder of its own (`<content>/gt1` .. `gt4`), GT2 first (the other games' part
//! options are measured on it). Nothing is asked of an image: the title only says how it is read, and an image that does
//! not hold what is read is an error for that title. Each is installed by this same program ([`Program`]) in a process
//! of its own, its lines kept in `<content>/install-<title>.log`.
//!
//! **An install never harms what is installed.** It writes into `<content>/<title>.new`; only a finished one (its
//! `installed.txt` is written last) takes the old folder's place ([`put_in_place`]). With `report` the game is running and
//! has the old files open, so a new install of a title that was there waits in `<title>.new` until the game starts again
//! ([`settle`]). One that fails or is stopped is thrown away ([`tidy`]).
//!
//! `installed.txt` says which file a title came from and the versions of the game's own content in it. A title already
//! installed from a file of that name at the same versions is left as it is, so a run can be stopped and started again;
//! with `again` (the game: the player chose the file) it is installed anew.
//!
//! **For the program that started the run** ([`Say::Lines`]): `all ... report` says how far it is as lines on standard
//! output ([`crate::report`]). What is installed and which images there are, that program asks of this library
//! ([`images`], [`state`]).
//!
//! **A mod's cars and tracks** go into an installed title ([`change`], `mod ... add` and `mod ... remove`):
//! its folder is copied to `<title>.add` with the change made in the copy, and the finished copy waits as `<title>.new`
//! like a new install. The log is `mod-<title>.log`. With `report` its steps are lines too.
//!
//! With the word `watch` the run stops, the install under way with it, when its standard input closes: the game holds the
//! other end, so nothing goes on installing after the game is gone, however it went. The process of each disc always
//! watches this one the same way.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use title_disc::edition::{self, Edition};
use ovol::io::lock::{InstallState, install_state};
use ovol::models::container::volume::VolumeName;
use title_gt2::parts;

use crate::Program;
use crate::report::{field, line};

/// The titles in the order they are installed, their folders and their names.
pub const TITLES: [(&str, &str); 4] =
    [("gt2", "Gran Turismo 2"), ("gt1", "Gran Turismo"), ("gt3", "Gran Turismo 3"), ("gt4", "Gran Turismo 4")];

/// The disc images in `dir` and the folders in it, sorted: a `.bin` beside its `.cue` is that image's.
pub fn images(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut v = Vec::new();
    let read = |d: &Path| -> Result<Vec<PathBuf>, String> {
        let say = |e: std::io::Error| format!("{}: {e}", d.display());
        Ok(std::fs::read_dir(d).map_err(say)?.filter_map(|e| e.ok().map(|e| e.path())).collect())
    };
    let mut files = read(dir)?;
    let folders: Vec<PathBuf> = files.iter().filter(|p| p.is_dir()).cloned().collect();
    for f in folders {
        files.extend(read(&f)?);
    }
    let is = |p: &Path, x: &str| p.extension().is_some_and(|e| e.eq_ignore_ascii_case(x));
    let cues: Vec<PathBuf> = files.iter().filter(|p| is(p, "cue")).cloned().collect();
    // (a .bin any .cue beside it names is that .cue's: the sheets are read for their files)
    let named: Vec<PathBuf> = cues
        .iter()
        .flat_map(|c| {
            let text = String::from_utf8_lossy(&std::fs::read(c).unwrap_or_default()).into_owned();
            let dir = c.parent().map(Path::to_path_buf).unwrap_or_default();
            text.lines().filter_map(|l| l.split('"').nth(1)).map(|n| dir.join(n)).collect::<Vec<_>>()
        })
        .collect();
    for p in files {
        if p.is_file() && (is(&p, "cue") || is(&p, "iso") || (is(&p, "bin") && !named.contains(&p))) {
            v.push(p);
        }
    }
    v.sort();
    Ok(v)
}

/// The versions of everything an install of `title` writes, as text: a newer one installs again. The other games carry
/// GT2's too (their part options are measured on it). Not the program itself: the Windows and Linux builds write the same.
fn version(title: &str) -> String {
    let gt2 = [title_gt2::install::VERSION, title_gt2::install::MENU_VERSION, parts::VERSION, ovol::insert::VERSION];
    let own = match title {
        "gt1" => {
            use title_gt1::{cars, course::splice, install};
            vec![install::VERSION, install::MENU_VERSION, cars::VERSION, splice::VERSION]
        }
        "gt3" => {
            use title_gt3::install;
            vec![install::VERSION, install::DATA_VERSION, install::MENU_VERSION]
        }
        "gt4" => {
            use title_gt4::{data, install};
            vec![install::VERSION, data::VERSION, install::MENU_VERSION]
        }
        _ => Vec::new(),
    };
    gt2.iter().chain(&own).map(u32::to_string).collect::<Vec<_>>().join(".")
}

/// The title `t` as a volume: mods can be added to each.
pub fn with_mods(t: &str) -> Option<VolumeName> {
    [VolumeName::Gt1, VolumeName::Gt2, VolumeName::Gt3, VolumeName::Gt4].into_iter().find(|v| v.dir() == t)
}

/// The mods installed in title `t`: tag and label.
pub fn mods(content: &Path, t: &str) -> Vec<(String, String)> {
    let Some(v) = with_mods(t) else { return Vec::new() };
    crate::edition::installed(&newest(content, t), v).map(|e| e.1).unwrap_or_default()
}

/// The name of title `t`.
pub(crate) fn full_name(t: &str) -> &str {
    TITLES.iter().find(|x| x.0 == t).map_or(t, |x| x.1)
}

/// The file in a title's folder that says it is installed.
const MARK: &str = "installed.txt";

/// What [`MARK`] says: the file it came from and the versions.
fn says(title: &str, file: &str) -> String {
    format!("file {}\nversion {}\n", field(file), version(title))
}

/// How a title is in the content folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum How {
    /// Not there, or not whole.
    #[default]
    Missing,
    /// There; the file it came from when that is known.
    Installed(Option<String>),
    /// There, but this program makes other files from the same disc.
    Outdated(Option<String>),
}

/// The folder a title's new install is made in, and the one the old install waits in while it is replaced.
fn beside(content: &Path, t: &str, what: &str) -> PathBuf {
    content.join(format!("{t}.{what}"))
}

/// The folder title `t`'s newest finished install is in: the one waiting to take its place, else its own.
pub(crate) fn newest(content: &Path, t: &str) -> PathBuf {
    let new = beside(content, t, "new");
    if new.join(MARK).is_file() { new } else { content.join(t) }
}

/// How title `t` is in `content`.
pub fn state(content: &Path, t: &str) -> How {
    let root = newest(content, t);
    let dir = root.join(t);
    if !dir.is_dir() || !matches!(install_state(&dir), Ok(InstallState::Idle)) {
        return How::Missing;
    }
    // (with no mark: installed some other way, and nothing here can tell its age)
    let was = std::fs::read_to_string(root.join(MARK)).unwrap_or_default();
    let line = |key: &str| was.lines().find_map(|l| l.strip_prefix(key)).map(str::to_string);
    let file = line("file ");
    match line("version ") {
        Some(v) if v != version(t) => How::Outdated(file),
        _ => How::Installed(file),
    }
}

/// Does `f` until it works, at most for `most`: on Windows a folder cannot be moved while something has a file in it open
/// (the game that started this one is still ending, a virus scanner).
fn patiently(most: Duration, mut f: impl FnMut() -> std::io::Result<()>) -> std::io::Result<()> {
    let most = disk::patience(most);
    let began = std::time::Instant::now();
    loop {
        match f() {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound && began.elapsed() < most => {
                std::thread::sleep(Duration::from_millis(200));
            }
            r => return r,
        }
    }
}

/// What moves and deletes the folders of installs. The tests have their own, which can end at any of its steps.
#[cfg(not(test))]
mod disk {
    pub use std::fs::{remove_dir_all, remove_file, rename};

    pub fn patience(most: std::time::Duration) -> std::time::Duration {
        most
    }
}
#[cfg(test)]
use tests::disk;

/// Deletes the folder `dir` of an install: what says that it is whole ([`MARK`]) goes first, so a delete that is cut short
/// or that a file held open stops half way never leaves a folder that looks whole.
fn discard(dir: &Path) -> std::io::Result<()> {
    let there = |r: std::io::Result<()>| match r {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    };
    let mark = dir.join(MARK);
    there(disk::remove_file(&mark))?;
    there(disk::remove_dir_all(dir))
}

/// Moves the install waiting in `<t>.new` out of the way, to `<t>.gone`, for another one to take its place there. Until
/// that one is whole this one is only moved, so a stop in between loses nothing ([`tidy`] puts it back).
fn set_aside(content: &Path, t: &str) -> std::io::Result<PathBuf> {
    let (new, gone) = (beside(content, t, "new"), beside(content, t, "gone"));
    patiently(Duration::from_secs(3), || discard(&gone))?;
    if new.exists() {
        patiently(Duration::from_secs(6), || disk::rename(&new, &gone))?;
    }
    Ok(gone)
}

/// The finished install waiting in `<t>.new` put in place of the old one. What fails leaves the old one where it was and
/// the new one waiting.
fn put_in_place(content: &Path, t: &str, most: Duration) -> Result<(), String> {
    let (now, new, old) = (content.join(t), beside(content, t, "new"), beside(content, t, "old"));
    let say = |e: std::io::Error| format!("{}: {e}", now.display());
    if now.exists() {
        patiently(most, || discard(&old)).map_err(say)?;
        patiently(most, || disk::rename(&now, &old)).map_err(say)?;
    }
    if let Err(e) = patiently(most, || disk::rename(&new, &now)) {
        if old.exists() {
            let _ = disk::rename(&old, &now);
        }
        return Err(say(e));
    }
    // (what cannot be removed now goes the next time)
    let _ = patiently(most, || discard(&old));
    Ok(())
}

/// Clears away what stopped installs left in `content`: the folders of unfinished ones and of replaced ones. An install
/// under way is left alone.
pub fn tidy(content: &Path) {
    for (t, _) in TITLES {
        let (new, old, gone) = (beside(content, t, "new"), beside(content, t, "old"), beside(content, t, "gone"));
        // (a mod's copy that was not finished; one that is being written is left alone)
        let add = beside(content, t, "add");
        if add.is_dir() && !matches!(install_state(&add.join(t)), Ok(InstallState::Installing(_))) {
            let _ = discard(&add);
        }
        let stopped = matches!(install_state(&new.join(t)), Ok(InstallState::Incomplete(_)));
        if new.is_dir() && !new.join(MARK).is_file() && stopped {
            let _ = discard(&new);
        }
        if gone.join(MARK).is_file() && !new.exists() {
            // (stopped before the one that was to take its place was there)
            let _ = disk::rename(&gone, &new);
        } else if gone.is_dir() {
            let _ = discard(&gone);
        }
        if old.is_dir() {
            let now = content.join(t);
            if now.is_dir() {
                let _ = discard(&old);
            } else if !new.join(MARK).is_file() {
                // (stopped between the two moves)
                let _ = disk::rename(&old, &now);
            }
        }
    }
}

/// Before the game opens its content: the installs that waited for this take their places. A line for each, for the log.
pub fn settle(content: &Path) -> Vec<String> {
    tidy(content);
    let mut said = Vec::new();
    for (t, full) in TITLES {
        if beside(content, t, "new").join(MARK).is_file() {
            said.push(match put_in_place(content, t, Duration::from_secs(6)) {
                Ok(()) => format!("{full}: the new install is in place"),
                Err(e) => format!("{full}: the new install waits, the old one is used: {e}"),
            });
        }
    }
    tidy(content);
    said
}

/// Who reads the lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Say {
    /// A person at a console.
    Person,
    /// The game.
    Lines,
}

/// The disc being installed, for who stops the run.
#[derive(Default)]
struct Under {
    child: Option<Child>,
    stopped: bool,
}

type Work = Arc<Mutex<Under>>;

fn lock(w: &Work) -> MutexGuard<'_, Under> {
    w.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs `then` when this process's standard input closes.
pub fn when_closed(then: impl FnOnce() + Send + 'static) -> Result<(), String> {
    let wait = move || {
        let mut b = [0u8; 64];
        let mut input = std::io::stdin().lock();
        loop {
            match input.read(&mut b) {
                Ok(0) => break,
                Err(e) if e.kind() != std::io::ErrorKind::Interrupted => break,
                _ => {}
            }
        }
        then();
    };
    std::thread::Builder::new().name("watch".into()).spawn(wait).map(|_| ()).map_err(|e| e.to_string())
}

/// The exit code of a run that was stopped.
pub const STOPPED: i32 = 3;

/// The exit code of an install that is whole but for things that could not be read.
pub const PARTLY: i32 = 4;

/// An image and the title the player said it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pick {
    pub title: &'static str,
    pub image: PathBuf,
}

/// The picks among the arguments (`gt2=<image>`), in the order they are installed.
pub fn picks(args: &[String]) -> Vec<Pick> {
    let of = |t: &'static str| {
        let image = args.iter().find_map(|a| a.strip_prefix(t)?.strip_prefix('='))?;
        Some(Pick { title: t, image: image.into() })
    };
    TITLES.iter().filter_map(|t| of(t.0)).collect()
}

/// How a run is done.
#[derive(Clone, Copy, Debug)]
pub struct Run {
    pub threads: usize,
    pub say: Say,
    /// It stops when the standard input closes.
    pub watch: bool,
    /// Titles already installed from the same file too.
    pub again: bool,
}

/// Ends the process under way and this one when the standard input closes.
fn stop_when_closed(work: &Work) -> Result<(), String> {
    let work = work.clone();
    when_closed(move || {
        let mut w = lock(&work);
        w.stopped = true;
        if let Some(c) = &mut w.child {
            let _ = c.kill();
            let _ = c.wait();
        }
        // (the lock is kept: nothing else begins)
        std::process::exit(STOPPED);
    })
}

/// Installs `picks` into `content`, each by `program`. Ok: every one is installed.
pub fn run(content: &Path, picks: &[Pick], how: Run, program: &Program) -> Result<(), String> {
    let say = how.say;
    let work = Work::default();
    if how.watch {
        stop_when_closed(&work)?;
    }
    let person = say == Say::Person;
    if picks.is_empty() {
        return Err("No file was chosen: gt2=<image> gt1=<image> gt3=<image> gt4=<image>.".into());
    }
    std::fs::create_dir_all(content).map_err(|e| format!("{}: {e}", content.display()))?;
    tidy(content);
    let gt2_now = || matches!(state(content, "gt2"), How::Installed(_));
    if picks[0].title != "gt2" {
        match state(content, "gt2") {
            How::Installed(_) => {}
            How::Missing => return Err("Gran Turismo 2 is needed first: the other games build on it.".into()),
            How::Outdated(_) => return Err("Gran Turismo 2 needs installing again first: the others build on it.".into()),
        }
    }
    let mut failed = Vec::new();
    for Pick { title: t, image } in picks {
        let full = full_name(t);
        let file = image.file_name().map(|n| field(&n.to_string_lossy())).unwrap_or_default();
        if !how.again && state(content, t) == How::Installed(Some(file.clone())) {
            match say {
                Say::Person => println!("{full}: already installed"),
                Say::Lines => line(&["kept", t]),
            }
            continue;
        }
        if !person {
            line(&["start", t]);
        }
        let done = install(content, t, image, &file, how, program, &work);
        match (&done, say) {
            (Ok(missing), Say::Person) => {
                println!("\r{full}: installed{}", " ".repeat(40));
                missing.iter().for_each(|m| println!("  not all of it: {m}"));
            }
            (Ok(missing), Say::Lines) => line(&["done", t, missing.as_deref().unwrap_or("")]),
            (Err(e), Say::Person) => println!("\r{full}: NOT installed: {e}"),
            (Err(e), Say::Lines) => line(&["failed", t, e]),
        }
        if done.is_err() {
            failed.push(full);
            if *t == "gt2" && !gt2_now() {
                break;
            }
        }
    }
    if failed.is_empty() {
        if person {
            println!("\nAll done. Start the game.");
        }
        Ok(())
    } else {
        Err(format!("Not installed: {}. The logs are in {}.", failed.join(", "), content.display()))
    }
}

/// One title installed from `image` beside the old one, and put in its place. Ok: what could not be read, when
/// something could not.
fn install(
    content: &Path,
    t: &str,
    image: &Path,
    file: &str,
    how: Run,
    program: &Program,
    work: &Work,
) -> Result<Option<String>, String> {
    let new = beside(content, t, "new");
    let say = |e: std::io::Error| format!("{}: {e}", new.display());
    let _ = discard(&set_aside(content, t).map_err(say)?);
    let gt2 = newest(content, "gt2");
    let note = |(tag, label): (String, String)| {
        format!("N\t{t}\tthe cars and tracks of edition {tag} ({label}) are not in the new install: add them again")
    };
    let notes: Vec<String> = mods(content, t).into_iter().map(note).collect();
    let done = one(t, disc_command(program, t, image, &new, &gt2, how.threads), content, how.say, &notes, work)
        .and_then(|missing| std::fs::write(new.join(MARK), says(t, file)).map(|()| missing).map_err(say));
    match done {
        Ok(missing) => {
            // (the game has the old files open: its next start does this)
            if how.say == Say::Person || !content.join(t).exists() {
                put_in_place(content, t, Duration::from_secs(6))?;
            }
            Ok(missing)
        }
        Err(e) => {
            let _ = patiently(Duration::from_secs(3), || discard(&new));
            Err(e)
        }
    }
}

/// `program` as the installer of one disc into `to`.
fn disc_command(program: &Program, t: &str, image: &Path, to: &Path, gt2: &Path, threads: usize) -> Command {
    let mut c = program.command();
    c.arg(image).arg(to).args(["as", t, "threads", &threads.to_string(), "watch"]);
    if t != "gt2" {
        c.arg("gt2").arg(gt2);
    }
    c
}

/// What the mod in file `image` for `title` is called: its name and its tag, from the file's name.
pub fn mod_name(title: &str, image: &Path) -> Edition {
    let file = image.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    edition::named(&file, full_name(title))
}

/// What [`change`] does to a title's mods.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    /// The cars and tracks of this disc image added, under this name.
    Add(PathBuf, Edition),
    /// The mod of this tag taken out.
    Remove(String),
}

/// A mod added to a title or taken out of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub title: &'static str,
    pub what: What,
}

impl Change {
    /// From the words after `mod <content folder>`. Without `label` the mod is named after its file.
    pub fn of(args: &[String]) -> Result<Change, String> {
        let word = |k: usize| args.get(k).map(String::as_str).unwrap_or_default();
        let title = with_mods(word(0)).ok_or("Mods can be added to gt1, gt2, gt3 and gt4.")?.dir();
        let what = match (word(1), word(2)) {
            (_, "") => return Err("mod <content folder> gt1|gt2|gt3|gt4 add <image> | remove <tag>".into()),
            ("add", image) => {
                let image = PathBuf::from(image);
                let label = args.windows(2).find(|w| w[0] == "label").map(|w| PathBuf::from(format!("{}.", w[1])));
                // (a mod folder names itself in its mod.txt)
                let ed = match image.is_dir() || crate::folder::is_pack(&image) {
                    true => crate::folder::edition_of(&image)?,
                    false => mod_name(title, label.as_deref().unwrap_or(&image)),
                };
                What::Add(image, ed)
            }
            ("remove", tag) => What::Remove(tag.to_string()),
            (w, _) => return Err(format!("mod: {w}: add or remove is expected")),
        };
        Ok(Change { title, what })
    }

    /// `program` as what makes the change of the title's folder `from` in a copy at `to`; `gt2`: GT2's folder.
    fn command(&self, program: &Program, from: &Path, to: &Path, gt2: &Path, threads: usize) -> Command {
        let mut c = program.command();
        match &self.what {
            What::Add(image, ed) => {
                c.arg(image).arg(from).args(["edition", &ed.tag, "label", &ed.label, "as", self.title]);
                c.args(["threads", &threads.to_string(), "watch"]).arg("gt2").arg(gt2).arg("to").arg(to);
            }
            What::Remove(tag) => {
                c.arg("remove").arg(from).args([self.title, tag, "watch", "to"]).arg(to);
            }
        }
        c
    }
}

/// Makes change `c` in `content`. The title must be installed: a mod's cars and tracks are the ones that are not the game's
/// own. The
/// installed files are only read; the copy with the change takes their place as a new install does.
pub fn change(content: &Path, c: &Change, how: Run, program: &Program) -> Result<(), String> {
    let (t, full) = (c.title, full_name(c.title));
    let work = Work::default();
    if how.watch {
        stop_when_closed(&work)?;
    }
    tidy(content);
    match state(content, t) {
        How::Installed(_) => {}
        How::Missing => return Err(format!("{full} is needed first: install it from your own disc, then add the mod.")),
        How::Outdated(_) => return Err(format!("{full} needs installing again first, then add the mod.")),
    }
    let (from, add, new) = (newest(content, t), beside(content, t, "add"), beside(content, t, "new"));
    let say = |e: std::io::Error| format!("{}: {e}", add.display());
    patiently(Duration::from_secs(3), || discard(&add)).map_err(say)?;
    let person = how.say == Say::Person;
    if !person {
        line(&["start", t]);
    }
    let (mut cars, mut tracks) = (String::new(), String::new());
    let mut on = |l: &str| {
        let w: Vec<&str> = l.split('\t').collect();
        match w[..] {
            ["P", _, k, n] if !person => line(&["part", t, k, n]),
            ["A", _, _, n, _, m, ..] => (cars, tracks) = (n.to_string(), m.to_string()),
            _ => {}
        }
    };
    if person {
        println!("{full}: working ...");
    }
    let cmd = c.command(program, &from, &add, &newest(content, "gt2"), how.threads);
    let done = one_process(cmd, &content.join(format!("mod-{t}.log")), &[], &work, &mut on)
        .and_then(|partly| partly.map_or(Ok(()), |why| Err(why.unwrap_or_else(|| "it stopped".into()))))
        .and_then(|()| {
            // (an install put there some other way has no mark: the copy needs one to take its place)
            let mark = add.join(MARK);
            if !mark.is_file() {
                std::fs::write(&mark, "").map_err(say)?;
            }
            // (only now: the copy is whole, and the install it was made from may be the one waiting)
            let gone = set_aside(content, t).map_err(say)?;
            if let Err(e) = patiently(Duration::from_secs(6), || disk::rename(&add, &new)) {
                if gone.exists() {
                    let _ = disk::rename(&gone, &new);
                }
                return Err(say(e));
            }
            // (what cannot be removed now goes the next time)
            let _ = discard(&gone);
            if person { put_in_place(content, t, Duration::from_secs(6)) } else { Ok(()) }
        });
    match done {
        Ok(()) => {
            match (&c.what, person) {
                (What::Add(_, ed), true) => println!("{full}: {cars} cars and {tracks} tracks of {} added", ed.label),
                (What::Remove(tag), true) => println!("{full}: {tag} taken out"),
                (What::Add(..), false) => line(&["added", t, &cars, &tracks]),
                (What::Remove(_), false) => line(&["removed", t]),
            }
            Ok(())
        }
        Err(e) => {
            let _ = patiently(Duration::from_secs(3), || discard(&add));
            if !person {
                line(&["failed", t, &e]);
            }
            Err(e)
        }
    }
}

/// What an installer's line says was left out: `L <title> WHAT: why`, or `N <title> WHAT: left out: why`.
fn left_out(l: &str) -> Option<String> {
    let mut w = l.split('\t');
    let (kind, text) = (w.next()?, w.nth(1)?);
    let (what, why) = text.split_once(": ")?;
    (kind == "L" || (kind == "N" && why.starts_with("left out"))).then(|| what.to_string())
}

/// One disc, by `c` in a process of its own; its lines to the title's log (after `notes`), how many files so far told.
/// Ok: what could not be read, when something could not.
fn one(
    t: &str,
    c: Command,
    content: &Path,
    say: Say,
    notes: &[String],
    work: &Work,
) -> Result<Option<String>, String> {
    let full = full_name(t);
    let mut files = 0;
    let mut left = Vec::new();
    if say == Say::Person {
        print!("{full}: reading the disc ...");
        let _ = std::io::stdout().flush();
    }
    let mut on = |l: &str| {
        left.extend(left_out(l));
        if l.starts_with("W\t") {
            files += 1;
            match say {
                Say::Person => {
                    print!("\r{full}: {files} files written ...   ");
                    let _ = std::io::stdout().flush();
                }
                Say::Lines => line(&["files", t, &files.to_string()]),
            }
        }
    };
    let partly = one_process(c, &content.join(format!("install-{t}.log")), notes, work, &mut on)?;
    let missing = (!left.is_empty()).then(|| {
        let more = left.len().saturating_sub(5);
        let names = left.iter().take(5).map(String::as_str).collect::<Vec<_>>().join(", ");
        let more = if more > 0 { format!(" and {more} more") } else { String::new() };
        format!("not in this image or not readable: {names}{more}")
    });
    Ok(match partly {
        None => missing,
        Some(last) => missing.or(last),
    })
}

/// Process `c` to its end: `notes` and what it says go to the file `log`, each line of its standard output also to `on`.
/// Ok: None, or for one that ended [`PARTLY`] the last line of the log. A failure is the last line of the log.
fn one_process(
    mut c: Command,
    log: &Path,
    notes: &[String],
    work: &Work,
    on: &mut dyn FnMut(&str),
) -> Result<Option<Option<String>>, String> {
    let said = |e: std::io::Error| format!("{}: {e}", log.display());
    let mut out = std::fs::File::create(log).map_err(said)?;
    for n in notes {
        writeln!(out, "{n}").map_err(said)?;
    }
    let errors = out.try_clone().map_err(said)?;
    c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(errors);
    let (lines, held) = {
        let mut w = lock(work);
        if w.stopped {
            return Err("it was stopped".into());
        }
        let mut child = c.spawn().map_err(|e| e.to_string())?;
        // (the child stops when this end closes, so it is kept until the child has ended)
        let ends = (child.stdout.take(), child.stdin.take());
        w.child = Some(child);
        ends
    };
    if let Some(lines) = lines {
        for l in BufReader::new(lines).lines().map_while(Result::ok) {
            writeln!(out, "{l}").map_err(said)?;
            on(&l);
        }
    }
    let ended = lock(work).child.take().map(|mut c| c.wait());
    drop(held);
    let last = || {
        let text = std::fs::read(log).unwrap_or_default();
        String::from_utf8_lossy(&text).lines().last().map(str::to_string)
    };
    match ended.map(|r| r.map(|s| s.code())) {
        Some(Ok(Some(0))) => Ok(None),
        Some(Ok(Some(PARTLY))) => Ok(Some(last())),
        Some(Ok(Some(1))) => Err(last().unwrap_or_else(|| "it stopped".into())),
        Some(Err(e)) => Err(e.to_string()),
        _ => {
            let name = log.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            Err(format!("The installer stopped in the middle; its log is {name}"))
        }
    }
}

#[cfg(test)]
mod tests;
