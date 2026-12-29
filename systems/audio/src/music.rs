//! Which song plays when, and the thread that decodes it. The window calls [`Music::frame`] once a tick
//! with where the game is; nothing here is the game's state, and nothing the game does depends on it.
//!
//! * A race plays the songs of the title its course comes from, or the group of songs set ([`RaceMusic`]), from the moment its
//!   picture is there; the menus play an installed title's menu songs. A title with none borrows another's.
//! * Songs come shuffled, each once before any comes again, and not the same one twice in a row.
//! * Next and previous stay inside what plays: the race's group, the menus' tunes, or the list a chosen song is on.
//! * A song is read and decoded on a thread of its own, about [`AHEAD_S`] seconds ahead of the mixer.
//! * One that cannot be read is left out for the rest of the session and said once.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use engine_audio::{Command, Feed, Resampler, StreamCommand};

use crate::mine;
use crate::songs::{RaceMusic, Reader, Song, SongId, Songs, Title, Use};

/// How far ahead a song is decoded, seconds.
pub const AHEAD_S: f32 = 2.0;
/// A song's fade out when the menus and a race change places, and a new one's fade in.
const CHANGE_S: f32 = 0.8;
/// Into and out of a pause.
const PAUSE_S: f32 = 0.25;
/// The level a setting moves to.
const LEVEL_S: f32 = 0.1;
/// How many songs in a row may fail before the music gives up until something changes.
const FAILS: u32 = 8;

/// Previous starts the song again when it has played longer, seconds.
const AGAIN_S: f32 = 3.0;
/// How many songs back previous goes.
const BACK: usize = 100;

/// What was asked of the music so far, as counts: what is asked now is the difference to the last tick's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Asks {
    /// How often a song was chosen on the Music page, and the last one.
    pub chosen: (u32, Option<SongId>),
    /// How often the next song was asked for, and the one before.
    pub skips: [u32; 2],
}

/// The song that plays, for the strip that tells it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Now {
    pub id: SongId,
    /// How many songs have begun so far, this one with them (a song that starts again counts again).
    pub begun: u32,
    /// How long it has played, seconds.
    pub played: f32,
}

/// Where the game is, for the music.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scene {
    /// Nothing is played (loading, a tool's screen).
    #[default]
    Quiet,
    Menu,
    /// A race on a course of this title.
    Race { title: Title, paused: bool },
}

/// What a song is played for: the kind of songs, and the title they should be of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Want {
    Menu,
    Race(Title, RaceMusic),
}

/// A song on its way to the mixer.
struct Playing {
    id: SongId,
    feed: Arc<Feed>,
    failed: Arc<Failed>,
    /// It was chosen on the Music page.
    chosen: bool,
}

/// Why a song's thread stopped early.
#[derive(Default)]
struct Failed {
    is: AtomicBool,
    why: Mutex<String>,
}

/// The music.
pub struct Music {
    songs: Arc<Songs>,
    /// Which songs a race plays.
    race: RaceMusic,
    /// The output's rate.
    rate: u32,
    /// The setting, 0 to 1; 0 plays nothing.
    level: f32,
    playing: Option<Playing>,
    /// The songs let go of that the mixer may still fade out. Each is kept until its thread and the mixer are done with it:
    /// a mixer that goes first closes none of them, and their buffers are freed here and not on the device's thread.
    leaving: Vec<Arc<Feed>>,
    /// What plays now is for this (None: nothing should).
    want: Option<Want>,
    held: bool,
    /// Stopped on the Music page: the menus stay quiet until a race was driven or a song is chosen.
    stopped: bool,
    /// The songs left of this round, the next one last.
    deck: Vec<SongId>,
    deck_for: Option<Want>,
    last: Option<SongId>,
    /// The songs played before this one, the last one last.
    before: Vec<SongId>,
    begun: u32,
    bad: BTreeSet<SongId>,
    fails: u32,
    /// The group that had nothing to play and was said so.
    fell: Option<Want>,
    asked: Option<Asks>,
    dice: u64,
}

impl Music {
    /// `seed`: any number (the order of the songs is drawn from it).
    pub fn new(songs: Arc<Songs>, rate: u32, level: f32, seed: u64) -> Music {
        Music {
            songs,
            race: RaceMusic::default(),
            rate,
            level,
            playing: None,
            leaving: Vec::new(),
            want: None,
            held: false,
            stopped: false,
            deck: Vec::new(),
            deck_for: None,
            last: None,
            before: Vec::new(),
            begun: 0,
            bad: BTreeSet::new(),
            fails: 0,
            fell: None,
            asked: None,
            dice: seed | 1,
        }
    }

    /// The song that plays.
    pub fn now(&self) -> Option<SongId> {
        self.playing.as_ref().map(|p| p.id)
    }

    /// The song that plays, with how long it has.
    pub fn playing(&self) -> Option<Now> {
        self.playing.as_ref().map(|p| Now { id: p.id, begun: self.begun, played: self.played(p) })
    }

    fn played(&self, p: &Playing) -> f32 {
        p.feed.played() as f32 / self.rate.max(1) as f32
    }

    /// Which songs the races play.
    pub fn set_race(&mut self, race: RaceMusic) {
        self.race = race;
    }

    /// The same songs with more among them (the player's own, once they are listed). What plays goes on.
    pub fn set_songs(&mut self, songs: Arc<Songs>) {
        self.songs = songs;
        self.deck.clear();
        self.fails = 0;
        self.fell = None;
    }

    fn song_level(&self, id: SongId) -> f32 {
        self.level * self.songs.get(id).map_or(0.0, |s| s.plays.level())
    }

    /// The setting, 0 to 1.
    pub fn set_level(&mut self, level: f32) -> Vec<Command> {
        self.level = level;
        match self.now() {
            Some(id) if level > 0.0 => {
                vec![Command::Stream(StreamCommand::Level { level: self.song_level(id), fade: LEVEL_S })]
            }
            _ => Vec::new(),
        }
    }

    /// A new device of this rate plays from now on: the song that played starts again on it.
    pub fn new_device(&mut self, rate: u32) {
        self.rate = rate;
        if let Some(p) = self.playing.take() {
            p.feed.close();
            if !self.bad.contains(&p.id) {
                self.deck.push(p.id);
            }
        }
        self.close_leaving();
        self.held = false;
    }

    /// Ends the threads of the songs that were fading out: the mixer that played them is gone.
    fn close_leaving(&mut self) {
        self.leaving.drain(..).for_each(|f| f.close());
    }

    /// Lets go of what plays.
    fn stop(&mut self, fade: f32) -> Option<Command> {
        let p = self.playing.take()?;
        self.last = Some(p.id);
        self.leaving.push(p.feed);
        self.held = false;
        Some(Command::Stream(StreamCommand::Stop { fade }))
    }

    /// One tick, with what was asked so far.
    pub fn frame(&mut self, scene: Scene, asks: Asks, say: &mut dyn FnMut(String)) -> Vec<Command> {
        let mut out = Vec::new();
        self.leaving.retain(|f| !f.is_closed() || Arc::strong_count(f) > 1);
        let was = self.asked.replace(asks).unwrap_or(asks);
        let chosen = asks.chosen.1.filter(|_| was.chosen.0 != asks.chosen.0);
        let skip = (0..2).find(|k| was.skips[*k] != asks.skips[*k]);
        let want = match scene {
            _ if self.level <= 0.0 => None,
            Scene::Quiet => None,
            Scene::Menu => Some(Want::Menu),
            Scene::Race { title, .. } => Some(Want::Race(title, self.race)),
        };
        if matches!(scene, Scene::Race { .. }) {
            self.stopped = false;
        }
        // (one that cannot be read goes, and the next one comes)
        if let Some(p) = &self.playing
            && p.failed.is.load(Ordering::Acquire)
        {
            let why = p.failed.why.lock().unwrap_or_else(PoisonError::into_inner).clone();
            let id = p.id;
            say(format!("music: {} left out: {why}", self.songs.name(id)));
            self.bad.insert(id);
            self.fails += 1;
            // (what was decoded before it failed may still sound)
            out.extend(self.stop(LEVEL_S));
        }
        if want != self.want {
            self.want = want;
            self.fails = 0;
            self.before.clear();
            out.extend(self.stop(CHANGE_S));
        }
        if let Some(id) = chosen.filter(|_| want == Some(Want::Menu)) {
            // (the song that plays: stop it)
            if self.now() == Some(id) {
                self.stopped = true;
                out.extend(self.stop(PAUSE_S));
            } else {
                self.stopped = false;
                self.bad.remove(&id);
                self.fails = 0;
                out.extend(self.start(id, PAUSE_S, true, say));
            }
        }
        // (a song that starts while the race is paused waits at its start)
        let mut fresh = false;
        if let (Some(w), Some(k)) = (want, skip) {
            self.stopped = false;
            self.fails = 0;
            let at_start = self.playing.as_ref().is_none_or(|p| self.played(p) <= AGAIN_S);
            let to = match (self.playing.as_ref().map(|p| (p.id, p.chosen)), k) {
                (now, 0) => {
                    self.keep(now.map(|n| n.0));
                    now.filter(|n| n.1).and_then(|n| self.along(n.0, 1)).map(|id| (id, true))
                }
                (Some(now), _) if !at_start => Some(now),
                (Some((id, true)), _) => self.along(id, -1).map(|id| (id, true)),
                (now, _) => match self.before.pop() {
                    Some(id) => {
                        self.deck.extend(now.map(|n| n.0));
                        Some((id, false))
                    }
                    None => now,
                },
            };
            if let Some((id, chosen)) = to.or_else(|| self.next(w, say).map(|id| (id, false))) {
                self.last = self.now();
                fresh = true;
                out.extend(self.start(id, 0.0, chosen, say));
            }
        }
        // played out: the next one
        if let Some(p) = self.playing.take_if(|p| p.feed.is_closed()) {
            self.keep(Some(p.id));
            self.last = Some(p.id);
            self.leaving.push(p.feed);
            self.fails = 0;
        }
        if let Some(w) = want
            && self.playing.is_none()
            && !self.stopped
            && self.fails < FAILS
            && let Some(id) = self.next(w, say)
        {
            // (the first of a race or of the menus comes in softly, one after another starts as it was made)
            out.extend(self.start(id, 0.0, false, say));
        }
        let hold = matches!(scene, Scene::Race { paused: true, .. });
        if self.playing.is_some() && hold != self.held {
            self.held = hold;
            let fade = if fresh { 0.0 } else { PAUSE_S };
            out.push(Command::Stream(StreamCommand::Hold { on: hold, fade }));
        }
        out
    }

    /// Keeps a song for going back to.
    fn keep(&mut self, id: Option<SongId>) {
        self.before.extend(id);
        let more = self.before.len().saturating_sub(BACK);
        self.before.drain(..more);
    }

    /// The song `by` places from `id` on the list of the Music page it is on, round its end.
    fn along(&self, id: SongId, by: isize) -> Option<SongId> {
        let mut list = self.songs.beside(id);
        list.retain(|s| *s == id || !self.bad.contains(s));
        let at = list.iter().position(|s| *s == id)? as isize;
        list.get((at + by).rem_euclid(list.len() as isize) as usize).copied()
    }

    /// The songs for `w` that can be read.
    fn pool(&mut self, w: Want, say: &mut dyn FnMut(String)) -> Vec<SongId> {
        let readable = |mut all: Vec<SongId>| {
            all.retain(|id| !self.bad.contains(id));
            all
        };
        let (title, of) = match w {
            Want::Menu => return readable(self.songs.all(Use::Menu)),
            Want::Race(t, of) => (t, of),
        };
        let all = readable(self.songs.race(title, of));
        // (the player's songs are still being listed: a race of them waits)
        let waits = of == RaceMusic::Mine && self.songs.mine().is_none();
        if !all.is_empty() || of == RaceMusic::Course || waits {
            return all;
        }
        let usual = readable(self.songs.race(title, RaceMusic::Course));
        if self.fell.replace(w) != Some(w) {
            say(format!("music: nothing to play in {}: the songs of {}", of.name(), title.name()));
        }
        usual
    }

    /// The next song for `w`, off the deck (a new round is shuffled when it is empty).
    fn next(&mut self, w: Want, say: &mut dyn FnMut(String)) -> Option<SongId> {
        if self.deck_for != Some(w) {
            self.deck.clear();
            self.deck_for = Some(w);
        }
        loop {
            while let Some(id) = self.deck.pop() {
                if !self.bad.contains(&id) {
                    return Some(id);
                }
            }
            let mut all = self.pool(w, say);
            if all.is_empty() {
                return None;
            }
            for k in (1..all.len()).rev() {
                all.swap(k, self.draw(k + 1));
            }
            // (not the one just heard first)
            if all.len() > 1 && all.last().copied() == self.last {
                all.rotate_right(1);
            }
            self.deck = all;
        }
    }

    /// A number under `n` (xorshift).
    fn draw(&mut self, n: usize) -> usize {
        self.dice ^= self.dice << 13;
        self.dice ^= self.dice >> 7;
        self.dice ^= self.dice << 17;
        ((self.dice >> 16) % n.max(1) as u64) as usize
    }

    fn start(&mut self, id: SongId, fade: f32, chosen: bool, say: &mut dyn FnMut(String)) -> Option<Command> {
        let song = self.songs.get(id)?.clone();
        say(format!("music: {}", self.songs.name(id)));
        let feed = Feed::new((AHEAD_S * self.rate as f32) as usize);
        let failed = Arc::new(Failed::default());
        let (f, why, rate) = (feed.clone(), failed.clone(), self.rate);
        let job = move || {
            if let Err(e) = mine::netted(|| decode(&song, rate, &f)) {
                *why.why.lock().unwrap_or_else(PoisonError::into_inner) = e;
                why.is.store(true, Ordering::Release);
            }
        };
        if let Err(e) = std::thread::Builder::new().name("music".into()).spawn(job) {
            *failed.why.lock().unwrap_or_else(PoisonError::into_inner) = format!("no thread: {e}");
            failed.is.store(true, Ordering::Release);
        }
        self.begun = self.begun.wrapping_add(1);
        let was = self.playing.replace(Playing { id, feed: feed.clone(), failed, chosen });
        self.leaving.extend(was.map(|p| p.feed));
        self.held = false;
        Some(Command::Stream(StreamCommand::Play { feed, level: self.song_level(id), fade }))
    }

    /// The song that plays was chosen on the Music page.
    pub fn chosen(&self) -> bool {
        self.playing.as_ref().is_some_and(|p| p.chosen)
    }

    /// Waits until the song that plays has `frames` ready or is all there (a mix made faster than it sounds).
    pub fn wait_for(&self, frames: usize) {
        let Some(p) = &self.playing else { return };
        while !p.feed.ready(frames) && !p.feed.is_closed() && !p.failed.is.load(Ordering::Acquire) {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

impl Drop for Music {
    fn drop(&mut self) {
        // (its thread ends with it)
        if let Some(p) = &self.playing {
            p.feed.close();
        }
        self.close_leaving();
    }
}

/// Reads `song` into `feed`, a little at a time, until it is all there or nobody listens.
fn decode(song: &Song, rate: u32, feed: &Feed) -> Result<(), String> {
    let mut r = Reader::open(song)?;
    feed.set_gain(mine::level(song));
    let mut resampler = Resampler::new(r.rate(), rate);
    let (mut raw, mut out) = (Vec::new(), Vec::new());
    loop {
        raw.clear();
        out.clear();
        let more = r.read(&mut raw)?;
        resampler.push(&raw, &mut out);
        if !more {
            resampler.finish(&mut out);
        }
        let mut rest = &out[..];
        while !rest.is_empty() {
            if feed.is_closed() {
                return Ok(());
            }
            rest = &rest[feed.write(rest)..];
            if !rest.is_empty() {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        if !more {
            feed.finish();
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests;
