//! The game's side of an event: a hall opened for the current car, an event entered (the day, the field and a drawn
//! course from the career's seed), its race or championship rounds started one after the other, the finish paid and
//! saved, and back to the hall.

use career::days::{Start, days_for};
use career::payout::{self, Finish};
use menu::events::{Hall, Outcome};
use menu::garage::thousands;
use ovol::models::records::event::EventKind;

use super::Running;
use super::book::{Book, Facts};
use super::leagues::{Leagues, SetPhysics};
use super::programs::{self, OwnEvent};
use super::settle::{Settled, ToWin, settle};
use super::title;
use crate::drivers::{Choice, Mix};
use crate::mixed::data::Profile;
use crate::mixed::rivals::Race;
use crate::prerace::Origin;
use crate::race::{self, EventCode, RaceMode, ordinal};
use crate::saved::SAVED;
use crate::state::{GameState, LoadJob};
use crate::{DriveRequest, Game, GameEvent, garage};

impl Game {
    /// The installed events, read at the first use.
    pub(crate) fn event_book(&mut self) -> &Book {
        let roots = &self.session.roots;
        let at_first = !self.session.controls.ai_lines;
        let before_long = !self.session.controls.long_races;
        let programs = &self.session.programs;
        self.event_book.get_or_insert_with(|| {
            let ph = draw::loadtime::Phase::start();
            let b = Book { at_first, before_long, ..Book::with(roots, programs) };
            ph.done("events: the installed events and the names they use");
            b
        })
    }

    /// The current car as the entry rules read it (None: no current car, or its parts cannot be read: logged).
    fn current_facts(&mut self) -> Option<Facts> {
        let k = self.garage.current.filter(|k| *k < self.garage.cars.len())?;
        let said = self.open_shop().and_then(|()| match &self.shop {
            Some(s) => Facts::of(s, &self.garage.cars[k], self.menu.garage.rows().get(k)).map_err(|e| e.to_string()),
            None => Err("no parts shop".into()),
        });
        said.map_err(|e| self.events.push(GameEvent::Said(format!("events: the current car: {e}")))).ok()
    }

    /// Opens hall `h` for the current car.
    pub(crate) fn open_hall(&mut self, h: Hall, now: f64) {
        let facts = self.current_facts();
        let units = garage::units(self.session.controls.units);
        let info = match self.garage.current.and_then(|k| self.menu.garage.rows().get(k)) {
            Some(r) => match r.power_w {
                Some(w) => format!("{}, {}", r.name, menu::garage::power_text(w)),
                None => r.name.clone(),
            },
            None => "No current car".into(),
        };
        self.event_book();
        if let Some(b) = &self.event_book {
            let mut model = match h {
                Hall::License => b.license_hall(&self.garage, units),
                _ => b.hall(h, &self.garage, facts.as_ref(), info, units, &self.session.controls),
            };
            if let Some(row) = self.saved.as_ref().filter(|s| s.shown_in(h) && self.session.controls.long_races).map(|s| s.row(&self.session.roots)) {
                if model.tabs.is_empty() {
                    model.tabs.push(Default::default());
                    model.empty = None;
                }
                // (on every page: the hall opens again on the one it was left on)
                model.tabs.iter_mut().for_each(|t| t.rows.insert(0, row.clone()));
            }
            if self.session.controls.graded_parts {
                b.add_parts(&mut model, &self.garage);
            }
            self.menu.events.open(model, now);
        }
    }

    /// The script's and the recording's `events STEP`: `open HALL` (`league`, `special`, `endurance`, `rally`), or a
    /// step of the open hall.
    pub(crate) fn events_step(&mut self, step: &str, now: f64) {
        if let Some(h) = step.strip_prefix("open ") {
            match Hall::parse(&format!("events-{h}")) {
                Some(h) if self.state == GameState::Menu => self.open_hall(h, now),
                _ => self.events.push(GameEvent::Said(format!("events {step:?}: no such hall, or not in the menu"))),
            }
            return;
        }
        match self.menu.events.script(step, now) {
            Ok(out) => self.hall_outcome(out, false, now),
            Err(e) => self.events.push(GameEvent::Said(e)),
        }
    }

    /// What a hall's action asked for. `page`: an event goes through the page before its race ([`crate::prerace`]; a script's
    /// `events enter` does not).
    pub(crate) fn hall_outcome(&mut self, out: Outcome, page: bool, now: f64) {
        match out {
            Outcome::Stay => {}
            Outcome::Leave => self.menu.events.close(),
            Outcome::Enter(_) | Outcome::Demo(_) => {
                let demo = matches!(out, Outcome::Demo(_));
                let (Outcome::Enter(id) | Outcome::Demo(id)) = out else { return };
                let entered = match self.menu.events.model.hall {
                    _ if id == SAVED => self.continue_race(),
                    Hall::License => self.enter_test(&id, demo, now),
                    _ => self.enter_event(&id, page, now),
                };
                if let Err(e) = entered {
                    self.events.push(GameEvent::Said(format!("events: {id}: {e}")));
                    self.menu.menu.note(e, now, 5.0);
                }
            }
        }
    }

    /// Enters event `id` with the current car: the day it costs, then its (first) race through Loading.
    /// With `page` the page before the race comes first, and the day passes when the race starts there.
    fn enter_event(&mut self, id: &str, page: bool, now: f64) -> Result<(), String> {
        let facts = self.current_facts();
        let units = garage::units(self.session.controls.units);
        let hall = self.menu.events.model.hall;
        self.event_book();
        let book = self.event_book.as_ref().ok_or("No events are installed.")?;
        let e = book.event(id).ok_or("This event is not installed.")?;
        book.may_enter_in(hall, e, &self.garage, facts.as_ref(), units)?;
        let code = Book::code(e).ok_or("This event's record has no race.")?;
        let days = days_for(&e.kind, Start::Entered);
        let series = e.kind == EventKind::Series;
        let rounds = u8::try_from(e.races.len()).map_err(|_| "This championship has too many races.")?;
        let day = self.garage.progress.day;
        let run = Running {
            event: id.to_string(),
            code,
            hall,
            physics: SetPhysics::of(hall, &self.session.controls),
            seed: self.garage.events.draw(&format!("field {id} {day}")),
            round: u8::from(series),
            rounds,
            points: Vec::new(),
            paid: false,
            field: None,
            page,
        };
        let rally = self.start_round(&run)?;
        self.running = Some(run);
        self.menu.events.close();
        if page {
            self.page_before(Origin::Event { days }, vec![self.driving], rally);
        } else {
            self.garage.progress.advance_days(days);
            self.career_changed(now);
        }
        Ok(())
    }

    /// Goes on with the saved race: no day passes (its entry's did), and nothing asks again whether the current car may enter.
    fn continue_race(&mut self) -> Result<(), String> {
        let s = self.saved.clone().ok_or("No race is saved.")?;
        let RaceMode::Event { code, seed, round } = s.request.mode else { return Err("No race is saved.".into()) };
        let event = match &s.request.own_event {
            Some(e) => e.0.id.clone(),
            None => self.event_book().by_code(code).map(|e| e.id.clone()).ok_or("This event is not installed.")?,
        };
        // the car it is driven with: where it was, else the first of its kind, else none (it may have been sold)
        let cars = &self.garage.cars;
        self.driving = s.car.as_ref().and_then(|(k, id)| {
            let same = cars.get(*k).is_some_and(|c| c.id == *id);
            if same { Some(*k) } else { cars.iter().position(|c| c.id == *id) }
        });
        self.running = Some(Running {
            event,
            code,
            hall: s.hall,
            physics: s.request.league.clone(),
            seed,
            round,
            rounds: 1,
            points: Vec::new(),
            paid: false,
            field: s.request.field.clone(),
            page: false,
        });
        self.request = Some(s.request);
        self.next = Some(GameState::Loading(LoadJob::Race));
        self.menu.events.close();
        Ok(())
    }

    /// Asks for the race of `run`'s round, with the current car. Whether it is driven on dirt.
    fn start_round(&mut self, run: &Running) -> Result<bool, String> {
        let k = self.garage.current.ok_or("Pick a current car in the Garage first.")?;
        let car = self.garage.cars.get(k).ok_or("Pick a current car in the Garage first.")?.id.clone();
        let book = self.event_book.as_ref().ok_or("No events are installed.")?;
        let e = book.event(&run.event).ok_or("This event is not installed.")?;
        let race = e.races.get(usize::from(run.round.max(1)) - 1).ok_or("This event has no such race.")?;
        let courses = book.courses_of(race);
        let day = self.garage.progress.day;
        let draw = self.garage.events.draw(&format!("course {} {day} {}", run.event, run.round));
        let course = courses.get(draw as usize % courses.len().max(1)).ok_or("None of its courses is installed.")?;
        let course = course.clone();
        // (GT2's rallies are all on dirt; another title's are where the event asks for the tires)
        let rally = if title::is_title(&e.id) { title::loose(e) } else { e.kind == EventKind::Rally };
        let (garage, own_setup, parts) = self.owned_garage(Some(k), rally);
        self.driving = Some(k);
        self.request = Some(DriveRequest {
            course: Some(course),
            car: Some(car),
            garage,
            own_setup,
            parts,
            paint: self.owned_color(Some(k)),
            mode: RaceMode::Event { code: run.code, seed: run.seed, round: run.round },
            field: run.field.clone(),
            league: run.physics.clone(),
            ..DriveRequest::default()
        });
        self.next = Some(GameState::Loading(LoadJob::Race));
        Ok(rally)
    }

    /// Why the current car cannot start the event under way (None: it can, or there is no event).
    pub(crate) fn out_of_rules(&mut self) -> Option<String> {
        let run = self.running.as_ref()?;
        let (id, hall) = (run.event.clone(), run.hall);
        let facts = self.current_facts();
        let units = garage::units(self.session.controls.units);
        self.event_book();
        let b = self.event_book.as_ref()?;
        b.may_enter_in(hall, b.event(&id)?, &self.garage, facts.as_ref(), units).err()
    }

    /// The opponents of the event race `req` asks for, when they are not settled yet: drawn from every installed
    /// title's cars with the option on, else GT2's own. A Single Race's are drawn as it is built. A replay takes the
    /// recording's, so another install races the same cars. A championship keeps them to its last round.
    pub(crate) fn settle_field(&mut self, req: &mut DriveRequest) -> Result<(), String> {
        if let RaceMode::Single { .. } | RaceMode::Split(_) = req.mode {
            // (drawn as the race is built, [`Game::keep_single`]; a recording made before the Arcade had mixed fields
            // has none: GT2's own)
            if let (None, true, Some(f)) = (&req.field, self.session.controls.mixed_fields, &self.recorded_fields) {
                req.field = Some(f.get(&self.clock.tick()).cloned().unwrap_or_default());
            }
            return Ok(());
        }
        let RaceMode::Event { code, seed, round } = req.mode else { return Ok(()) };
        if programs::is_own(code.as_str()) {
            // (a race under way keeps the record it was entered with)
            let was = req.own_event.take().map(|e| (*e.0).clone());
            let e = was.or_else(|| self.event_book().event(code.as_str()).cloned());
            req.own_event = Some(e.map(OwnEvent::new).ok_or_else(|| format!("{}: no league has this event", code.as_str()))?);
        }
        let profile = Profile::of(req.physics(&self.session.controls));
        if req.field.is_none() && code.is_content() {
            // (another title's: drawn with the option off as well, and recorded: the record names no order)
            let t = self.clock.tick();
            let field = match &self.recorded_fields {
                Some(f) => f.get(&t).cloned().ok_or_else(|| format!("the recording has no field for the race at tick {t}"))?,
                None => match self.draw_rivals(req, code, seed, round, profile) {
                    Some(f) => f,
                    None => {
                        let f = self.draw_title_field(code, seed, round, profile, req.car.as_deref())?;
                        self.with_more(f, req, code, seed, round, profile)
                    }
                },
            };
            self.drawn_field = Some((t, field.clone()));
            req.field = Some(field);
        }
        if req.field.is_none() {
            let field = match (&self.recorded_fields, self.session.controls.mixed_fields) {
                (_, false) => Vec::new(),
                (Some(f), _) => {
                    let t = self.clock.tick();
                    f.get(&t).cloned().ok_or_else(|| format!("the recording has no field for the race at tick {t}"))?
                }
                (None, _) => match self.draw_rivals(req, code, seed, round, profile) {
                    Some(f) => f,
                    None => {
                        let f = self.draw_field(code, seed, round, profile);
                        self.with_more(f, req, code, seed, round, profile)
                    }
                },
            };
            if self.session.controls.mixed_fields {
                self.drawn_field = Some((self.clock.tick(), field.clone()));
            }
            req.field = Some(field);
        }
        self.request = Some(req.clone());
        if let Some(run) = self.running.as_mut().filter(|r| r.code == code) {
            run.field = req.field.clone();
        }
        Ok(())
    }

    /// Keeps the field the Single Race or split screen race `req` was built with: the recording's, and the race's when it is started again.
    pub(crate) fn keep_single(&mut self, req: &DriveRequest) {
        if let (RaceMode::Single { .. } | RaceMode::Split(_), Some(f)) = (req.mode, &req.field) {
            self.drawn_field = Some((self.clock.tick(), f.clone()));
        }
    }

    /// Which driver and styles the opponents of the race `req` have, when that is not settled yet: a replay takes the
    /// recording's, a new race the mix of its league (Arcade's and split screen's is by their level, [`crate::drivers::put_in`]).
    pub(crate) fn settle_driver(&mut self, req: &mut DriveRequest) {
        if self.session.controls.computer_driver == 0 || req.drivers.is_some() {
            return;
        }
        if let Some(s) = &self.recorded_styles {
            // (none: the race had GT2's, as one with no line for the game's own)
            let s = s.get(&self.clock.tick()).cloned();
            req.drivers = Some(s.map_or(Choice::Gt2, Choice::Styles));
            return;
        }
        let RaceMode::Event { code, .. } = req.mode else { return };
        let hall = match &req.league {
            Some(l) => Some(l.league),
            None => {
                let own = self.session.programs.hall_of(code.as_str());
                self.event_book();
                let e = self.event_book.as_ref().and_then(|b| b.by_code(code));
                own.or_else(|| Leagues::shipped().of_event(e?).map(|(h, _)| h))
            }
        };
        req.drivers = hall.and_then(Mix::of).map(Choice::Mix);
    }

    /// Keeps the styles the race was built with, for a recording and for the race started again.
    pub(crate) fn keep_styles(&mut self, req: &DriveRequest) {
        if let Some(Choice::Styles(s)) = &req.drivers {
            self.drawn_styles = Some((self.clock.tick(), s.clone()));
        }
        if let Some(r) = self.request.as_mut() {
            r.drivers = req.drivers.clone();
        }
    }

    /// The opponents of the event race `req` by the difficulty setting, all that Options' "Cars on grid" asks for
    /// ([`crate::mixed::rivals`]). None: the setting leaves the race as it was, or the event's own cars race in it.
    fn draw_rivals(&mut self, req: &DriveRequest, code: EventCode, seed: u32, round: u8, profile: Profile) -> Option<Vec<crate::mixed::Rival>> {
        self.event_book();
        let c = &self.session.controls;
        let by = c.difficulty?.field(race::level_of(req, c))?;
        let e = self.event_book.as_ref().and_then(|b| b.by_code(code))?;
        if !c.mixed_fields && !programs::is_own(&e.id) {
            return None;
        }
        // (GT2's rallies are against a ghost)
        let native = (!code.is_content()).then(|| code.round(round.min(1)));
        let own = match &native {
            Some(_) if e.kind == EventKind::Rally => return None,
            Some(_) => crate::mixed::PLACES,
            None => usize::from(title::cars(title::race_of(e, round).ok()?)) - 1,
        };
        let count = own + crate::grid::more(c.testing.grid(), 1, own);
        let r = Race { by, own, count, seed, profile, player: req.car.as_deref(), parts: c.brand_parts() };
        let ph = draw::loadtime::Phase::start();
        let got = crate::mixed::rivals::from_installs(&self.session.roots, e, native.as_deref(), &r);
        ph.done("race: field drawn by the difficulty");
        match got {
            Ok(d) => d.map(|d| d.field),
            Err(e) => {
                self.events.push(GameEvent::Said(format!("difficulty: the field from before it: {e}")));
                None
            }
        }
    }

    /// A field for event `code`; GT2's own (empty) where the pool has none to give or cannot be read (logged).
    fn draw_field(&mut self, code: EventCode, seed: u32, round: u8, profile: Profile) -> Vec<crate::mixed::Rival> {
        let ph = draw::loadtime::Phase::start();
        self.event_book();
        let e = self.event_book.as_ref().and_then(|b| b.by_code(code));
        let got = match e {
            // (the rallies' opponent is a ghost)
            Some(e) if e.kind == EventKind::Rally => return Vec::new(),
            Some(e) => crate::mixed::draw_from(&self.session.roots, e, &code.round(round.min(1)), seed, profile),
            None => Err(format!("{} is not installed", code.as_str())),
        };
        ph.done("race: mixed field drawn");
        match got {
            Ok(d) => {
                let notes = d.notes.into_iter().map(|n| GameEvent::Said(format!("mixed field: {n}")));
                notes.for_each(|n| self.events.push(n));
                d.field
            }
            Err(e) => {
                self.events.push(GameEvent::Said(format!("mixed field: GT2's own field: {e}")));
                Vec::new()
            }
        }
    }

    /// `field`, just drawn for the race `req`, with the opponents Options' "Cars on grid" asks for behind it ([`crate::grid`]). A
    /// field of GT2's own lists (an empty one) gets its as the race is built.
    fn with_more(&mut self, mut field: Vec<crate::mixed::Rival>, req: &DriveRequest, code: EventCode, seed: u32, round: u8, profile: Profile) -> Vec<crate::mixed::Rival> {
        let c = &self.session.controls;
        let count = crate::grid::more(c.testing.grid(), 1, field.len());
        let Some(e) = self.event_book.as_ref().and_then(|b| b.by_code(code)).filter(|e| count > 0 && !field.is_empty() && e.kind != EventKind::Rally) else {
            return field;
        };
        let round = code.round(round.min(1));
        let native = (!code.is_content()).then_some(round.as_str());
        match crate::grid::for_event(&self.session.roots, e, native, &field, req.car.as_deref(), count, seed, profile, c.mixed_fields) {
            Ok(more) => {
                let said = format!("grid: {} of {count} more opponents", more.len());
                self.events.push(GameEvent::Said(said));
                field.extend(more);
            }
            Err(e) => self.events.push(GameEvent::Said(format!("grid: no more opponents: {e}"))),
        }
        field
    }

    /// The field of another title's event `code`: from every title's cars with the option on, else the event's own.
    fn draw_title_field(
        &mut self,
        code: EventCode,
        seed: u32,
        round: u8,
        profile: Profile,
        player: Option<&str>,
    ) -> Result<Vec<crate::mixed::Rival>, String> {
        let ph = draw::loadtime::Phase::start();
        let mixed = self.session.controls.mixed_fields;
        self.event_book();
        let e = self.event_book.as_ref().and_then(|b| b.by_code(code));
        let e = e.ok_or_else(|| format!("{} is not installed", code.as_str()))?;
        let count = usize::from(title::cars(title::race_of(e, round)?)) - 1;
        let d = crate::mixed::title::draw_for(&self.session.roots, e, count, seed, profile, mixed, player)?;
        ph.done("race: field drawn");
        for n in d.notes {
            self.events.push(GameEvent::Said(format!("mixed field: {n}")));
        }
        Ok(d.field)
    }

    /// The names the event's race shows: its own, its field's cars' and the courses'.
    pub(crate) fn name_event(&mut self, r: race::Naming<'_>) {
        let (code, round, test) = match r.request.mode {
            RaceMode::Event { code, round, .. } => (code, round, false),
            RaceMode::License { code, .. } => (code, 0, true),
            _ => return,
        };
        self.event_book();
        let Some(b) = &self.event_book else { return };
        let own = r.request.own_event.as_ref().map(|e| &*e.0);
        let e = own.or_else(|| b.by_code(code));
        *r.endurance = e.is_some_and(|e| e.kind == EventKind::Endurance);
        *r.event_name = e.map_or_else(|| code.as_str().to_string(), |e| if test { b.test_title(e) } else { b.event_name(e) });
        if let Some(e) = e.filter(|_| test) {
            *r.targets = career::license::Targets::of(e).map_or(Vec::new(), |t| t.ms.into_iter().take(3).collect());
            *r.test_best = self.garage.events.test(&e.id).best;
        }
        if let (1.., Some(e)) = (round, e) {
            r.event_name.push_str(&format!(", race {round} of {}", e.races.len()));
        }
        let cars: Vec<_> = r.field.iter().filter_map(|e| e.id.clone()).map(|id| (id, None, false, 0)).collect();
        let cars = menu::garage::rows_of(&self.session.roots, &cars);
        *r.names = cars.into_iter().map(|c| (c.id, c.name)).collect();
        r.names.extend(b.course_names().iter().map(|(id, n)| (id.clone(), n.clone())));
        let course = format!("gt2-{}", r.course_stem.to_lowercase());
        if r.request.course.is_none() {
            r.request.course = Some(course);
        }
    }

    /// The event's race is over: the finish paid, kept and saved, and what it gave told on Results.
    pub(crate) fn event_finished(&mut self, now: f64) {
        if let Err(e) = self.open_shop() {
            race::log(&format!("events: the parts shop: {e}"));
        }
        let (Some(mut run), Some(book), Some(r)) = (self.running.take(), self.event_book.take(), self.race.as_mut())
        else {
            return;
        };
        let cars = self.garage.cars.len();
        let shop = self.shop.as_ref();
        // what a part won is drawn from: the parts of the car that raced
        let offers = self.session.controls.graded_parts.then(|| {
            let car = self.driving.or(self.garage.current).and_then(|k| self.garage.cars.get(k));
            let can = shop.zip(car).map(|(s, c)| s.can_win(c));
            can.and_then(|r| r.map_err(|e| race::log(&format!("events: the parts to win: {e}"))).ok()).unwrap_or_default()
        });
        let c = &self.session.controls;
        let today = career::parts::roll::Today { vendors: c.engine_vendors, makers: c.engine_vendors && c.part_makers };
        let offers = offers.as_deref().map(|offers| ToWin { offers, today });
        let demo = match r.request.mode {
            RaceMode::License { demo, .. } => Some(demo),
            _ => None,
        };
        let own = r.request.own_event.clone();
        match own.as_ref().map(|e| &*e.0).or_else(|| book.event(&run.event)) {
            Some(e) if demo.is_some() => {
                let lines = self.test_finished(&book, e, demo == Some(true), offers);
                if let Some(r) = self.race.as_mut() {
                    r.settled = lines;
                }
            }
            Some(e) if !run.paid => {
                let place = r.finished();
                let mut lines = Vec::new();
                let pay = |g: &mut garage::Garage, f: Finish| -> Settled {
                    settle(&book, g, e, f, &|id, d| book.paint(id, d), offers).unwrap_or_else(|why| {
                        race::log(&format!("events: {}: {why}", e.id));
                        Settled::default()
                    })
                };
                let cr = |n: i64| format!("{} Cr.", thousands(n));
                let (mut car, mut sets, mut part) = (None, Vec::new(), None);
                if run.round == 0 {
                    if let Some(place) = place {
                        let s = pay(&mut self.garage, Finish::Race { place });
                        lines.push(if s.credits > 0 { format!("Prize money: {}", cr(s.credits)) } else { "No prize money".into() });
                        (car, sets, part) = (s.car, s.sets, s.part);
                    }
                } else {
                    // the points by the places at the player's finish; one who did not finish gets none
                    run.points.resize(r.field.len(), 0);
                    for (k, p) in run.points.iter_mut().enumerate() {
                        let at = if k == 0 { place } else { r.place(k) };
                        *p += at.map_or(0, |at| i64::from(payout::place_points(&e.rewards, at)));
                    }
                    if let Some(place) = place {
                        let s = pay(&mut self.garage, Finish::Round { place });
                        lines.push(format!("Prize money: {}", cr(s.credits)));
                    }
                    let standing = payout::standing_of(&run.points, 0);
                    let mine = run.points.first().copied().unwrap_or(0);
                    if run.round < run.rounds {
                        lines.push(format!("You are {} with {mine} points", ordinal(standing)));
                    } else {
                        let s = pay(&mut self.garage, Finish::Series { standing });
                        lines.push(match standing {
                            1 => format!("You are the champion with {mine} points: {}", cr(s.credits)),
                            n => format!("You are {} in the championship with {mine} points", ordinal(n)),
                        });
                        (car, sets, part) = (s.car, s.sets, s.part);
                    }
                }
                if let Some(id) = car {
                    lines.push(format!("You won the {}. It is in your garage.", book.car_name(&id)));
                }
                for id in sets {
                    lines.push(format!("The whole set is won: the {} is in your garage.", book.car_name(&id)));
                }
                lines.extend(part.map(|w| garage::gtauto::won_text(shop, &w)));
                self.events.push(GameEvent::Said(format!("events: {}: {}", e.id, lines.join("; "))));
                r.settled = lines;
            }
            _ => {}
        }
        run.paid = true;
        self.event_book = Some(book);
        self.running = Some(run);
        for at in cars..self.garage.cars.len() {
            self.give_included_to(at);
        }
        self.garage_changed(true, now);
        // a saved race is over with its own finish, and no other race's; the career is written first. (Also with the finish of
        // the same entry driven anew, which is paid once.)
        let is_its = |s: &crate::saved::SavedRace| self.race.as_ref().is_some_and(|r| s.is_of(&r.request));
        if self.saved.as_ref().is_some_and(is_its) {
            self.saved = None;
            self.events.push(GameEvent::SaveRace(None));
        }
    }

    /// The race left (`done`: from its results), its data dropped: where the game goes. An event goes on with its
    /// next round, or back to its hall; a drive picked in Arcade Mode to its select; any other to the menu.
    pub(crate) fn after_race(&mut self, done: bool, now: f64) -> GameState {
        self.waiting = None;
        if let Some(RaceMode::Machine(t)) = self.request.as_ref().map(|q| q.mode) {
            self.drop_race();
            self.machine_back(t, now);
            return GameState::Menu;
        }
        let arcade = self.arcade.is_some() && self.request.as_ref().is_some_and(|q| q.car.is_some());
        // (left with a save: the hall's highlight is on Continue, so that Cross does not enter it anew)
        let on = self.saved.as_ref().zip(self.request.as_ref()).is_some_and(|(s, q)| q.kept.is_some() && s.is_of(q));
        self.drop_race();
        let Some(mut run) = self.running.take() else {
            return if arcade { GameState::Arcade } else { GameState::Menu };
        };
        if done && run.paid && run.round > 0 && run.round < run.rounds {
            run.round += 1;
            run.paid = false;
            match self.start_round(&run) {
                Ok(rally) => {
                    let page = run.page;
                    self.running = Some(run);
                    if page {
                        self.page_before(Origin::Event { days: 0 }, vec![self.driving], rally);
                    }
                    return self.next.take().unwrap_or(GameState::Loading(LoadJob::Race));
                }
                Err(e) => self.menu.menu.note(e, now, 5.0),
            }
        } else if run.round > 0 && !(run.paid && run.round == run.rounds) {
            self.menu.menu.note("Championship left.".into(), now, 5.0);
        }
        self.open_hall(run.hall, now);
        if on {
            self.menu.events.highlight(SAVED);
        }
        GameState::Menu
    }

    /// The events' lines of the state dump: only while a hall is open or an event is driven.
    pub(crate) fn events_dump(&self) -> String {
        let p = &self.menu.events;
        let hall = if p.is_open() { format!("events {}\n", p.place()) } else { String::new() };
        hall + &self.running.as_ref().map(|r| format!("event {r:?}\n")).unwrap_or_default()
    }
}
