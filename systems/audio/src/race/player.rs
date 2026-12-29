//! One player's car: its recordings, read when the car comes, and each tick's commands for the one player's voices.

use std::sync::mpsc::{Receiver, TryRecvError};

use engine_audio::Command;

use super::{CarKey, Note, Player, Reading, Shots};
use crate::bank::{CarBanks, Shelf};
use crate::engine::EnginePlayer;
use crate::{CarInput, RaceSound};

/// A car's one-shot counts as last heard (None: not heard yet).
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Counts(Option<Shots>);

/// What happened to a car since the last tick heard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct News {
    pub blown: bool,
    pub hit: bool,
}

impl Counts {
    /// What is new in `now` (the first tick of a car only sets the counts).
    pub fn news(&mut self, now: Option<Shots>) -> News {
        let was = std::mem::replace(&mut self.0, now);
        let new = |(a, b): (Shots, Shots)| News { blown: a.blow_offs != b.blow_offs, hit: a.hits != b.hits };
        was.zip(now).map_or_else(News::default, new)
    }
}

/// What a worker sends when it has read a car's recordings (Ok(None): the install has none for the car).
type Read = Result<Option<CarBanks>, String>;

/// One player's car: what it plays, and the recordings on their way.
#[derive(Default)]
pub(super) struct PlayerCar {
    tone: RaceSound,
    /// The car's own recordings (None: it has none, or they are not read yet).
    engine: Option<Box<EnginePlayer>>,
    /// The car the sound is loaded for, or loading.
    car: Option<CarKey>,
    loading: Option<Receiver<Read>>,
    counts: Counts,
}

impl PlayerCar {
    /// What stops everything the car plays.
    pub fn stop(&mut self) -> Vec<Command> {
        let mut cs = self.tone.frame(None);
        if let Some(p) = &mut self.engine {
            cs.extend(p.frame(None));
        }
        cs
    }

    /// Another car came (or none): stop what plays and read its recordings.
    fn load(
        &mut self,
        key: Option<CarKey>,
        shelf: &Shelf,
        reading: Reading,
        say: &mut dyn FnMut(Note),
    ) -> Vec<Command> {
        let mut cs = self.stop();
        self.engine = None;
        self.loading = None;
        self.counts = Counts::default();
        self.car = key.clone();
        let Some((id, root, variant)) = key else { return cs };
        if !reading.workers {
            cs.extend(self.came(shelf.load(&root, &id, variant), say));
            return cs;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let shelf = shelf.clone();
        let job = move || {
            let _ = tx.send(shelf.load(&root, &id, variant));
        };
        match std::thread::Builder::new().name("sound-load".into()).spawn(job) {
            Ok(_) => self.loading = Some(rx),
            Err(e) => say(Note::NoCarThread { why: &e.to_string() }),
        }
        cs
    }

    /// The recordings a worker finished reading, if any.
    fn take_loaded(&mut self, say: &mut dyn FnMut(Note)) -> Vec<Command> {
        let Some(rx) = &self.loading else { return Vec::new() };
        let read = match rx.try_recv() {
            Ok(r) => r,
            Err(TryRecvError::Empty) => return Vec::new(),
            Err(TryRecvError::Disconnected) => Err("the loading thread stopped".into()),
        };
        self.loading = None;
        self.came(read, say)
    }

    /// The car's recordings were read: they play from now on.
    fn came(&mut self, read: Read, say: &mut dyn FnMut(Note)) -> Vec<Command> {
        let car = self.car.as_ref().map_or("", |c| c.0.as_str());
        match read {
            Ok(Some(banks)) => {
                say(Note::Plays { car, banks: &banks });
                self.engine = Some(Box::new(EnginePlayer::new(banks)));
                self.tone.frame(None)
            }
            Ok(None) => {
                say(Note::NoRecord { car });
                Vec::new()
            }
            Err(why) => {
                say(Note::Failed { car, why: &why });
                Vec::new()
            }
        }
    }

    /// One tick's commands: the player's car as the tick left it (None: no such player, nothing heard). `shown`: the
    /// race's picture is there.
    pub fn frame(
        &mut self,
        at: Option<&Player>,
        paused: bool,
        shown: bool,
        shelf: &Shelf,
        reading: Reading,
        say: &mut dyn FnMut(Note),
    ) -> Vec<Command> {
        let key = at.and_then(|p| p.key.clone());
        let mut cs = if key != self.car { self.load(key, shelf, reading, say) } else { Vec::new() };
        cs.extend(self.take_loaded(say));
        let news = self.counts.news(at.map(|p| p.shots));
        let quiet = !shown || self.loading.is_some();
        let car = at.filter(|_| !quiet).map(|p| CarInput {
            paused,
            blow_off: p.input.blow_off.filter(|_| news.blown),
            hit: p.input.hit.filter(|_| news.hit),
            ..p.input
        });
        cs.extend(match &mut self.engine {
            Some(p) => p.frame(car.as_ref()),
            None if reading.tone => self.tone.frame(car.as_ref()),
            None => Vec::new(),
        });
        cs
    }
}
