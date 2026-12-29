//! The events planned for the leagues: each league one program, with courses and cars of every title and no title
//! named. They are `EventPlan` records of the `game` volume ([`super::shipped`]) and become [`Event`] records on
//! what is installed: a race is on the first installed of its courses, a prize is the first installed of its cars.
//! From there on they are raced, paid and kept as another title's events are ([`super::title`]).
//!
//! What such a record has beyond another title's: the `tags` rule (the game's car tags,
//! [`crate::mixed::themes`]), the parameters `level`, `pace_from_ms`, `pace_to_ms`, `part_tier` and `apart`
//! (`ovol::models::records::league`), and the two set here: [`NO_CARS`] and [`RIVALS_NOT`].

use std::sync::Arc;

use menu::events::Hall;
use ovol::models::records::event::{Event, EventKind, Param, Prize, Race};
use ovol::models::records::league::{EVENT_PREFIX, EventPlan, EventWords, Format, Need};
use ovol::models::records::value::Value;

pub mod recorded;

/// The parameter of an event for cars with a tag none of which is installed: it has no race, and the hall says why
/// ([`super::title::not_yet`]).
pub const NO_CARS: &str = "no_cars";
/// The parameter of a planned event whose opponents have not this tag: set when a round is on one of the courses
/// its plan names (the player's car may have the tag).
pub const RIVALS_NOT: &str = "rivals_not";

/// Whether `id` is a planned event's.
pub fn is_own(id: &str) -> bool {
    id.starts_with(EVENT_PREFIX)
}

/// The record of a planned event, as a race asks for it. One ID is one record within a session.
#[derive(Clone, Debug)]
pub struct OwnEvent(pub Arc<Event>);

impl OwnEvent {
    pub fn new(e: Event) -> OwnEvent {
        OwnEvent(Arc::new(e))
    }
}

impl PartialEq for OwnEvent {
    fn eq(&self, o: &OwnEvent) -> bool {
        self.0.id == o.0.id
    }
}

impl Eq for OwnEvent {}

#[derive(Debug, Default, PartialEq)]
struct Read {
    words: EventWords,
    /// Each plan with its league's hall.
    plans: Vec<(Hall, EventPlan)>,
}

/// The plans and the words they share.
#[derive(Clone, Debug, PartialEq)]
pub struct Programs(Arc<Read>);

impl Default for Programs {
    /// The shipped ones ([`super::shipped`]).
    fn default() -> Programs {
        static SHIPPED: std::sync::OnceLock<Programs> = std::sync::OnceLock::new();
        let read = || {
            let p = super::shipped::program();
            Programs::of(p.words.clone(), p.plans.clone()).unwrap_or_else(|e| {
                crate::race::log(&format!("events: the leagues' events: {e}"));
                Programs::none()
            })
        };
        SHIPPED.get_or_init(read).clone()
    }
}

fn param(name: &str, value: Value) -> Param {
    Param { name: name.into(), value }
}

impl Programs {
    /// No program: every league shows the discs' events.
    pub fn none() -> Programs {
        Programs(Arc::new(Read::default()))
    }

    pub fn is_empty(&self) -> bool {
        self.0.plans.is_empty()
    }

    /// The programs of `plans` with the shared `words`. An error names a plan whose league is not one of the game's.
    pub fn of(words: EventWords, plans: Vec<EventPlan>) -> Result<Programs, String> {
        let hall = |p: EventPlan| match super::leagues::league(&p.league) {
            Some(h) => Ok((h, p)),
            None => Err(format!("{}: no league {}", p.event.id, p.league)),
        };
        let plans = plans.into_iter().map(hall).collect::<Result<_, _>>()?;
        Ok(Programs(Arc::new(Read { words, plans })))
    }

    /// The words and the plans, as [`Programs::of`] takes them.
    pub fn records(&self) -> (EventWords, Vec<EventPlan>) {
        (self.0.words.clone(), self.0.plans.iter().map(|p| p.1.clone()).collect())
    }

    /// Whether league `h` has a program.
    pub fn has(&self, h: Hall) -> bool {
        self.0.plans.iter().any(|p| p.0 == h)
    }

    /// The league of the planned event `id`.
    pub fn hall_of(&self, id: &str) -> Option<Hall> {
        self.0.plans.iter().find(|p| p.1.event.id == id).map(|p| p.0)
    }

    /// What the cars with all of `tags` are called (None: there are no words for exactly these tags).
    pub fn tag_words(&self, tags: &[&str]) -> Option<&str> {
        self.0.words.tag_words(tags)
    }

    /// The events on what is installed (`course`: one that can be raced on; `car`: one that can be won). An event
    /// none of whose courses is there has no race, and the hall says so; so has one for cars with a tag
    /// ([`NO_CARS`]) when no car of the shipped tags that has it is installed. One without what it needs is left
    /// out, and so is one of single races with more than one race: the game runs no such event yet.
    pub fn events(&self, course: &dyn Fn(&str) -> bool, car: &dyn Fn(&str) -> bool) -> Vec<Event> {
        let tagged = |x: &(Hall, EventPlan)| career::param(&x.1.event.rules, "tags").is_some();
        if !self.0.plans.iter().any(tagged) {
            return self.events_with(&|_| true, course, car);
        }
        let themes = crate::mixed::themes::Themes::shipped();
        self.events_with(&|t| themes.ids_with(t).any(car), course, car)
    }

    /// [`Programs::events`]; `tagged`: whether a car with the tag is installed.
    pub(super) fn events_with(
        &self,
        tagged: &dyn Fn(&str) -> bool,
        course: &dyn Fn(&str) -> bool,
        car: &dyn Fn(&str) -> bool,
    ) -> Vec<Event> {
        let (snow, wet) = (self.0.words.courses("snow"), self.0.words.courses("wet"));
        let runs = |p: &&(Hall, EventPlan)| p.1.format != Format::Single || p.1.rounds.len() == 1;
        let on = self.0.plans.iter().filter(runs).map(|(_, p)| (p, on(p, snow, tagged, course, car)));
        on.filter(|(p, e)| listed(p, e, wet)).map(|x| x.1).collect()
    }
}

/// Whether what plan `p` needs is in `e`, the event on what is installed. An endurance event always needs a car and
/// a course.
fn listed(p: &EventPlan, e: &Event, wet: &[String]) -> bool {
    let long = p.event.kind == EventKind::Endurance;
    (!long || !e.races.is_empty())
        && p.needs.iter().all(|n| match n {
            Need::Prize => !e.rewards.prizes.is_empty(),
            Need::Wet => e.races.iter().any(|r| r.course.as_ref().is_some_and(|c| wet.contains(c))),
        })
}

/// Plan `p` on what is installed.
fn on(
    p: &EventPlan,
    snow: &[String],
    tagged: &dyn Fn(&str) -> bool,
    course: &dyn Fn(&str) -> bool,
    car: &dyn Fn(&str) -> bool,
) -> Event {
    let mut e = p.event.clone();
    // (an event for cars with a tag, and none of them installed: nobody can enter it and it has no field)
    if let Some(Value::List(tags)) = career::param(&e.rules, "tags")
        && !tags.iter().any(|t| matches!(t, Value::Text(t) if tagged(t)))
    {
        e.params.push(param(NO_CARS, Value::Int(1)));
        return e;
    }
    e.races = p
        .rounds
        .iter()
        .filter_map(|r| {
            let c = r.courses.iter().find(|c| course(&c.id))?;
            Some((c.laps.unwrap_or(r.laps), r.minutes, &c.id))
        })
        .map(|(laps, minutes, c)| Race {
            course: Some(c.clone()),
            courses: Vec::new(),
            laps: minutes.is_none().then_some(laps),
            opponents: Vec::new(),
            targets: Vec::new(),
            params: std::iter::once(param("grid", Value::Int(p.grid.into())))
                .chain(minutes.map(|m| param("time_limit_min", Value::Int(m.into()))))
                .collect(),
        })
        .collect();
    // (opponents with a tag are left out when a round is on a course they cannot drive)
    if let Some(not) = &p.rivals_not
        && e.races.iter().any(|r| r.course.as_ref().is_some_and(|c| not.courses.contains(c)))
    {
        e.params.push(param(RIVALS_NOT, Value::Text(not.tag.clone())));
    }
    // (an event on snow whose snow courses are not installed is one on dirt: the tires are the same)
    if !e.races.iter().any(|r| r.course.as_ref().is_some_and(|c| snow.contains(c))) {
        for p in e.rules.iter_mut().filter(|p| p.name == "tires" && p.value == Value::Text("snow".into())) {
            p.value = Value::Text("dirt".into());
        }
    }
    // (a series left with one race on what is installed is a single race)
    let series = e.races.len() > 1;
    if series {
        e.kind = EventKind::Series;
    } else {
        e.rewards.bonus = None;
    }
    let by_format = if series { "series_win" } else { "win" };
    let won = p.prize_when.as_deref().filter(|w| series || *w != "series_win").unwrap_or(by_format);
    let prize = p.prizes.iter().find(|c| car(c));
    e.rewards.prizes =
        prize.map(|c| Prize { car: c.clone(), condition: won.into(), pick: "all".into() }).into_iter().collect();
    // (the rules for the car as bought, beside those for the car as raced)
    e.rules.extend(p.stock.iter().map(|r| param(&format!("{}{}", career::entry::STOCK, r.name), r.value.clone())));
    e
}

#[cfg(test)]
mod tests;
