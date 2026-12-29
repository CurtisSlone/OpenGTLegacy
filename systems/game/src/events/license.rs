//! The License Center: GT2's six licenses of ten tests. The pages are an event hall's ([`menu::events`]), one page
//! a license; a test is driven in its own car with its own rules ([`crate::race::RaceMode::License`]), graded by
//! `career::license`, and its medals kept with the career's events ([`super::log::EventLog`]).
//!
//! * A license's tests open when the license below it is held; ten passed tests hold it; ten golds give its prize
//!   car, once. Holding a license gives a Tuned part and ten silvers a Works one ([`career::parts::prize`]), once each.
//!   Nothing pays money. The first start of a test costs a day, a retry does not.
//! * The demonstration is the developers' run from the disc, on classic physics (it is their pad input).

use career::days::{Start, days_for};
use career::entry::may_take;
use career::license::{Targets, TestResult, grade_name};
use career::parts::prize::{self, Won};
use career::{param_int, param_text, payout};
use menu::events::{Hall, Model, PrizeCar, Row, Tab};
use menu::garage::{Units, thousands};
use ovol::models::records::event::{Event, EventKind, License};
use race::components::LicenceStatus;
use race::licence::LicenceFail;

use super::Running;
use super::book::{Book, Career};
use super::settle::{ToWin, draw_part};
use crate::garage::{Came, Garage, OwnedCar};
use crate::race::{EventCode, RaceMode};
use crate::state::{GameState, LoadJob};
use crate::{DriveRequest, Game, GameEvent};

/// The licenses the game has the tests of (another title's records are not driven yet).
const TITLE: &str = "gt2-";

/// A test's time as the HUD writes it.
fn clock(ms: u32) -> String {
    hud::text::race_time(Some(ms))
}

/// A whole-number parameter of the test's race.
fn int(e: &Event, name: &str) -> Option<i64> {
    e.races.first().and_then(|r| param_int(&r.params, name))
}

/// The content ID of the test's car.
pub(super) fn test_car(e: &Event) -> Option<&str> {
    e.races.first().and_then(|r| param_text(&r.params, "car"))
}

/// The tests' best grades in the license's order.
fn grades(l: &License, garage: &Garage) -> Vec<Option<u32>> {
    l.tests.iter().map(|id| garage.events.test(id).grade).collect()
}

/// Whether the career holds `l`.
pub(super) fn holds(l: &License, garage: &Garage) -> bool {
    payout::license_held(&grades(l, garage))
}

/// What a test asks for, in words.
fn goal(e: &Event) -> String {
    let m = |n: i64| format!("{} m", thousands(n));
    match (int(e, "test_kind"), int(e, "stop_box_from_m"), int(e, "stop_box_length_m")) {
        (Some(2), Some(from), Some(len)) => format!("Stop at {} to {}", thousands(from), m(from + len)),
        (Some(5), ..) => match e.races.first().and_then(|r| r.laps) {
            Some(1) | None => "Drive one lap".into(),
            Some(n) => format!("Drive {n} laps"),
        },
        _ => "Reach the finish line".into(),
    }
}

/// How a test starts.
fn start(e: &Event, u: Units) -> String {
    match int(e, "start_speed_kmh").unwrap_or(0) {
        0 => "Standing start".into(),
        kmh => match u {
            Units::Metric => format!("Rolling start at {kmh} km/h"),
            Units::Us => format!("Rolling start at {:.0} mph", kmh as f64 / 1.609_344),
        },
    }
}

impl Book {
    /// The licenses with tests this game drives, the lowest first.
    fn ladder(&self) -> impl Iterator<Item = &License> {
        self.licenses.iter().filter(|l| l.id.starts_with(TITLE) && !l.tests.is_empty())
    }

    /// Whether the career holds the license of `level` (one that is not installed cannot be asked for).
    pub(crate) fn holds_level(&self, level: &str, garage: &Garage) -> bool {
        self.ladder().find(|l| l.level == level).is_none_or(|l| holds(l, garage))
    }

    /// The license test `id` is in, and the test's number from 1.
    fn license_of(&self, id: &str) -> Option<(&License, usize)> {
        self.ladder().find_map(|l| Some((l, l.tests.iter().position(|t| t == id)? + 1)))
    }

    /// `B-1`.
    pub(super) fn test_name(&self, id: &str) -> String {
        self.license_of(id).map_or_else(|| id.to_string(), |(l, n)| format!("{}-{n}", l.level))
    }

    /// `B-1, Toyota Vitz F '99`.
    pub(super) fn test_title(&self, e: &Event) -> String {
        let name = self.test_name(&e.id);
        test_car(e).map_or(name.clone(), |id| format!("{name}, {}", self.car_name(id)))
    }

    /// May the career take the tests of `l`? Else why not.
    fn may_take(&self, l: &License, garage: &Garage) -> Result<(), String> {
        if may_take(l, &Career(garage, self)) {
            return Ok(());
        }
        let below = l.requires.iter().map(|id| self.license_name(id)).collect::<Vec<_>>().join(" and the ");
        Err(format!("You need the {below} first."))
    }

    fn test_row(&self, l: &License, k: usize, e: &Event, garage: &Garage, refused: Option<String>, u: Units) -> Row {
        let got = garage.events.test(&e.id);
        let targets = Targets::of(e).unwrap_or(Targets { ms: Vec::new(), near_miss_limit: 0 });
        let mut facts = vec![("Goal".to_string(), goal(e)), ("Start".into(), start(e, u))];
        let medals: Vec<String> = targets.ms.iter().take(3).map(|t| clock(*t)).collect();
        facts.push(("Medals".into(), medals.join("  /  ")));
        facts.push((
            "Best".into(),
            match (got.best, got.grade) {
                (None, _) => "Not passed yet".into(),
                (Some((t, _)), Some(g)) => format!("{}  ({})", clock(t), grade_name(g)),
                (Some((t, _)), None) if got.near_misses > 0 => {
                    format!("{}  ({} of {} near misses)", clock(t), got.near_misses, targets.near_miss_limit)
                }
                (Some((t, _)), None) => format!("{}  (no medal)", clock(t)),
            },
        ));
        let course = e.races.first().and_then(|r| r.course.clone());
        let car = |id: &str, label: &str, given: bool| {
            let r = self.cars.get(id);
            PrizeCar {
                id: id.to_string(),
                title: r.map_or_else(String::new, |r| r.title.clone()),
                name: self.car_name(id),
                root: r.and_then(|r| r.root.clone()),
                given,
                label: label.to_string(),
            }
        };
        let mut cars: Vec<PrizeCar> = test_car(e).map(|id| car(id, "Test car: ", false)).into_iter().collect();
        let gold = payout::license_prizes(l, &vec![None; l.tests.len()], &vec![Some(0); l.tests.len()]);
        let won = garage.events.results.get(&l.id).map_or(&[][..], |r| &r.given[..]);
        cars.extend(gold.iter().map(|p| {
            let had = won.contains(&p.car);
            car(&p.car, if had { "Won with ten golds: " } else { "For ten golds: " }, had)
        }));
        Row {
            id: e.id.clone(),
            name: format!("{}-{}", l.level, k + 1),
            sub: test_car(e).map_or_else(String::new, |id| self.car_name(id)),
            license: String::new(),
            best: got.grade.map_or_else(String::new, |g| grade_name(g).to_string()),
            won: got.grade.is_some(),
            course,
            facts,
            cars,
            part: String::new(),
            refused,
        }
    }

    /// The part a license still gives, for its tests' rows.
    pub(super) fn license_part(&self, test: &str, garage: &Garage) -> String {
        let Some((l, _)) = self.license_of(test) else { return String::new() };
        let given = garage.events.results.get(&l.id).map_or(&[][..], |r| &r.given[..]);
        let has = |word: &str| given.iter().any(|g| g == word);
        if !has(prize::PASSED) {
            "For all tests passed: a Tuned part".into()
        } else if !has(prize::SILVER) {
            "For ten silvers: a Works part".into()
        } else {
            String::new()
        }
    }

    /// The License Center for the career in `garage`.
    pub fn license_hall(&self, garage: &Garage, u: Units) -> Model {
        let tabs: Vec<Tab> = self
            .ladder()
            .map(|l| {
                let refused = self.may_take(l, garage).err();
                let g = grades(l, garage);
                let passed = g.iter().flatten().count();
                let golds = g.iter().filter(|g| **g == Some(0)).count();
                let name = self.license_name(&l.id);
                let info = match &refused {
                    Some(why) => format!("{name}. {why}"),
                    None if passed == l.tests.len() => format!("{name}, held. {golds} of {passed} golds"),
                    None => format!("{name}. {passed} of {} tests passed, {golds} gold", l.tests.len()),
                };
                let tests = l.tests.iter().enumerate();
                let rows = tests.filter_map(|(k, id)| {
                    Some(self.test_row(l, k, self.event(id)?, garage, refused.clone(), u))
                });
                Tab { name: l.level.clone(), info, rows: rows.collect(), ..Tab::default() }
            })
            .collect();
        let empty = tabs.is_empty().then(|| {
            "No license tests are installed. Install Gran Turismo 2 again to add them.".into()
        });
        Model { hall: Hall::License, info: String::new(), physics: String::new(), empty, tabs }
    }
}

/// What a run of a test gave.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Graded {
    lines: Vec<String>,
    /// The all-gold car, put into the garage (its content ID).
    car: Option<String>,
    /// The license's parts, put into the garage.
    parts: Vec<Won>,
}

/// Grades the run `status` of test `e` (its top speed `top`, 0.01 mph) into `garage`. `parts`: what its current car is
/// offered, for the license's parts (None: the `graded-parts` option is off).
fn grade(
    book: &Book,
    garage: &mut Garage,
    e: &Event,
    (status, top): (LicenceStatus, u32),
    parts: Option<ToWin<'_>>,
) -> Graded {
    let mut out = Graded { lines: Vec::new(), car: None, parts: Vec::new() };
    let Some((l, _)) = book.license_of(&e.id) else { return out };
    let time = match status {
        LicenceStatus::Passed { time } => time.0,
        LicenceStatus::Failed(why) => {
            out.lines.push(
                match why {
                    LicenceFail::Overshoot => "Failed: you passed the end of the stopping zone",
                    LicenceFail::OffCourse => "Failed: you left the course",
                    LicenceFail::Crash => "Failed: you crashed",
                }
                .into(),
            );
            return out;
        }
        LicenceStatus::Running => {
            out.lines.push("The test was not finished".into());
            return out;
        }
    };
    let Some(targets) = Targets::of(e) else {
        out.lines.push(format!("Your time: {}. This test has no target times.", clock(time)));
        return out;
    };
    let before = grades(l, garage);
    let old: TestResult = garage.events.test(&e.id);
    let new = targets.after(old, time, top);
    garage.events.tests.insert(e.id.clone(), new);
    let after = grades(l, garage);
    out.lines.push(match targets.medal(time) {
        Some(g) => format!("{}: {}", grade_name(g), clock(time)),
        None => format!("No medal: {}", clock(time)),
    });
    // the next better medal's time
    let next = targets.medal(time).map_or(Some(2), |g| g.checked_sub(1));
    if let Some((g, t)) = next.and_then(|g| Some((g, targets.ms.get(g as usize)?))) {
        out.lines.push(format!("{} is under {}", grade_name(g), clock(*t)));
    }
    if new.near_misses > old.near_misses {
        out.lines.push(match new.grade {
            Some(_) => format!("{} near misses: the test is passed", new.near_misses),
            None => format!("Near miss {} of {}", new.near_misses, targets.near_miss_limit),
        });
    }
    if old.best.is_some_and(|(t, _)| time < t) {
        out.lines.push("Your best time in this test".into());
    }
    if payout::license_held(&after) && !payout::license_held(&before) {
        out.lines.push(format!("You now hold the {}!", book.license_name(&l.id)));
    }
    let given = garage.events.results.get(&l.id).map_or(Vec::new(), |r| r.given.clone());
    if let Some(p) = payout::license_prizes(l, &before, &after).into_iter().find(|p| !given.contains(&p.car)) {
        let color = book.paint(&p.car, garage.events.draw(&format!("paint {}", l.id)));
        garage.cars.push(OwnedCar {
            color,
            mileage_m: Some(0),
            day: Some(garage.progress.day),
            ..OwnedCar::stock(&p.car, Came::Prize)
        });
        garage.current.get_or_insert(garage.cars.len() - 1);
        garage.events.finished(&l.id, 1, std::slice::from_ref(&p.car));
        out.lines.push(format!("Ten golds! You won the {}. It is in your garage.", book.car_name(&p.car)));
        out.car = Some(p.car.clone());
    }
    if let Some(from) = parts {
        let silver = after.iter().all(|g| g.is_some_and(|g| g <= 1));
        let held = payout::license_held(&after);
        let won = draw_part(garage, from, &l.id, |c| prize::of_license(l.order, held, silver, &given, c));
        for w in won {
            match garage.win_part(&w) {
                Ok(_) => out.parts.push(w),
                Err(e) => crate::race::log(&format!("license: {e}")),
            }
        }
        let keep: Vec<String> = out.parts.iter().filter_map(|w| w.keep.clone()).collect();
        if !keep.is_empty() {
            garage.events.finished(&l.id, 1, &keep);
        }
    }
    out
}

impl Game {
    /// Starts test `id`, or its demonstration.
    pub(super) fn enter_test(&mut self, id: &str, demo: bool, now: f64) -> Result<(), String> {
        self.event_book();
        let book = self.event_book.as_ref().ok_or("No license tests are installed.")?;
        let e = book.event(id).filter(|e| e.kind == EventKind::LicenseTest);
        let e = e.ok_or("This test is not installed.")?;
        let (l, _) = book.license_of(id).ok_or("This test belongs to no license.")?;
        book.may_take(l, &self.garage)?;
        let code = param_text(&e.params, "native_id").and_then(EventCode::new);
        let code = code.ok_or("This test's record has no race.")?;
        let days = if demo { 0 } else { days_for(&e.kind, Start::Entered) };
        self.running = Some(Running {
            event: id.to_string(),
            code,
            hall: Hall::License,
            physics: None,
            seed: 0,
            round: 0,
            rounds: 1,
            points: Vec::new(),
            paid: false,
            field: None,
            page: false,
        });
        self.driving = None;
        self.request = Some(DriveRequest { mode: RaceMode::License { code, demo }, ..DriveRequest::default() });
        self.next = Some(GameState::Loading(LoadJob::Race));
        self.menu.events.close();
        if days > 0 {
            self.garage.progress.advance_days(days);
            self.career_changed(now);
        }
        Ok(())
    }

    /// The test is over: graded and kept (a demonstration is not), its lines for Results.
    pub(super) fn test_finished(
        &mut self,
        book: &Book,
        e: &Event,
        demo: bool,
        parts: Option<ToWin<'_>>,
    ) -> Vec<String> {
        let Some(r) = self.race.as_ref() else { return Vec::new() };
        let w = r.model.world();
        let status = w.cars.licence.rows.first().copied().unwrap_or(LicenceStatus::Running);
        if demo {
            return match status {
                LicenceStatus::Passed { time } => vec![format!("The demonstration's time: {}", clock(time.0))],
                _ => Vec::new(),
            };
        }
        let top = w.race.result.lap_tables.first().map_or(0, |t| u32::from(t.best.top_speed.0));
        let mut g = grade(book, &mut self.garage, e, (status, top), parts);
        g.lines.extend(g.parts.iter().map(|w| crate::garage::gtauto::won_text(self.shop.as_ref(), w)));
        self.events.push(GameEvent::Said(format!("license: {}: {}", e.id, g.lines.join("; "))));
        g.lines
    }

    /// The test (a license's, or a Machine Test's run) driven again from its results: no day, the same car and rules.
    pub(crate) fn retry_test(&mut self) -> bool {
        if matches!(self.request.as_ref().map(|q| q.mode), Some(RaceMode::Machine(_))) {
            self.restart("machine test: again");
            return true;
        }
        let Some(run) = self.running.as_mut().filter(|r| r.hall == Hall::License) else { return false };
        run.paid = false;
        self.restart("license: again");
        true
    }
}

#[cfg(test)]
mod tests;
