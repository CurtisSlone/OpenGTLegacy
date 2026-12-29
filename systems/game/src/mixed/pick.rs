//! Which cars race: what an event asks for ([`Wants`]) and the draw ([`draw`]).
//!
//! **What an event asks for** is its entry rules: drivetrain, turbo or none, the power limit, and the racing
//! modification rule read as race car or road car. A list of eligible cars is read as their makers: the models it names
//! are the rule for the player's car. Three things more, which GT2 says only by the event's name and its own opponents:
//! the years of a period event ([`YEARS`]), the theme of a themed one ([`super::themes`]), and race cars where every
//! opponent GT2 lists is one. A car whose year, kind, drivetrain or tag is not known stays out of an event that asks
//! for it.
//!
//! The Arcade's Single Race has no rules of its own: [`Wants::arcade`].
//!
//! **The draw.** GT2's own five picks on the same seed say how fast each place is. Each place gets a car of the pool
//! whose pace is within [`STEPS`]' first window of that pick's, wider when there is none, and GT2's own pick when the
//! widest has none. No car twice, and one of a family (the Skylines) at most while the windows allow it; cars with the
//! same name are drawn as one, so a car that four titles have is no likelier than another.

use ovol::models::records::car::CarKind;
use ovol::models::records::event::{Event, EventKind};
use ovol::models::records::gt2_classic::EventSource;
use ovol::models::records::value::Value;
use cardb::tune::PartKind;
use profile_classic::load::ClassicData;

use super::data::{Pace, Pool, PoolCar, Profile, RALLY};
use super::entry::Raced;

/// The events whose name asks for a period, by GT2's group, and its years (the game's own: GT2 checks none, its own
/// lists keep to them: 1982 to 1990 and up to 1975).
pub const YEARS: [(&str, (u16, u16)); 2] = [("80S", (1980, 1989)), ("HTC", (1900, 1975))];

/// The rules read here (an event with another is not drawn from the pool).
const RULES: [&str; 6] = ["power_max", "power_unit", "drivetrain", "aspiration", "tuning", "cars"];
/// Rules about the player's career, not about a car.
const CAREER_RULES: [&str; 1] = ["requires_place"];

/// The event's power limit `rule` in whole hp (None: no limit, or 0).
fn power_limit(e: &Event, rule: &str) -> Result<Option<i64>, String> {
    let limit = career::entry::power_limit(e, rule).map_err(|_| format!("{rule}: no power in a unit that is known"))?;
    Ok(limit.filter(|p| *p > 0))
}

/// What an event asks of its opponents.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wants {
    /// One of these makers (empty: any).
    pub makers: Vec<String>,
    /// `FF`, `FR`, `MR`, `RR`, `4WD`.
    pub drivetrain: Option<String>,
    pub turbo: Option<bool>,
    /// The most and the least power, whole hp.
    pub power_max_hp: Option<i64>,
    pub power_min_hp: Option<i64>,
    pub weight_max_kg: Option<i64>,
    /// The makers' countries, as the game's tags name them (`country=jp`; empty: any).
    pub countries: Vec<String>,
    /// A race (or rally) car, or a road car.
    pub race: Option<bool>,
    pub years: Option<(u16, u16)>,
    /// One of these tags (empty: any car): the event's theme ([`super::themes`]).
    pub theme: Vec<String>,
    /// None of these tags (the game's own events': a rally car whose record calls it a road car).
    pub not_tags: Vec<String>,
    /// A race car only when it is one made for rallies (a rally that names no other).
    pub rally_cars: bool,
    /// Not a car of this maker and these names' words: the player's own car in the Arcade.
    pub but: Option<(String, Vec<String>)>,
}

impl Wants {
    /// The Arcade's: road cars, as every class of GT2's lists but for one Cobra, and not the player's car `player` (a
    /// content ID) nor another of its name, which GT2 does not pick either.
    pub fn arcade(player: Option<&str>, pool: &Pool) -> Wants {
        // (an edition's car is not in the pool: the stock car of its code stands for it)
        let player = player.map(|p| p.split_once('~').map_or(p, |(stock, _)| stock));
        let own = pool.cars.iter().find(|c| player == Some(c.id.as_str()));
        Wants { race: Some(false), but: own.map(|c| (c.maker.clone(), c.model.clone())), ..Wants::default() }
    }

    /// From the event's rules. `Err`: why its field is GT2's own.
    pub fn of(e: &Event, pool: &Pool) -> Result<Wants, String> {
        let text = |n: &str| career::param_text(&e.rules, n);
        if text("tires").is_some() {
            return Err("a dirt event".into());
        }
        if let Some(r) = career::entry::unknown_rules(e).first() {
            return Err(format!("the rule {r} is not known"));
        }
        if let Some(p) = e.rules.iter().find(|p| !RULES.contains(&p.name.as_str()) && !CAREER_RULES.contains(&p.name.as_str())) {
            return Err(format!("the rule {} is not one of a car's", p.name));
        }
        let mut w = Wants { drivetrain: text("drivetrain").map(str::to_string), ..Wants::default() };
        w.turbo = match text("aspiration") {
            None => None,
            Some("na") => Some(false),
            Some("turbo") => Some(true),
            Some(x) => return Err(format!("aspiration {x:?}")),
        };
        w.race = match text("tuning") {
            None => None,
            Some("racing_modification") => Some(true),
            // (a car of the pool is on its stock set-up)
            Some("no_racing_modification" | "none") => Some(false),
            Some(x) => return Err(format!("tuning {x:?}")),
        };
        w.power_max_hp = power_limit(e, "power_max")?;
        if let Some(Value::List(l)) = career::param(&e.rules, "cars") {
            for id in l.iter().filter_map(|v| if let Value::Text(t) = v { Some(t) } else { None }) {
                if let Some(m) = pool.makers.get(id).filter(|m| !m.is_empty() && !w.makers.contains(m)) {
                    w.makers.push(m.clone());
                }
            }
            if w.makers.is_empty() && !l.is_empty() {
                return Err("its cars' maker is not known".into());
            }
        }
        let group = e.group.as_deref().unwrap_or("");
        w.years = YEARS.iter().find(|(g, _)| g.eq_ignore_ascii_case(group)).map(|y| y.1);
        w.theme = pool.themes.of_event(group).to_vec();
        Ok(w)
    }

    /// Another title's event: its entry rules read as GT2's are, and the facts only these titles ask for. A length
    /// limit is read by the game's tags (K cars, compacts), the pool having no lengths; the tires allowed say nothing
    /// of a
    /// car on its stock ones. Race or road cars alone where every opponent the event names is one, or none. A rally
    /// takes no race car but a rally car while it names no other, and rally cars alone where it names nothing else.
    pub fn of_title(e: &Event, pool: &Pool) -> Result<Wants, String> {
        let int = |n: &str| career::param_int(&e.rules, n).filter(|p| *p > 0);
        // (what GT2's own reading knows, with the tuning words of GT3's rules in GT2's)
        let mut plain = e.clone();
        plain.group = None;
        plain.rules.retain(|p| RULES.contains(&p.name.as_str()) && p.name != "tuning");
        let mut w = Wants::of(&plain, pool)?;
        w.race = match career::param_text(&e.rules, "tuning") {
            None => None,
            Some("racing_car" | "racing_modification") => Some(true),
            Some("normal" | "tuned" | "none" | "no_racing_modification") => Some(false),
            Some(x) => return Err(format!("tuning {x:?}")),
        };
        match career::param_text(&e.rules, "car_kind") {
            None => {}
            Some("road") => w.race = Some(false),
            Some("race") => w.race = Some(true),
            Some("open") => w.theme = vec!["open".into()],
            Some(x) => return Err(format!("car_kind {x:?}")),
        }
        if let Some(mm) = int("length_max_mm") {
            w.theme = if mm < 3500 { vec!["kcar".into()] } else { vec!["kcar".into(), "compact".into()] };
        }
        if let Some(Value::List(l)) = career::param(&e.rules, "tags") {
            w.theme = l.iter().filter_map(|v| if let Value::Text(t) = v { Some(t.clone()) } else { None }).collect();
        }
        if let Some(Value::List(l)) = career::param(&e.rules, "not_tags") {
            w.not_tags = l.iter().filter_map(|v| if let Value::Text(t) = v { Some(t.clone()) } else { None }).collect();
        }
        // (an event of the game's own whose rivals, not the player, have not this tag: in its field and in a bigger
        // grid's other cars)
        if let Some(tag) = career::param_text(&e.params, crate::events::programs::RIVALS_NOT) {
            w.not_tags.push(tag.to_string());
        }
        w.power_min_hp = power_limit(e, "power_min")?;
        w.weight_max_kg = int("weight_max_kg");
        if let (None, None) = (int("year_min"), int("year_max")) {
        } else {
            let year = |n: &str, or: u16| int(n).and_then(|y| u16::try_from(y).ok()).unwrap_or(or);
            w.years = Some((year("year_min", 0), year("year_max", u16::MAX)));
        }
        if let Some(Value::List(l)) = career::param(&e.rules, "countries") {
            let of = |v: &Value| if let Value::Text(t) = v { Some(format!("country={}", t.to_lowercase())) } else { None };
            w.countries = l.iter().filter_map(of).collect();
        }
        if w.race.is_none() {
            let of = |id: &str| pool.cars.iter().find(|c| c.id == id).and_then(PoolCar::race);
            let mut kinds = super::title::named(e).into_iter().map(of);
            let first = kinds.next().flatten();
            w.race = first.filter(|_| kinds.all(|k| k == first));
        }
        if e.kind == EventKind::Rally {
            let named = super::title::named(e).into_iter().filter_map(|id| pool.cars.iter().find(|c| c.id == id));
            let (rally, other): (Vec<_>, Vec<_>) = named.partition(|c| c.rally());
            w.rally_cars = !other.iter().any(|c| c.race() == Some(true));
            // (rally cars alone: one GT2 takes for a road car is one too)
            if !rally.is_empty() && other.is_empty() {
                (w.race, w.theme) = (None, vec![RALLY.into()]);
            }
        }
        Ok(w)
    }

    /// With race cars asked for where GT2's own opponents in `native` are race cars, all of them.
    pub fn of_listed(mut self, data: &ClassicData, native: &str, pool: &Pool) -> Wants {
        if self.race.is_some() {
            return self;
        }
        let src = EventSource::GtMode;
        let (Some(ev), Ok(cat)) = (data.event(src, native), data.catalog(src)) else { return self };
        let mut n = 0;
        for w in ev.cars.iter().take(16) {
            let Some(o) = usize::from(w.entry as u16).checked_sub(1).and_then(|k| cat.opponents.get(k)) else { continue };
            let rm = profile_classic::field::record_parts(o).get(PartKind::RacingModify);
            let modified = data.cars.racing_modify.get(usize::from(rm)).is_some_and(|p| p.stage != 0);
            let id = crate::race_draw::car_id(o.car).unwrap_or_default();
            let born = pool.cars.iter().any(|c| c.id == id && c.kind == Some(CarKind::Race));
            if !modified && !born {
                return self;
            }
            n += 1;
        }
        self.race = (n > 0).then_some(true);
        self
    }

    /// What the car's facts say.
    pub fn admits(&self, c: &PoolCar) -> bool {
        (self.makers.is_empty() || self.makers.contains(&c.maker))
            && self.drivetrain.as_ref().is_none_or(|d| c.layout.is_some_and(|l| menu::garage::layout_word(l) == d))
            && self.race.is_none_or(|r| c.race() == Some(r))
            && (!self.rally_cars || c.rally() || c.race() == Some(false))
            && self.years.is_none_or(|(a, b)| c.year.is_some_and(|y| (a..=b).contains(&y)))
            && self.but.as_ref().is_none_or(|(m, n)| (m, n) != (&c.maker, &c.model))
            && (self.countries.is_empty() || c.tags.iter().any(|t| self.countries.contains(t)))
            && (self.theme.is_empty() || c.tags.iter().any(|t| self.theme.contains(t)))
            && !c.tags.iter().any(|t| self.not_tags.contains(t))
    }

    /// What only the car as raced says.
    pub fn admits_raced(&self, r: &Raced) -> bool {
        self.power_max_hp.is_none_or(|p| r.hp() <= p)
            && self.power_min_hp.is_none_or(|p| r.hp() >= p)
            && self.weight_max_kg.is_none_or(|w| i64::from(r.kg) <= w)
            && self.turbo.is_none_or(|t| t == r.turbo)
    }
}

/// How alike two cars of a field may be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Alike {
    /// Not of one family.
    No,
    /// Not of one name.
    Family,
}

/// The windows tried in turn: how far from the place's pace (a fraction of the lap time), and how alike.
const STEPS: [(f64, Alike); 5] =
    [(0.015, Alike::No), (0.03, Alike::No), (0.03, Alike::Family), (0.06, Alike::No), (0.06, Alike::Family)];
/// Past the first window the nearest cars are drawn from, this many names.
const NEAREST: usize = 6;

/// A small generator (splitmix64) on the race's seed; `stream` tells two uses of one seed apart.
#[derive(Clone, Debug)]
pub struct Dice(u64);

impl Dice {
    pub fn new(seed: u32, stream: u32) -> Dice {
        Dice(u64::from(seed) | (u64::from(stream) << 32))
    }

    pub(crate) fn next(&mut self) -> u64 {
        engine_core::splitmix::next(&mut self.0)
    }

    /// 0 to `n` - 1 (`n` at least 1).
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    pub(crate) fn shuffle<T>(&mut self, v: &mut [T]) {
        for k in (1..v.len()).rev() {
            v.swap(k, self.below(k + 1));
        }
    }
}

/// Whether the two are versions of one car: one maker's, and the name's first word the same.
fn one_family(a: &PoolCar, b: &PoolCar) -> bool {
    a.maker == b.maker && a.model.first() == b.model.first()
}

fn one_name(a: &PoolCar, b: &PoolCar) -> bool {
    a.maker == b.maker && a.model == b.model
}

/// Five cars of `cars` for the places whose paces are `targets` (None: that pick of GT2's was not measured: the place
/// stays GT2's). `raced` reads a car as raced (None: it cannot race). The answer: a place's car, or None for GT2's pick.
pub fn draw(
    cars: &[PoolCar],
    want: &Wants,
    targets: &[Option<Pace>],
    profile: Profile,
    seed: u32,
    raced: &mut dyn FnMut(&PoolCar) -> Option<Raced>,
) -> Vec<Option<usize>> {
    draw_beside(cars, want, targets, profile, seed, raced, &[])
}

/// [`draw`] for the places left of a field that has the cars `taken` already: none of them, and no other version of
/// one by the same rules as among themselves.
pub fn draw_beside(
    cars: &[PoolCar],
    want: &Wants,
    targets: &[Option<Pace>],
    profile: Profile,
    seed: u32,
    raced: &mut dyn FnMut(&PoolCar) -> Option<Raced>,
    taken: &[usize],
) -> Vec<Option<usize>> {
    let able: Vec<(usize, Pace)> = (0..cars.len())
        .filter(|&k| want.admits(&cars[k]))
        .filter_map(|k| Some((k, cars[k].pace[profile as usize]?)))
        .collect();
    let mut dice = Dice::new(seed, 1);
    let mut field: Vec<usize> = taken.to_vec();
    let mut out = Vec::new();
    for t in targets {
        let got = t.and_then(|t| place(cars, want, &able, &t, &field, &mut dice, raced));
        field.extend(got);
        out.push(got);
    }
    out
}

/// One car of `near` (its pace and its place in `cars`) that is not like one of `field`, on the dice: the cars of one
/// name count as one. `alike`: one of the same family may race. `ok`: it can race here.
pub(super) fn one_of(
    cars: &[PoolCar],
    near: &[(f64, usize)],
    field: &[(f64, usize)],
    alike: bool,
    dice: &mut Dice,
    ok: &mut dyn FnMut(&PoolCar) -> bool,
) -> Option<(f64, usize)> {
    let mut names: Vec<Vec<(f64, usize)>> = Vec::new();
    for &(s, k) in near {
        let like = |f: &PoolCar| if alike { one_name(f, &cars[k]) } else { one_family(f, &cars[k]) };
        if field.iter().any(|f| like(&cars[f.1])) {
            continue;
        }
        match names.iter_mut().find(|n| one_name(&cars[n[0].1], &cars[k])) {
            Some(n) => n.push((s, k)),
            None => names.push(vec![(s, k)]),
        }
    }
    dice.shuffle(&mut names);
    for mut name in names {
        dice.shuffle(&mut name);
        if let Some(x) = name.into_iter().find(|&(_, k)| ok(&cars[k])) {
            return Some(x);
        }
    }
    None
}

fn place(
    cars: &[PoolCar],
    want: &Wants,
    able: &[(usize, Pace)],
    target: &Pace,
    field: &[usize],
    dice: &mut Dice,
    raced: &mut dyn FnMut(&PoolCar) -> Option<Raced>,
) -> Option<usize> {
    for (step, (window, alike)) in STEPS.iter().enumerate() {
        let free = |k: usize| {
            field.iter().all(|&f| match alike {
                Alike::No => !one_family(&cars[f], &cars[k]),
                Alike::Family => !one_name(&cars[f], &cars[k]),
            })
        };
        let mut near: Vec<(f64, usize)> =
            able.iter().map(|(k, p)| (p.apart(target), *k)).filter(|(d, k)| d <= window && free(*k)).collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        // the cars of one name together, the nearest first
        let mut names: Vec<Vec<usize>> = Vec::new();
        for (_, k) in near {
            match names.iter_mut().find(|n| one_name(&cars[n[0]], &cars[k])) {
                Some(n) => n.push(k),
                None => names.push(vec![k]),
            }
        }
        let chunk = if step == 0 { names.len().max(1) } else { NEAREST };
        for some in names.chunks_mut(chunk) {
            dice.shuffle(some);
            for name in some {
                dice.shuffle(name);
                let ok = name.iter().find(|&&k| raced(&cars[k]).is_some_and(|r| want.admits_raced(&r)));
                if let Some(&k) = ok {
                    return Some(k);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests;
