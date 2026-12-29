//! A field by the difficulty setting ([`crate::difficulty`]): how quick each place should be follows from the event and the
//! setting, and each gets a car that is, as it comes or with a kit of brand parts ([`super::kit`]). The same rules say who may
//! race as in the other draws ([`super::pick::Wants`]), and they are asked of the car with its parts on.
//!
//! The quickest start in front.

use std::collections::HashMap;
use std::path::PathBuf;

use engine_core::units::hp;
use ovol::models::records::event::Event;
use ovol::models::records::gt2_classic::EventSource;

use super::data::{Pool, PoolCar, Profile};
use super::entry::{Maker, Raced, Tires};
use super::kit::{self, Makers, Tuned};
use super::pick::{self, Dice, Wants};
use super::{Drawn, Rival, classic_of, climbs, listed_picks, title};
use crate::difficulty::{Field, Gain, lined_up, table};

/// What a field is drawn for.
pub struct Ask<'a> {
    pub by: &'static Field,
    pub want: &'a Wants,
    /// The laps on the reference courses the event's own opponents have, quickest and slowest, s.
    pub band: (f64, f64),
    /// The opponents the race has by itself, and all that are drawn.
    pub own: usize,
    pub count: usize,
    pub seed: u32,
    pub profile: Profile,
    pub tires: Tires,
    /// No car has parts: the event is for cars as they come, or there are no brand parts to buy.
    pub stock: bool,
    /// The event says what tires a car may have: every car keeps its own.
    pub own_tires: bool,
}

/// How like another car of the field one may be.
#[derive(Clone, Copy, PartialEq)]
enum Alike {
    Family,
    Name,
    /// Another car by its ID, as one-makes of a few models need.
    Id,
}

/// How far from its place's lap a car may be, and how alike two may be, in turn.
const STEPS: [(f64, Alike); 10] = [
    (0.006, Alike::Family),
    (0.012, Alike::Family),
    (0.012, Alike::Name),
    (0.012, Alike::Id),
    (0.03, Alike::Name),
    (0.03, Alike::Id),
    (0.05, Alike::Id),
    (0.08, Alike::Id),
    (0.12, Alike::Id),
    (0.5, Alike::Id),
];
/// So many cars are tried with parts for one place and step.
const TRIES: usize = 6;
/// So many kits are fitted for one field; after that cars come as they are. Where the rules let hardly any part in, the search
/// would otherwise go through hundreds for nothing. A usual field takes 15 to 90.
const FITS: usize = 120;
/// So many cars say what parts make of a car of the event.
const MIDDLE: usize = 5;

struct Drawing<'a, 'm, 'd> {
    maker: &'m mut Maker<'d>,
    pool: &'a Pool,
    ask: &'a Ask<'a>,
    gain: Gain,
    /// Every car with a kit that was tried.
    tried: HashMap<(usize, usize), Option<Tuned>>,
}

/// One opponent: its lap, its place in the pool and its parts.
type One = (f64, usize, Vec<String>);

impl Drawing<'_, '_, '_> {
    /// Car `k` with its first `n` kits, the makers of its own by the race's seed: another place that tries it finds the same.
    fn with(&mut self, k: usize, n: usize, stock: &Raced) -> Option<Tuned> {
        if let Some(t) = self.tried.get(&(k, n)) {
            return t.clone();
        }
        if self.tried.len() >= FITS {
            return None;
        }
        let seed = self.ask.seed;
        let by = Makers::draw(&self.ask.by.tiers, &mut Dice::new(seed ^ k as u32, 8))?;
        let but = if self.ask.own_tires { "tires" } else { "" };
        let t = kit::fit(self.maker, &self.pool.cars[k], stock, &by, n, seed, but).unwrap_or_else(|e| {
            crate::race::log(&format!("difficulty: {e}"));
            None
        });
        self.tried.insert((k, n), t.clone());
        t
    }

    /// The lap of a middling road car of the event with every kit its rules let in: of the [`MIDDLE`] cars nearest the middle of the
    /// event's own laps the one in the middle. None: no such car can have parts.
    fn tuned_to_the_limit(&mut self, able: &[(f64, usize)]) -> Option<f64> {
        if self.ask.stock {
            return None;
        }
        let middle = (self.ask.band.0 + self.ask.band.1) / 2.0;
        let mut near: Vec<(f64, usize)> = able.iter().copied().filter(|c| self.pool.cars[c.1].race() != Some(true)).collect();
        near.sort_by(|a, b| (a.0 - middle).abs().total_cmp(&(b.0 - middle).abs()).then(a.1.cmp(&b.1)));
        let mut laps: Vec<f64> = Vec::new();
        for (s, k) in near.into_iter().take(MIDDLE) {
            let Some(stock) = self.maker.raced_on(&self.pool.cars[k], Tires::Stock) else { continue };
            // (the more kits the more power and the less weight: the farthest one let in is found by halves)
            let (mut low, mut high, mut legal) = (1, table().kits.len(), None);
            let mut n = high;
            while low <= high {
                match self.with(k, n, &stock).filter(|t| self.ask.want.admits_raced(&t.raced)) {
                    Some(t) => (low, legal) = (n + 1, Some(t)),
                    None => high = n - 1,
                }
                n = (low + high) / 2;
            }
            laps.extend(legal.map(|t| s * lap_with(&self.gain, &stock, &t)));
        }
        laps.sort_by(f64::total_cmp);
        laps.get(laps.len() / 2).copied()
    }

    /// The kits a car may have here (from 1) and how much each mostly takes off a lap.
    fn kits(&self) -> impl Iterator<Item = (usize, f64)> + use<> {
        table().about.iter().copied().enumerate().map(|(n, a)| (n + 1, a)).take(self.ask.by.most)
    }

    /// Car `k` with the kit that brings it nearest to `lap`, when that is within `window`. `s`: its lap as it comes.
    fn kit(&mut self, k: usize, s: f64, lap: f64, window: f64) -> Option<One> {
        let stock = self.maker.raced_on(&self.pool.cars[k], Tires::Stock)?;
        let need = s / lap - 1.0;
        let off = |x: f64| (x / lap - 1.0).abs();
        let mut best: Option<One> = None;
        // from the kit that mostly does it, one by one toward the place's lap until it is passed
        let mut n = self.kits().min_by(|a, b| (a.1 - need).abs().total_cmp(&(b.1 - need).abs()))?.0;
        let mut up = None;
        while (1..=self.ask.by.most).contains(&n) {
            let t = self.with(k, n, &stock)?;
            let with = s * lap_with(&self.gain, &stock, &t);
            let legal = self.ask.want.admits_raced(&t.raced);
            if legal && best.as_ref().is_none_or(|b| off(with) < off(b.0)) {
                best = Some((with, k, t.serials));
            }
            // (still slower than its place: more parts; a car that may have no more has less)
            let more = legal && with > lap;
            if up.replace(more).is_some_and(|u| u != more) {
                break;
            }
            n = if more { n + 1 } else { n - 1 };
        }
        best.filter(|b| (b.0 / lap - 1.0).abs() <= window)
    }

    /// A car for the place of `lap` beside `field`.
    fn place(&mut self, able: &[(f64, usize)], field: &[One], lap: f64, dice: &mut Dice) -> Option<One> {
        let Ask { want, by, tires, stock, .. } = *self.ask;
        let first = !stock && dice.below(100) < by.tuned;
        let cars = &self.pool.cars;
        // (the best kit makes a little more of some cars than of most)
        let reach = self.kits().last().map_or(0.0, |k| k.1 * 1.25);
        for (window, alike) in STEPS {
            for parts in [first, !first] {
                let kits = parts && !stock;
                if parts && stock {
                    continue;
                }
                let there = |k: usize| alike == Alike::Id && field.iter().any(|f| cars[f.1].id == cars[k].id);
                let fits = |s: f64| if kits { (0.002..reach).contains(&(s / lap - 1.0)) } else { (s / lap - 1.0).abs() <= window };
                let near: Vec<(f64, usize)> =
                    able.iter().copied().filter(|&(s, k)| fits(s) && !there(k) && (!kits || cars[k].race() != Some(true))).collect();
                let beside: Vec<(f64, usize)> = if alike == Alike::Id { Vec::new() } else { field.iter().map(|f| (f.0, f.1)).collect() };
                let (mut tries, mut found) = (0, None);
                let got = pick::one_of(cars, &near, &beside, alike != Alike::Family, dice, &mut |c| {
                    if !kits {
                        return self.maker.raced_on(c, tires).is_some_and(|r| want.admits_raced(&r));
                    }
                    tries += 1;
                    let Some(&(s, k)) = near.iter().find(|n| cars[n.1].id == c.id).filter(|_| tries <= TRIES) else { return false };
                    found = self.kit(k, s, lap, window);
                    found.is_some()
                });
                if let Some((s, k)) = got {
                    return Some(found.unwrap_or((s, k, Vec::new())));
                }
            }
        }
        None
    }
}

/// A lap's time of a car with `t`'s parts as a share of its own.
pub fn lap_with(g: &Gain, stock: &Raced, t: &Tuned) -> f64 {
    let by = |a: f64, b: f64| a.max(1.0) / b.max(1.0);
    let (own, with, kg) = (hp(stock.power_w), hp(t.raced.power_w), f64::from(stock.kg));
    g.lap(by(own, kg), by(with, own), by(f64::from(t.raced.kg), kg), t.tires)
}

/// The cars of a race's field as it is drawn, with the lap each should have: the quickest first. None: no car at all may enter.
pub fn cars(maker: &mut Maker<'_>, pool: &Pool, ask: &Ask<'_>) -> Option<Vec<One>> {
    let mut able: Vec<(f64, usize)> = (pool.cars.iter().enumerate())
        .filter(|(_, c)| ask.want.admits(c))
        .filter_map(|(k, c)| Some((c.pace[ask.profile as usize]?.lap_s(), k)))
        .collect();
    able.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut d = Drawing { maker, pool, ask, gain: table().gains[ask.profile as usize], tried: HashMap::new() };
    let mut dice = Dice::new(ask.seed, 7);
    let mut field: Vec<One> = Vec::new();
    let tuned = d.tuned_to_the_limit(&able);
    for lap in ask.by.laps(ask.band, tuned, ask.count, ask.seed) {
        field.extend(d.place(&able, &field, lap, &mut dice));
    }
    // (a one-make with fewer cars than places: they come again)
    let found = field.len();
    while found > 0 && field.len() < ask.count {
        field.push(field[field.len() % found].clone());
    }
    field.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    (found > 0).then_some(field)
}

/// [`cars`] as a race's field, in the order of its entries ([`lined_up`]).
pub fn draw(maker: &mut Maker<'_>, roots: &[PathBuf], pool: &Pool, ask: &Ask<'_>) -> Result<Option<Vec<Rival>>, String> {
    let Some(field) = cars(maker, pool, ask) else { return Ok(None) };
    let id = |c: &PoolCar| c.id.clone();
    let painted = title::painted(roots, field.iter().map(|f| id(&pool.cars[f.1])).collect(), ask.seed)?;
    let with = painted.into_iter().zip(field).map(|(r, f)| match r {
        Rival::Car { id, paint, .. } => Rival::Car { id, paint, parts: f.2 },
        r => r,
    });
    Ok(Some(lined_up(with.collect(), ask.own)))
}

/// The race the opponents are wanted for.
pub struct Race<'a> {
    pub by: &'static Field,
    /// The opponents the race has by itself, and all of them.
    pub own: usize,
    pub count: usize,
    pub seed: u32,
    pub profile: Profile,
    /// The player's car (a content ID): no opponent where the event says so.
    pub player: Option<&'a str>,
    /// There are brand parts to buy (Options' "Graded parts").
    pub parts: bool,
}

/// [`for_event`] with everything read from the installs.
pub fn from_installs(roots: &[PathBuf], e: &Event, native: Option<&str>, r: &Race<'_>) -> Result<Option<Drawn>, String> {
    let (o, classic) = classic_of(roots)?;
    let pool = Pool::read(roots);
    for_event(&mut Maker::new(roots, &o, &classic)?, &classic, roots, &pool, e, native, r)
}

/// The field of event `e` by the difficulty setting. `native`: GT2's record of it (None: another title's, or one of the
/// game's own). None: the
/// event has no field of this kind (a ghost's rally, a rule that is not known), and the draw from before the setting has it.
#[allow(clippy::too_many_arguments)]
pub fn for_event(
    maker: &mut Maker<'_>,
    classic: &profile_classic::load::ClassicData,
    roots: &[PathBuf],
    pool: &Pool,
    e: &Event,
    native: Option<&str>,
    r: &Race<'_>,
) -> Result<Option<Drawn>, String> {
    let of = |id: &str| pool.cars.iter().find(|c| c.id == id).and_then(|c| c.pace[r.profile as usize]);
    let among = |v: Vec<f64>| v.iter().copied().reduce(f64::min).zip(v.iter().copied().reduce(f64::max));
    let (want, band, tires) = match native {
        Some(id) => {
            let Ok(want) = Wants::of(e, pool) else { return Ok(None) };
            let picks = listed_picks(classic, id, r.seed)?;
            let laps = picks.iter().filter_map(|k| pool.figures.listed(EventSource::GtMode, *k, r.profile)).map(|p| p.lap_s()).collect();
            (want.of_listed(classic, id, pool), among(laps), Tires::Stock)
        }
        None => {
            let Ok(want) = Wants::of_title(e, pool) else { return Ok(None) };
            let band = title::band(e).or_else(|| {
                // (as many of the cars the event names as it has places, the same ones the setting before had)
                let able: Vec<String> = title::named(e).into_iter().filter(|id| of(id).is_some()).map(String::from).collect();
                among(title::places(&able, r.own, &mut Dice::new(r.seed, 3)).iter().filter_map(|id| of(id)).map(|p| p.lap_s()).collect())
            });
            (want, band, crate::events::title::tires(e))
        }
    };
    let Some(band) = band else { return Ok(None) };
    let rule = |n: &str| career::param_text(&e.rules, n);
    let ask = Ask {
        by: r.by,
        want: &want,
        band,
        own: r.own,
        count: r.count,
        seed: r.seed,
        profile: r.profile,
        tires,
        // (on dirt and snow no kit was timed; and where the player's car must be as it comes, so are the others)
        stock: !r.parts || tires == Tires::Dirt || matches!(rule("tuning"), Some("none" | "normal")),
        own_tires: ["tires", "tires_max"].into_iter().any(|n| rule(n).is_some()),
    };
    let apart = native.is_none() && career::param_int(&e.params, ovol::models::records::league::APART).is_some();
    let but = r.player.filter(|_| apart).and_then(|p| Wants::arcade(Some(p), pool).but);
    let drawn = climbs::drawn(pool, &climbs::courses_of(e), r.profile, |pool| {
        if let Some(but) = but.clone() {
            let want = Wants { but: Some(but), ..want.clone() };
            let field = draw(maker, roots, pool, &Ask { want: &want, ..ask })?.unwrap_or_default();
            let ids: std::collections::BTreeSet<&str> = field.iter().filter_map(Rival::id).collect();
            if !field.is_empty() && ids.len() == field.len() {
                return Ok(Drawn { field, notes: Vec::new() });
            }
        }
        Ok(Drawn { field: draw(maker, roots, pool, &ask)?.unwrap_or_default(), notes: Vec::new() })
    })?;
    Ok(Some(drawn).filter(|d| !d.field.is_empty()))
}

/// The field of an Arcade race, as [`super::draw_arcade`] with its arguments.
pub fn arcade(maker: &mut Maker<'_>, roots: &[PathBuf], pool: &Pool, course: &str, picks: &[u16], r: &Race<'_>) -> Result<Option<Drawn>, String> {
    let want = Wants::arcade(r.player, pool);
    let laps: Vec<f64> = picks.iter().filter_map(|k| pool.figures.listed(EventSource::Arcade, *k, r.profile)).map(|p| p.lap_s()).collect();
    let Some(band) = laps.iter().copied().reduce(f64::min).zip(laps.iter().copied().reduce(f64::max)) else { return Ok(None) };
    let ask = Ask {
        by: r.by,
        want: &want,
        band,
        own: r.own,
        count: r.count,
        seed: r.seed,
        profile: r.profile,
        tires: Tires::Stock,
        stock: !r.parts,
        own_tires: false,
    };
    let drawn = climbs::drawn(pool, &[course], r.profile, |pool| {
        Ok(Drawn { field: draw(maker, roots, pool, &ask)?.unwrap_or_default(), notes: Vec::new() })
    })?;
    Ok(Some(drawn).filter(|d| !d.field.is_empty()))
}
