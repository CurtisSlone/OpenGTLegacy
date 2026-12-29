//! Who may enter (GT2: ovl4 `8001973C` and `80019B88`), as rules over the generic
//! records. Nothing else gates an event: no money, no days. The checks run in GT2's order and the first that
//! fails is the answer, so the message a player sees is the one GT2 shows.
//!
//! | Order | Check | Read from the event |
//! |---:|---|---|
//! | 1 | there is a car, and no rule of the event is one this crate does not know ([`unknown_rules`]) | |
//! | 2 | every `requires` event is finished at `requires_place` or better | `requires`, rule `requires_place` (absent: any finish) |
//! | 3 | the tires the event needs are owned | rule `tires` (`dirt`, `snow`) |
//! | 4 | the license is held, or one above it in its ladder | `license` and the licenses' `requires`; another title's license asks for GT2's of its level ([`gate`]) |
//! | 5 | the drivetrain | rule `drivetrain` |
//! | 6 | naturally aspirated, turbocharged or supercharged | rule `aspiration` (`na`, `turbo`, `supercharger`) |
//! | 7 | the tuning rule | rule `tuning` (GT2 `no_racing_modification`, `racing_modification`, `none`; GT3 `racing_car`, `tuned`, `normal`) |
//! | 8 | the power limit | rule `power_max`, in hp ([`power_limit`]) |
//! | 9 | the least power | rule `power_min`, in hp ([`power_limit`]) |
//! | 10 | the greatest weight and length | rules `weight_max_kg`, `length_max_mm` |
//! | 11 | the model year | rules `year_min`, `year_max` |
//! | 12 | the maker's country | rule `countries` |
//! | 13 | the car's kind | rule `car_kind` (`road`, `race`, `open`) |
//! | 14 | the best tires allowed | rule `tires_max` (`normal`, `sports`) |
//! | 15 | the car has one of the game's tags (a K car, a wagon, a model) | rule `tags` |
//! | 16 | the car has none of these tags (a rally car that its record calls a road car) | rule `not_tags` |
//! | 17 | the car is one of the eligible cars | rule `cars` |
//! | 18 | the least weight and length | rules `weight_min_kg`, `length_min_mm` |
//! | 19 | the maker | rule `makers` |
//! | 20 | the torque | rules `torque_min_nm`, `torque_max_nm` |
//! | 21 | the power for each tonne of weight | rules `hp_per_tonne_min`, `hp_per_tonne_max` |
//! | 22 | the displacement | rules `displacement_min_cc`, `displacement_max_cc` |
//! | 23 | the fitted parts | rule `parts`: a list of `<part kind>=<highest stage>` (0: none of the kind) |
//! | 24 | the car as bought | every rule named `stock_` and a rule of checks 5, 6, 8 to 13 and 15 to 22 |
//!
//! GT2's events use checks 1 to 8 and 17 only, and only the game's planned events use 15, 16 and 18 to 24. A car
//! whose year, kind or other fact is not known stays out of an event that asks for it ([`Refusal::NotKnown`]).
//!
//! Checks 5 to 23 read the car as raced, with its fitted parts ([`Entrant`]). Check 24 reads the car as bought
//! ([`Entrant::stock`]) and answers [`Refusal::Stock`] with the rule it breaks. A car that breaks the parts rule is
//! refused with every part over its limit ([`Refusal::Parts`]); nothing here changes the car.

use engine_core::units::disc_ps_limit_hp;
use ovol::models::records::event::{Event, License, Param};
use ovol::models::records::value::Value;

use crate::param;

/// The title whose licenses open every title's events, as its license IDs begin.
pub const LADDER: &str = "gt2-license-";
/// The titles whose own licenses cannot be earned; a ladder of another name (one of the game's own) is asked for as it
/// is.
const OTHERS: [&str; 3] = ["gt1-license-", "gt3-license-", "gt4-license-"];
/// The levels that are not on that ladder, and the one that stands for each: GT3's rally license.
const LEVEL_AS: [(&str, &str); 1] = [("R", "A")];

/// A rule that is known and not asked: GT4's share of the game done, which means nothing in a career of four titles.
pub const NOT_ASKED: [&str; 1] = ["requires_share_pct"];

/// How the name of a rule for the car as bought begins (`stock_power_max`).
pub const STOCK: &str = "stock_";

/// The rules that cannot be asked of the car as bought: it has no parts, and what comes before the car's own
/// checks is asked once.
const NOT_STOCK: [&str; 6] = ["requires_place", "tires", "tuning", "tires_max", "parts", "power_unit"];

/// The rule names [`may_enter`] reads.
pub const RULES: [&str; 28] = [
    "requires_place",
    "tires",
    "drivetrain",
    "aspiration",
    "tuning",
    "power_max",
    "power_unit",
    "cars",
    "power_min",
    "weight_max_kg",
    "length_max_mm",
    "year_min",
    "year_max",
    "countries",
    "car_kind",
    "tires_max",
    "tags",
    "not_tags",
    "weight_min_kg",
    "length_min_mm",
    "makers",
    "torque_min_nm",
    "torque_max_nm",
    "hp_per_tonne_min",
    "hp_per_tonne_max",
    "displacement_min_cc",
    "displacement_max_cc",
    "parts",
];

/// How good tires are, as rule `tires_max` compares them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum TireClass {
    Normal,
    Sports,
    /// Racing tires, and those of other ground (dirt, snow): over every limit.
    Racing,
}

/// The car that wants to enter, as the checks read it. The career builds it from the garage car and its fitted
/// parts. A fact in an `Option` is None when it is not known.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entrant<'a> {
    /// The car's content ID (the base car, not a race body).
    pub car: &'a str,
    /// Its drivetrain label (`FF`, `FR`, `MR`, `RR`, `4WD`).
    pub drivetrain: &'a str,
    /// Its power as tuned, in whole hp (as shown).
    pub power: i64,
    /// Turbocharged as fitted.
    pub turbo: bool,
    /// The racing modification is fitted.
    pub racing_modification: bool,
    /// A tuning part is fitted (GT2 counts suspension, brakes, chassis, engine parts, turbo, intercooler, muffler,
    /// ASC / TCS and the LSD; not tires or weight reduction).
    pub tuning_parts: bool,
    /// The tire kinds owned, as rule `tires` names them (`dirt`, `snow`).
    pub tires: &'a [&'a str],
    /// Supercharged as fitted.
    pub supercharger: bool,
    /// Its weight and length as tuned.
    pub weight_kg: Option<i64>,
    pub length_mm: Option<i64>,
    /// The model year.
    pub year: Option<i64>,
    /// The maker's country, ISO 3166 two letters.
    pub country: Option<&'a str>,
    /// `road`, `race` or `rally`.
    pub kind: Option<&'a str>,
    /// Whether it is an open car (a road car may be one too).
    pub open: Option<bool>,
    /// The tires it is on.
    pub tire_class: Option<TireClass>,
    /// What the game's tags call it (empty: no tag is known).
    pub tags: &'a [String],
    /// Its peak torque as tuned, in whole N.m.
    pub torque_nm: Option<i64>,
    /// Its displacement as tuned, in cm^3.
    pub displacement_cc: Option<i64>,
    /// Its maker's id.
    pub maker: Option<&'a str>,
    /// The parts fitted: each part kind with its stage, from 1 (None: not known; a kind left out: none fitted).
    pub parts: Option<&'a [(&'a str, u8)]>,
    /// The same car as bought, with no part fitted (None: not known).
    pub stock: Option<&'a Entrant<'a>>,
}

/// A fitted part over the limit of rule `parts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartOver {
    /// The part kind (`turbo`).
    pub kind: String,
    /// The stage fitted, from 1.
    pub fitted: u8,
    /// The highest stage the event takes (0: none of the kind).
    pub allowed: u8,
}

/// The career facts the checks read.
pub trait Progress {
    /// The best place in an event (content ID), 1 = won; `None`: never finished.
    fn best_place(&self, event: &str) -> Option<u32>;
    /// Whether a license (content ID) is held.
    fn holds(&self, license: &str) -> bool;
}

/// Why an entry is refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// No current car.
    NoCar,
    /// A required event is not finished well enough (its content ID).
    Requires(String),
    /// The tires are not owned (the rule's label).
    Tires(String),
    /// The license is not held (its content ID).
    License(String),
    /// The wrong drivetrain.
    Drivetrain,
    /// The wrong aspiration.
    Aspiration,
    /// The tuning rule is broken.
    Tuning,
    /// Too much power.
    Power,
    /// Too little power.
    PowerLow,
    /// Too heavy.
    Weight,
    /// Too long.
    Length,
    /// A model year the event does not take.
    Year,
    /// A maker of another country.
    Country,
    /// The wrong kind of car.
    Kind,
    /// Better tires than allowed.
    TireClass,
    /// None of the tags the event takes.
    Tags,
    /// The event asks for a fact of the car that is not known (the rule's name).
    NotKnown(String),
    /// The car is not one of the eligible cars.
    NotEligible,
    /// Too light.
    WeightLow,
    /// Too short.
    LengthLow,
    /// A car of another maker.
    Maker,
    /// Too much torque.
    Torque,
    /// Too little torque.
    TorqueLow,
    /// Too much power for its weight.
    PowerToWeight,
    /// Too little power for its weight.
    PowerToWeightLow,
    /// Too large an engine.
    Displacement,
    /// Too small an engine.
    DisplacementLow,
    /// Fitted parts the event does not take: every one over its limit.
    Parts(Vec<PartOver>),
    /// The car as bought breaks a `stock_` rule: the refusal that rule gives.
    Stock(Box<Refusal>),
    /// A rule this crate cannot read (its name): refused, never guessed.
    BadRule(String),
}

/// The rule names of an event that [`may_enter`] does not know.
pub fn unknown_rules(event: &Event) -> Vec<&str> {
    event
        .rules
        .iter()
        .map(|p| p.name.as_str())
        .filter(|n| !RULES.contains(n) && !NOT_ASKED.contains(n) && !stock_rule(n))
        .collect()
}

/// Whether `name` is a rule for the car as bought that [`may_enter`] reads.
fn stock_rule(name: &str) -> bool {
    name.strip_prefix(STOCK).is_some_and(|r| RULES.contains(&r) && !NOT_STOCK.contains(&r))
}

/// The license to hold for an event that asks for `needed`: GT2's own is itself; another title's is GT2's of the same
/// level (GT3's rally license as A). None: no license is asked, because no license of GT2's ladder is installed, so
/// none could be earned. A license with no match on an installed ladder is itself, which refuses.
pub fn gate<'a>(needed: &'a str, licenses: &'a [License]) -> Option<&'a str> {
    if !OTHERS.iter().any(|t| needed.starts_with(t)) {
        return Some(needed);
    }
    let Some(own) = licenses.iter().find(|l| l.id == needed) else {
        return Some(needed);
    };
    let level = LEVEL_AS.iter().find(|x| x.0 == own.level).map_or(own.level.as_str(), |x| x.1);
    let mut ladder = licenses.iter().filter(|l| l.id.starts_with(LADDER)).peekable();
    ladder.peek()?;
    Some(ladder.find(|l| l.level == level).map_or(needed, |l| &l.id))
}

/// Whether `needed` is held: itself, or a held license whose `requires` chain reaches it (a ladder: holding A
/// means B was held).
pub fn license_reached(needed: &str, licenses: &[License], progress: &dyn Progress) -> bool {
    if progress.holds(needed) {
        return true;
    }
    licenses.iter().filter(|l| progress.holds(&l.id)).any(|l| {
        // walk down the chain from l; the visited list ends a loop in bad data
        let mut seen: Vec<&str> = vec![&l.id];
        let mut next: Vec<&str> = l.requires.iter().map(String::as_str).collect();
        while let Some(id) = next.pop() {
            if id == needed {
                return true;
            }
            if seen.contains(&id) {
                continue;
            }
            seen.push(id);
            if let Some(below) = licenses.iter().find(|x| x.id == id) {
                next.extend(below.requires.iter().map(String::as_str));
            }
        }
        false
    })
}

/// A fact the rule `rule` asks for.
fn known<T>(fact: Option<T>, rule: &str) -> Result<T, Refusal> {
    fact.ok_or_else(|| Refusal::NotKnown(rule.into()))
}

/// May `car` enter `event`? The first failing check, in the module's order. `licenses` are the installed License
/// records (the ladder the event's license is on).
pub fn may_enter(event: &Event, licenses: &[License], car: Option<&Entrant>, progress: &dyn Progress) -> Result<(), Refusal> {
    let rules = &event.rules;
    let Some(car) = car else {
        return Err(Refusal::NoCar);
    };
    if let Some(r) = unknown_rules(event).first() {
        return Err(Refusal::BadRule((*r).into()));
    }
    let int = |name: &str| -> Result<Option<i64>, Refusal> {
        match param(rules, name) {
            None => Ok(None),
            Some(Value::Int(v)) => Ok(Some(*v)),
            Some(_) => Err(Refusal::BadRule(name.into())),
        }
    };
    let place = int("requires_place")?;
    for id in &event.requires {
        match progress.best_place(id) {
            Some(p) if place.is_none_or(|need| i64::from(p) <= need) => {}
            _ => return Err(Refusal::Requires(id.clone())),
        }
    }
    let text = |name: &str| -> Result<Option<&str>, Refusal> {
        match param(rules, name) {
            None => Ok(None),
            Some(Value::Text(t)) => Ok(Some(t)),
            Some(_) => Err(Refusal::BadRule(name.into())),
        }
    };
    if let Some(t) = text("tires")?
        && !car.tires.contains(&t)
    {
        return Err(Refusal::Tires(t.into()));
    }
    if let Some(l) = event.license.as_ref().and_then(|l| gate(l, licenses))
        && !license_reached(l, licenses, progress)
    {
        return Err(Refusal::License(l.into()));
    }
    car_rules(rules, car)?;
    let stock: Vec<Param> = rules
        .iter()
        .filter(|p| stock_rule(&p.name))
        .map(|p| Param { name: p.name[STOCK.len()..].to_string(), value: p.value.clone() })
        .collect();
    if !stock.is_empty() {
        let bought = known(car.stock, "stock")?;
        car_rules(&stock, bought).map_err(|why| Refusal::Stock(Box::new(why)))?;
    }
    Ok(())
}

/// The checks of one car against `rules`: 5 to 23 of the module's list, the first that fails.
fn car_rules(rules: &[Param], car: &Entrant) -> Result<(), Refusal> {
    let int = |name: &str| -> Result<Option<i64>, Refusal> {
        match param(rules, name) {
            None => Ok(None),
            Some(Value::Int(v)) => Ok(Some(*v)),
            Some(_) => Err(Refusal::BadRule(name.into())),
        }
    };
    let text = |name: &str| -> Result<Option<&str>, Refusal> {
        match param(rules, name) {
            None => Ok(None),
            Some(Value::Text(t)) => Ok(Some(t)),
            Some(_) => Err(Refusal::BadRule(name.into())),
        }
    };
    if let Some(d) = text("drivetrain")?
        && d != car.drivetrain
    {
        return Err(Refusal::Drivetrain);
    }
    match text("aspiration")? {
        None => {}
        Some("na") if !car.turbo && !car.supercharger => {}
        Some("turbo") if car.turbo => {}
        Some("supercharger") if car.supercharger => {}
        Some("na" | "turbo" | "supercharger") => return Err(Refusal::Aspiration),
        Some(_) => return Err(Refusal::BadRule("aspiration".into())),
    }
    // a race car as made, or made one by the racing modification
    let racing = || -> Result<bool, Refusal> {
        if car.racing_modification {
            return Ok(true);
        }
        known(car.kind, "tuning").map(|k| matches!(k, "race" | "rally"))
    };
    let broken = match text("tuning")? {
        None => false,
        Some("no_racing_modification") => car.racing_modification,
        Some("racing_modification") => !car.racing_modification,
        Some("none") => car.racing_modification || car.tuning_parts,
        Some("racing_car") => !racing()?,
        Some("tuned") => racing()? || !car.tuning_parts,
        Some("normal") => racing()? || car.tuning_parts,
        Some(_) => return Err(Refusal::BadRule("tuning".into())),
    };
    if broken {
        return Err(Refusal::Tuning);
    }
    if power_limit_in(rules, "power_max")?.is_some_and(|max| max > 0 && car.power > max) {
        return Err(Refusal::Power);
    }
    if power_limit_in(rules, "power_min")?.is_some_and(|least| car.power < least) {
        return Err(Refusal::PowerLow);
    }
    if let Some(most) = int("weight_max_kg")?
        && known(car.weight_kg, "weight_max_kg")? > most
    {
        return Err(Refusal::Weight);
    }
    if let Some(most) = int("length_max_mm")?
        && known(car.length_mm, "length_max_mm")? > most
    {
        return Err(Refusal::Length);
    }
    let (first, last) = (int("year_min")?, int("year_max")?);
    if first.or(last).is_some() {
        let y = known(car.year, if first.is_some() { "year_min" } else { "year_max" })?;
        if first.is_some_and(|f| y < f) || last.is_some_and(|l| y > l) {
            return Err(Refusal::Year);
        }
    }
    match param(rules, "countries") {
        None => {}
        Some(Value::List(of)) => {
            let own = known(car.country, "countries")?;
            if !of.iter().any(|c| matches!(c, Value::Text(c) if c == own)) {
                return Err(Refusal::Country);
            }
        }
        Some(_) => return Err(Refusal::BadRule("countries".into())),
    }
    match text("car_kind")? {
        None => {}
        Some("open") => {
            if !known(car.open, "car_kind")? {
                return Err(Refusal::Kind);
            }
        }
        Some(k @ ("road" | "race")) => {
            if known(car.kind, "car_kind")? != k {
                return Err(Refusal::Kind);
            }
        }
        Some(_) => return Err(Refusal::BadRule("car_kind".into())),
    }
    let best = match text("tires_max")? {
        None => None,
        Some("normal") => Some(TireClass::Normal),
        Some("sports") => Some(TireClass::Sports),
        Some(_) => return Err(Refusal::BadRule("tires_max".into())),
    };
    if let Some(best) = best
        && known(car.tire_class, "tires_max")? > best
    {
        return Err(Refusal::TireClass);
    }
    match param(rules, "tags") {
        None => {}
        Some(Value::List(of)) => {
            if !of.iter().any(|t| matches!(t, Value::Text(t) if car.tags.contains(t))) {
                return Err(Refusal::Tags);
            }
        }
        Some(_) => return Err(Refusal::BadRule("tags".into())),
    }
    match param(rules, "not_tags") {
        None => {}
        Some(Value::List(of)) => {
            if of.iter().any(|t| matches!(t, Value::Text(t) if car.tags.contains(t))) {
                return Err(Refusal::Kind);
            }
        }
        Some(_) => return Err(Refusal::BadRule("not_tags".into())),
    }
    match param(rules, "cars") {
        None => {}
        Some(Value::List(cars)) => {
            if !cars.is_empty() && !cars.iter().any(|c| matches!(c, Value::Text(id) if id == car.car)) {
                return Err(Refusal::NotEligible);
            }
        }
        Some(_) => return Err(Refusal::BadRule("cars".into())),
    }
    if let Some(least) = int("weight_min_kg")?
        && known(car.weight_kg, "weight_min_kg")? < least
    {
        return Err(Refusal::WeightLow);
    }
    if let Some(least) = int("length_min_mm")?
        && known(car.length_mm, "length_min_mm")? < least
    {
        return Err(Refusal::LengthLow);
    }
    match param(rules, "makers") {
        None => {}
        Some(Value::List(of)) => {
            let own = known(car.maker, "makers")?;
            if !of.iter().any(|m| matches!(m, Value::Text(m) if m == own)) {
                return Err(Refusal::Maker);
            }
        }
        Some(_) => return Err(Refusal::BadRule("makers".into())),
    }
    // a figure between its least and greatest value: the refusal for under the least, then for over the greatest
    let between = |fact: Option<i64>, names: [&str; 2], out: [Refusal; 2]| -> Result<(), Refusal> {
        let (least, most) = (int(names[0])?, int(names[1])?);
        if least.or(most).is_none() {
            return Ok(());
        }
        let v = known(fact, if least.is_some() { names[0] } else { names[1] })?;
        let [low, high] = out;
        match (least.is_some_and(|l| v < l), most.is_some_and(|m| v > m)) {
            (true, _) => Err(low),
            (_, true) => Err(high),
            _ => Ok(()),
        }
    };
    between(car.torque_nm, ["torque_min_nm", "torque_max_nm"], [Refusal::TorqueLow, Refusal::Torque])?;
    // (whole hp for each tonne, rounded down)
    let per_tonne = car.weight_kg.filter(|kg| *kg > 0).map(|kg| car.power * 1000 / kg);
    let names = ["hp_per_tonne_min", "hp_per_tonne_max"];
    between(per_tonne, names, [Refusal::PowerToWeightLow, Refusal::PowerToWeight])?;
    let names = ["displacement_min_cc", "displacement_max_cc"];
    between(car.displacement_cc, names, [Refusal::DisplacementLow, Refusal::Displacement])?;
    match param(rules, "parts") {
        None => {}
        Some(Value::List(limits)) => {
            let fitted = known(car.parts, "parts")?;
            let mut over = Vec::new();
            for l in limits {
                let limit = match l {
                    Value::Text(t) => t.split_once('=').and_then(|(k, n)| Some((k, n.parse::<u8>().ok()?))),
                    _ => None,
                };
                let (kind, allowed) = limit.ok_or_else(|| Refusal::BadRule("parts".into()))?;
                let on = fitted.iter().filter(|p| p.0 == kind).map(|p| p.1).max().unwrap_or(0);
                if on > allowed {
                    over.push(PartOver { kind: kind.into(), fitted: on, allowed });
                }
            }
            if !over.is_empty() {
                return Err(Refusal::Parts(over));
            }
        }
        Some(_) => return Err(Refusal::BadRule("parts".into())),
    }
    Ok(())
}

/// The event's power limit `rule` (`power_max` or `power_min`) in whole hp, None when the event has none.
///
/// A rule with no `power_unit` is in hp. A title's record that stores its limit in PS says `power_unit` `ps`: it is
/// read into hp here, as the hp shown for a car of exactly that many PS. An error names a rule that is no whole
/// number, or a unit that is not known.
pub fn power_limit(event: &Event, rule: &str) -> Result<Option<i64>, Refusal> {
    power_limit_in(&event.rules, rule)
}

/// [`power_limit`] of the rules `rules`.
fn power_limit_in(rules: &[Param], rule: &str) -> Result<Option<i64>, Refusal> {
    let limit = match param(rules, rule) {
        None => return Ok(None),
        Some(Value::Int(v)) => *v,
        Some(_) => return Err(Refusal::BadRule(rule.into())),
    };
    match param(rules, "power_unit") {
        None => Ok(Some(limit)),
        Some(Value::Text(u)) if u == "hp" => Ok(Some(limit)),
        Some(Value::Text(u)) if u == "ps" => Ok(Some(disc_ps_limit_hp(limit))),
        Some(_) => Err(Refusal::BadRule("power_unit".into())),
    }
}

/// May a license's tests be taken? When every license (or event) it `requires` is held or won: GT2's ladder (B
/// is open; each other needs the one below held). Tests inside a license are not ordered.
pub fn may_take(license: &License, progress: &dyn Progress) -> bool {
    license
        .requires
        .iter()
        .all(|id| progress.holds(id) || progress.best_place(id) == Some(1))
}

#[cfg(test)]
mod tests;
