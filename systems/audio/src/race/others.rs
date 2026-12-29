//! The race's other cars: which are heard, their recordings read on a thread of their own, and each tick's inputs
//! for [`crate::field`].
//!
//! The field has voices for [`CARS`] cars. In a race of more, the rivals' voices go to the nearest ones, one change
//! a tick: a car that is left falls silent first, and the new one starts on the next tick.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};

use engine_audio::Command;

use super::player::{Counts, News};
use super::{Car, FieldKey, Tick, plays};
use crate::bank::{CarBanks, Shelf};
use crate::field::{CARS, Ear, Field, FieldCar, Loader};

/// What the loading thread sends: a car's sounds (Ok(None): its install has none for it), then one line at the end.
enum Loaded {
    Car(usize, Result<Option<CarBanks>, String>),
    Done(String),
}

/// What the field plays, and what is on its way.
#[derive(Default)]
pub(super) struct Others {
    field: Field,
    /// By car number: what each car loads (None: not heard as one of the field).
    cars: Vec<Option<FieldKey>>,
    /// By car number: its recordings, in a race of more cars than have voices.
    banks: Vec<Option<CarBanks>>,
    places: Places,
    /// The installs: GT2's has the engine of a car with none of its own.
    roots: Vec<PathBuf>,
    loading: Option<Receiver<Loaded>>,
    counts: Vec<Counts>,
    /// Each tick waits for the recordings that are being read.
    wait: bool,
}

/// Which car has which of the field's voices (its place), and the one that is about to get one.
#[derive(Default)]
struct Places {
    cars: [Option<usize>; CARS],
    next: Option<(usize, usize)>,
}

impl Places {
    /// How much nearer than the farthest car with a voice one without has to be, m.
    const NEARER: f64 = 5.0;

    /// The next change: the places from `first` on go to the nearest of `cars` (a car's number and how far it is).
    fn change(&mut self, first: usize, cars: &[(usize, f64)]) {
        let far = |c: &Option<usize>| c.and_then(|c| cars.iter().find(|x| x.0 == c)).map_or(f64::MAX, |x| x.1);
        let out = cars.iter().filter(|c| !self.cars.contains(&Some(c.0))).min_by(|a, b| a.1.total_cmp(&b.1));
        let last = (first..CARS).max_by(|&a, &b| far(&self.cars[a]).total_cmp(&far(&self.cars[b])));
        if let (Some(&(car, at)), Some(place)) = (out, last)
            && (self.cars[place].is_none() || at + Places::NEARER < far(&self.cars[place]))
        {
            self.cars[place] = None;
            self.next = Some((place, car));
        }
    }
}

/// What each car loads as one of the field: the rivals, never a ghost; with `all` (an ear that rides no car) the
/// players' cars too.
fn keys(cars: &[Car], all: bool) -> Vec<Option<FieldKey>> {
    let key = |c: &Car| if c.ghost || (c.car.player && !all) { None } else { c.key.clone() };
    cars.iter().map(key).collect()
}

/// A car's inputs for the field.
fn input(c: &Car, news: News) -> FieldCar {
    let mut car = c.car;
    car.engine.blow_off = car.engine.blow_off.filter(|_| news.blown);
    // (only the players' own cars are heard to crash)
    car.engine.hit = None;
    car
}

impl Others {
    /// For the installs at `roots`. `wait`: no tick goes by without the recordings.
    pub fn new(roots: Vec<PathBuf>, wait: bool) -> Others {
        Others { roots, wait, ..Others::default() }
    }

    /// What stops everything the field plays (the cars stay loaded).
    pub fn stop(&mut self) -> Vec<Command> {
        self.field.frame(&[], &[], false, 1.0)
    }

    /// The race's cars came or changed: stop what plays and read their recordings on a worker.
    fn load(&mut self, cars: Vec<Option<FieldKey>>, shelf: &Shelf, say: &mut dyn FnMut(String)) -> Vec<Command> {
        let cs = self.field.clear();
        self.cars = cars.clone();
        self.loading = None;
        self.counts = cars.iter().map(|_| Counts::default()).collect();
        self.banks = cars.iter().map(|_| None).collect();
        self.places = Places::default();
        if cars.iter().all(Option::is_none) {
            return cs;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let mut loader = Loader::new(shelf.clone(), self.roots.clone());
        let job = move || {
            let started = std::time::Instant::now();
            let mut n = 0;
            for (k, c) in cars.iter().enumerate() {
                let Some(((id, root, variant), turbo)) = c else { continue };
                n += 1;
                // (nobody waits for it any more: another race)
                if tx.send(Loaded::Car(k, loader.load(root, id, *variant, *turbo))).is_err() {
                    return;
                }
            }
            let (sets, bytes) = loader.size();
            let _ = tx.send(Loaded::Done(format!(
                "sound: the other cars: {n} read in {:.0} ms; the race's recordings: {sets} sets, {:.1} MB",
                started.elapsed().as_secs_f64() * 1e3,
                bytes as f64 / 1e6
            )));
        };
        match std::thread::Builder::new().name("sound-field".into()).spawn(job) {
            Ok(_) => self.loading = Some(rx),
            Err(e) => say(format!("sound: no loading thread ({e}); the other cars are silent")),
        }
        cs
    }

    /// The recordings that came.
    fn take_loaded(&mut self, say: &mut dyn FnMut(String)) {
        while let Some(rx) = &self.loading {
            let got = if self.wait { rx.recv().map_err(|_| TryRecvError::Disconnected) } else { rx.try_recv() };
            let (k, sounds) = match got {
                Ok(Loaded::Car(k, s)) => (k, s),
                Ok(Loaded::Done(line)) => {
                    self.loading = None;
                    return say(line);
                }
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    self.loading = None;
                    return say("sound: the other cars' loading thread stopped".into());
                }
            };
            let car = self.cars.get(k).and_then(|c| c.as_ref()).map_or("", |c| c.0.0.as_str());
            let n = k + 1;
            match sounds {
                Ok(Some(b)) => {
                    say(format!("sound: car {n}, {car}, plays {}", plays(&b)));
                    if self.cars.len() > CARS {
                        self.banks[k] = Some(b);
                    } else {
                        self.field.set(k, b);
                    }
                }
                Ok(None) => {
                    say(format!("sound: car {n}, {car}, has no engine sound and no GT2 is installed: silent"));
                }
                Err(e) => say(format!("sound: car {n}, {car}: {e}; silent")),
            }
        }
    }

    /// What each of the field's places plays in a race of more cars than places: `heard` by car.
    fn nearest(&mut self, t: &Tick, heard: &[Option<FieldCar>], from: Option<&Ear>) -> Vec<Option<FieldCar>> {
        if let Some((place, car)) = self.places.next.take()
            && let Some(b) = &self.banks[car]
        {
            self.field.set(place, b.clone());
            self.places.cars[place] = Some(car);
        }
        let ears = from.map_or_else(|| t.ears.clone(), |e| vec![*e]);
        let far = |c: &FieldCar| {
            let to = |e: &Ear| e.place.iter().zip(c.place).map(|(a, b)| (a - b) * (a - b)).sum::<f64>().sqrt();
            ears.iter().map(to).fold(f64::MAX, f64::min)
        };
        let ready = heard.iter().enumerate().filter(|(k, _)| self.banks[*k].is_some());
        let cars: Vec<(usize, f64)> = ready.filter_map(|(k, c)| Some((k, far(c.as_ref()?)))).collect();
        // (a player's own voices are the places from the front)
        let first = if from.is_some() { 0 } else { t.cars.iter().filter(|c| c.car.player).count() };
        self.places.change(first, &cars);
        self.places.cars.iter().map(|c| c.and_then(|c| heard[c])).collect()
    }

    /// One tick's commands for the field of the race in `t` (None: no race heard). `quiet`: its picture is not there
    /// yet. `level`: the players' cars' level. `from`: every car is heard from there by GT2's replay rules, the
    /// players' too.
    pub fn frame(
        &mut self,
        t: Option<&Tick>,
        shelf: &Shelf,
        quiet: bool,
        level: f32,
        from: Option<Ear>,
        say: &mut dyn FnMut(String),
    ) -> Vec<Command> {
        let cars = t.map(|t| keys(&t.cars, from.is_some())).unwrap_or_default();
        let mut cs = if cars != self.cars { self.load(cars, shelf, say) } else { Vec::new() };
        self.take_loaded(say);
        let Some(t) = t else { return cs };
        let mut heard: Vec<Option<FieldCar>> = vec![None; self.cars.len()];
        let keyed = |k: &usize| self.cars.get(*k).is_some_and(Option::is_some);
        for (k, c) in t.cars.iter().enumerate().filter(|(k, _)| keyed(k)) {
            heard[k] = Some(input(c, self.counts[k].news(Some(c.shots))));
        }
        if self.cars.len() > CARS {
            heard = self.nearest(t, &heard, from.as_ref());
        }
        let heard: &[_] = if quiet || t.paused { &[] } else { &heard };
        cs.extend(match from {
            Some(ear) => self.field.frame(heard, &[ear], true, 1.0),
            None => self.field.frame(heard, &t.ears, false, level),
        });
        cs
    }
}

#[cfg(test)]
mod tests;
