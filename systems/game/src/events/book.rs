//! The event book: the installed `Event` and `License` records with the names of their courses and cars, read once at
//! the first hall opened, and the halls made of them for the current car ([`Book::hall`]). The entry rules are the
//! `career` crate's ([`may_enter`]); here they are asked and put into words.

use std::collections::HashMap;
use std::path::PathBuf;

use career::parts::kit;
use career::parts::prize::{self, Tier};
use career::entry::{Entrant, Progress, TireClass, may_enter};
use career::payout::Rules;
use career::{param, param_text, payout};
use menu::events::{Hall, Model, PrizeCar, Row, Tab};
use menu::garage::{Row as CarRow, Units, layout_word, thousands};
use engine_core::units::whole_hp;
use ovol::models::container::index::Row as IndexRow;
use ovol::io::{Ovol, Volume};
use ovol::models::container::kind::Kind;
use ovol::models::records::car::CarKind;
use ovol::models::records::event::{Award, Event, EventKind, License};
use ovol::models::records::value::Value;
use cardb::shop::{self as items, Item};

use super::known::{Known, kind_word};
use super::leagues::{self, Leagues, Sort};
use super::pages::{self, PAGES, Page};
use super::programs::{self, Programs};
use super::{awards, license, settle, title};
use crate::arcade::OWN_COURSES;
use crate::pad::Controls;
use crate::race::EventCode;
use crate::garage::shop::{DIRT, Refusal as ShopRefusal, Shop};
use crate::garage::{Garage, OwnedCar};
use crate::mixed::data::Figures;
use crate::mixed::themes::Themes;

/// The shop kinds GT2 counts as tuning parts in its "no tuning parts" rule (not the tires, the weight reduction or
/// the drivetrain's clutch, flywheel and shaft).
const TUNING_KINDS: [&str; 14] = [
    "suspension",
    "brakes",
    "brake_controller",
    "port_polish",
    "engine_balance",
    "displacement",
    "computer",
    "na_tune",
    "turbo",
    "intercooler",
    "muffler",
    "asc",
    "tcs",
    "lsd",
];

/// The part kinds that change the engine's torque.
const ENGINE_KINDS: [&str; 14] = [
    "port_polish",
    "engine_balance",
    "displacement",
    "computer",
    "na_tune",
    "turbo",
    "intercooler",
    "muffler",
    "air_intake",
    "exhaust_manifold",
    "camshafts",
    "supercharger",
    "rev_limiter",
    "torque_camshafts",
];

/// The installed events.
#[derive(Clone, Debug, Default)]
pub struct Book {
    /// In each title's own order.
    pub events: Vec<Event>,
    pub licenses: Vec<License>,
    /// What sets of races give ([`super::awards`]).
    pub awards: Vec<Award>,
    /// The courses' names, by content ID.
    pub(super) courses: HashMap<String, String>,
    /// The cars the events name.
    pub(super) cars: HashMap<String, CarRow>,
    /// The events' courses installed without their racing lines (an install made by an older installer).
    pub(super) old_courses: Vec<String>,
    /// The leagues' own events, as the file has them; resolved on what is installed they are in `events`.
    pub(super) programs: Programs,
    /// Which events can be raced is what it was in the first build with the other titles' events
    /// ([`title::not_yet_at_first`]): for its recordings.
    pub(crate) at_first: bool,
    /// The races by the clock that are not for 2 hours cannot be raced yet: for recordings from before they could.
    pub(crate) before_long: bool,
}

/// The current car as the entry rules read it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    pub car: String,
    pub drivetrain: String,
    /// Its power with its parts on, in whole hp (as shown).
    pub power_hp: i64,
    pub turbo: bool,
    /// Its own or a part.
    pub supercharger: bool,
    pub racing_modification: bool,
    pub tuning_parts: bool,
    pub dirt_tires: bool,
    /// What only the other titles' events ask for: the car's own facts, its weight with its parts, and how good its
    /// fitted tires are.
    pub known: Known,
    pub weight_kg: Option<i64>,
    pub tires: Option<TireClass>,
    /// What the game's tags call the car.
    pub tags: Vec<String>,
    /// The parts fitted: each part kind with its stage, from 1.
    pub parts: Vec<(String, u8)>,
}

/// How good the tires of stage `stage` are (GT2's kinds: 1 sports, 2 to 5 racing, 6 the simulation ones, 7 dirt) on a
/// car whose own are `stock`.
fn tire_class(stage: u8, stock: TireClass) -> TireClass {
    match stage {
        1 => TireClass::Sports,
        2..=5 => TireClass::Racing,
        // (dirt tires are put on for a rally only: another event is driven on the car's own)
        0 | 7 => stock,
        _ => TireClass::Normal,
    }
}

impl Facts {
    /// Garage car `c`, its drivetrain from its row on the Garage page.
    pub fn of(shop: &Shop, c: &OwnedCar, row: Option<&CarRow>) -> Result<Facts, ShopRefusal> {
        let w = shop.work(c)?;
        let on = |id: &str| -> Result<bool, ShopRefusal> {
            items::kind_of(id).map_or(Ok(false), |k| Ok(w.fitted(shop, c, k)? != 0))
        };
        let mut tuned = false;
        for k in TUNING_KINDS {
            tuned |= on(k)?;
        }
        let figures = shop.figures(c);
        let watts = figures.as_ref().and_then(|f| f.power_w).or(row.and_then(|r| r.power_w));
        let (lines, themes) = (Figures::shipped(), Themes::shipped());
        let known = Known::of(&*shop.record(&c.id)?, lines.cars.get(&c.id), themes.of_car(&c.id));
        let racing_modification = on("racing_modification")?;
        let race = racing_modification || matches!(known.kind, Some(CarKind::Race | CarKind::Rally));
        let stage = items::kind_of("tires").map_or(Ok(0), |k| w.fitted(shop, c, k))?;
        let mut parts = Vec::new();
        for k in &items::KINDS {
            let on = w.fitted(shop, c, k)?;
            parts.extend((on != 0).then(|| (k.id.to_string(), on)));
        }
        let graded = c.parts.iter().filter(|p| c.graded_on.contains(&p.id) && items::kind_of(&p.kind).is_none());
        parts.extend(graded.map(|p| (p.kind.clone(), p.stage)));
        Ok(Facts {
            car: c.id.clone(),
            drivetrain: row.and_then(|r| r.layout).map_or("", layout_word).to_string(),
            power_hp: whole_hp(watts.unwrap_or(0.0)),
            // (the set-up's boost: a car with a turbo, its own or a kit's, has one)
            turbo: w.tune.settings.turbo[0] != 0,
            racing_modification,
            tuning_parts: tuned || c.tuned_with_kinds(),
            dirt_tires: Item::of("tires", DIRT).is_some_and(|i| c.owns(i)),
            weight_kg: figures.and_then(|f| f.mass_kg).map(|m| m.round() as i64),
            tires: Some(tire_class(stage, if race { TireClass::Racing } else { TireClass::Normal })),
            supercharger: known.supercharger || c.graded_of(career::parts::kinds::KINDS[3].id).is_some(),
            known,
            tags: themes.of_car(&c.id).to_vec(),
            parts,
        })
    }

    /// The fitted parts as the entry rules read them.
    fn fitted(&self) -> Vec<(&str, u8)> {
        self.parts.iter().map(|p| (p.0.as_str(), p.1)).collect()
    }

    /// The car as bought: its own figures, no part fitted. The turbo and the tags are the car's as it is.
    fn bought(&self) -> Entrant<'_> {
        let k = &self.known;
        Entrant {
            power: k.power_hp.unwrap_or(0),
            racing_modification: false,
            tuning_parts: false,
            weight_kg: k.weight_kg,
            kind: k.kind.map(kind_word),
            torque_nm: k.torque_nm,
            displacement_cc: k.displacement_cc,
            parts: Some(&[]),
            ..self.entrant(&[], None)
        }
    }

    /// The car as raced, with its `fitted` parts ([`Facts::fitted`]) and the same car as `bought`.
    fn entrant<'a>(&'a self, fitted: &'a [(&'a str, u8)], bought: Option<&'a Entrant<'a>>) -> Entrant<'a> {
        // (a part that changes the engine: its torque and displacement as tuned are not worked out)
        let engine = |kinds: &[&str]| !self.parts.iter().any(|p| kinds.contains(&p.0.as_str()));
        let stock_engine = engine(&ENGINE_KINDS);
        Entrant {
            torque_nm: self.known.torque_nm.filter(|_| stock_engine),
            displacement_cc: self.known.displacement_cc.filter(|_| engine(&["displacement"])),
            maker: self.known.maker.as_deref(),
            parts: Some(fitted),
            stock: bought,
            car: &self.car,
            drivetrain: &self.drivetrain,
            power: self.power_hp,
            turbo: self.turbo,
            racing_modification: self.racing_modification,
            tuning_parts: self.tuning_parts,
            // (the dirt tires are the ones for snow too: GT2 has one kind for loose ground)
            tires: if self.dirt_tires { &["dirt", "snow"] } else { &[] },
            supercharger: self.supercharger,
            weight_kg: self.weight_kg,
            length_mm: self.known.length_mm,
            year: self.known.year,
            country: self.known.country.as_deref(),
            // (the racing modification makes it a race car)
            kind: if self.racing_modification { Some("race") } else { self.known.kind.map(kind_word) },
            open: self.known.open,
            tire_class: self.tires,
            tags: &self.tags,
        }
    }
}

/// The career as the entry rules read it.
pub(super) struct Career<'a>(pub(super) &'a Garage, pub(super) &'a Book);

impl Progress for Career<'_> {
    fn best_place(&self, event: &str) -> Option<u32> {
        self.0.events.best(event)
    }

    /// A license is held when all its tests are passed (one that is not installed cannot be asked for).
    fn holds(&self, id: &str) -> bool {
        let l = self.1.licenses.iter().find(|l| l.id == id && !l.tests.is_empty());
        l.is_none_or(|l| license::holds(l, self.0))
    }
}

/// The English name in a record's names.
fn english(names: &ovol::models::records::model::Names) -> Option<String> {
    catalog::courses::display_name(names)
}

/// The cars a rule or a prize list names.
fn named_cars(e: &Event) -> impl Iterator<Item = &str> {
    let eligible = match param(&e.rules, "cars") {
        Some(Value::List(l)) => l.as_slice(),
        _ => &[],
    };
    eligible
        .iter()
        .filter_map(|v| match v {
            Value::Text(t) => Some(t.as_str()),
            _ => None,
        })
        .chain(e.rewards.prizes.iter().map(|p| p.car.as_str()))
        .chain(license::test_car(e))
}

/// The imported courses of `events` that are installed and have no finished racing lines.
fn old_courses(roots: &[PathBuf], events: &[Event]) -> Vec<String> {
    let races = events.iter().flat_map(|e| &e.races);
    let mut ids: Vec<&String> = races.flat_map(|r| r.course.iter().chain(&r.courses)).collect();
    ids.retain(|id| crate::race::imported_course(id));
    ids.sort();
    ids.dedup();
    let with = |id: &str, kind| crate::race::root_with(roots, id, kind).is_some();
    ids.into_iter().filter(|id| with(id, Kind::Physics) && !with(id, Kind::RaceLines)).cloned().collect()
}

fn records<T: ovol::models::records::Record>(v: &Volume, kind: Kind, out: &mut Vec<T>) {
    let rows = (0..v.index.len()).map(|i| v.index.row(i));
    for r in rows.filter(|r: &IndexRow| r.kind == kind.tag()) {
        match v.read_record_row::<T>(&r) {
            Ok(x) => out.push(x),
            Err(e) => crate::race::log(&format!("events: {}: {e}", v.index.entry(&r).key.id)),
        }
    }
}

/// `3 laps`.
fn laps_word(n: u32) -> String {
    format!("{n} {}", if n == 1 { "lap" } else { "laps" })
}

/// `2 hours`, `2 h 45 min`, `45 min`.
pub(crate) fn minutes_word(m: i64) -> String {
    match (m / 60, m % 60) {
        (0, m) => format!("{m} min"),
        (1, 0) => "1 hour".into(),
        (h, 0) => format!("{h} hours"),
        (h, m) => format!("{h} h {m} min"),
    }
}

impl Book {
    /// The events and licenses installed in `roots` (an ID in two roots: the first root's), and no events of the game's
    /// own.
    pub fn read(roots: &[PathBuf]) -> Book {
        Book::with(roots, &Programs::none())
    }

    /// [`Book::read`], with the leagues' own events of `programs` on what is installed.
    pub fn with(roots: &[PathBuf], programs: &Programs) -> Book {
        let mut b = Book { programs: programs.clone(), ..Book::default() };
        for root in roots {
            let o = match Ovol::shared(root) {
                Ok(o) => o,
                Err(e) => {
                    crate::race::log(&format!("events: {}: {e}", root.display()));
                    continue;
                }
            };
            let (mut ev, mut li, mut aw) = (Vec::new(), Vec::new(), Vec::new());
            for (_, v) in &o.volumes {
                records(v, Kind::Event, &mut ev);
                records(v, Kind::License, &mut li);
                records(v, Kind::Award, &mut aw);
            }
            ev.retain(|e: &Event| b.event(&e.id).is_none());
            li.retain(|l: &License| b.licenses.iter().all(|x| x.id != l.id));
            ev.sort_by_key(|e| e.order);
            li.sort_by_key(|l| l.order);
            b.events.extend(ev);
            b.licenses.extend(li);
            aw.retain(|a: &Award| b.awards.iter().all(|x| x.id != a.id));
            b.awards.extend(aw);
        }
        let opened = content_library::open_roots(roots, engine_ui::log);
        let on: Vec<catalog::Root<'_>> =
            opened.iter().map(|r| catalog::Root { path: &r.path, ovol: &r.ovol }).collect();
        let (courses, _) = catalog::courses::courses(&on);
        b.courses = courses.into_iter().map(|c| (c.line.id.clone(), c.name())).collect();
        let with = |id: &str, kind| crate::race::root_with(roots, id, kind).is_some();
        // (an imported course without its racing lines cannot be raced: the next one stands in)
        let course = |id: &str| {
            b.courses.contains_key(id) && (!crate::race::imported_course(id) || with(id, Kind::RaceLines))
        };
        let own = programs.events(&course, &|id| with(id, Kind::Car));
        b.events.extend(own);
        b.old_courses = old_courses(roots, &b.events);
        let mut ids: Vec<String> = b.events.iter().flat_map(named_cars).map(str::to_string).collect();
        ids.extend(b.licenses.iter().flat_map(|l| &l.rewards.prizes).map(|p| p.car.clone()));
        ids.extend(b.awards.iter().flat_map(|a| &a.rewards.prizes).map(|p| p.car.clone()));
        ids.sort();
        ids.dedup();
        let ask: Vec<(String, Option<String>, bool, u64)> = ids.into_iter().map(|id| (id, None, false, 0)).collect();
        b.cars = menu::garage::rows_of(roots, &ask).into_iter().map(|r| (r.id.clone(), r)).collect();
        b
    }

    /// Why `e` cannot be raced yet with what is installed, for the player (None: it can).
    pub fn not_yet(&self, e: &Event) -> Option<String> {
        if self.at_first {
            return title::not_yet_at_first(e);
        }
        title::not_yet(e).or_else(|| title::long(e).filter(|_| self.before_long)).or_else(|| title::no_field(e)).or_else(|| {
            let mut on = e.races.iter().flat_map(|r| r.course.iter().chain(&r.courses));
            let old = on.find(|c| title::is_title(&e.id) && self.old_courses.contains(c))?;
            Some(format!("Not yet: its course has no racing lines. {}", crate::race::install_again(old)))
        })
    }

    pub fn event(&self, id: &str) -> Option<&Event> {
        self.events.iter().find(|e| e.id == id)
    }

    /// What event `e`'s race is asked for by: GT2's own ID, or another title's content ID.
    pub fn code(e: &Event) -> Option<EventCode> {
        match title::is_title(&e.id) {
            true => EventCode::new(&e.id),
            false => param_text(&e.params, "native_id").and_then(EventCode::new),
        }
    }

    /// The event asked for by `code`.
    pub fn by_code(&self, code: EventCode) -> Option<&Event> {
        if code.is_content() {
            return self.event(code.as_str());
        }
        let own = |e: &&Event| !title::is_title(&e.id) && param_text(&e.params, "native_id") == Some(code.as_str());
        self.events.iter().find(own)
    }

    /// A course's name (its ID when it is not installed).
    pub fn course_name(&self, id: &str) -> String {
        self.courses.get(id).cloned().unwrap_or_else(|| id.to_string())
    }

    /// Every course's name, by content ID.
    pub fn course_names(&self) -> &HashMap<String, String> {
        &self.courses
    }

    pub fn car_name(&self, id: &str) -> String {
        self.cars.get(id).map_or_else(|| id.to_string(), |r| r.name.clone())
    }

    /// The number the garage keeps for the paint `draw` picks of car `id` (None: it has none of its own).
    pub fn paint(&self, id: &str, draw: u32) -> Option<u32> {
        let root = self.cars.get(id)?.root.as_ref()?;
        let paints = menu::paint::read(&*Ovol::shared(root).ok()?, id).ok()?;
        menu::paint::key(id, &paints, draw as usize % paints.len().max(1))
    }

    /// The hall event `e` is entered in.
    pub fn hall_of(e: &Event) -> Option<Hall> {
        Page::of(e).map(|p| p.hall)
    }

    /// The races `e` is numbered with: GT2's cup, another title's set.
    fn cup_of<'a>(&'a self, e: &'a Event) -> impl Iterator<Item = &'a Event> {
        let other = title::is_title(&e.id);
        let (set, none) = (title::set(e), if other { title::set(e).is_none() } else { e.group.is_none() });
        let same = move |x: &&Event| match other {
            true => title::is_title(&x.id) && title::set(x) == set && pages::title_of(x) == pages::title_of(e),
            false => x.group == e.group,
        };
        self.events.iter().filter(move |_| !none).filter(same)
    }

    /// The event's name: the cup's, numbered when the cup has several races (a makers' event: with the maker, and
    /// marked RM when it is for cars with the racing modification).
    pub fn event_name(&self, e: &Event) -> String {
        let mut name = english(&e.names).unwrap_or_else(|| e.id.clone());
        if Page::of(e).is_some_and(|p| p.makers) {
            // (GT4 names some with the maker already)
            if let Some(m) = self.maker(e).filter(|m| !title::is_title(&e.id) || !name.contains(m)) {
                name = format!("{m} {name}");
            }
            if param_text(&e.rules, "tuning") == Some("racing_modification") {
                name.push_str(" (RM)");
            }
        }
        let cup: Vec<&str> = self.cup_of(e).map(|x| x.id.as_str()).collect();
        match cup.iter().position(|id| *id == e.id) {
            Some(k) if cup.len() > 1 => format!("{name} {}", k + 1),
            _ => name,
        }
    }

    /// The maker of a makers' event's cars.
    fn maker(&self, e: &Event) -> Option<&str> {
        named_cars(e).find_map(|id| self.cars.get(id)).map(|r| r.maker_name.as_str())
    }

    /// The courses `race` is drawn from (one, when the record names it), the installed ones.
    pub fn courses_of(&self, race: &ovol::models::records::event::Race) -> Vec<String> {
        match &race.course {
            Some(c) => vec![c.clone()],
            // (GT2's list names one course that no disc has)
            None => race.courses.iter().filter(|c| self.courses.contains_key(*c)).cloned().collect(),
        }
    }

    /// May the career's current car (`car`; None: there is none) enter `e`? Else why not, in words.
    pub fn may_enter(&self, e: &Event, garage: &Garage, car: Option<&Facts>, u: Units) -> Result<(), String> {
        if let Some(why) = self.not_yet(e) {
            return Err(why);
        }
        let fitted = car.map(Facts::fitted).unwrap_or_default();
        // (a car whose power as bought is not known has no car as bought: an event that asks for it refuses)
        let bought = car.filter(|f| f.known.power_hp.is_some()).map(Facts::bought);
        let entrant = car.map(|f| f.entrant(&fitted, bought.as_ref()));
        let career = Career(garage, self);
        let check = |e: &Event| {
            let why = may_enter(e, &self.licenses, entrant.as_ref(), &career);
            // (an event of the game's own asks for the tires last: a car that may never enter is not sent to buy dirt
            // tires first. GT2's events keep GT2's order)
            if matches!(why, Err(career::entry::Refusal::Tires(_))) && programs::is_own(&e.id) {
                let mut rest = e.clone();
                rest.rules.retain(|p| p.name != "tires");
                may_enter(&rest, &self.licenses, entrant.as_ref(), &career)?;
            }
            why
        };
        if !title::is_title(&e.id) || e.requires.is_empty() {
            return check(e).map_err(|why| self.refusal(e, why, (0, 0), u));
        }
        // (an event that cannot be raced yet is not asked for)
        let mut asked = e.clone();
        asked.requires.retain(|id| self.event(id).is_some_and(|x| self.not_yet(x).is_none()));
        let won = asked.requires.iter().filter(|id| garage.events.best(id) == Some(1)).count();
        check(&asked).map_err(|why| self.refusal(e, why, (won, asked.requires.len()), u))
    }

    /// [`Book::may_enter`] from hall `h`: a league locks nothing, so there neither a license nor
    /// another event is asked for; the same event in its game's own hall asks as its game does. The rules for the car
    /// stay.
    pub fn may_enter_in(&self, h: Hall, e: &Event, garage: &Garage, car: Option<&Facts>, u: Units) -> Result<(), String> {
        if !h.is_league() || self.programs.is_empty() {
            return self.may_enter(e, garage, car, u);
        }
        self.may_enter(&Event { license: None, requires: Vec::new(), ..e.clone() }, garage, car, u)
    }

    pub(super) fn license_name(&self, id: &str) -> String {
        let l = self.licenses.iter().find(|l| l.id == id);
        l.and_then(|l| english(&l.names)).unwrap_or_else(|| id.to_string())
    }

    /// `IA License`.
    fn license_word(&self, id: &str) -> String {
        let l = self.licenses.iter().find(|l| l.id == id);
        format!("{} License", l.map_or(id, |l| l.level.as_str()))
    }

    /// The order of a page: by cup, the cup whose first race needs the lowest license first, else the title's.
    fn cup_order(&self, e: &Event) -> (u32, u32, u32) {
        let level = |e: &Event| {
            let l = self.licenses.iter().find(|l| Some(&l.id) == e.license.as_ref());
            l.map_or(0, |l| l.order + 1)
        };
        if title::is_title(&e.id) {
            // (as the disc lists them)
            return (0, 0, e.order);
        }
        let cup = || self.events.iter().filter(|x| x.group == e.group);
        (cup().map(level).min().unwrap_or(0), cup().map(|x| x.order).min().unwrap_or(0), e.order)
    }

    /// What the event asks for and pays.
    fn facts(&self, e: &Event, u: Units) -> Vec<(String, String)> {
        let cr = |n: i64| thousands(n);
        let mut v = vec![("Rules".to_string(), self.rules_text(e, u))];
        if let Some(Value::List(l)) = param(&e.rules, "cars") {
            // (a car's versions have one name: each once)
            let mut names: Vec<String> = Vec::new();
            for id in l.iter().filter_map(|c| if let Value::Text(t) = c { Some(t) } else { None }) {
                let name = self.car_name(id);
                if !names.contains(&name) {
                    names.push(name);
                }
            }
            if !names.is_empty() {
                v.push(("Cars".into(), names.join(", ")));
            }
        }
        // (the first three places: all six do not fit the line)
        let places: Vec<String> = (1..=3)
            .map(|p| Rules::OURS.paid(payout::place_credits(&e.rewards, p)))
            .take_while(|c| *c > 0)
            .map(cr)
            .collect();
        if !places.is_empty() {
            let each = if e.kind == EventKind::Series { "Each race" } else { "Prize" };
            v.push((each.into(), format!("{} Cr.", places.join(" / "))));
        }
        let bonus = Rules::OURS.paid(payout::bonus(&e.rewards));
        if bonus > 0 {
            v.push(("Title".into(), format!("{} Cr.", cr(bonus))));
        }
        v
    }

    fn prize_car(&self, id: &str) -> PrizeCar {
        let r = self.cars.get(id);
        PrizeCar {
            id: id.to_string(),
            title: r.map_or_else(String::new, |r| r.title.clone()),
            name: self.car_name(id),
            root: r.and_then(|r| r.root.clone()),
            ..PrizeCar::default()
        }
    }

    fn row(&self, e: &Event, garage: &Garage, car: Option<&Facts>, u: Units) -> Row {
        let first = e.races.first();
        let course = first.and_then(|r| r.course.clone());
        let sub = if e.races.len() > 1 {
            format!("{} races", e.races.len())
        } else {
            let place = course.as_ref().map_or("Drawn course".into(), |c| self.course_name(c));
            match (first.and_then(|r| r.laps), first.and_then(title::minutes)) {
                (Some(n), _) => format!("{place}, {}", laps_word(n)),
                (None, Some(m)) => format!("{place}, {}", minutes_word(m)),
                (None, None) => place,
            }
        };
        let best = match (garage.events.wins(&e.id), garage.events.best(&e.id)) {
            (0, Some(p)) => format!("Best: {}", crate::race::ordinal(p)),
            (1, _) => "Won".into(),
            (n, _) if n > 1 => format!("Won {n} times"),
            _ => String::new(),
        };
        let left = settle::left(self, garage, e);
        let prizes = e.rewards.prizes.iter();
        let mut cars: Vec<PrizeCar> =
            prizes.map(|p| PrizeCar { given: !left.contains(&p.car), ..self.prize_car(&p.car) }).collect();
        let mut facts = self.facts(e, u);
        for a in self.awards_of(&e.id) {
            let (won, of) = self.award_won(a, garage);
            let given = awards::given(garage, a);
            facts.push((awards::word(a).into(), format!("{won} of {of} won")));
            cars.extend(a.rewards.prizes.iter().filter(|p| p.condition == "complete").map(|p| PrizeCar {
                label: if given.contains(&p.car) { String::new() } else { format!("All {of} won: ") },
                given: given.contains(&p.car),
                ..self.prize_car(&p.car)
            }));
        }
        Row {
            id: e.id.clone(),
            name: self.event_name(e),
            sub,
            license: e.license.as_ref().map_or_else(String::new, |l| self.license_word(l)),
            won: best.starts_with("Won"),
            best,
            course,
            facts,
            cars,
            part: String::new(),
            refused: self.may_enter(e, garage, car, u).err(),
        }
    }

    /// Puts the parts the events give for sure on the rows of `m` (the `graded-parts` option is on).
    pub fn add_parts(&self, m: &mut Model, garage: &Garage) {
        for row in m.tabs.iter_mut().flat_map(|t| &mut t.rows) {
            row.part = match m.hall {
                Hall::License => self.license_part(&row.id, garage),
                _ => self.event(&row.id).map_or_else(String::new, |e| self.part_of(e, garage)),
            };
        }
    }

    fn part_of(&self, e: &Event, garage: &Garage) -> String {
        let given = garage.events.results.get(&e.id).map_or(&[][..], |r| &r.given[..]);
        let has = |word: &str| given.iter().any(|g| g == word);
        let tier = Tier::of(e, &self.licenses);
        if let Some((id, k, p)) = kit::at_home(&e.id).and_then(|id| Some((id, id.kit()?, id.piece()?))) {
            let word = if has(&id.word()) { "Won" } else { "First win" };
            return format!("{word}: {} kit's {}", k.name, p.word());
        }
        match tier {
            Tier::Feature => "Every win: a Works part".into(),
            _ if !e.rewards.prizes.is_empty() || has(prize::FIRST) => String::new(),
            Tier::One | Tier::Two => "First win: a Tuned part".into(),
            Tier::Three => "First win: a Tuned or Works part".into(),
            Tier::Four => "First win: a Works part".into(),
        }
    }

    /// The pages of hall `h` as each title has them: GT2's, then the others'.
    fn title_pages(&self, h: Hall, garage: &Garage, car: Option<&Facts>, u: Units, offered: impl Fn(&&Event) -> bool) -> Vec<Tab> {
        let mut on: Vec<(&Page, Vec<&Event>)> = PAGES.iter().filter(|p| p.hall == h).map(|p| (p, Vec::new())).collect();
        for e in self.events.iter().filter(offered) {
            if let Some(p) = Page::of(e)
                && let Some((_, l)) = on.iter_mut().find(|(q, _)| std::ptr::eq(*q, p))
            {
                l.push(e);
            }
        }
        on.retain(|(_, l)| !l.is_empty());
        let several = on.iter().any(|(p, _)| p.title != on[0].0.title);
        on.into_iter()
            .map(|(p, mut l)| {
                if p.makers {
                    // by maker, the events of one in the title's order
                    l.sort_by_cached_key(|e| self.maker(e).unwrap_or("").to_lowercase());
                } else {
                    l.sort_by_cached_key(|e| self.cup_order(e));
                }
                Tab {
                    name: p.word.to_string(),
                    game: if several { pages::game_name(p.title).to_string() } else { String::new() },
                    rows: l.into_iter().map(|e| self.row(e, garage, car, u)).collect(),
                    ..Tab::default()
                }
            })
            .collect()
    }

    /// The league `h` for the career in `garage` with the current car `car`: every title's events together, the ones that
    /// pay least first, then each title's own in its order (`offered`: those the controls let in).
    fn league(&self, h: Hall, garage: &Garage, car: Option<&Facts>, u: Units, offered: impl Fn(&&Event) -> bool) -> Vec<Tab> {
        let row = |e: &Event| {
            let r = self.row(e, garage, car, u);
            match self.programs.is_empty() {
                true => r,
                false => Row { license: String::new(), refused: self.may_enter_in(h, e, garage, car, u).err(), ..r },
            }
        };
        if self.programs.has(h) {
            // (the game's own program: its pages in the file's order, with no game named)
            let mut tabs: Vec<Tab> = Vec::new();
            for e in self.events.iter().filter(|e| self.programs.hall_of(&e.id) == Some(h)) {
                let page = e.group.clone().unwrap_or_default();
                match tabs.iter_mut().find(|t| t.name == page) {
                    Some(t) => t.rows.push(row(e)),
                    None => tabs.push(Tab { name: page, rows: vec![row(e)], ..Tab::default() }),
                }
            }
            return tabs;
        }
        let leagues = Leagues::shipped();
        let discs = self.events.iter().filter(|e| !programs::is_own(&e.id)).filter(offered);
        let placed = discs.filter_map(|e| Some((leagues.of_event(e)?, e)));
        let mut on: Vec<(Sort, &Event)> = placed.filter(|((l, _), _)| *l == h).map(|((_, s), e)| (s, e)).collect();
        let mut least: HashMap<(&str, &str), i64> = HashMap::new();
        for (_, e) in &on {
            let p = least.entry((pages::title_of(e), leagues::cup(e))).or_insert(i64::MAX);
            *p = (*p).min(leagues::pays(e));
        }
        // (a cup's races stay together)
        on.sort_by_cached_key(|(s, e)| {
            let maker = if *s == Sort::Makers { self.maker(e).unwrap_or("").to_lowercase() } else { String::new() };
            let cup = (pages::title_of(e), leagues::cup(e));
            (*s, maker, least.get(&cup).copied(), cup, e.order)
        });
        let rows: Vec<(Sort, &Event, Row)> = on.into_iter().map(|(s, e)| (s, e, row(e))).collect();
        let mut titles: Vec<&str> = rows.iter().map(|(_, e, _)| pages::title_of(e)).collect();
        titles.sort_unstable();
        titles.dedup();
        let mut tabs = Vec::new();
        let several = titles.len() > 1;
        for title in several.then_some(None).into_iter().chain(titles.into_iter().map(Some)) {
            for s in Sort::ALL {
                let mut l: Vec<_> = rows.iter().filter(|(k, e, _)| *k == s && title.is_none_or(|t| pages::title_of(e) == t)).collect();
                if title.is_some() && s != Sort::Makers {
                    l.sort_by_cached_key(|(_, e, _)| self.cup_order(e));
                }
                let row = |(_, e, r): &(Sort, &Event, Row)| Row {
                    sub: match title {
                        None => format!("{}: {}", pages::short_name(pages::title_of(e)), r.sub),
                        Some(_) => r.sub.clone(),
                    },
                    ..r.clone()
                };
                let tab = Tab {
                    name: s.word().to_string(),
                    game: match title {
                        _ if !several => String::new(),
                        None => "All games".into(),
                        Some(t) => pages::game_name(t).to_string(),
                    },
                    rows: l.into_iter().map(row).collect(),
                    ..Tab::default()
                };
                if !tab.rows.is_empty() {
                    tabs.push(tab);
                }
            }
        }
        tabs
    }

    /// The hall `h` for the career in `garage` with the current car `car`: GT2's pages, then the others' (`title_events`
    /// of the controls `c`; `own_courses`: those on a course of the game's own too).
    pub fn hall(&self, h: Hall, garage: &Garage, car: Option<&Facts>, info: String, u: Units, c: &Controls) -> Model {
        let own = |e: &Event| e.races.iter().any(|r| r.course.as_deref().is_some_and(|c| OWN_COURSES.contains(&c)));
        let offered = |e: &&Event| (c.title_events || !title::is_title(&e.id)) && (c.own_courses || !own(e));
        let tabs = match h.is_league() {
            true => self.league(h, garage, car, u, offered),
            false => self.title_pages(h, garage, car, u, offered),
        };
        let empty = tabs.is_empty().then(|| {
            "No events are installed. Install Gran Turismo 2 again to add them.".into()
        });
        Model { hall: h, info, physics: leagues::physics_name(h, c).into(), empty, tabs }
    }
}
