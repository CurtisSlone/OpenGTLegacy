//! The page before a race: between the choice of an event or an Arcade race and its
//! start. The race is built once for it ([`LoadJob::PreRace`]), so its opponents are settled and shown, and what is changed
//! here never picks others. The car's settings are GT Auto's own page and rules: a garage car's are the career's, any other
//! car's are for this race only. The day an event costs passes at Start Race; the way back costs nothing.
//!
//! The page waits while its race is driven ([`Game::waiting`]): Pause's Quit race comes back to it ([`Game::pre_back`]) with
//! the same car, settings and grid, and a start from there is what Pause's Restart is: no second day, the same opponents.

use menu::gtauto::{Only, Outcome as Set, SetRow};
use menu::prerace::{Car, Key, Model, Outcome, PreRacePage, Row};
use input::{MenuAction, Source};
use cardb::settings::Setting;

use crate::arcade::Setup;
use crate::garage::gtauto::{self, Desk};
use crate::garage::{Came, Garage, OwnedCar};
use crate::pad::players::Transmission;
use crate::race::{self, RaceMode};
use crate::{DriveRequest, Game, GameEvent, GameState, LoadJob, garage};

/// Where the page was opened from, and what its Exit puts back.
#[derive(Clone, Debug, PartialEq)]
pub enum Origin {
    /// An event's hall; the days the entry costs when the race starts.
    Event { days: u32 },
    /// Arcade Mode (its card or split screen's lobby): the field seed and the last setup as they were.
    Arcade { seed: u32, last: Option<Setup> },
}

/// A player's car on the page.
struct Seat {
    /// The garage car (None: an Arcade car).
    owned: Option<usize>,
    /// An Arcade car as a garage of its own, for this race.
    own: Garage,
    line: Option<menu::garage::Row>,
    /// GT Auto's work on it (None: nothing on it can be set).
    work: Option<(Desk, menu::gtauto::Model)>,
}

/// The page before a race.
pub struct PreRace {
    pub page: PreRacePage,
    from: Origin,
    /// The players' garage cars.
    owned: Vec<Option<usize>>,
    /// The race is on dirt (a garage car then goes on its dirt tires).
    rally: bool,
    seats: Vec<Seat>,
    /// Whose settings are open.
    open: usize,
    /// What of the model the car does not change: the title, the race and the grid.
    race: Model,
    /// The race last started from the page (None: none yet).
    raced: Option<Raced>,
}

/// A started race: its mode (with the field seed and a championship's round), course and car.
type Raced = (RaceMode, Option<String>, Option<String>);

fn raced_of(q: &DriveRequest) -> Raced {
    (q.mode, q.course.clone(), q.car.clone())
}

impl PreRace {
    /// The row of setting `s` of the one player's car.
    fn aid(&self, s: Setting) -> Option<&SetRow> {
        let [seat] = &self.seats[..] else { return None };
        let n = gtauto::number_of(s)?;
        seat.work.as_ref()?.1.sets.iter().flat_map(|t| &t.rows).find(|r| r.setting == n)
    }
}

/// What the page tells of the race: the course (without a label), how long it is, the physics, the cars.
fn facts(r: &race::Lineup, course: String, physics: &str) -> Vec<(String, String)> {
    let length = match r.request.mode {
        RaceMode::TimeTrial => ("Mode", "Time Trial".to_string()),
        RaceMode::Rally => ("Mode", "Rally, against the clock".into()),
        _ => ("Length", r.length_word()),
    };
    [("", course), length, ("Physics", physics.to_string()), ("Cars", r.field.len().to_string())]
        .map(|(l, t)| (l.to_string(), t))
        .to_vec()
}

impl Game {
    /// The race just asked for goes through the page first. `owned`: the players' garage cars.
    pub(crate) fn page_before(&mut self, from: Origin, owned: Vec<Option<usize>>, rally: bool) {
        self.pre = Some(PreRace {
            page: PreRacePage::default(),
            from,
            owned,
            rally,
            seats: Vec::new(),
            open: 0,
            race: Model::default(),
            raced: None,
        });
        self.waiting = None;
        self.next = Some(GameState::Loading(LoadJob::PreRace));
    }

    /// Loading: the race's field drawn and its grid listed, for its opponents and what the page tells of it (no world
    /// is built for it: [`race::lineup`]).
    pub(crate) fn pre_load(&mut self, now: f64) {
        let mut req = self.request.clone().unwrap_or_default();
        let fresh = req.field.is_none();
        let field = self.settle_field(&mut req);
        let ph = draw::loadtime::Phase::start();
        // (who drives them is dealt as the race itself loads)
        req.drivers = Some(crate::drivers::Choice::Gt2);
        let built = field.and_then(|()| race::lineup(&self.session.roots, &req, &self.session.controls));
        ph.done("page before the race: the race's field and grid");
        let mut r = match built {
            Ok(r) => r,
            Err(e) => return self.race_refused(&e, now),
        };
        if fresh && matches!(r.request.mode, RaceMode::Single { .. } | RaceMode::Split(_)) {
            self.keep_single(&r.request);
            if let Some(q) = self.request.as_mut() {
                q.field = r.request.field.clone();
            }
        }
        r.names = self.arcade_names();
        self.name_event(r.naming());
        let course = r.request.course.clone();
        let course_name = course.as_ref().and_then(|c| r.names.get(c)).unwrap_or(&r.course_stem).clone();
        let physics = match &req.league {
            Some(l) => l.level.name(),
            None => profiles::name(&self.session.controls.physics),
        };
        // the grid's front first
        let grid: Vec<Car> = (r.grid.iter().filter_map(|&k| Some((k, r.field.get(k)?))))
            .map(|(k, e)| {
                let player = k < r.racing.max(1);
                let name = if r.racing > 1 && player { format!("Player {}: {}", k + 1, r.car_name(e)) } else { r.car_name(e) };
                // (an opponent's brand parts are no secret)
                let tuned = k.checked_sub(r.racing.max(1)).is_some_and(|k| crate::mixed::tuned(r.request.field.as_deref(), k));
                let name = if tuned { format!("{name} (tuned)") } else { name };
                Car { name, player }
            })
            .collect();
        let round = self.running.as_ref().map_or(0, |x| x.round);
        let title = match r.request.mode {
            RaceMode::Event { .. } => r.event_name.clone(),
            RaceMode::TimeTrial => "Time Trial".into(),
            RaceMode::Rally => "Rally".into(),
            RaceMode::Split(_) => "Split Screen".into(),
            _ => "Single Race".into(),
        };
        let model = Model {
            title,
            course,
            facts: facts(&r, course_name, physics),
            grid,
            rivals: matches!(r.request.mode, RaceMode::Single { .. }),
            ask_exit: round > 1 || round == 1 && self.pre.as_ref().is_some_and(|p| p.raced.is_some()),
            ..Model::default()
        };
        drop(r);
        let Some(mut p) = self.pre.take() else {
            self.next = Some(GameState::Menu);
            return;
        };
        p.race = model;
        if p.seats.is_empty() {
            let ph = draw::loadtime::Phase::start();
            p.seats = std::iter::once(&req).chain(&req.others).zip(&p.owned).map(|(q, o)| self.seat(q, *o)).collect();
            ph.done("page before the race: the cars' settings");
        } else if let Some(shop) = &self.shop {
            // (the units may have changed in the race's pause menu)
            let units = garage::units(self.session.controls.units);
            for s in &mut p.seats {
                let g = if s.owned.is_some() { &self.garage } else { &s.own };
                if let Some((d, m)) = s.work.as_mut()
                    && let Err(e) = gtauto::settings_changed(m, shop, g, d, units)
                {
                    self.events.push(GameEvent::Said(format!("before the race: {e}")));
                }
            }
        }
        self.pre = Some(p);
        self.pre_model();
        self.next = Some(GameState::PreRace);
    }

    /// The car of `req`: garage car `owned`, or one of no garage.
    fn seat(&mut self, req: &DriveRequest, owned: Option<usize>) -> Seat {
        let owned = owned.filter(|k| *k < self.garage.cars.len());
        let id = req.car.clone().unwrap_or_default();
        let mut seat = Seat { owned, own: Garage::default(), line: None, work: None };
        match owned {
            Some(k) => seat.line = self.menu.garage.rows().get(k).cloned(),
            None => {
                seat.own.cars.push(OwnedCar::stock(&id, Came::Test));
                seat.own.current = Some(0);
                seat.line = menu::garage::rows_of(&self.session.roots, &[(id.clone(), None, false, 0)]).pop();
            }
        }
        // (an edition's GT2 car drives on its own disc's set-up, whatever a garage has for it)
        if id.starts_with("gt2-") && id.contains('~') {
            return seat;
        }
        let units = garage::units(self.session.controls.units);
        let opened = self.open_shop().and_then(|()| {
            let shop = self.shop.as_ref().ok_or("no parts shop")?;
            let g = if owned.is_some() { &self.garage } else { &seat.own };
            let d = Desk::at(shop, g, owned.unwrap_or(0)).map_err(|e| e.to_string())?;
            let m = gtauto::settings_model(shop, g, &d, seat.line.as_ref(), units).map_err(|e| e.to_string())?;
            Ok((d, m))
        });
        match opened {
            Ok((d, m)) if m.sets.iter().any(|t| !t.rows.is_empty()) => seat.work = Some((d, m)),
            Ok(_) => {}
            Err(e) => self.events.push(GameEvent::Said(format!("before the race: {id}: no settings: {e}"))),
        }
        seat
    }

    /// The page's rows as the cars and the options are now.
    fn pre_model(&mut self) {
        let refused = match self.pre.as_ref().map(|p| &p.from) {
            Some(Origin::Event { .. }) => self.out_of_rules(),
            _ => None,
        };
        let Some(p) = self.pre.as_mut() else { return };
        let many = p.seats.len() > 1;
        let row = |key, label: &str, value: String, dim| Row { key, label: label.into(), value, dim };
        let named = |k: usize, w: &str| if many { format!("Player {} {w}", k + 1) } else { w.to_string() };
        let mut rows = vec![row(Key::Start, "Start Race", String::new(), refused.is_some())];
        for (k, s) in p.seats.iter().enumerate() {
            let value = match &s.work {
                None => "No settings",
                Some(_) if s.owned.is_none() => "For this race",
                Some(_) => "",
            };
            rows.push(row(Key::Settings(k), &named(k, "Car Settings"), value.into(), s.work.is_none()));
            let gear = match self.session.controls.players[k].transmission {
                Transmission::Automatic => "Automatic",
                Transmission::Manual => "Manual",
            };
            rows.push(row(Key::Transmission(k), &named(k, "Transmission"), gear.into(), false));
        }
        for (s, key, label) in [(Setting::Tcs, Key::Traction, "Traction Control"), (Setting::Asc, Key::Stability, "Stability Control")] {
            if let Some(c) = p.aid(s).and_then(|r| r.cells.first()) {
                rows.push(row(key, label, format!("{} of {}", c.text, c.most), c.min >= c.max));
            }
        }
        rows.push(row(Key::Exit, "Exit", if p.race.ask_exit { "Leaves the championship".into() } else { String::new() }, false));
        let info = match &p.seats[..] {
            [s] => {
                let name = s.line.as_ref().map_or("", |r| r.name.as_str());
                let figures = s.work.as_ref().map_or_else(String::new, |w| format!("    {}", w.1.figures.join("    ")));
                format!("{name}{figures}")
            }
            all => format!("{} players", all.len()),
        };
        p.page.set_model(Model { rows, info, refused, ..p.race.clone() });
    }

    /// An action on the page, or on the car's settings over it.
    pub(crate) fn pre_action(&mut self, a: MenuAction, src: Source, now: f64) {
        if let MenuAction::PointerMove { .. } | MenuAction::PointerLeft = a {
            self.mouse = Some(a);
        }
        if self.menu.gtauto.is_open() {
            let out = self.menu.gtauto.apply(a, src);
            if out == Set::Leave {
                self.pre_save(now, 0.0);
                self.menu.gtauto.close();
                self.pre_model();
            } else {
                let open = self.pre.as_ref().map_or(0, |p| p.open);
                self.pre_set(open, &out, now);
            }
            return;
        }
        let Some(p) = self.pre.as_mut() else { return };
        match p.page.apply(a, src) {
            Outcome::Stay => {}
            Outcome::Start => self.pre_start(now),
            Outcome::Exit => self.pre_exit(now),
            Outcome::Settings(k) => {
                let Some(s) = p.seats.get(k) else { return };
                if let Some((_, m)) = &s.work {
                    let only = if s.owned.is_some() { Only::Settings } else { Only::Loaned };
                    p.open = k;
                    self.menu.gtauto.open_settings(m.clone(), only, now);
                }
            }
            Outcome::Step(Key::Transmission(k), _) => {
                let lobby = self.arcade.as_ref().is_some_and(|a| a.lobby.is_some()) && self.running.is_none();
                let Some(t) = self.session.controls.players.get_mut(k).map(|p| &mut p.transmission) else { return };
                *t = if *t == Transmission::Manual { Transmission::Automatic } else { Transmission::Manual };
                let word = t.word().to_string();
                // (a seat in the lobby: until the lobby is left, as its controller)
                if !lobby {
                    self.player_setting(k, "transmission", word);
                }
                self.pre_model();
            }
            Outcome::Step(key, by) => {
                let s = if key == Key::Traction { Setting::Tcs } else { Setting::Asc };
                let step = p.aid(s).and_then(|r| Some(Set::Step { setting: r.setting, at: r.cells.first()?.at, by }));
                if let Some(out) = step {
                    self.pre_set(0, &out, now);
                }
            }
            Outcome::Rivals => {
                // the Arcade's next field
                let (Some(q), Some(a)) = (self.request.as_mut(), self.arcade.as_mut()) else { return };
                if let RaceMode::Single { seed, .. } = &mut q.mode {
                    *seed = a.seed;
                    a.next_seed();
                    q.field = None;
                    // (and who drives them)
                    q.drivers = None;
                    self.next = Some(GameState::Loading(LoadJob::PreRace));
                }
            }
        }
    }

    /// A change of player `k`'s car's settings, by GT Auto's rules: the race takes it, the grid stays.
    fn pre_set(&mut self, k: usize, out: &Set, now: f64) {
        if !matches!(out, Set::Step { .. } | Set::Reset(_) | Set::Revert | Set::Save(_) | Set::Load(_) | Set::Clear(_)) {
            return;
        }
        let units = garage::units(self.session.controls.units);
        let (Some(shop), Some(p)) = (&self.shop, self.pre.as_mut()) else { return };
        let (rally, open) = (p.rally, self.menu.gtauto.is_open());
        let Some(seat) = p.seats.get_mut(k) else { return };
        let owned = seat.owned;
        let g = if owned.is_some() { &mut self.garage } else { &mut seat.own };
        let Some((d, m)) = seat.work.as_mut() else { return };
        let done = match g.gtauto(shop, d, out) {
            Ok(None) => return,
            Ok(Some(done)) => done,
            Err(e) => {
                self.events.push(GameEvent::Said(format!("before the race: {e}")));
                self.menu.gtauto.say(format!("Not done, {e}."), now + 5.0);
                return;
            }
        };
        if owned.is_some() {
            d.unsaved = Some(now);
        }
        if let Err(e) = gtauto::settings_changed(m, shop, g, d, units) {
            self.events.push(GameEvent::Said(format!("before the race: {e}")));
        }
        if open {
            self.menu.gtauto.set_model(m.clone());
            if let Some(n) = done.note {
                self.menu.gtauto.say(n, now + 4.0);
            }
        }
        self.events.push(GameEvent::Said(format!("before the race: {}", done.said)));
        // the race's car, and another player's who drives the same garage car
        let same: Vec<usize> = match owned {
            Some(_) => p.seats.iter().enumerate().filter(|(_, s)| s.owned == owned).map(|(i, _)| i).collect(),
            None => vec![k],
        };
        for s in p.seats.iter_mut().enumerate().filter(|(i, _)| *i != k && same.contains(i)).map(|(_, s)| s) {
            if let Some((d, m)) = s.work.as_mut()
                && let Err(e) = gtauto::settings_changed(m, shop, &self.garage, d, units)
            {
                self.events.push(GameEvent::Said(format!("before the race: {e}")));
            }
        }
        let own = p.seats[k].own.drive_request("-").ok();
        let (garage, setup, parts) = match (owned, own) {
            (Some(_), _) => self.owned_garage(owned, rally),
            (None, Some(q)) => (q.garage, q.own_setup, q.parts),
            (None, None) => return,
        };
        if let Some(q) = self.request.as_mut() {
            for i in same {
                let to = if i == 0 { Some(&mut *q) } else { q.others.get_mut(i - 1) };
                if let Some(to) = to {
                    (to.garage, to.own_setup, to.parts) = (garage.clone(), setup, parts.clone());
                }
            }
        }
        if !open {
            self.pre_model();
        }
    }

    /// Saves a garage car's settings changed `after` seconds ago or longer.
    pub(crate) fn pre_save(&mut self, now: f64, after: f64) {
        let Some(p) = self.pre.as_mut() else { return };
        let desks = || p.seats.iter().filter_map(|s| s.work.as_ref()).filter_map(|w| w.0.unsaved);
        if !desks().any(|t| now - t >= after) {
            return;
        }
        p.seats.iter_mut().filter_map(|s| s.work.as_mut()).for_each(|w| w.0.unsaved = None);
        self.garage_changed(true, now);
    }

    /// Start Race: the day an event costs passes now.
    fn pre_start(&mut self, now: f64) {
        self.pre_save(now, 0.0);
        self.pre_model();
        if self.pre.as_ref().is_none_or(|p| p.page.model.refused.is_some()) {
            return;
        }
        if let Some(mut p) = self.pre.take() {
            match &mut p.from {
                Origin::Event { days } => {
                    // (once: a start after a Quit race costs no other)
                    if *days > 0 {
                        self.garage.progress.advance_days(std::mem::take(days));
                        self.career_changed(now);
                    }
                }
                // (from here on the Arcade is as a started race leaves it)
                Origin::Arcade { seed, last } => {
                    if let Some(a) = &self.arcade {
                        (*seed, *last) = (a.seed, a.last.clone());
                    }
                }
            }
            p.raced = self.request.as_ref().map(raced_of);
            self.waiting = Some(p);
        }
        self.next = Some(GameState::Loading(LoadJob::Race));
    }

    /// Pause's Quit race: the page the race was started from again. False: there is none (the old way back then), or the race
    /// was saved at a stop, which goes on by its hall's Continue and not by a start from the page.
    pub(crate) fn pre_back(&mut self) -> bool {
        let Some(q) = self.request.as_ref().filter(|q| q.kept.is_none()) else { return false };
        let of = raced_of(q);
        let Some(mut p) = self.waiting.take_if(|p| p.raced.as_ref() == Some(&of)) else { return false };
        self.drop_race();
        p.page = PreRacePage::default();
        self.pre = Some(p);
        self.next = Some(GameState::Loading(LoadJob::PreRace));
        true
    }

    /// Exit: back to where the race was chosen, with no day passed and no race driven. After a race quit, as that quit always
    /// left them: its day is spent, and the Arcade has the next rivals.
    fn pre_exit(&mut self, now: f64) {
        self.pre_save(now, 0.0);
        let Some(p) = self.pre.take() else { return };
        let asked = self.request.take();
        self.driving = None;
        match p.from {
            Origin::Event { .. } => {
                if let Some(run) = self.running.take() {
                    if run.round > 1 || run.round == 1 && p.raced.is_some() {
                        self.menu.menu.note("Championship left.".into(), now, 5.0);
                    }
                    self.open_hall(run.hall, now);
                }
                self.next = Some(GameState::Menu);
            }
            Origin::Arcade { seed, last } => {
                if let Some(a) = self.arcade.as_mut() {
                    // (the rivals shown last are the ones of the next start)
                    a.seed = match asked.map(|q| q.mode) {
                        Some(m @ RaceMode::Single { seed, .. }) if p.raced.as_ref().is_none_or(|r| r.0 != m) => seed,
                        _ => seed,
                    };
                    let seed = a.seed;
                    a.last = last;
                    if let Some(l) = a.lobby.as_mut() {
                        l.rules.seed = seed;
                    }
                }
                if let Some(to) = self.mouse.take() {
                    let m = &mut self.menu;
                    m.menu.apply(&m.layout, to, Source::Mouse, now);
                }
                self.next = Some(GameState::Arcade);
            }
        }
    }

    /// Where the page is, for the menu sounds.
    pub(crate) fn pre_place(&self) -> String {
        let g = &self.menu.gtauto;
        if g.is_open() {
            return format!("gtauto {}", g.place());
        }
        self.pre.as_ref().map_or_else(String::new, |p| format!("pre-race {}", p.page.place()))
    }

    /// The page's line of the dump: only while it is there, or waits for its race.
    pub(crate) fn pre_dump(&self) -> String {
        let Some(p) = self.pre.as_ref().or(self.waiting.as_ref()) else { return String::new() };
        let cars: Vec<String> = p.seats.iter().filter(|s| s.owned.is_none()).map(|s| s.own.dump_line()).collect();
        let place = if self.pre.is_some() { p.page.place() } else { "waits".into() };
        format!("pre-race {place} {:?} {cars:?}\n", p.from)
    }
}

#[cfg(test)]
mod live;
