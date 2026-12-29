//! The league events a recording keeps in its start folder, so that a replay races the events the recording was
//! made with.
//!
//! * [`FILE`] (`event-plans.bin`): [`MAGIC`], then the shared words and the plans as one encoded value
//!   ([`encode`], [`decode`]).
//! * `league-events.tsv`, in recordings that hold one: tab separated text ([`parse`]). Lines: `version 1`;
//!   `snow` and `wet` with their courses; `tag TAG WORDS`; `event ID NAME LEAGUE PAGE`, and for the event above
//!   them `rule NAME VALUE...`, `part-tier N`, `grid N`, `apart`, `level L`, `pace FASTEST SLOWEST` (seconds),
//!   `race LAPS COURSE...` (a stand-in's own laps after a star), `race-minutes MINUTES COURSE...`, `endurance`,
//!   `rivals_not TAG COURSE...`, `pays CREDITS...`, `title BONUS`, `needs prize|wet`, `prize CAR...`. Empty lines
//!   and lines that start with `#` are skipped.

use ovol::format::codec::{decode_blocks, encode_blocks};
use ovol::models::records::event::{Event, EventKind, Param, Rewards};
use ovol::models::records::league::{
    APART, CourseGroup, EVENT_PREFIX, EventPlan, EventWords, Format, LEVEL, Need, PACE, PART_TIER, RivalsNot, Round,
    RoundCourse, TagWords,
};
use ovol::models::records::value::Value;

use super::Programs;

/// The file of the encoded plans in a recording's start folder.
pub const FILE: &str = "event-plans.bin";
/// How [`FILE`] begins: its name and the version of its layout.
pub const MAGIC: &[u8; 8] = b"GTLPLAN1";

/// The version of the text [`parse`] reads.
const VERSION: &str = "1";

/// Entry rules whose value is a number.
const NUMBERS: [&str; 5] = ["power_max", "power_min", "weight_max_kg", "year_min", "year_max"];
/// Entry rules whose value is a word.
const WORDS: [&str; 4] = ["drivetrain", "aspiration", "tires", "car_kind"];
/// Entry rules whose value is a list of words.
const LISTS: [&str; 3] = ["tags", "countries", "not_tags"];

/// The bytes of [`FILE`] for `p`.
pub fn encode(p: &Programs) -> Result<Vec<u8>, String> {
    let mut b = MAGIC.to_vec();
    b.extend(encode_blocks(&p.records()).map_err(|e| e.0)?);
    Ok(b)
}

/// The programs in the bytes of a [`FILE`].
pub fn decode(b: &[u8]) -> Result<Programs, String> {
    let rest = b.strip_prefix(MAGIC).ok_or("not an event plans file of this version")?;
    let (words, plans) = decode_blocks::<(EventWords, Vec<EventPlan>)>(rest, "event plans").map_err(|e| e.0)?;
    Programs::of(words, plans)
}

fn param(name: &str, value: Value) -> Param {
    Param { name: name.into(), value }
}

/// A plan with a name and nothing else.
fn blank(id: &str, name: &str, league: &str, page: &str, order: u32) -> EventPlan {
    let event = Event {
        id: format!("{EVENT_PREFIX}{id}"),
        names: vec![("en-US".into(), name.into())],
        kind: EventKind::Race,
        group: Some(page.into()),
        order,
        races: Vec::new(),
        license: None,
        requires: Vec::new(),
        rules: Vec::new(),
        rewards: Rewards::default(),
        params: Vec::new(),
        rows: Vec::new(),
    };
    EventPlan {
        event,
        league: league.into(),
        format: Format::Single,
        rounds: Vec::new(),
        grid: 6,
        prizes: Vec::new(),
        prize_when: None,
        needs: Vec::new(),
        rivals_not: None,
        stock: Vec::new(),
        complete: Default::default(),
        series: Default::default(),
    }
}

/// One line of event `p`: its key and its values.
fn line(p: &mut EventPlan, key: &str, of: &[&str]) -> Result<(), String> {
    let int = |v: &str| v.parse::<u32>().map_err(|_| format!("{v:?} is no number"));
    let texts = |of: &[&str]| of.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    let e = &mut p.event;
    match (key, of) {
        ("rule", [name, of @ ..]) if LISTS.contains(name) && !of.is_empty() => {
            let l = of.iter().map(|t| Value::Text(t.to_string())).collect();
            e.rules.push(param(name, Value::List(l)));
        }
        ("rule", [name, v]) if NUMBERS.contains(name) => e.rules.push(param(name, Value::Int(int(v)?.into()))),
        ("rule", [name, v]) if WORDS.contains(name) => e.rules.push(param(name, Value::Text(v.to_string()))),
        ("level", [l]) => e.params.push(param(LEVEL, Value::Text(l.to_string()))),
        ("part-tier", [n]) => e.params.push(param(PART_TIER, Value::Int(int(n)?.into()))),
        ("pace", [from, to]) => {
            let ms = |v: &str| match v.parse::<f64>() {
                Ok(s) if (1.0..1000.0).contains(&s) => Ok((s * 1000.0).round() as i64),
                _ => Err(format!("{v:?} is no number of seconds")),
            };
            let (a, b) = (ms(from)?, ms(to)?);
            if a >= b {
                return Err("the fastest lap first".into());
            }
            for (name, ms) in PACE.into_iter().zip([a, b]) {
                e.params.push(param(name, Value::Int(ms)));
            }
        }
        ("grid", [n]) => p.grid = int(n)?,
        ("apart", []) => e.params.push(param(APART, Value::Int(1))),
        ("rivals_not", [tag, courses @ ..]) if !courses.is_empty() => {
            p.rivals_not = Some(RivalsNot { tag: tag.to_string(), courses: texts(courses) });
        }
        ("endurance", []) => e.kind = EventKind::Endurance,
        ("race" | "race-minutes", [long, courses @ ..]) if !courses.is_empty() => {
            let mut r = Round::default();
            if key == "race" {
                r.laps = int(long)?;
            } else {
                let day = super::super::title::DAY;
                let m = int(long)?.try_into().ok().filter(|m| (1..=day).contains(m));
                r.minutes = Some(m.ok_or_else(|| format!("{long:?}: 1 to {day} minutes"))?);
            }
            for c in courses {
                let (id, own) = match c.split_once('*') {
                    Some(_) if r.minutes.is_some() => return Err(format!("{c:?}: the race is by the clock")),
                    Some((id, n)) => (id, Some(int(n)?)),
                    None => (*c, None),
                };
                r.courses.push(RoundCourse { id: id.to_string(), laps: own });
            }
            p.rounds.push(r);
        }
        ("pays", places) if !places.is_empty() => {
            e.rewards.credits_by_place = places.iter().map(|v| int(v)).collect::<Result<_, _>>()?;
        }
        ("title", [n]) => e.rewards.bonus = Some(int(n)?),
        ("prize", cars) if !cars.is_empty() => p.prizes = texts(cars),
        ("needs", ["prize"]) => p.needs.push(Need::Prize),
        ("needs", ["wet"]) => p.needs.push(Need::Wet),
        _ => return Err("not known".into()),
    }
    Ok(())
}

/// The programs in the text of a recording's `league-events.tsv`.
pub fn parse(text: &str) -> Result<Programs, String> {
    let mut words = EventWords::default();
    let mut plans: Vec<EventPlan> = Vec::new();
    let mut version = None;
    let mut group = |name: &str, of: &[&str]| {
        let courses = of.iter().map(|c| c.to_string());
        match words.course_groups.iter_mut().find(|g| g.name == name) {
            Some(g) => g.courses.extend(courses),
            None => words.course_groups.push(CourseGroup { name: name.into(), courses: courses.collect() }),
        }
    };
    let mut tags = Vec::new();
    for (n, text_line) in text.lines().enumerate().filter(|(_, l)| !l.is_empty() && !l.starts_with('#')) {
        let w: Vec<&str> = text_line.split('\t').collect();
        let bad = |why: &str| format!("line {}: {why}: {text_line:?}", n + 1);
        match w[..] {
            ["version", v] => version = Some(v.to_string()),
            ["tag", tag, word] => {
                tags.push(TagWords { tags: tag.split(' ').map(str::to_string).collect(), words: word.into() });
            }
            ["snow", ref of @ ..] => group("snow", of),
            ["wet", ref of @ ..] => group("wet", of),
            ["event", id, name, league, page] => {
                if super::super::leagues::league(league).is_none() {
                    return Err(bad("no such league"));
                }
                plans.push(blank(id, name, league, page, plans.len() as u32));
            }
            [key, ref of @ ..] => {
                let p = plans.last_mut().ok_or_else(|| bad("before the first event"))?;
                line(p, key, of).map_err(|why| bad(&why))?;
            }
            [] => {}
        }
    }
    if version.as_deref() != Some(VERSION) {
        return Err(format!("version {version:?}: this build reads {VERSION}"));
    }
    words.car_tags = tags;
    for p in &mut plans {
        let id = &p.event.id;
        let long = p.event.kind == EventKind::Endurance;
        if p.rounds.is_empty() {
            return Err(format!("{id}: no race"));
        }
        if p.rounds.iter().flat_map(|r| r.courses.iter().filter_map(|c| c.laps).chain([r.laps])).any(|n| n > 255) {
            return Err(format!("{id}: at most 255 laps"));
        }
        if long && p.rounds.len() > 1 {
            return Err(format!("{id}: an endurance event is one race"));
        }
        p.format = match (long, p.rounds.len()) {
            (true, _) => Format::Endurance,
            (false, 1) => Format::Single,
            (false, _) => Format::Series,
        };
    }
    Programs::of(words, plans)
}

#[cfg(test)]
mod tests;
