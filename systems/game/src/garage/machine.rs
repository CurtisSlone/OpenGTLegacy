//! GT Auto's Machine Test: GT2's three runs with the current car, as it is set up. 0-400 m,
//! 0-1000 m and top speed, alone on the test's own course ([`crate::race::RaceMode::Machine`]). A run costs no day and
//! pays nothing; each car's best result is kept in the save (the `MTST` chunk, [`super::file`]). GT2 keeps the eight
//! best cars a run instead; here every car keeps its own.

use std::collections::BTreeMap;

use career::parts::prize::{self, Won};
use menu::garage::Units;
use menu::gtauto::TestRow;
use race::resources::MachineTest;

use super::Garage;
use crate::race::RaceMode;
use crate::state::{GameState, LoadJob};
use crate::{DriveRequest, Game, GameEvent};

/// A run's result: its time in ms and the highest speed reached in it, 0.01 mph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MachineResult {
    pub ms: u32,
    pub top: u32,
}

/// The best results by car (content ID) and run (its place in [`MachineTest::ALL`]).
pub type MachineBests = BTreeMap<(String, u8), MachineResult>;

fn number(t: MachineTest) -> u8 {
    MachineTest::ALL.iter().position(|x| *x == t).unwrap_or(0) as u8
}

pub fn name(t: MachineTest) -> &'static str {
    match t {
        MachineTest::M400 => "0-400 m",
        MachineTest::M1000 => "0-1000 m",
        MachineTest::TopSpeed => "Top speed",
    }
}

/// Is `a` a better result of run `t` than `b`?
fn better(t: MachineTest, a: MachineResult, b: MachineResult) -> bool {
    match t {
        MachineTest::TopSpeed => a.top > b.top,
        _ => a.ms < b.ms,
    }
}

fn speed(top: u32, u: Units) -> String {
    let mph = f64::from(top) / 100.0;
    match u {
        Units::Us => format!("{mph:.1} mph"),
        Units::Metric => format!("{:.1} km/h", mph * 1.609_344),
    }
}

/// What a run is told as: its time, or its speed.
fn told(t: MachineTest, r: MachineResult, u: Units) -> String {
    match t {
        MachineTest::TopSpeed => speed(r.top, u),
        _ => hud::text::race_time(Some(r.ms)),
    }
}

impl Garage {
    /// Keeps `r` when it is the car's best in run `t`: the one before, if there was one, and whether it is kept.
    fn keep_machine(&mut self, car: &str, t: MachineTest, r: MachineResult) -> (Option<MachineResult>, bool) {
        let key = (car.to_string(), number(t));
        let before = self.machine.get(&key).copied();
        let kept = before.is_none_or(|b| better(t, r, b));
        if kept {
            self.machine.insert(key, r);
        }
        (before, kept)
    }

    /// An event gave what `word` names ([`Won::keep`]).
    fn was_given(&self, word: &str) -> bool {
        self.events.results.values().any(|r| r.given.iter().any(|g| g == word))
    }

    /// The kit piece a 0-400 m run of `ms` gives, put into the garage.
    fn run400_part(&mut self, ms: u32) -> Result<Option<Won>, String> {
        let Some(won) = prize::of_run400(ms, &|word| self.was_given(word)) else { return Ok(None) };
        self.win_part(&won)?;
        let keep: Vec<String> = won.keep.iter().cloned().collect();
        self.events.finished(RUN_400, 1, &keep);
        Ok(Some(won))
    }
}

/// The content ID of the 0-400 m run's record, where what it gave is kept.
const RUN_400: &str = "gt2-event-g400";

/// The page's three runs for the current car. `parts`: graded parts are on.
pub fn rows(g: &Garage, parts: bool, u: Units) -> Vec<TestRow> {
    let car = g.current_car().map_or("", |c| c.id.as_str());
    let row = |t: MachineTest| {
        let best = g.machine.get(&(car.to_string(), number(t)));
        let (sub, about) = match t {
            MachineTest::M400 => ("Standing start", "The time to 400 m, from a stop."),
            MachineTest::M1000 => ("Standing start", "The time to 1000 m, from a stop."),
            MachineTest::TopSpeed => ("One lap", "The highest speed in one lap."),
        };
        let mut lines = vec![about.to_string()];
        match (best, t) {
            (None, _) => {}
            (Some(b), MachineTest::TopSpeed) => lines.push(format!("Best lap run in {}", hud::text::race_time(Some(b.ms)))),
            (Some(b), _) => lines.push(format!("Best run reached {}", speed(b.top, u))),
        }
        match parts.then(career::parts::kit::of_run400).flatten() {
            Some((id, ms)) if t == MachineTest::M400 && !g.was_given(&id.word()) => {
                let kit = id.kit().map_or("", |k| k.name);
                lines.push(format!("In {} s or less: a part of the {kit} kit", super::gtauto::seconds(ms)));
            }
            _ => lines.push("A run costs no day.".into()),
        }
        TestRow {
            name: name(t).into(),
            sub: sub.into(),
            best: best.map_or_else(|| "No run yet".into(), |b| told(t, *b, u)),
            lines,
        }
    };
    MachineTest::ALL.into_iter().map(row).collect()
}

impl Game {
    /// Starts run `k` with the current car (GT Auto's settings saved first).
    pub(crate) fn machine_start(&mut self, k: usize, now: f64) {
        let (Some(t), Some(at)) = (MachineTest::ALL.get(k).copied(), self.garage.current) else { return };
        let Some(car) = self.garage.cars.get(at).map(|c| c.id.clone()) else { return };
        self.save_settings(now, 0.0);
        let (garage, own_setup, parts) = self.owned_garage(Some(at), false);
        self.driving = Some(at);
        self.request = Some(DriveRequest {
            car: Some(car),
            garage,
            own_setup,
            parts,
            paint: self.owned_color(Some(at)),
            mode: RaceMode::Machine(t),
            ..DriveRequest::default()
        });
        self.menu.gtauto.close();
        self.desk = None;
        self.next = Some(GameState::Loading(LoadJob::Race));
    }

    /// The name the run shows and the car's best in it.
    pub(crate) fn machine_names(&self, r: &mut crate::race::RaceSession) {
        let (RaceMode::Machine(t), Some(car)) = (r.request.mode, &r.request.car) else { return };
        let rows = self.menu.garage.rows();
        let named = self.driving.and_then(|k| rows.get(k)).map_or_else(|| car.clone(), |c| c.name.clone());
        r.event_name = format!("{}: {named}", name(t));
        r.test_best = self.garage.machine.get(&(car.clone(), number(t))).map(|b| (b.ms, b.top));
    }

    /// The run is over: its result told on Results, and kept and saved when it is the car's best.
    pub(crate) fn machine_finished(&mut self, now: f64) {
        let Some(r) = self.race.as_mut() else { return };
        let (RaceMode::Machine(t), Some(car)) = (r.request.mode, r.request.car.clone()) else { return };
        let Some((ms, top)) = r.model.hud().best else {
            r.settled = vec!["The run was not finished".into()];
            return;
        };
        let u = super::units(self.session.controls.units);
        let got = MachineResult { ms, top };
        let (before, kept) = self.garage.keep_machine(&car, t, got);
        let mut lines = match t {
            MachineTest::TopSpeed => vec![format!("Top speed: {}", speed(top, u))],
            _ => vec![format!("Time: {}", told(t, got, u)), format!("Speed reached: {}", speed(top, u))],
        };
        lines.push(match before {
            None => "The first result with this car".into(),
            Some(b) if kept => format!("A new best with this car. Before: {}", told(t, b, u)),
            Some(b) => format!("Best with this car: {}", told(t, b, u)),
        });
        let mut won = None;
        if t == MachineTest::M400 && self.session.controls.graded_parts {
            match self.garage.run400_part(ms) {
                Ok(w) => won = w,
                Err(e) => crate::race::log(&format!("machine test: {e}")),
            }
        }
        lines.extend(won.iter().map(|w| super::gtauto::won_text(self.shop.as_ref(), w)));
        self.events.push(GameEvent::Said(format!("machine test: {} {car}: {}", name(t), lines.join("; "))));
        r.settled = lines;
        if kept || won.is_some() {
            self.garage_changed(true, now);
        }
    }

    /// Back on GT Auto's Machine Test page after run `t`.
    pub(crate) fn machine_back(&mut self, t: MachineTest, now: f64) {
        self.open_gtauto(now);
        self.menu.gtauto.show_tests(usize::from(number(t)));
    }
}

#[cfg(test)]
mod tests;
