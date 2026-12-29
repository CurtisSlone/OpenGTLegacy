//! Races of more than six cars, Options' test row "Cars on grid": the opponents beyond the event's own.
//!
//! The field every race has today is drawn first and stays as it is; the rest is drawn after it, by the same rules: from the pool
//! of every title's cars, each as fast as one of the field, or with mixed fields off from the cars the event names. None is the
//! player's car or a car of the field, so an event with few cars that fit has a smaller grid. The cars drawn from the pool are part of the
//! race's field and so of a recording; those of GT2's own lists follow from the race's seed and the row.
//!
//! On the grid the new cars stand behind the event's own and in front of the players.

use std::path::PathBuf;

use ovol::models::records::event::Event;
use ovol::models::records::gt2_classic::EventSource;
use race::field::Pick;
use profile_classic::load::{ClassicData, EntryCar, RaceBuild};
use profile_classic::resources::DriverKind;
use race::grid::{GT2, MOST};

use crate::mixed::data::{Pace, Pool, Profile};
use crate::mixed::pick::{self, Dice, Wants};
use crate::mixed::{Rival, climbs, entry, title};
use crate::race::{Entrant, FieldCar};

/// The opponents a race of `cars` has beyond the `have` it has anyway, beside `players` players.
pub(crate) fn more(cars: Option<usize>, players: usize, have: usize) -> usize {
    cars.map_or(0, |n| n.min(MOST).saturating_sub(players + have))
}

/// `count` opponents beside `field` from the pool: each as fast as one of `targets`, in turn, and none that cannot climb one of `courses`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn from_pool(
    maker: &mut entry::Maker<'_>,
    roots: &[PathBuf],
    pool: &Pool,
    want: &Wants,
    field: &[Rival],
    targets: &[Pace],
    player: Option<&str>,
    courses: &[&str],
    count: usize,
    seed: u32,
    profile: Profile,
    tires: entry::Tires,
) -> Result<Vec<Rival>, String> {
    let of = |id: &str| pool.cars.iter().position(|c| c.id == id);
    let stock = |id: &str| id.split_once('~').map_or(id, |(s, _)| s).to_string();
    let own = field.iter().filter_map(|r| if let Rival::Car { id, .. } = r { of(id) } else { None });
    let taken: Vec<usize> = own.chain(player.and_then(|p| of(&stock(p)))).collect();
    if targets.is_empty() {
        return Ok(Vec::new());
    }
    let targets: Vec<Option<Pace>> = targets.iter().copied().cycle().take(count).map(Some).collect();
    let mut draw = |pool: &Pool| -> Vec<String> {
        let got = pick::draw_beside(&pool.cars, want, &targets, profile, seed ^ MORE_SEED, &mut |c| maker.raced_on(c, tires), &taken);
        got.into_iter().flatten().map(|k| pool.cars[k].id.clone()).collect()
    };
    let mut ids = draw(pool);
    if ids.iter().any(|id| !pool.climbs.gets_up(id, courses, profile)) {
        ids = draw(&climbs::without(pool, courses, profile));
    }
    title::painted(roots, ids, seed ^ MORE_SEED)
}

/// The new cars' draws are others than the field's.
const MORE_SEED: u32 = 0x6772_6964;

/// How fast the cars of `field` are, those of them the pool knows.
fn paces(pool: &Pool, field: &[Rival], profile: Profile) -> Vec<Pace> {
    let of = |id: &str| pool.cars.iter().find(|c| c.id == id)?.pace[profile as usize];
    field.iter().filter_map(|r| if let Rival::Car { id, .. } = r { of(id) } else { None }).collect()
}

/// The opponents event `e` gets beside its drawn `field`, up to `count`. `native`: GT2's record of it (None: another title's).
#[allow(clippy::too_many_arguments)]
pub(crate) fn for_event(
    roots: &[PathBuf],
    e: &Event,
    native: Option<&str>,
    field: &[Rival],
    player: Option<&str>,
    count: usize,
    seed: u32,
    profile: Profile,
    mixed: bool,
) -> Result<Vec<Rival>, String> {
    let (o, classic) = crate::mixed::classic_of(roots)?;
    let pool = Pool::read(roots);
    let mut maker = entry::Maker::new(roots, &o, &classic)?;
    let mut targets = paces(&pool, field, profile);
    let (want, tires) = match native {
        Some(id) => {
            let listed = crate::mixed::listed_picks(&classic, id, seed)?;
            if targets.is_empty() {
                targets.extend(listed.iter().filter_map(|k| pool.figures.listed(EventSource::GtMode, *k, profile)));
            }
            (Wants::of(e, &pool).map(|w| w.of_listed(&classic, id, &pool)), entry::Tires::Stock)
        }
        None => (Wants::of_title(e, &pool), crate::events::title::tires(e)),
    };
    let own = crate::events::programs::is_own(&e.id);
    let courses = climbs::courses_of(e);
    if native.is_none() && !mixed && !own {
        // (the cars the event names that are not in the race yet)
        let gets_round = |id: &str| pool.cars.iter().find(|c| c.id == id).is_none_or(|c| c.pace[profile as usize].is_some());
        let there = |id: &str| field.iter().any(|r| matches!(r, Rival::Car { id: f, .. } if f == id)) || player == Some(id);
        let mut left: Vec<String> = title::named(e).into_iter().filter(|id| !there(id) && gets_round(id)).map(String::from).collect();
        Dice::new(seed ^ MORE_SEED, 3).shuffle(&mut left);
        left.retain(|id| pool.climbs.gets_up(id, &courses, profile) && maker.races(id, tires));
        left.truncate(count);
        return title::painted(roots, left, seed ^ MORE_SEED);
    }
    from_pool(&mut maker, roots, &pool, &want?, field, &targets, player, &courses, count, seed, profile, tires)
}

/// Which of GT2's own lists a race's opponents are from.
pub(crate) struct Listed<'a> {
    pub src: EventSource,
    pub event: &'a str,
    /// The ones it has.
    pub picks: &'a [Pick],
    pub seed: u32,
    /// The player's car.
    pub player: u32,
}

/// Makes room in race `b`, its first car the player's and the others opponents, for those beyond the event's own: the cars of
/// `drawn` past the ones there, to be put in by [`entry::take_places`], or with nothing drawn up to `count` from GT2's own list.
pub(crate) fn enter(
    data: &ClassicData,
    b: &mut RaceBuild,
    field: &mut Vec<Entrant>,
    drawn: &[Rival],
    count: usize,
    from: &Listed<'_>,
) -> Result<(), String> {
    let have = b.entries.len().saturating_sub(1);
    if drawn.len() > have {
        for _ in have..drawn.len() {
            let any = b.entries.last().cloned().ok_or("a race with no car")?;
            b.entries.push(EntryCar { driver: DriverKind::Ai, ..any });
            field.push(Entrant::default());
        }
    } else if drawn.is_empty() && count > 0 {
        for p in listed(data, from, count)? {
            b.entries.push(data.opponent_entry(from.src, &p, 0).map_err(|e| e.0)?);
            field.push(crate::race::rival(data, &p));
        }
    } else {
        return Ok(());
    }
    let places: Vec<Option<u8>> = b.entries.iter().map(|e| e.grid).collect();
    for (e, at) in b.entries.iter_mut().zip(behind(&places, have)) {
        e.grid = Some(at);
    }
    Ok(())
}

/// The grid places of a race with more cars than its own, from those it has (`places`, the player's first): the `own` opponents of
/// the event in front in their order, then the new ones, the player last.
pub(crate) fn behind(places: &[Option<u8>], own: usize) -> Vec<u8> {
    let mut order: Vec<(usize, u8, usize)> = (places.iter().enumerate())
        .map(|(i, at)| (if i == 0 { 2 } else { usize::from(i > own) }, if i > own { 0 } else { at.unwrap_or(0) }, i))
        .collect();
    order.sort_unstable();
    let mut out = vec![0; places.len()];
    for (at, (.., i)) in order.into_iter().enumerate() {
        out[i] = at as u8;
    }
    out
}

/// Up to `count` cars of the event's own list that are not in the race yet, by GT2's pick.
fn listed(data: &ClassicData, from: &Listed<'_>, count: usize) -> Result<Vec<Pick>, String> {
    let ev = data.event(from.src, from.event).ok_or_else(|| format!("no event {}", from.event))?;
    let (cat, parts) = (data.catalog(from.src).map_err(|e| e.0)?, data.parts_of(from.src).map_err(|e| e.0)?);
    let mut out: Vec<Pick> = Vec::new();
    // (GT2's pick repeats cars once its list is used up: those are left out, and a few more picks find the last of a short list)
    for p in race::field::draw_field(&cat, parts, &ev.cars, &[], MOST * 4, from.seed ^ MORE_SEED) {
        let there = |o: &Pick| o.car == p.car || o.body == p.body;
        if out.len() < count && p.car != from.player && p.body != from.player && !from.picks.iter().any(there) && !out.iter().any(there) {
            out.push(p);
        }
    }
    Ok(out)
}

/// Leaves the race with `cars` cars: the last of the new ones go.
pub(crate) fn fewer(b: &mut RaceBuild, field: &mut Vec<Entrant>, drawn: &mut Option<Vec<Rival>>, pool: &mut Vec<(usize, FieldCar)>, players: usize, cars: usize) {
    let cars = cars.max(GT2);
    b.entries.truncate(cars);
    field.truncate(cars);
    pool.retain(|(k, _)| *k < cars);
    if let Some(d) = drawn.as_mut().filter(|d| !d.is_empty()) {
        d.truncate(cars.saturating_sub(players));
    }
    let mut order: Vec<(u8, usize)> = b.entries.iter().enumerate().map(|(i, e)| (e.grid.unwrap_or(0), i)).collect();
    order.sort_unstable();
    for (at, (_, i)) in order.into_iter().enumerate() {
        b.entries[i].grid = Some(at as u8);
    }
}

#[cfg(test)]
mod tests;
