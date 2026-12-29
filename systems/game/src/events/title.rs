//! The other titles' events as races: what the game makes of a GT1, GT3 or GT4 [`Event`] record.
//! The race is the record's own (course, laps, grid, start); what these titles do not give, how GT2's AI drives and how
//! the field is held together, comes from a GT2 event of the same license ([`like`]). GT2's own events are GT2's
//! classic records ([`crate::race`]) and do not come here.

use std::path::PathBuf;

use career::{param_int, param_text};
use ovol::io::Ovol;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::event::{Event, EventKind, Race};
use race::field::TitleRace;

use crate::mixed::entry::Tires;

/// Whether `id` is an event of a title other than GT2.
pub fn is_title(id: &str) -> bool {
    !id.starts_with("gt2-")
}

/// Event `id`'s record.
pub fn read(roots: &[PathBuf], id: &str) -> Result<Event, String> {
    let (_, o): (_, std::sync::Arc<Ovol>) =
        crate::race::root_with(roots, id, Kind::Event).ok_or_else(|| format!("{id}: this event is not installed"))?;
    let key = Key { id: id.into(), kind: Kind::Event.tag(), sub: 0 };
    o.read_record::<Event>(&key).ok_or_else(|| format!("{id}: no event record"))?.map_err(|e| format!("{id}: {e}"))
}

/// The race of round `round` (from 1; 0: a single race's own).
pub fn race_of(e: &Event, round: u8) -> Result<&Race, String> {
    let k = usize::from(round.max(1)) - 1;
    e.races.get(k).ok_or_else(|| format!("{}: no race {}", e.id, k + 1))
}

/// The cars on the grid of `r`, the player's among them: 2 to 6, GT2's race having no more.
pub fn cars(r: &Race) -> u8 {
    param_int(&r.params, "grid").unwrap_or(6).clamp(2, 1 + crate::mixed::PLACES as i64) as u8
}

/// The opponents' cars are GT2 AI cars: the GT2 event whose AI bytes and rubber band `e` is driven on, one of the same
/// license (GT3's rally license as A) and an endurance event for an endurance race.
pub fn like(e: &Event) -> &'static str {
    // (an event of the game's own asks for no license and says the level: [`super::programs`])
    let own = param_text(&e.params, ovol::models::records::league::LEVEL);
    let level = own.or(e.license.as_deref().and_then(|l| l.rsplit('-').next())).unwrap_or("");
    if e.kind == EventKind::Endurance {
        return if matches!(level, "ia" | "s") { "ELS0001" } else { "EPS0001" };
    }
    match level {
        "b" => "FFC0001",
        "a" | "r" => "FFC0002",
        "ib" => "FFC0003",
        "ia" => "GTC0002",
        "s" => "GTW0501",
        _ => "SND0001",
    }
}

/// Whether `e` is driven on loose ground, dirt or snow: its rule asks for the tires.
pub fn loose(e: &Event) -> bool {
    matches!(param_text(&e.rules, "tires"), Some("dirt" | "snow"))
}

/// What the opponents of `e` are on.
pub fn tires(e: &Event) -> Tires {
    if loose(e) { Tires::Dirt } else { Tires::Stock }
}

/// GT2 has one race by the clock: in a race of 99 laps a car finishes at its first lap line after 2 hours
/// (`race::clock`), as its Rome Circuit 2 Hours.
const TWO_HOURS: (i64, u32) = (120, 99);

/// The minutes `r` is driven for (None: it is a race of laps).
pub fn minutes(r: &Race) -> Option<i64> {
    param_int(&r.params, "time_limit_min")
}

/// The longest race by the clock, minutes.
pub const DAY: u16 = 1440;

/// How long race `r` of event `id` is: its laps, and its minutes when it is by the clock and that is not GT2's own 2 hours
/// (an event of the game's own has no GT2 rule to keep). None: the record says neither, or both.
fn length(id: &str, r: &Race) -> Option<(u32, Option<u16>)> {
    match (r.laps, minutes(r)) {
        (Some(n), None) if n > 0 => Some((n, None)),
        (None, Some(m)) if m == TWO_HOURS.0 && !super::programs::is_own(id) => Some((TWO_HOURS.1, None)),
        (None, Some(m)) => u16::try_from(m).ok().filter(|m| (1..=DAY).contains(m)).map(|m| (TWO_HOURS.1, Some(m))),
        _ => None,
    }
}

/// Why `e` could not be raced before the long races (`long-races` off): it is by the clock, and not for 2 hours.
pub(super) fn long(e: &Event) -> Option<String> {
    let on = |r: &Race| length(&e.id, r).is_some_and(|(_, m)| m.is_some());
    (is_title(&e.id) && e.races.iter().any(on)).then(|| BY_THE_CLOCK.into())
}

/// What race `r` of `e` is to the race builder. `pits`: its course has a pit lane. Without one an endurance race is
/// driven without tire wear, as worn tires could not be changed.
pub fn race<'a>(e: &'a Event, r: &Race, point_to_point: bool, pits: bool) -> Result<TitleRace<'a>, String> {
    // (a point-to-point course is driven once)
    let (laps, minutes) = length(&e.id, r).ok_or_else(|| format!("{}: {BY_THE_CLOCK}", e.id))?;
    let laps = if point_to_point { 1 } else { laps };
    Ok(TitleRace {
        id: &e.id,
        like: like(e),
        laps: u8::try_from(laps).map_err(|_| format!("{}: {laps} laps: at most 255", e.id))?,
        minutes: minutes.filter(|_| !point_to_point),
        cars: cars(r),
        start_speed_kmh: param_int(&r.params, "start_speed_kmh").unwrap_or(0).clamp(0, 255) as u8,
        tire_wear: e.kind == EventKind::Endurance && pits,
    })
}

/// The courses the opponents do not get round on either physics (`mixed-cars titlecourses` and `titleraces`). None.
const OFF_ROUTE: [&str; 0] = [];

const BY_THE_CLOCK: &str = "Not yet: a race by the clock.";

/// What the hall says of an event of the game's own for cars with a tag none of which is installed.
const NO_CARS: &str = "No car for this event is installed.";

/// Why `e` cannot be raced yet, for the player (None: it can).
pub fn not_yet(e: &Event) -> Option<String> {
    if !is_title(&e.id) {
        return None;
    }
    if param_int(&e.params, super::programs::NO_CARS).is_some() {
        return Some(NO_CARS.into());
    }
    let of = |r: &Race, f: &dyn Fn(&str) -> bool| r.course.iter().chain(&r.courses).any(|c| f(c));
    Some(match e.kind {
        EventKind::Challenge => "Not yet: missions are still to come.".into(),
        EventKind::Race | EventKind::Series | EventKind::Endurance | EventKind::Rally => {
            if e.races.iter().any(|r| length(&e.id, r).is_none()) {
                BY_THE_CLOCK.into()
            } else if e.races.iter().any(|r| of(r, &|c| OFF_ROUTE.contains(&c))) {
                "Not yet: the opponents do not get round its course.".into()
            } else if e.races.is_empty() {
                "Not yet: its record has no race.".into()
            } else {
                return None;
            }
        }
        _ => "Not yet: this kind of event is still to come.".into(),
    })
}

/// The events whose opponents cannot be built: GT1's disc gives the eleven of this one no weight.
/// Apart from [`not_yet`], as the first build offered it and its recordings may have tried.
const NO_FIELD: [&str; 1] = ["gt1-event-17"];

pub(super) fn no_field(e: &Event) -> Option<String> {
    NO_FIELD.contains(&e.id.as_str()).then(|| "Not yet: the weight of its opponents is not on the disc.".into())
}

/// [`not_yet`] as it was in the first build with these events (39726e4), for its recordings (`ai-lines` off).
pub(super) fn not_yet_at_first(e: &Event) -> Option<String> {
    let on = |ids: &[&str]| {
        e.races.iter().any(|r| r.course.iter().chain(&r.courses).any(|c| ids.contains(&c.as_str())))
    };
    match e.kind {
        _ if !is_title(&e.id) => None,
        EventKind::Rally => Some("Not yet: rallies are still to come.".into()),
        EventKind::Race | EventKind::Series | EventKind::Endurance => {
            if e.races.iter().any(|r| r.laps.is_none() || minutes(r).is_some()) {
                Some(BY_THE_CLOCK.into())
            } else if on(&["gt1-outbahn"]) {
                Some("Not yet: its course has no racing line for the opponents.".into())
            } else if on(&["gt4-motegi", "gt4-motegi-east"]) {
                Some("Not yet: the opponents do not get round its course.".into())
            } else {
                not_yet(e)
            }
        }
        _ => not_yet(e),
    }
}

/// The set an event is one of (GT3's and GT4's `set`: the races of one cup).
pub fn set(e: &Event) -> Option<&str> {
    param_text(&e.params, "set")
}

#[cfg(test)]
mod tests;
