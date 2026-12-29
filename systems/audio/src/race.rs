//! A race's sound for one tick: each player's car, the start's beeps, then the other cars, as mixer commands.
//!
//! [`Race::frame`] takes what a tick says of the race ([`Tick`]) and returns the commands for it. The caller owns
//! the device or the mixer, and makes the [`Tick`] from the game's snapshot. Nothing here reads or writes the game's
//! state.
//!
//! [`Reading`] says how the cars' recordings are read: on worker threads while the race goes on, or at once on the
//! calling thread, so that every tick has all of its sound. [`Listen`] narrows what is heard, for measuring.

mod others;
mod player;

use std::path::PathBuf;
use std::sync::mpsc::Receiver;

use engine_audio::Command;

use crate::CarInput;
use crate::bank::{Bank, CarBanks, Shelf};
use crate::engine::LOOP_VOICES;
use crate::field::{Ear, FieldCar};
use crate::split;
use crate::start::Start;

use others::Others;
use player::PlayerCar;

/// A car as its recordings are loaded: its content ID, its install's root and its engine sound variant.
pub type CarKey = (String, PathBuf, u8);

/// A car of the field: what it loads, and whether it has a turbo.
pub type FieldKey = (CarKey, bool);

/// How many one-shot sounds a car has had since it came. A sound plays when its count changes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shots {
    pub blow_offs: u32,
    pub hits: u32,
}

/// A player's car after a tick.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Player {
    /// What its sound is loaded by (None: it has no content ID, so no recordings).
    pub key: Option<CarKey>,
    pub shots: Shots,
    /// Its inputs. `blow_off` and `hit` hold the last one's values; each is played only when its count in `shots`
    /// changed. `paused` is not read: [`Tick::paused`] is.
    pub input: CarInput,
}

/// One car of the race after a tick, as the views hear it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Car {
    /// What its sound is loaded by (None: nothing, the car is silent).
    pub key: Option<FieldKey>,
    /// A ghost: never heard.
    pub ghost: bool,
    pub shots: Shots,
    /// Its inputs, place and speed. `engine.blow_off` holds the last one's value, played when its count in `shots`
    /// changed. `engine.hit` is not read: only a player's own car is heard to crash.
    pub car: FieldCar,
}

/// What a tick says of the race that is heard.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tick {
    /// Each player's car (None: no such player).
    pub players: [Option<Player>; split::CARS],
    /// Every car of the race, by its number.
    pub cars: Vec<Car>,
    /// One listener per player view.
    pub ears: Vec<Ear>,
    pub paused: bool,
    /// The steps of 1/60 s to the start, and the steps to go at which the start's sounds play: the beeps, then the
    /// start's own ([`Start::frame`]).
    pub to_go: i32,
    pub cues: [i32; 4],
    /// The first player's car's install: its title's beeps play.
    pub root: PathBuf,
}

/// How the race's recordings are read, and what is heard without them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reading {
    /// Worker threads read them while the race goes on, and a player's car is silent until its own came. False:
    /// each is read when its car comes, and the tick waits for it.
    pub workers: bool,
    /// A player's car with no recordings plays the made-up engine tone ([`crate::RaceSound`]).
    pub tone: bool,
    /// The recordings are kept when the race is over (false: they go with it).
    pub keep: bool,
}

impl Reading {
    /// A race that is played: nothing waits for a recording.
    pub const LIVE: Reading = Reading { workers: true, tone: true, keep: false };
    /// A race that is rendered to a file: every tick has all of its recordings, and only recordings are heard.
    pub const AT_ONCE: Reading = Reading { workers: false, tone: false, keep: true };
}

/// What of the race is heard. The default: everything, from the views' cameras.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Listen {
    /// Every car is heard from this place (course space, m) by GT2's replay rules, looking at the race's first car.
    pub ear: Option<[f64; 3]>,
    /// The players' cars' whine, kerb and dirt loops play at level 0.
    pub mute_loops: bool,
    /// Only these voices of the players' cars are heard ([`crate::engine`]'s numbers; [`START_SOLO`]: the start's
    /// beeps). Empty: everything.
    pub solo: Vec<usize>,
}

/// [`Listen::solo`]'s number for the start's beeps.
pub const START_SOLO: usize = 99;

/// Something for the caller's log.
#[derive(Clone, Debug)]
pub enum Note<'a> {
    /// A player's car's recordings came.
    Plays { car: &'a str, banks: &'a CarBanks },
    /// A player's car's install has no engine sound record for it.
    NoRecord { car: &'a str },
    /// A player's car's recordings did not read.
    Failed { car: &'a str, why: &'a str },
    /// No thread could be started to read a player's car's recordings.
    NoCarThread { why: &'a str },
    /// No thread could be started to read the start's beeps: the start has none.
    NoStartThread { why: &'a str },
    /// A title's start beeps did not read.
    Start { why: &'a str },
    /// A line about the other cars, in words.
    Others(String),
}

/// The words for what a car plays, for a log.
pub fn plays(b: &CarBanks) -> String {
    let count = |b: &Option<Bank>| b.as_ref().map_or(0, |b| b.recordings.len());
    let has = |b: bool| if b { "yes" } else { "none" };
    format!(
        "{} (engine {} recordings, exhaust {:?} {} recordings, blow-off {}, squeal {}, kerb and dirt {})",
        b.id,
        count(&b.engine),
        b.exhaust_role,
        count(&b.exhaust),
        has(b.blow_off.is_some()),
        has(b.squeal.is_some()),
        b.loops_error.as_deref().unwrap_or(has(b.loops.is_some()))
    )
}

/// The commands' voices that `muted` names play at level 0.
fn silence(cs: &mut [Command], muted: impl Fn(&usize) -> bool) {
    for c in cs {
        if let Command::Start { voice, left, right, .. } | Command::Set { voice, left, right, .. } = c
            && muted(voice)
        {
            (*left, *right) = (0.0, 0.0);
        }
    }
}

/// An ear standing at `at`, looking at `to`.
fn looking(at: [f64; 3], to: [f64; 3]) -> Ear {
    let (x, z) = (to[0] - at[0], to[2] - at[2]);
    let n = x.hypot(z);
    // (y up: the right of a view along (x, z) is (-z, x))
    let right = if n > 0.0 { [-z / n, 0.0, x / n] } else { [1.0, 0.0, 0.0] };
    Ear { place: at, right, velocity: [0.0; 3] }
}

/// The sound of the races of one session: what each car plays and what is being read.
pub struct Race {
    /// Each player's car (split screen has several).
    cars: [PlayerCar; split::CARS],
    /// The race's other cars.
    others: Others,
    /// The recordings all of the race's cars share.
    shelf: Shelf,
    /// The start's beeps, and the thread that reads them.
    start: Start,
    start_loading: Option<Receiver<(Start, Vec<String>)>>,
    reading: Reading,
    listen: Listen,
}

impl Race {
    /// With no installs: no recordings and no beeps.
    pub fn new(reading: Reading, listen: Listen) -> Race {
        Race {
            cars: Default::default(),
            others: Others::new(Vec::new(), !reading.workers),
            shelf: Shelf::default(),
            start: Start::default(),
            start_loading: None,
            reading,
            listen,
        }
    }

    /// For the installs at `roots`. The start's beeps are read here: at once, or by a worker ([`Reading::workers`]).
    pub fn load(roots: &[PathBuf], reading: Reading, listen: Listen, say: &mut dyn FnMut(Note)) -> Race {
        let mut race = Race::new(reading, listen);
        race.others = Others::new(roots.to_vec(), !reading.workers);
        race.shelf = Shelf::new(roots);
        if !reading.workers {
            let (start, why) = Start::load(roots);
            race.start = start;
            why.iter().for_each(|why| say(Note::Start { why }));
            return race;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let roots = roots.to_vec();
        let job = move || {
            let _ = tx.send(Start::load(&roots));
        };
        match std::thread::Builder::new().name("sound-start".into()).spawn(job) {
            Ok(_) => race.start_loading = Some(rx),
            Err(e) => say(Note::NoStartThread { why: &e.to_string() }),
        }
        race
    }

    /// One tick's commands. `tick`: the race heard (None: none, and everything stops). `shown`: the race's picture
    /// is there; until then nothing is heard, and the recordings load.
    pub fn frame(&mut self, tick: Option<&Tick>, shown: bool, say: &mut dyn FnMut(Note)) -> Vec<Command> {
        if let Some((start, why)) = self.start_loading.as_ref().and_then(|rx| rx.try_recv().ok()) {
            (self.start, self.start_loading) = (start, None);
            why.iter().for_each(|why| say(Note::Start { why }));
        }
        let level = split::level(tick.map_or(1, |t| t.players.iter().flatten().count()));
        let paused = tick.is_some_and(|t| t.paused);
        if tick.is_none() && !self.reading.keep {
            self.shelf = self.shelf.emptied();
        }
        let Listen { ear, mute_loops, solo } = &self.listen;
        let alone = |v: &usize| !solo.is_empty() && !solo.contains(v);
        let mut cs = Vec::new();
        for (k, c) in self.cars.iter_mut().enumerate() {
            // (from an ear by the road the players' cars are heard as the field's)
            let own = tick.filter(|_| ear.is_none()).and_then(|t| t.players[k].as_ref());
            let mut car = c.frame(own, paused, shown, &self.shelf, self.reading, say);
            silence(&mut car, |v| (*mute_loops && LOOP_VOICES.contains(v)) || alone(v));
            cs.extend(split::for_player(car, k, level));
        }
        let mut start = match tick {
            Some(t) => self.start.frame((shown && !t.paused).then_some(t.to_go), &t.cues, &t.root),
            None => {
                self.start.over();
                Vec::new()
            }
        };
        silence(&mut start, |_| alone(&START_SOLO));
        cs.extend(start);
        let first = tick.and_then(|t| t.cars.first());
        let from = ear.map(|at| looking(at, first.map_or(at, |c| c.car.place)));
        let mut others = self.others.frame(tick, &self.shelf, !shown, level, from, &mut |l| say(Note::Others(l)));
        silence(&mut others, |_| !solo.is_empty());
        cs.extend(others);
        cs
    }

    /// The mixer is a new one that plays nothing: the next tick starts every voice again.
    pub fn forget(&mut self) {
        for c in &mut self.cars {
            c.stop();
        }
        self.others.stop();
    }

    /// The recording sets kept for the race and their samples' bytes.
    pub fn kept(&self) -> (usize, usize) {
        self.shelf.size()
    }
}

#[cfg(test)]
mod tests;
