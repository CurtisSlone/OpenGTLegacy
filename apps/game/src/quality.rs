//! Which quality level Auto draws races at (what a level is: [`Quality`]).
//!
//! * The note is `quality.txt` beside `graphics.txt`: the card, driver and API it is about, and Auto's level. Without one
//!   for the card in use the levels are timed at the start ([`engine_render::WgpuRenderer::measure`]) and the highest
//!   that takes at most [`ENOUGH_MS`] is Auto's. A start that died while it timed them is not tried again.
//! * Less than High on a real card is measured once more at the next start, and the higher result stays: one bad
//!   measurement does not stick.
//! * A race on Auto that ran slow ([`Watch`]) takes Auto down one level for the next race, and the next start measures
//!   again, up to the level that ran slow. When that level runs slow a second time it is not used again.
//! * Races drawn at more than [`LARGER`] times the pixels measured: the next start measures at their size.
//! * Otherwise it never goes up by itself: another card or driver, or Options' "Try all graphics again", measures anew.
//! * What the player chose in Options is used as it is, and nothing is learned from its races.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Instant;

use engine_render::{Measured, Quality};

/// The note's file, in the logs folder.
pub(crate) const FILE: &str = "quality.txt";
/// The most a picture of the test scene takes on a level that holds 60 a second, ms. (A guess: two thirds of the 16.7 ms
/// there are. A race has more to do than the scene: its cars' light, the HUD, a mirror, a fuller course.)
pub(crate) const ENOUGH_MS: f64 = 11.0;
/// The level when the machine could not be measured.
const UNKNOWN: Quality = Quality::Medium;
/// A picture of more than this many times the pixels measured is measured again.
const LARGER: f64 = 1.5;
/// The pictures a second the levels are for.
pub(crate) const AIM: f64 = 60.0;

/// The level for a measurement: the highest one fast enough, Low when none is.
fn decide(m: &Measured) -> Quality {
    m.times.iter().filter(|t| t.ms <= ENOUGH_MS).map(|t| t.level).max().unwrap_or(Quality::Low)
}

type Size = (u32, u32);

fn pixels(s: Size) -> f64 {
    f64::from(s.0) * f64::from(s.1)
}

/// Whether `a` is larger than `b` by enough to be measured.
fn larger(a: Size, b: Size) -> bool {
    pixels(a) > pixels(b) * LARGER
}

/// Whether the level is certain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Confirmed {
    Yes,
    /// The next start measures once more.
    No,
    /// A measurement is going on (or never ended).
    Measuring,
}

/// What is known about a card.
#[derive(Clone, Debug, PartialEq)]
struct Note {
    level: Quality,
    confirmed: Confirmed,
    /// The size it was measured at ((0, 0): never).
    size: Size,
    /// The size races were drawn at, when it is [`larger`].
    raced: Option<Size>,
    /// The highest level Auto may have.
    most: Quality,
    /// The levels that ran slow once.
    slow: Vec<Quality>,
    why: String,
}

impl Default for Note {
    fn default() -> Note {
        Note {
            level: UNKNOWN,
            confirmed: Confirmed::Yes,
            size: (0, 0),
            raced: None,
            most: Quality::High,
            slow: Vec::new(),
            why: String::new(),
        }
    }
}

impl Note {
    /// What `text` says about `card`; None: nothing, or it does not read.
    fn parse(text: &str, card: &str) -> Option<Note> {
        let value = |key: &str| {
            let mut l = text.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once('='));
            l.find(|(k, _)| k.trim() == key).map(|(_, v)| v.trim())
        };
        let size = |v: &str| {
            let (w, h) = v.split_once('x')?;
            Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
        };
        if value("card") != Some(card) {
            return None;
        }
        Some(Note {
            level: Quality::parse(value("level")?)?,
            confirmed: match value("confirmed")? {
                "yes" => Confirmed::Yes,
                "no" => Confirmed::No,
                "measuring" => Confirmed::Measuring,
                _ => return None,
            },
            size: size(value("size")?)?,
            raced: value("raced").and_then(size),
            most: value("most").map_or(Some(Quality::High), Quality::parse)?,
            slow: value("slow").unwrap_or("").split_whitespace().filter_map(Quality::parse).collect(),
            why: value("why").unwrap_or("").to_string(),
        })
    }

    fn text(&self, card: &str) -> String {
        let confirmed = match self.confirmed {
            Confirmed::Yes => "yes",
            Confirmed::No => "no",
            Confirmed::Measuring => "measuring",
        };
        let mut t = format!(
            "# The picture quality Auto uses on this computer. Delete this file to measure it again.\ncard = {card}\nlevel = {}\nconfirmed = {confirmed}\nsize = {} x {}\n",
            self.level.word(),
            self.size.0,
            self.size.1
        );
        if let Some((w, h)) = self.raced {
            let _ = writeln!(t, "raced = {w} x {h}");
        }
        if self.most < Quality::High {
            let _ = writeln!(t, "most = {}", self.most.word());
        }
        if !self.slow.is_empty() {
            let _ = writeln!(t, "slow = {}", self.slow.iter().map(|q| q.word()).collect::<Vec<_>>().join(" "));
        }
        let _ = writeln!(t, "why = {}", self.why);
        t
    }
}

/// Auto's level on this machine.
pub(crate) struct Auto {
    file: PathBuf,
    card: String,
    /// No real card: what it measures is not asked twice.
    software: bool,
    log: fn(&str),
    note: Note,
    pub(crate) watch: Watch,
}

impl Auto {
    /// What the note `file` says about `card` (the card, driver and API in use).
    pub(crate) fn new(file: PathBuf, card: &str, software: bool, log: fn(&str)) -> Auto {
        let card = card.replace(['\n', '\r'], " ").trim().to_string();
        let found = Note::parse(&std::fs::read_to_string(&file).unwrap_or_default(), &card);
        let mut a = Auto { file, card, software, log, note: Note::default(), watch: Watch::default() };
        if let Some(n) = found {
            a.note = n;
            if a.note.confirmed == Confirmed::Measuring {
                a.note.confirmed = Confirmed::Yes;
                a.keep("the last start ended while it measured; not tried again".into());
            } else {
                log(&format!("quality: Auto is {} ({FILE})", a.note.level.name()));
            }
        }
        a
    }

    /// The size to measure at this start, in a window of `window`. None: no need.
    pub(crate) fn wanted(&self, window: Size) -> Option<Size> {
        let n = &self.note;
        let size = [Some(window), n.raced].into_iter().flatten().fold(n.size, |a, b| if pixels(b) > pixels(a) { b } else { a });
        (n.confirmed == Confirmed::No || larger(size, n.size)).then_some(size)
    }

    fn keep(&mut self, why: String) {
        let sure = if self.note.confirmed == Confirmed::No { "; measured again at the next start" } else { "" };
        (self.log)(&format!("quality: Auto is {}: {why}{sure}", self.note.level.name()));
        self.note.why = why;
        self.put();
    }

    fn put(&self) {
        if let Err(e) = engine_storage::replace(&self.file, self.note.text(&self.card).as_bytes()) {
            (self.log)(&format!("quality: {}: {e}; not kept", self.file.display()));
        }
    }

    /// Times the levels with `measure` at `size` (of [`Auto::wanted`]) and takes what comes of it.
    pub(crate) fn measure(&mut self, size: Size, measure: impl FnOnce(Size) -> Result<Measured, String>) {
        // (a much larger picture than measured: what was known is not about it)
        let anew = larger(size, self.note.size);
        self.note.size = size;
        self.note.raced = None;
        self.note.confirmed = Confirmed::Measuring;
        // before the levels are timed: the next start finds it when this one dies of it
        self.put();
        (self.log)("quality: measuring this computer");
        let _ = engine_storage::writer::flush(std::time::Duration::from_secs(2));
        let got = measure(size);
        let n = &mut self.note;
        let why = match got {
            Ok(m) => {
                let q = decide(&m);
                n.level = if anew { q } else { q.max(n.level) }.min(n.most);
                let each: Vec<String> = m.times.iter().map(|t| {
                    let woke = if t.first_ms > t.ms * 1.5 { format!(" (first {:.1})", t.first_ms) } else { String::new() };
                    format!("{} {:.1} ms{woke}", t.level.name(), t.ms)
                }).collect();
                format!(
                    "measured {} at {} x {} (at most {ENOUGH_MS} ms; made ready in {:.0} ms, drawn in {:.0} ms)",
                    each.join(", "),
                    size.0,
                    size.1,
                    m.prepared_ms,
                    m.drawn_ms
                )
            }
            Err(e) => format!("could not be measured: {}", e.replace(['\n', '\r'], " ")),
        };
        let sure = !anew || self.software || n.level >= n.most;
        n.confirmed = if sure { Confirmed::Yes } else { Confirmed::No };
        self.keep(why);
    }

    /// The level to draw at; `set`: the player's (None: Auto).
    pub(crate) fn level(&self, set: Option<Quality>) -> Quality {
        set.unwrap_or(self.note.level)
    }

    /// A race drawn at `drawn` in a window of `window` is over.
    pub(crate) fn race_over(&mut self, set: Option<Quality>, drawn: Quality, window: Size) {
        let ran = self.watch.over();
        // ("Try all graphics again" took the note away: the next start measures, and nothing is written before)
        let noted = self.file.exists();
        if larger(window, self.note.size) && self.note.raced.is_none_or(|r| pixels(window) > pixels(r)) {
            self.note.raced = Some(window);
            if noted {
                (self.log)(&format!("quality: races are drawn at {} x {}; measured at the next start", window.0, window.1));
                self.put();
            }
        }
        let Some(r) = ran.filter(Ran::was_slow) else { return };
        let said = format!("{} of {} seconds under the {:.0} pictures a second it could have", r.slow, r.seconds, r.rate);
        (self.log)(&format!("quality: that race ran slow on {}: {said}", drawn.name()));
        if set.is_some() || drawn != self.note.level {
            return;
        }
        let Some(below) = drawn.below() else { return };
        let n = &mut self.note;
        let again = !n.slow.contains(&drawn);
        if again {
            n.slow.push(drawn);
        }
        n.level = below;
        n.most = n.most.min(if again { drawn } else { below });
        n.confirmed = if again { Confirmed::No } else { Confirmed::Yes };
        if noted {
            self.keep(format!("a race ran slow on {}: {said}", drawn.name()));
        }
    }
}

/// Options' "Try all graphics again": the note is forgotten, so the next start measures.
pub(crate) fn forget(file: &Path) -> Result<(), String> {
    crate::graphics::forget(file)
}

/// The race's first seconds do not count: pipelines and pictures are still being made.
const SETTLE_S: f64 = 3.0;
/// A race shorter than this, seconds that count, says nothing.
const LEAST_S: u32 = 20;
/// A second is slow under this share of the pictures it could have had (60: 55.8). (A guess.)
const SLOW: f64 = 0.93;
/// A race is slow with this share of slow seconds. (A guess.) So a hitch, which spoils one second, does not count.
const SLOW_SHARE: f64 = 0.25;
/// A longer wait between two pictures is no drawing at all (the computer slept).
const ASLEEP_S: f64 = 2.0;

/// The pictures drawn in each second of a race. Whole seconds, not single pictures: a limit of 60 on a display of 75 Hz
/// shows one picture for one refresh and the next for two, and is not slow.
#[derive(Debug, Default)]
pub(crate) struct Watch {
    last: Option<Instant>,
    /// The race's time that counted so far, up to [`SETTLE_S`].
    settled: f64,
    /// The second going on: its time and its pictures.
    now: (f64, u32),
    ran: Ran,
}

/// How a race ran.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Ran {
    slow: u32,
    seconds: u32,
    rate: f64,
}

impl Ran {
    fn was_slow(&self) -> bool {
        self.seconds >= LEAST_S && f64::from(self.slow) >= f64::from(self.seconds) * SLOW_SHARE
    }
}

impl Watch {
    /// A picture was shown at `now`. `counts`: of a race being driven, in a window in view. `waited`: for the game's own
    /// ticks, seconds (no picture quality changes that). `rate`: the most pictures a second the settings and the display
    /// allow.
    pub(crate) fn shown(&mut self, now: Instant, counts: bool, waited: f64, rate: f64) {
        if !counts {
            (self.last, self.now) = (None, (0.0, 0));
            return;
        }
        let Some(last) = self.last.replace(now) else { return };
        let gap = now.saturating_duration_since(last).as_secs_f64();
        if gap > ASLEEP_S {
            self.now = (0.0, 0);
            return;
        }
        if self.settled < SETTLE_S {
            self.settled += gap;
            return;
        }
        self.now.0 += (gap - waited).max(0.0);
        self.now.1 += 1;
        if self.now.0 >= 1.0 {
            let rate = rate.min(AIM);
            self.ran.rate = rate;
            self.ran.seconds += 1;
            self.ran.slow += u32::from(f64::from(self.now.1) / self.now.0 < rate * SLOW);
            self.now = (0.0, 0);
        }
    }

    /// The race is over (None: none was seen).
    fn over(&mut self) -> Option<Ran> {
        let r = std::mem::take(self).ran;
        (r.seconds > 0).then_some(r)
    }
}

#[cfg(test)]
mod tests;
