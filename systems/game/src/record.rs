//! Session recording and its headless replay.
//! A recording is what the game took from outside, tick by tick ([`TickInput`]), plus copies of
//! the files the session started from; the replay rebuilds the game from those copies, hands it the same inputs on
//! the same ticks, and checks the state's hash where the recording wrote one: EXACT, or DIVERGED at the first
//! mismatch.
//!
//! `DIR/game-<stamp>.rec`, text, one item a line:
//!
//! ```text
//! gt-legacy game recording 1
//! version 0.1.0
//! args ["--skip-title"]                    the command line (information)
//! started unix 1765200000                  (information)
//! skip_title true
//! root /path/to/ovol/gt2                   one line per OVol root, in order
//! root-files /path/to/ovol/gt2 12 345678   the root's files and bytes when recorded (the replay warns on a change)
//! editions aspec                           the editions whose cars the lists show (only when there are any)
//! course-editions aspec                    the same for the courses
//! edition-edits gt2:blue=2e735826943c90cc  the mods made from a player's folder (game:tag) and the mark of what
//!                                          each changed (only when there are any; the replay says when one was
//!                                          changed since)
//! layout game-<stamp>-start/layout.json    the start copy of the menu layout (relative to the .rec file)
//! controls game-<stamp>-start/controls.cfg the controller options and set-up rows the session ran with (G2b; a
//!                                          recording without the line replays with the defaults)
//! saved-race game-<stamp>-start/race.gtlr   the long race saved when it started (only when there was one)
//! t 12 0                                   tick 12's input follows; its pads go after item 0
//! p 12 0 empty                             tick 12, pad slot 0 read empty
//! p 12 0 s 0010:0:0 0000:0:0               tick 12, slot 0 read: its states, oldest first (buttons hex:lx:ly,
//!                                          then :lt:rt when a trigger is down, :lt:rt:rx:ry when the right
//!                                          stick is off center)
//! a 12 kb move up                          tick 12, an action: source, action, arguments
//! c 12 note 5 TEXT                         tick 12, a command (`drive COURSE DEMO`: a free drive, G2; `drive
//!                                          COURSE garage CAR BODY TRANSMISSION SETUP`: a garage car, G2b)
//! k 12 throttle down                       tick 12, a drive key down or up
//! k 12 throttle down p2                    the same of player 2 (to 4), when that player is on the keyboard
//! y 12 KeyW                                tick 12, a key an Options control waited for
//! m 12 next                                tick 12, the keyboard asked for the next song (or `previous`)
//! f 92 gt4-a:3,listed,gt1-b                the opponents drawn on tick 92 for an event's race
//!                                          (`-`: GT2's own): the replay takes these and draws none
//! h 30 0123456789abcdef                    the state's hash after tick 30 (every 30 ticks)
//! end 157 0123456789abcdef                 the last tick and the hash after it
//! ```
//!
//! A tick with no `t` line had no input (no pad read, no items). The tool screens (Showroom, CourseRunner, the
//! Explorer) are drawn by egui on the draw side and are not game state: their own clicks are not recorded.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use engine_controller::PadSnapshot;
use engine_storage::writer::Target;
use input::{Dir, MenuAction, PointerButton, Source};

use crate::garage::careers::Careers;
use crate::events::programs::{Programs, recorded};
use crate::{DriveKey, DriveRequest, Game, GameCommand, InputItem, PadRead, Session, TickInput};

pub type Res<T> = Result<T, String>;

/// The first line of a recording.
pub const MAGIC: &str = "gt-legacy game recording 1";
/// A hash line every this many ticks.
pub const HASH_EVERY: u64 = 30;

/// FNV-1a, 64 bits: the state hash (stable across builds and Rust versions, unlike `DefaultHasher`).
pub fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// The game state's hash (of its dump).
pub fn state_hash(g: &Game) -> u64 {
    fnv1a(g.dump().as_bytes())
}

/// The dump a replay writes, and what a recorded run's dump starts with: the final state, then one hash per tick.
pub fn state_dump(g: &Game, hashes: &[u64]) -> String {
    let mut s = g.dump();
    s.push_str(&format!("{} ticks\n", hashes.len()));
    for (i, h) in hashes.iter().enumerate() {
        s.push_str(&format!("tick {} {h:016x}\n", i + 1));
    }
    s
}

/// `YYYYMMDD-HHMMSS` (UTC) of now.
pub fn stamp() -> String {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs()) as i64;
    let (days, secs) = (t.div_euclid(86_400), t.rem_euclid(86_400));
    // days to the civil date (Howard Hinnant's algorithm)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}{m:02}{d:02}-{:02}{:02}{:02}",
        secs / 3600,
        secs / 60 % 60,
        secs % 60
    )
}

/// The files under `root` and their bytes (a cheap check that an install is the one recorded).
pub fn root_files(root: &Path) -> (u64, u64) {
    let mut n = (0, 0);
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            match e.file_type() {
                Ok(t) if t.is_dir() => stack.push(e.path()),
                Ok(t) if t.is_file() => {
                    n.0 += 1;
                    n.1 += e.metadata().map_or(0, |m| m.len());
                }
                _ => {}
            }
        }
    }
    n
}

// ---- the text form of one tick's input ----

fn src_word(s: Source) -> String {
    match s {
        Source::Pad(i) => format!("pad{i}"),
        Source::Keyboard => "kb".into(),
        Source::Mouse => "mouse".into(),
    }
}

fn parse_src(w: &str) -> Res<Source> {
    Ok(match w {
        "kb" => Source::Keyboard,
        "mouse" => Source::Mouse,
        p => Source::Pad(
            p.strip_prefix("pad")
                .and_then(|n| n.parse().ok())
                .ok_or_else(|| format!("source {p:?}"))?,
        ),
    })
}

fn dir_word(d: Dir) -> &'static str {
    match d {
        Dir::Up => "up",
        Dir::Down => "down",
        Dir::Left => "left",
        Dir::Right => "right",
    }
}

/// An action as words (f32 written so it reads back to the same bits).
fn action_words(a: MenuAction) -> String {
    match a {
        MenuAction::Move(d) => format!("move {}", dir_word(d)),
        MenuAction::Select => "select".into(),
        MenuAction::Back => "back".into(),
        MenuAction::PagePrev => "page-prev".into(),
        MenuAction::PageNext => "page-next".into(),
        MenuAction::Start => "start".into(),
        MenuAction::ButtonX => "button-x".into(),
        MenuAction::ButtonY => "button-y".into(),
        MenuAction::PointerMove { x, y } => format!("pointer {x:?} {y:?}"),
        MenuAction::PointerPress(PointerButton::Primary) => "press primary".into(),
        MenuAction::PointerPress(PointerButton::Secondary) => "press secondary".into(),
        MenuAction::PointerRelease => "release primary".into(),
        MenuAction::PointerWheel(n) => format!("wheel {n:?}"),
        MenuAction::PointerLeft => "pointer-left".into(),
    }
}

fn parse_action(w: &[&str]) -> Res<MenuAction> {
    let f = |i: usize| -> Res<f32> {
        w.get(i)
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| format!("action {w:?}: a number"))
    };
    Ok(match w.first().copied().unwrap_or("") {
        "move" => MenuAction::Move(match w.get(1).copied().unwrap_or("") {
            "up" => Dir::Up,
            "down" => Dir::Down,
            "left" => Dir::Left,
            "right" => Dir::Right,
            d => return Err(format!("direction {d:?}")),
        }),
        "select" => MenuAction::Select,
        "back" => MenuAction::Back,
        "page-prev" => MenuAction::PagePrev,
        "page-next" => MenuAction::PageNext,
        "start" => MenuAction::Start,
        "button-x" => MenuAction::ButtonX,
        "button-y" => MenuAction::ButtonY,
        "char" => return Err("action char: typed characters went with the Arcade's search (CARLIST)".into()),
        "pointer" => MenuAction::PointerMove { x: f(1)?, y: f(2)? },
        "press" => MenuAction::PointerPress(match w.get(1).copied() {
            Some("primary") => PointerButton::Primary,
            Some("secondary") => PointerButton::Secondary,
            b => return Err(format!("button {b:?}")),
        }),
        "release" => match w.get(1).copied() {
            Some("primary") => MenuAction::PointerRelease,
            b => return Err(format!("button {b:?}")),
        },
        "wheel" => MenuAction::PointerWheel(f(1)?),
        "pointer-left" => MenuAction::PointerLeft,
        other => return Err(format!("action {other:?}")),
    })
}

const BUTTONS: usize = 14;

/// A pad state as `bits:lx:ly`, with `:lt:rt` when a trigger is down and `:lt:rt:rx:ry` when the right stick is off
/// center (bits: up, down, left, right, A, B, LB, RB, Start, X, Y, Back, L3, R3; the last three and the right stick
/// since G2b, so older recordings read the same).
fn pad_word(p: &PadSnapshot) -> String {
    let b = [
        p.up, p.down, p.left, p.right, p.a, p.b, p.lb, p.rb, p.start, p.x, p.y, p.back, p.l3, p.r3,
    ];
    let bits = b.iter().enumerate().fold(0u16, |m, (i, on)| m | (u16::from(*on) << i));
    if p.rx != 0 || p.ry != 0 {
        format!("{bits:04x}:{}:{}:{}:{}:{}:{}", p.lx, p.ly, p.lt, p.rt, p.rx, p.ry)
    } else if p.lt != 0 || p.rt != 0 {
        format!("{bits:04x}:{}:{}:{}:{}", p.lx, p.ly, p.lt, p.rt)
    } else {
        format!("{bits:04x}:{}:{}", p.lx, p.ly)
    }
}

fn parse_pad(w: &str) -> Res<PadSnapshot> {
    let bad = || format!("pad state {w:?}");
    let f: Vec<&str> = w.split(':').collect();
    if !matches!(f.len(), 3 | 5 | 7) {
        return Err(bad());
    }
    let bits = u16::from_str_radix(f[0], 16).map_err(|_| bad())?;
    let n16 = |i: usize| f.get(i).map_or(Ok(0), |s| s.parse::<i16>().map_err(|_| bad()));
    let n8 = |i: usize| f.get(i).map_or(Ok(0), |s| s.parse::<u8>().map_err(|_| bad()));
    if bits >> BUTTONS != 0 {
        return Err(bad());
    }
    let on = |i: u16| bits & (1 << i) != 0;
    Ok(PadSnapshot {
        up: on(0),
        down: on(1),
        left: on(2),
        right: on(3),
        a: on(4),
        b: on(5),
        lb: on(6),
        rb: on(7),
        start: on(8),
        lx: n16(1)?,
        ly: n16(2)?,
        x: on(9),
        y: on(10),
        lt: n8(3)?,
        rt: n8(4)?,
        back: on(11),
        l3: on(12),
        r3: on(13),
        rx: n16(5)?,
        ry: n16(6)?,
    })
}

/// The lines of tick `t`'s input (none when it had none).
pub fn input_lines(t: u64, input: &TickInput) -> Vec<String> {
    let empty = input.items.is_empty() && input.pads.iter().all(|p| *p == PadRead::NotRead);
    if empty {
        return Vec::new();
    }
    let mut v = vec![format!("t {t} {}", input.pads_after)];
    for (i, p) in input.pads.iter().enumerate() {
        match p {
            PadRead::NotRead => {}
            PadRead::Empty => v.push(format!("p {t} {i} empty")),
            PadRead::States(s) => {
                let s: Vec<String> = s.iter().map(pad_word).collect();
                v.push(format!("p {t} {i} s {}", s.join(" ")));
            }
        }
    }
    for item in &input.items {
        v.push(match item {
            InputItem::Action(a, s) => format!("a {t} {} {}", src_word(*s), action_words(*a)),
            InputItem::Command(GameCommand::ScreenBack) => format!("c {t} screen-back"),
            InputItem::Command(GameCommand::Note(text, secs)) => {
                format!("c {t} note {secs:?} {}", text.replace('\n', " "))
            }
            InputItem::Command(GameCommand::LeaveRace(why)) => format!("c {t} leave-race {}", why.replace('\n', " ")),
            InputItem::Command(GameCommand::Dealers(step)) => format!("c {t} dealers {step}"),
            InputItem::Command(GameCommand::Quit) => format!("c {t} quit"),
            InputItem::Command(GameCommand::Drive(q)) => format!("c {t} drive {}", q.words()),
            InputItem::Command(GameCommand::Arcade(step)) => format!("c {t} arcade {step}"),
            InputItem::Command(GameCommand::Garage(step)) => format!("c {t} garage {step}"),
            InputItem::Command(GameCommand::Career(step)) => format!("c {t} career {step}"),
            InputItem::Command(GameCommand::Events(step)) => format!("c {t} events {step}"),
            InputItem::Command(GameCommand::GarageLoad(g)) => {
                format!("c {t} garage-load {}", crate::garage::file::hex(&crate::garage::file::encode(g)))
            }
            InputItem::Command(GameCommand::DriveCurrent(course)) => format!("c {t} drive-current {course}"),
            InputItem::Command(GameCommand::FullScreen(on)) => format!("c {t} full-screen {on}"),
            InputItem::Key(k, down) => format!("k {t} {} {}", k.name(), if *down { "down" } else { "up" }),
            InputItem::PlayerKey(p, k, down) => {
                format!("k {t} {} {} p{}", k.name(), if *down { "down" } else { "up" }, p + 1)
            }
            InputItem::KeyPressed(k) => format!("y {t} {}", k.id()),
            InputItem::Music(skip) => format!("m {t} {}", skip.word()),
            InputItem::Command(GameCommand::MySongs(n)) => format!("c {t} my-songs {n}"),
            InputItem::Typed(c) => format!("w {t} {:x}", u32::from(*c)),
            InputItem::Command(GameCommand::Careers(c)) => {
                format!("c {t} careers {}", crate::garage::file::hex(c.text().as_bytes()))
            }
            InputItem::Command(GameCommand::Cards(o)) => format!("c {t} cards {}", o.words()),
            InputItem::Command(GameCommand::ShowPage(p)) => format!("c {t} show-page {p}"),
        });
    }
    v
}

// ---- the recorder ----

/// Writes a recording as the game runs: [`Recorder::input`] before each tick, [`Recorder::after`] after it. The
/// lines are kept here and handed to the writer thread ([`engine_storage::writer`]) at each hash line and whenever
/// [`HAND_BYTES`] are waiting (the tick never waits for the disk; HITCHLOG); [`Recorder::end`] writes the `end` line
/// and waits until the whole file is written. Dropping the recorder ends it.
pub struct Recorder {
    path: PathBuf,
    out: Target,
    buf: Vec<u8>,
    last: Option<(u64, u64)>,
    ended: bool,
}

/// The recording's lines handed to the writer once this many bytes wait (as the old 8 KB file buffer did).
pub const HAND_BYTES: usize = 8 << 10;

/// The longest [`Recorder::end`] waits for the writer.
pub const END_WAIT: std::time::Duration = std::time::Duration::from_secs(30);

impl Recorder {
    /// A new recording in `dir` (made if missing): `game-<stamp>.rec` and the start copies in `game-<stamp>-start/`.
    /// `layout`: the text of the menu layout the session started from; `args`: the command line (written as information).
    pub fn create(dir: &Path, session: &Session, layout: &str, args: &[String]) -> Res<Recorder> {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let mut stem = format!("game-{}", stamp());
        let mut k = 1;
        while dir.join(format!("{stem}.rec")).exists() {
            k += 1;
            stem = format!("game-{}-{k}", stamp());
        }
        let start = dir.join(format!("{stem}-start"));
        std::fs::create_dir_all(&start).map_err(|e| format!("{}: {e}", start.display()))?;
        let copy = start.join("layout.json");
        std::fs::write(&copy, layout).map_err(|e| format!("{}: {e}", copy.display()))?;
        let path = dir.join(format!("{stem}.rec"));
        let f = std::fs::File::create(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut out = std::io::BufWriter::new(f);
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let mut head = vec![
            MAGIC.to_string(),
            format!("version {}", env!("CARGO_PKG_VERSION")),
            format!("args {args:?}"),
            format!("started unix {secs}"),
            format!("skip_title {}", session.skip_title),
        ];
        for r in &session.roots {
            head.push(format!("root {}", r.display()));
        }
        for r in &session.roots {
            let (n, b) = root_files(r);
            head.push(format!("root-files {n} {b} {}", r.display()));
        }
        if !session.editions.is_empty() {
            head.push(format!("editions {}", session.editions.join(" ")));
        }
        if !session.course_editions.is_empty() {
            head.push(format!("course-editions {}", session.course_editions.join(" ")));
        }
        // (read only where the lists show a mod's cars or courses)
        let listed = || session.editions.iter().chain(&session.course_editions);
        let edits = if listed().next().is_none() { Vec::new() } else { crate::arcade::edition_edits(&session.roots) };
        let shown = |key: &str| listed().any(|t| Some(t.as_str()) == key.split(':').nth(1));
        let edits: Vec<String> = edits.iter().filter(|e| shown(&e.0)).map(|e| format!("{}={}", e.0, e.1)).collect();
        if !edits.is_empty() {
            head.push(format!("edition-edits {}", edits.join(" ")));
        }
        head.push(format!("layout {stem}-start/layout.json"));
        let controls = start.join("controls.cfg");
        std::fs::write(&controls, session.controls.to_text()).map_err(|e| format!("{}: {e}", controls.display()))?;
        head.push(format!("controls {stem}-start/controls.cfg"));
        if !session.programs.is_empty() {
            let p = start.join(recorded::FILE);
            let bytes = recorded::encode(&session.programs).map_err(|e| format!("{}: {e}", p.display()))?;
            std::fs::write(&p, bytes).map_err(|e| format!("{}: {e}", p.display()))?;
            head.push(format!("event-plans {stem}-start/{}", recorded::FILE));
        }
        // GARAGE: the garage the session started with and the saves offered for import, in the game's own format
        // (money or parts with no cars count too: the replay must start with them)
        if session.garage != crate::garage::Garage::default() {
            let p = start.join("garage.gtls");
            std::fs::write(&p, crate::garage::file::encode(&session.garage))
                .map_err(|e| format!("{}: {e}", p.display()))?;
            head.push(format!("garage {stem}-start/garage.gtls"));
        }
        for (k, i) in session.imports.iter().enumerate() {
            let p = start.join(format!("import-{k}.gtls"));
            std::fs::write(&p, crate::garage::file::encode(&i.garage)).map_err(|e| format!("{}: {e}", p.display()))?;
            let credits = i.credits.map_or("-".to_string(), |c| c.to_string());
            head.push(format!("import {stem}-start/import-{k}.gtls {credits} {}", i.name.replace('\n', " ")));
        }
        for r in &session.refused {
            let clean = |s: &str| s.replace(['\n', '\t'], " ");
            head.push(format!("import-refused {}\t{}", clean(&r.why), clean(&r.name)));
        }
        if let Some(c) = &session.careers {
            let p = start.join("careers.tsv");
            std::fs::write(&p, c.text()).map_err(|e| format!("{}: {e}", p.display()))?;
            head.push(format!("careers {stem}-start/careers.tsv"));
        }
        if let Some(s) = &session.saved {
            let p = start.join("race.gtlr");
            let b = s.encode()?.0;
            std::fs::write(&p, b).map_err(|e| format!("{}: {e}", p.display()))?;
            head.push(format!("saved-race {stem}-start/race.gtlr"));
        }
        for l in head {
            writeln!(out, "{l}").map_err(|e| format!("{}: {e}", path.display()))?;
        }
        let f = out.into_inner().map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(Recorder {
            path,
            out: Target::file(f, crate::files::RECORDING),
            buf: Vec::new(),
            last: None,
            ended: false,
        })
    }

    /// The recording's file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Before a tick: its input (`g` not yet ticked).
    pub fn input(&mut self, g: &Game, input: &TickInput) {
        let t = g.clock.tick() + 1;
        for l in input_lines(t, input) {
            let _ = writeln!(self.buf, "{l}");
        }
        if self.buf.len() >= HAND_BYTES {
            self.hand();
        }
    }

    /// The lines kept so far to the writer.
    fn hand(&mut self) {
        if !self.buf.is_empty() {
            self.out.append(std::mem::take(&mut self.buf));
        }
    }

    /// After a tick: the state's hash kept (written every [`HASH_EVERY`] ticks).
    pub fn after(&mut self, g: &Game) {
        let t = g.clock.tick();
        let h = state_hash(g);
        self.last = Some((t, h));
        if let Some((_, f)) = g.drawn_field.as_ref().filter(|(at, _)| *at == t) {
            let _ = writeln!(self.buf, "f {t} {}", crate::mixed::words(f));
        }
        if let Some((_, s)) = g.drawn_styles.as_ref().filter(|(at, _)| *at == t) {
            let _ = writeln!(self.buf, "s {t} {}", crate::drivers::word(s));
        }
        if t.is_multiple_of(HASH_EVERY) {
            let _ = writeln!(self.buf, "h {t} {h:016x}");
            self.hand();
        }
    }

    /// The `end` line (the last tick and its hash), and a wait (at most [`END_WAIT`]) until the writer has written
    /// the whole file. Done once; also on drop.
    pub fn end(&mut self) -> Res<()> {
        if self.ended {
            return Ok(());
        }
        self.ended = true;
        let (t, h) = self.last.unwrap_or((0, 0));
        let _ = writeln!(self.buf, "end {t} {h:016x}");
        self.hand();
        if !self.out.flush(END_WAIT) {
            return Err(format!(
                "{}: not all written after {} s",
                self.path.display(),
                END_WAIT.as_secs()
            ));
        }
        match self.out.error() {
            Some(e) => Err(format!("{}: {e}", self.path.display())),
            None => Ok(()),
        }
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        let _ = self.end();
    }
}

// ---- reading and replaying ----

/// A recording read back.
#[derive(Debug, Default)]
pub struct Recording {
    pub version: String,
    pub skip_title: bool,
    pub roots: Vec<PathBuf>,
    /// The editions whose cars the session's lists showed (none when the recording has no line).
    pub editions: Vec<String>,
    /// The same for the courses.
    pub course_editions: Vec<String>,
    /// The mods made from a player's folder, and the mark of what each changed (`edition-edits`).
    pub edition_edits: Vec<(String, String)>,
    /// Each root's files and bytes when recorded.
    pub root_files: Vec<(u64, u64, PathBuf)>,
    /// The start copy of the layout (resolved against the recording's folder).
    pub layout: PathBuf,
    /// The controller options the session ran with (its `controls` start file; the defaults when the recording
    /// has none).
    pub controls: crate::pad::Controls,
    /// The leagues' own events it ran with (none when the recording is from before them).
    pub programs: crate::events::programs::Programs,
    /// The garage the session started with and the GT2 saves it offered for import (GARAGE; the `garage` and
    /// `import` start files; empty when the recording has none).
    pub garage: crate::garage::Garage,
    pub imports: Vec<crate::garage::Import>,
    /// The files it could not use, with the reasons.
    pub refused: Vec<crate::garage::cards::Refused>,
    /// The careers the session knew (None: the recording is from before there were several, or had no save folder).
    pub careers: Option<Careers>,
    /// The long race saved when the session started.
    pub saved: Option<crate::saved::SavedRace>,
    /// The ticks with input.
    pub inputs: BTreeMap<u64, TickInput>,
    /// The opponents drawn for the events' races, by tick.
    pub fields: BTreeMap<u64, Vec<crate::mixed::Rival>>,
    /// The styles the races' opponents were dealt, by tick.
    pub styles: BTreeMap<u64, crate::drivers::Dealt>,
    /// The hashes written (tick, hash).
    pub hashes: Vec<(u64, u64)>,
    /// The `end` line (missing when the session did not end cleanly).
    pub end: Option<(u64, u64)>,
}

fn word<'a>(w: &[&'a str], i: usize, line: &str) -> Res<&'a str> {
    w.get(i)
        .copied()
        .ok_or_else(|| format!("recording: short line {line:?}"))
}

fn tick_of(w: &[&str], line: &str) -> Res<u64> {
    word(w, 1, line)?
        .parse()
        .map_err(|_| format!("recording: tick in {line:?}"))
}

fn hex(s: &str, line: &str) -> Res<u64> {
    u64::from_str_radix(s, 16).map_err(|_| format!("recording: hash in {line:?}"))
}

impl Recording {
    /// Reads `path`.
    pub fn read(path: &Path) -> Res<Recording> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Recording::parse(&text, path.parent().unwrap_or(Path::new(".")))
    }

    /// From the text of a recording whose start copies are under `dir`.
    pub fn parse(text: &str, dir: &Path) -> Res<Recording> {
        let mut lines = text.lines();
        if lines.next() != Some(MAGIC) {
            return Err(format!("not a recording (the first line is not {MAGIC:?})"));
        }
        let mut r = Recording { programs: Programs::none(), ..Recording::default() };
        for line in lines {
            let w: Vec<&str> = line.split(' ').collect();
            let rest = |n: usize| line.splitn(n + 1, ' ').nth(n).unwrap_or("").to_string();
            match w[0] {
                "" => {}
                "version" => r.version = rest(1),
                "args" | "started" => {}
                "skip_title" => r.skip_title = word(&w, 1, line)? == "true",
                "root" => r.roots.push(PathBuf::from(rest(1))),
                "root-files" => {
                    let n = word(&w, 1, line)?.parse().map_err(|_| format!("recording: {line:?}"))?;
                    let b = word(&w, 2, line)?.parse().map_err(|_| format!("recording: {line:?}"))?;
                    r.root_files.push((n, b, PathBuf::from(rest(3))));
                }
                "editions" => r.editions = w[1..].iter().map(|t| t.to_string()).collect(),
                "course-editions" => r.course_editions = w[1..].iter().map(|t| t.to_string()).collect(),
                "edition-edits" => {
                    let pair = |t: &&str| t.split_once('=').map(|(tag, edit)| (tag.to_string(), edit.to_string()));
                    r.edition_edits = w[1..].iter().filter_map(pair).collect();
                }
                "layout" => r.layout = dir.join(rest(1)),
                "garage" => {
                    let p = dir.join(rest(1));
                    let b = std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
                    r.garage = crate::garage::file::decode(&b).map_err(|e| format!("{}: {e}", p.display()))?;
                }
                "import" => {
                    // import FILE CREDITS|- NAME
                    let p = dir.join(word(&w, 1, line)?);
                    let credits = match word(&w, 2, line)? {
                        "-" => None,
                        c => Some(c.parse().map_err(|_| format!("recording: {line:?}"))?),
                    };
                    let b = std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
                    r.imports.push(crate::garage::Import {
                        name: rest(3),
                        garage: crate::garage::file::decode(&b).map_err(|e| format!("{}: {e}", p.display()))?,
                        credits,
                    });
                }
                "import-refused" => {
                    if let Some((why, name)) = rest(1).split_once('\t') {
                        r.refused.push(crate::garage::cards::Refused { name: name.into(), why: why.into() });
                    }
                }
                "controls" => {
                    let p = dir.join(rest(1));
                    let text = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
                    r.controls = crate::pad::Controls::from_text(&text).map_err(|e| format!("{}: {e}", p.display()))?;
                }
                "careers" => {
                    let p = dir.join(rest(1));
                    let text = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
                    r.careers = Some(Careers::parse(&text).map_err(|e| format!("{}: {e}", p.display()))?);
                }
                "saved-race" => {
                    let p = dir.join(rest(1));
                    let b = std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
                    r.saved = Some(crate::saved::SavedRace::decode(&b).map_err(|e| format!("{}: {e}", p.display()))?);
                }
                "event-plans" => {
                    let p = dir.join(rest(1));
                    let b = std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
                    r.programs = recorded::decode(&b).map_err(|e| format!("{}: {e}", p.display()))?;
                }
                // (the same as text, in recordings that hold it)
                "league-events" => {
                    let p = dir.join(rest(1));
                    let text = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
                    r.programs = recorded::parse(&text).map_err(|e| format!("{}: {e}", p.display()))?;
                }
                "t" => {
                    let t = tick_of(&w, line)?;
                    let after = word(&w, 2, line)?.parse().map_err(|_| format!("recording: {line:?}"))?;
                    r.inputs.insert(
                        t,
                        TickInput {
                            pads_after: after,
                            ..Default::default()
                        },
                    );
                }
                "p" | "a" | "c" | "k" | "y" | "w" | "m" => {
                    let t = tick_of(&w, line)?;
                    let input = r
                        .inputs
                        .get_mut(&t)
                        .ok_or_else(|| format!("recording: {line:?} before its t line"))?;
                    match w[0] {
                        "p" => {
                            let slot: usize = word(&w, 2, line)?
                                .parse()
                                .ok()
                                .filter(|s| *s < 4)
                                .ok_or_else(|| format!("recording: slot in {line:?}"))?;
                            input.pads[slot] = match word(&w, 3, line)? {
                                "empty" => PadRead::Empty,
                                "s" => PadRead::States(w[4..].iter().map(|s| parse_pad(s)).collect::<Res<Vec<_>>>()?),
                                o => return Err(format!("recording: pad read {o:?}")),
                            };
                        }
                        "k" => {
                            let k = DriveKey::parse(word(&w, 2, line)?)
                                .ok_or_else(|| format!("recording: drive key in {line:?}"))?;
                            let down = match word(&w, 3, line)? {
                                "down" => true,
                                "up" => false,
                                o => return Err(format!("recording: key {o:?}")),
                            };
                            input.items.push(match w.get(4) {
                                None => InputItem::Key(k, down),
                                Some(p) => {
                                    let p = p.strip_prefix('p').and_then(|p| p.parse().ok());
                                    let p: u8 = p
                                        .filter(|p| (2..=4).contains(p))
                                        .ok_or_else(|| format!("recording: player in {line:?}"))?;
                                    InputItem::PlayerKey(p - 1, k, down)
                                }
                            });
                        }
                        "y" => {
                            let k = engine_controller::keys::Key::parse(word(&w, 2, line)?);
                            let k = k.ok_or_else(|| format!("recording: key in {line:?}"))?;
                            input.items.push(InputItem::KeyPressed(k));
                        }
                        "m" => {
                            let skip = crate::music::Skip::parse(word(&w, 2, line)?);
                            input.items.push(InputItem::Music(skip.ok_or_else(|| format!("recording: {line:?}"))?));
                        }
                        "w" => {
                            let c = u32::from_str_radix(word(&w, 2, line)?, 16).ok().and_then(char::from_u32);
                            input.items.push(InputItem::Typed(c.ok_or_else(|| format!("recording: {line:?}"))?));
                        }
                        "a" => {
                            let s = parse_src(word(&w, 2, line)?)?;
                            let a = parse_action(&w[3..]).map_err(|e| format!("recording: {line:?}: {e}"))?;
                            input.action(a, s);
                        }
                        _ => {
                            let c = match word(&w, 2, line)? {
                                "screen-back" => GameCommand::ScreenBack,
                                "quit" => GameCommand::Quit,
                                "full-screen" => GameCommand::FullScreen(word(&w, 3, line)? == "true"),
                                "leave-race" => GameCommand::LeaveRace(rest(3)),
                                "dealers" => GameCommand::Dealers(rest(3)),
                                "arcade" => GameCommand::Arcade(rest(3)),
                                "garage" => GameCommand::Garage(rest(3)),
                                "career" => GameCommand::Career(rest(3)),
                                "events" => GameCommand::Events(rest(3)),
                                "garage-load" => GameCommand::GarageLoad(
                                    crate::garage::file::unhex(word(&w, 3, line)?)
                                        .and_then(|b| crate::garage::file::decode(&b).map(Box::new))
                                        .map_err(|e| format!("recording: garage-load: {e}"))?,
                                ),
                                "careers" => GameCommand::Careers(
                                    crate::garage::file::unhex(word(&w, 3, line)?)
                                        .and_then(|b| String::from_utf8(b).map_err(|e| e.to_string()))
                                        .and_then(|t| Careers::parse(&t))
                                        .map(Box::new)
                                        .map_err(|e| format!("recording: careers: {e}"))?,
                                ),
                                "my-songs" => {
                                    let n = word(&w, 3, line)?.parse().map_err(|_| format!("recording: {line:?}"))?;
                                    // (no more than the list ever has)
                                    GameCommand::MySongs(usize::min(n, audio::mine::MOST))
                                }
                                "cards" => GameCommand::Cards(Box::new(
                                    crate::garage::cards::Offers::parse(&rest(3)).map_err(|e| format!("recording: cards: {e}"))?,
                                )),
                                "show-page" => GameCommand::ShowPage(rest(3)),
                                "drive-current" => GameCommand::DriveCurrent(word(&w, 3, line)?.to_string()),
                                "drive" => GameCommand::Drive(Box::new(
                                    DriveRequest::parse(&w[3..]).map_err(|e| format!("recording: {e}"))?,
                                )),
                                "note" => {
                                    let secs =
                                        word(&w, 3, line)?.parse().map_err(|_| format!("recording: {line:?}"))?;
                                    GameCommand::Note(rest(4), secs)
                                }
                                o => return Err(format!("recording: command {o:?}")),
                            };
                            input.command(c);
                        }
                    }
                }
                "f" => {
                    let f = crate::mixed::parse(word(&w, 2, line)?).map_err(|e| format!("recording: {line:?}: {e}"))?;
                    r.fields.insert(tick_of(&w, line)?, f);
                }
                "s" => {
                    let s = crate::drivers::parse(word(&w, 2, line)?).map_err(|e| format!("recording: {line:?}: {e}"))?;
                    r.styles.insert(tick_of(&w, line)?, s);
                }
                "h" => r.hashes.push((tick_of(&w, line)?, hex(word(&w, 2, line)?, line)?)),
                "end" => r.end = Some((tick_of(&w, line)?, hex(word(&w, 2, line)?, line)?)),
                other => return Err(format!("recording: unknown line {other:?}")),
            }
        }
        Ok(r)
    }

    /// The ticks the session ran: the `end` line's, else the last tick written.
    pub fn ticks(&self) -> u64 {
        if let Some((t, _)) = self.end {
            return t;
        }
        let a = self.inputs.keys().next_back().copied().unwrap_or(0);
        let h = self.hashes.last().map_or(0, |x| x.0);
        a.max(h)
    }

    /// The session to rebuild (the recorded roots, or `roots` when given).
    pub fn session(&self, roots: Option<Vec<PathBuf>>) -> Session {
        Session {
            roots: roots.unwrap_or_else(|| self.roots.clone()),
            titles: Vec::new(),
            editions: self.editions.clone(),
            course_editions: self.course_editions.clone(),
            skip_title: self.skip_title,
            controls: self.controls.clone(),
            programs: self.programs.clone(),
            store: None,
            garage: self.garage.clone(),
            imports: self.imports.clone(),
            refused: self.refused.clone(),
            cards: None,
            careers: self.careers.clone(),
            saved: self.saved.clone(),
            race_file: Default::default(),
            import_hint: String::new(),
            notice: None,
            ghosts: None,
        }
    }

    /// The opponents the recording names that `roots` do not have: a replay without them cannot run the same race.
    pub fn missing_cars(&self, roots: &[PathBuf]) -> Vec<String> {
        let asked = self.inputs.values().flat_map(|i| &i.items).filter_map(|i| match i {
            InputItem::Command(GameCommand::Drive(q)) => q.field.as_ref(),
            _ => None,
        });
        let mut ids: Vec<&String> = (self.fields.values().chain(asked).flatten())
            .filter_map(|r| if let crate::mixed::Rival::Car { id, .. } = r { Some(id) } else { None })
            .collect();
        ids.sort();
        ids.dedup();
        let kind = ovol::models::container::kind::Kind::Car;
        ids.into_iter().filter(|id| crate::race::root_with(roots, id, kind).is_none()).cloned().collect()
    }

    /// The player's own mods that are not what they were when this was recorded: a line for each, to log. The
    /// cars and tracks of such a mod are as they are now, so the replay may end another way.
    pub fn changed_mods(&self, roots: &[PathBuf]) -> Vec<String> {
        if self.edition_edits.is_empty() {
            return Vec::new();
        }
        Self::mods_changed(&self.edition_edits, &crate::arcade::edition_edits(roots))
    }

    /// `then`: (key, mark) as recorded; `now`: (key, mark, name) of the install. A key is `game:tag`; one with no
    /// game (an earlier build wrote the tag alone) is compared with the first mod of that tag.
    fn mods_changed(then: &[(String, String)], now: &[(String, String, String)]) -> Vec<String> {
        let tag_of = |key: &str| key.rsplit(':').next().unwrap_or_default().to_string();
        let line = |(key, edit): &(String, String)| {
            let found = match key.contains(':') {
                true => now.iter().find(|n| n.0 == *key),
                false => now.iter().find(|n| tag_of(&n.0) == *key),
            };
            match found {
                Some(n) if n.1 == *edit => None,
                Some(n) => Some(format!("the mod {} was changed after this recording: its cars and tracks are not the ones recorded", n.2)),
                None => Some(format!("the mod {} of this recording is not installed, or is another mod now", tag_of(key))),
            }
        };
        then.iter().filter_map(line).collect()
    }

    /// Roots whose files or bytes differ from the recording's (the replay may then differ too).
    pub fn changed_roots(&self, roots: &[PathBuf]) -> Vec<String> {
        let mut v = Vec::new();
        for (i, (n, b, p)) in self.root_files.iter().enumerate() {
            match roots.get(i) {
                Some(r) => {
                    let now = root_files(r);
                    if now != (*n, *b) {
                        v.push(format!(
                            "{}: {} files {} bytes, recorded {} ({n} files {b} bytes)",
                            r.display(),
                            now.0,
                            now.1,
                            p.display()
                        ));
                    }
                }
                None => v.push(format!("{}: recorded, not given", p.display())),
            }
        }
        v
    }
}

/// What a replay found.
pub struct Replay {
    pub game: Game,
    /// The state's hash after every tick.
    pub hashes: Vec<u64>,
    /// Hashes compared.
    pub checked: usize,
    /// The first mismatch: (tick, got, recorded).
    pub diverged: Option<(u64, u64, u64)>,
}

impl Replay {
    pub fn exact(&self) -> bool {
        self.diverged.is_none()
    }

    pub fn dump(&self) -> String {
        state_dump(&self.game, &self.hashes)
    }
}

/// Plays `rec` back on `game` (a new game over the recording's session and layout): every tick's input, every
/// recorded hash compared; it goes on past a mismatch (the dump shows the whole run).
pub fn replay(
    rec: &Recording,
    game: Game,
    observers: &mut [&mut dyn engine_core::Observer<crate::GameEvent>],
) -> Replay {
    replay_each(rec, game, observers, &mut |_| {})
}

/// [`replay`], calling `each` with the game after every tick (read only: the headless sound's WAV).
pub fn replay_each(
    rec: &Recording,
    mut game: Game,
    observers: &mut [&mut dyn engine_core::Observer<crate::GameEvent>],
    each: &mut dyn FnMut(&Game),
) -> Replay {
    game.recorded_fields = Some(rec.fields.clone());
    game.recorded_styles = Some(rec.styles.clone());
    let want: BTreeMap<u64, u64> = rec.hashes.iter().copied().chain(rec.end).collect();
    let mut hashes = Vec::new();
    let (mut checked, mut diverged) = (0, None);
    // measurement only (camfeel): GTL_CAMLOG
    let mut camlog = crate::camlog::CamLog::from_env();
    let mut shots = crate::Shots::new(game.snapshot().clone());
    // measurement only (HITCHLOG): GTL_COURSELOG, player 1's place on the course at each race tick
    let mut courselog = crate::camlog::CourseLog::from_env();
    // measurement only (SQUEALCHECK): GTL_SOUNDLOG, player 1's squeal level next to the wheels' slip
    let mut soundlog = crate::camlog::SoundLog::from_env();
    // measurement only (SINK): GTL_SINKLOG, the drawn wheels over the road
    let mut sinklog = crate::camlog::SinkLog::from_env();
    // measurement only (YAWLOG): GTL_YAWLOG, player 1's yaw at every physics tick
    let mut yawlog = crate::yawlog::YawTrace::from_env();
    for t in 1..=rec.ticks() {
        let input = rec.inputs.get(&t).cloned().unwrap_or_default();
        game.tick(input, observers);
        if let Some(l) = camlog.as_mut() {
            shots.push(game.snapshot().clone());
            l.tick(&game, &shots);
        }
        if let Some(l) = courselog.as_mut() {
            l.tick(game.snapshot());
        }
        if let Some(l) = soundlog.as_mut() {
            l.tick(&game);
        }
        if let Some(l) = sinklog.as_mut() {
            l.tick(&game);
        }
        if let Some(l) = yawlog.as_mut() {
            l.tick(&game);
        }
        each(&game);
        let h = state_hash(&game);
        hashes.push(h);
        if let Some(&w) = want.get(&t) {
            checked += 1;
            if h != w && diverged.is_none() {
                diverged = Some((t, h, w));
            }
        }
    }
    Replay {
        game,
        hashes,
        checked,
        diverged,
    }
}

#[cfg(test)]
mod tests;
