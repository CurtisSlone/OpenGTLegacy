//! The fields of the other titles' events: GT1, GT3 and GT4 name the
//! cars an event's opponents are picked from, and nothing more that is read (no set-up, no order). Each place gets one
//! of the named cars on the race's seed, no car twice while the list has others; with the option on, a car of the pool
//! as fast as that one on its stock set-up, off, the named car itself. Every opponent is named in the drawn field
//! ([`Rival::Car`]), so a recording holds it either way.
//!
//! A rally (GT3's and GT4's: one opponent, on the road) is drawn the same way. On dirt and snow the opponent is on dirt
//! tires ([`super::entry::Tires`]) and its pace is the tarmac one: of 1,385 road cars timed on two dirt courses half
//! were within 1.7% of what their tarmac pace says (modern 2.2%), nine in ten within 4.6%.

use std::path::PathBuf;

use ovol::io::Ovol;
use ovol::models::container::kind::Kind;
use ovol::models::records::event::Event;

use super::data::{Pace, Pool, Profile};
use super::pick::{self, Dice, Wants};
use super::{Drawn, Rival, classic_of, climbs, entry};

/// The opponents' cars `e` names, over all its races, each once, in the record's order.
pub fn named(e: &Event) -> Vec<&str> {
    let mut v: Vec<&str> = Vec::new();
    for c in e.races.iter().flat_map(|r| &r.opponents) {
        if !v.contains(&c.as_str()) {
            v.push(c);
        }
    }
    v
}

/// `places` cars of `cars` in a drawn order: every car once before one comes twice.
pub(super) fn places(cars: &[String], places: usize, dice: &mut Dice) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    while out.len() < places && !cars.is_empty() {
        let mut round = cars.to_vec();
        dice.shuffle(&mut round);
        round.truncate(places - out.len());
        out.extend(round);
    }
    out
}

/// Draws the field of `e`, `count` opponents, on `seed`; `mixed`: from every title's cars. An error: none of its cars
/// is installed and can race.
pub fn draw(roots: &[PathBuf], e: &Event, count: usize, seed: u32, profile: Profile, mixed: bool) -> Result<Drawn, String> {
    draw_for(roots, e, count, seed, profile, mixed, None)
}

/// [`draw`] for the player in car `player` (a content ID): in an event of the game's own that asks for it
/// (`ovol::models::records::league::APART`) that car, and another of its name, is no opponent while enough others
/// may enter.
pub fn draw_for(
    roots: &[PathBuf],
    e: &Event,
    count: usize,
    seed: u32,
    profile: Profile,
    mixed: bool,
    player: Option<&str>,
) -> Result<Drawn, String> {
    let (o, classic) = classic_of(roots)?;
    let pool = Pool::read(roots);
    draw_on_for(&mut entry::Maker::new(roots, &o, &classic)?, roots, &pool, e, count, seed, profile, mixed, player)
}

/// [`draw`] on what is read already.
#[allow(clippy::too_many_arguments)]
pub fn draw_on(
    maker: &mut entry::Maker<'_>,
    roots: &[PathBuf],
    pool: &Pool,
    e: &Event,
    count: usize,
    seed: u32,
    profile: Profile,
    mixed: bool,
) -> Result<Drawn, String> {
    draw_on_for(maker, roots, pool, e, count, seed, profile, mixed, None)
}

/// [`draw_for`] on what is read already; no car that cannot climb one of the event's courses ([`climbs`]).
#[allow(clippy::too_many_arguments)]
pub fn draw_on_for(
    maker: &mut entry::Maker<'_>,
    roots: &[PathBuf],
    pool: &Pool,
    e: &Event,
    count: usize,
    seed: u32,
    profile: Profile,
    mixed: bool,
    player: Option<&str>,
) -> Result<Drawn, String> {
    climbs::drawn(pool, &climbs::courses_of(e), profile, |pool| draw_from_pool(maker, roots, pool, e, count, seed, profile, mixed, player))
}

#[allow(clippy::too_many_arguments)]
fn draw_from_pool(
    maker: &mut entry::Maker<'_>,
    roots: &[PathBuf],
    pool: &Pool,
    e: &Event,
    count: usize,
    seed: u32,
    profile: Profile,
    mixed: bool,
    player: Option<&str>,
) -> Result<Drawn, String> {
    let tires = crate::events::title::tires(e);
    if let Some(band) = band(e) {
        let want = Wants::of_title(e, pool)?;
        // (the player's own car is no opponent; a class with too few other cars to fill the grid keeps it)
        let apart = career::param_int(&e.params, ovol::models::records::league::APART).is_some();
        let but = player.filter(|_| apart).and_then(|p| Wants::arcade(Some(p), pool).but);
        let without = but.and_then(|but| {
            let cars = in_band(maker, pool, &Wants { but: Some(but), ..want.clone() }, band, count, seed, profile, tires)?;
            let different: std::collections::BTreeSet<&String> = cars.iter().collect();
            (different.len() == cars.len()).then_some(cars)
        });
        let cars = match without {
            Some(cars) => cars,
            None => in_band(maker, pool, &want, band, count, seed, profile, tires)
                .ok_or_else(|| format!("{}: no installed car may race against you here", e.id))?,
        };
        return Ok(Drawn { field: painted(roots, cars, seed)?, notes: Vec::new() });
    }
    let mut notes = Vec::new();
    let of = |id: &str| pool.cars.iter().find(|c| c.id == id);
    // the named cars that race here: one that does not get round on this physics is no opponent
    let gets_round = |id: &str| of(id).is_none_or(|c| c.pace[profile as usize].is_some());
    let able: Vec<String> =
        named(e).into_iter().filter(|id| gets_round(id) && maker.races(id, tires)).map(str::to_string).collect();
    let left = named(e).len() - able.len();
    if left > 0 {
        notes.push(format!("{left} of the event's {} cars cannot race here", named(e).len()));
    }
    if able.is_empty() {
        return Err(format!("{}: none of its opponents' cars is installed and can race", e.id));
    }
    let mut cars = places(&able, count, &mut Dice::new(seed, 3));
    if mixed {
        match Wants::of_title(e, pool) {
            Ok(want) => {
                let pace = |id: &String| of(id).and_then(|c| c.pace[profile as usize]);
                let targets: Vec<Option<Pace>> = cars.iter().map(pace).collect();
                let got = pick::draw(&pool.cars, &want, &targets, profile, seed, &mut |c| maker.raced_on(c, tires));
                let own = got.iter().filter(|g| g.is_none()).count();
                if own > 0 {
                    notes.push(format!("{own} place(s) from the event's own list: the pool has no other car as fast that may enter"));
                }
                for (car, g) in cars.iter_mut().zip(got) {
                    if let Some(k) = g {
                        *car = pool.cars[k].id.clone();
                    }
                }
            }
            Err(why) => notes.push(format!("the event's own cars: {why}")),
        }
    }
    Ok(Drawn { field: painted(roots, cars, seed)?, notes })
}

/// The laps on the reference courses the opponents of `e` have, fastest and slowest, in seconds: the game's own events
/// say it (None: another title's, which names its opponents).
pub fn band(e: &Event) -> Option<(f64, f64)> {
    let [a, b] = ovol::models::records::league::PACE.map(|n| career::param_int(&e.params, n));
    Some((a? as f64 / 1000.0, b? as f64 / 1000.0))
}

/// How far outside the band a car may be when too few are in it.
const WIDER: [f64; 4] = [1.0, 1.03, 1.08, 2.0];

/// `count` cars of the pool that may enter and lap within `band`, the fastest first: the band's cars by pace in as many
/// equal parts as there are places, one from each, so a field has quick and slow ones. No two of one family while
/// there are others. None: no car at all may enter.
#[allow(clippy::too_many_arguments)]
fn in_band(
    maker: &mut entry::Maker<'_>,
    pool: &Pool,
    want: &Wants,
    band: (f64, f64),
    count: usize,
    seed: u32,
    profile: Profile,
    tires: entry::Tires,
) -> Option<Vec<String>> {
    let mut dice = Dice::new(seed, 4);
    let mut able: Vec<(f64, usize)> = (0..pool.cars.len())
        .filter(|&k| want.admits(&pool.cars[k]))
        .filter_map(|k| Some((pool.cars[k].pace[profile as usize]?.lap_s(), k)))
        .collect();
    able.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut field: Vec<(f64, usize)> = Vec::new();
    for (wider, alike) in WIDER.into_iter().flat_map(|w| [(w, false), (w, true)]) {
        let near: Vec<(f64, usize)> =
            able.iter().copied().filter(|(s, _)| (band.0 / wider..=band.1 * wider).contains(s)).collect();
        let places = count.max(1);
        for p in 0..places {
            if field.len() >= count {
                break;
            }
            let part = &near[near.len() * p / places..near.len() * (p + 1) / places];
            field.extend(pick::one_of(&pool.cars, part, &field, alike, &mut dice, &mut |c| {
                maker.raced_on(c, tires).is_some_and(|r| want.admits_raced(&r))
            }));
        }
    }
    // (a one-make with fewer cars than places: they come again)
    let found = field.len();
    while found > 0 && field.len() < count {
        field.push(field[field.len() % found]);
    }
    field.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    (found > 0).then(|| field.into_iter().map(|(_, k)| pool.cars[k].id.clone()).collect())
}

/// The cars `ids` as opponents, each in one of its paints.
pub(crate) fn painted(roots: &[PathBuf], cars: Vec<String>, seed: u32) -> Result<Vec<Rival>, String> {
    let mut paints = Dice::new(seed, 2);
    let mut field = Vec::new();
    for id in cars {
        let (root, _) = crate::race::root_with(roots, &id, Kind::Car).ok_or_else(|| format!("{id} is not installed"))?;
        let list = menu::paint::read(&*Ovol::shared(&root).map_err(|e| e.to_string())?, &id)?;
        let paint = menu::paint::key(&id, &list, paints.below(list.len().max(1)));
        field.push(Rival::car(&id, paint));
    }
    Ok(field)
}

#[cfg(test)]
mod tests;
