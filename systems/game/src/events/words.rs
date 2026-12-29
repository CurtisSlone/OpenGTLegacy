//! An event's entry rules in words: the facts line of a hall and the sentence that says why the current car cannot
//! enter.

use career::entry::Refusal;
use career::{param, param_int, param_text};
use menu::garage::{Units, mass_text, thousands};
use ovol::models::records::event::Event;
use ovol::models::records::value::Value;

use super::book::Book;
use super::title;

/// How a car of each country is called.
const COUNTRIES: [(&str, &str); 12] = [
    ("JP", "Japanese"),
    ("US", "American"),
    ("GB", "British"),
    ("DE", "German"),
    ("FR", "French"),
    ("IT", "Italian"),
    ("AU", "Australian"),
    ("KR", "Korean"),
    ("SE", "Swedish"),
    ("NL", "Dutch"),
    ("ES", "Spanish"),
    ("BE", "Belgian"),
];

/// A power limit of `e` as shown (`340 hp`).
fn power(e: &Event, rule: &str) -> Option<String> {
    let hp = career::entry::power_limit(e, rule).ok().flatten().filter(|hp| *hp > 0)?;
    Some(format!("{} hp", thousands(hp)))
}

fn weight(e: &Event, u: Units) -> Option<String> {
    param_int(&e.rules, "weight_max_kg").map(|kg| mass_text(kg as f64, u))
}

fn length(e: &Event, u: Units) -> Option<String> {
    param_int(&e.rules, "length_max_mm").map(|mm| match u {
        Units::Us => format!("{:.1} ft.", mm as f64 / 304.8),
        Units::Metric => format!("{} mm", thousands(mm)),
    })
}

/// `from 1970 to 1979`.
fn years(e: &Event) -> Option<String> {
    match (param_int(&e.rules, "year_min"), param_int(&e.rules, "year_max")) {
        (Some(a), Some(b)) => Some(format!("from {a} to {b}")),
        (Some(a), None) => Some(format!("from {a} or later")),
        (None, Some(b)) => Some(format!("from {b} or earlier")),
        (None, None) => None,
    }
}

/// `Japanese or American`; GT4's eight countries are its European ones, and with the American they are both.
fn countries(e: &Event) -> Option<String> {
    let Some(Value::List(l)) = param(&e.rules, "countries") else { return None };
    let codes = l.iter().filter_map(|v| if let Value::Text(t) = v { Some(t.as_str()) } else { None });
    let v: Vec<&str> = codes.map(|t| COUNTRIES.iter().find(|c| c.0 == t).map_or(t, |c| c.1)).collect();
    Some(match v.contains(&"American") {
        _ if v.len() <= 3 => v.join(" or "),
        true => "American or European".into(),
        false => "European".into(),
    })
    .filter(|t| !t.is_empty())
}

/// `1,000 kg` (`2,205 lbs.`): the least weight.
fn weight_least(e: &Event, u: Units) -> Option<String> {
    param_int(&e.rules, "weight_min_kg").map(|kg| mass_text(kg as f64, u))
}

/// `3,400 mm` (`11.2 ft.`): the least length.
fn length_least(e: &Event, u: Units) -> Option<String> {
    param_int(&e.rules, "length_min_mm").map(|mm| match u {
        Units::Us => format!("{:.1} ft.", mm as f64 / 304.8),
        Units::Metric => format!("{} mm", thousands(mm)),
    })
}

/// A whole-number rule with its unit (`400 N.m`).
fn figure(e: &Event, rule: &str, unit: &str) -> Option<String> {
    param_int(&e.rules, rule).map(|n| format!("{} {unit}", thousands(n)))
}

/// `honda or nissan`: the makers `e` takes, by their ids.
fn makers(e: &Event) -> Option<String> {
    let Some(Value::List(l)) = param(&e.rules, "makers") else { return None };
    let text = |v: &Value| if let Value::Text(t) = v { Some(t.clone()) } else { None };
    Some(l.iter().filter_map(text).collect::<Vec<_>>().join(" or ")).filter(|t| !t.is_empty())
}

/// A part kind's id as words (`weight reduction`).
fn part_word(kind: &str) -> String {
    kind.replace('_', " ")
}

/// `no turbo, lsd up to stage 2`: the parts rule of `e`.
fn parts(e: &Event) -> Option<String> {
    let Some(Value::List(l)) = param(&e.rules, "parts") else { return None };
    let limits = l.iter().filter_map(|v| if let Value::Text(t) = v { t.split_once('=') } else { None });
    let v: Vec<String> = limits
        .map(|(kind, n)| match n {
            "0" => format!("no {}", part_word(kind)),
            n => format!("{} up to stage {n}", part_word(kind)),
        })
        .collect();
    Some(v.join(", ")).filter(|t| !t.is_empty())
}

/// The rules of `e` for the car as bought, as an event that has them as its own (None: it has none).
fn bought(e: &Event) -> Option<Event> {
    let stock = |p: &ovol::models::records::event::Param| {
        let name = p.name.strip_prefix(career::entry::STOCK)?.to_string();
        Some(ovol::models::records::event::Param { name, value: p.value.clone() })
    };
    let rules: Vec<_> = e.rules.iter().filter_map(stock).collect();
    (!rules.is_empty()).then(|| Event { rules, ..e.clone() })
}

/// `text` with a small first letter, to go on after a colon.
fn small(text: &str) -> String {
    let mut c = text.chars();
    c.next().map_or(String::new(), |f| f.to_lowercase().chain(c).collect())
}

fn kind(e: &Event) -> Option<&'static str> {
    Some(match param_text(&e.rules, "car_kind")? {
        "road" => "road",
        "race" => "race",
        "open" => "open",
        _ => "other",
    })
}

/// Whether `e` takes road cars and rally cars: it keeps other race cars out by tag and names no kind.
fn road_and_rally(e: &Event) -> bool {
    kind(e).is_none() && param(&e.rules, "not_tags").is_some()
}

/// Whether `e` takes race cars but no rally cars (they are race cars by their records, kept out by tag).
fn race_no_rally(e: &Event) -> bool {
    let rally = |l: &Vec<Value>| l.iter().any(|v| matches!(v, Value::Text(t) if t == "rally"));
    kind(e) == Some("race") && matches!(param(&e.rules, "not_tags"), Some(Value::List(l)) if rally(l))
}

/// What a car's unknown fact is called in a sentence.
fn fact(rule: &str) -> &'static str {
    match rule {
        "weight_max_kg" => "weight is",
        "length_max_mm" => "length is",
        "year_min" | "year_max" => "model year is",
        "countries" => "country is",
        "car_kind" => "kind (road, race or open) is",
        "tires_max" => "tires are",
        "weight_min_kg" | "hp_per_tonne_min" | "hp_per_tonne_max" => "weight is",
        "length_min_mm" => "length is",
        "makers" => "maker is",
        "torque_min_nm" | "torque_max_nm" => "torque with its parts is",
        "displacement_min_cc" | "displacement_max_cc" => "engine size with its parts is",
        "parts" => "fitted parts are",
        "stock" => "figures as bought are",
        _ => "data for this event is",
    }
}

impl Book {
    /// Why the car stays out of `e`, for the player. `won`: how many of the events `e` asks for are won, and how many
    /// it asks for.
    pub(super) fn refusal(&self, e: &Event, why: Refusal, won: (usize, usize), u: Units) -> String {
        match why {
            Refusal::NoCar => "Pick a current car in the Garage first.".into(),
            Refusal::Requires(_) if won.1 > 1 => {
                let halls = if e.id.starts_with("gt4-event-pr-") { "other Beginner and Professional" } else { "required" };
                format!("Win all the {halls} events first ({} of {} won).", won.0, won.1)
            }
            Refusal::Requires(id) => {
                let name = self.event(&id).map_or(id.clone(), |x| self.event_name(x));
                format!("Win the {name} first.")
            }
            Refusal::Tires(_) if title::is_title(&e.id) => "Your car needs dirt tires (GT Auto, Tires).".into(),
            Refusal::Tires(t) => format!("Your car needs {t} tires."),
            Refusal::License(id) => format!("You need the {}.", self.license_name(&id)),
            Refusal::Drivetrain => {
                format!("Only for {} cars.", param_text(&e.rules, "drivetrain").unwrap_or("other"))
            }
            Refusal::Aspiration => match param_text(&e.rules, "aspiration") {
                Some("na") => "Only for cars without a turbo.".into(),
                Some("supercharger") => "Only for cars with a supercharger.".into(),
                _ => "Only for cars with a turbo.".into(),
            },
            Refusal::Tuning => match param_text(&e.rules, "tuning") {
                Some("racing_modification") => "Your car needs a racing modification.".into(),
                Some("none" | "normal") => "Only for cars without tuning parts.".into(),
                Some("tuned") => "Only for cars with tuning parts.".into(),
                Some("racing_car") => "Only for race cars.".into(),
                _ => "Not for cars with a racing modification.".into(),
            },
            Refusal::Power => format!("Your car has over {}.", power(e, "power_max").unwrap_or_default()),
            Refusal::PowerLow => format!("Your car has under {}.", power(e, "power_min").unwrap_or_default()),
            // (`lbs.` and `ft.` end the sentence themselves)
            Refusal::Weight => {
                format!("Your car weighs over {}.", weight(e, u).unwrap_or_default().trim_end_matches('.'))
            }
            Refusal::Length => {
                format!("Your car is longer than {}.", length(e, u).unwrap_or_default().trim_end_matches('.'))
            }
            Refusal::Year => format!("Only for cars {}.", years(e).unwrap_or_default()),
            Refusal::Country => format!("Only for {} cars.", countries(e).unwrap_or_default()),
            Refusal::Kind if road_and_rally(e) => "Only for road and rally cars.".into(),
            // (one sentence for a road car and for a rally car: both get this refusal)
            Refusal::Kind if race_no_rally(e) => "Only for race cars, no rally cars.".into(),
            Refusal::Kind => format!("Only for {} cars.", kind(e).unwrap_or("other")),
            Refusal::TireClass => match param_text(&e.rules, "tires_max") {
                Some("sports") => "Not for cars on racing tires.".into(),
                _ => "Only for cars on normal tires.".into(),
            },
            Refusal::Tags => format!("Only for {}.", self.tags_text(e).unwrap_or_else(|| "other cars".into())),
            Refusal::NotKnown(r) => format!("Your car's {} not known, so it cannot enter.", fact(&r)),
            Refusal::NotEligible => "Your car is not one of this event's cars.".into(),
            Refusal::BadRule(r) => format!("This event's {r} rule cannot be read."),
            Refusal::WeightLow => {
                format!("Your car weighs under {}.", weight_least(e, u).unwrap_or_default().trim_end_matches('.'))
            }
            Refusal::LengthLow => {
                let least = length_least(e, u).unwrap_or_default();
                format!("Your car is shorter than {}.", least.trim_end_matches('.'))
            }
            Refusal::Maker => format!("Only for cars made by {}.", makers(e).unwrap_or_default()),
            Refusal::Torque => format!("Your car has over {}.", figure(e, "torque_max_nm", "N.m").unwrap_or_default()),
            Refusal::TorqueLow => {
                format!("Your car has under {}.", figure(e, "torque_min_nm", "N.m").unwrap_or_default())
            }
            Refusal::PowerToWeight => {
                let most = figure(e, "hp_per_tonne_max", "hp per tonne").unwrap_or_default();
                format!("Your car has over {most}.")
            }
            Refusal::PowerToWeightLow => {
                let least = figure(e, "hp_per_tonne_min", "hp per tonne").unwrap_or_default();
                format!("Your car has under {least}.")
            }
            Refusal::Displacement => {
                format!("Your car's engine is over {}.", figure(e, "displacement_max_cc", "cc").unwrap_or_default())
            }
            Refusal::DisplacementLow => {
                format!("Your car's engine is under {}.", figure(e, "displacement_min_cc", "cc").unwrap_or_default())
            }
            Refusal::Parts(over) => {
                let each = |p: &career::entry::PartOver| match p.allowed {
                    0 => format!("{} (none allowed)", part_word(&p.kind)),
                    n => format!("{} stage {} (up to stage {n})", part_word(&p.kind), p.fitted),
                };
                let list = over.iter().map(each).collect::<Vec<_>>().join(", ");
                format!("This event does not take these parts: {list}. Take them off at GT Auto to enter.")
            }
            Refusal::Stock(why) => {
                let rules = bought(e).unwrap_or_else(|| e.clone());
                format!("As bought, before any parts: {}", small(&self.refusal(&rules, *why, won, u)))
            }
        }
    }

    /// `K cars`: what the tags `e` takes are called.
    fn tags_text(&self, e: &Event) -> Option<String> {
        let Some(Value::List(l)) = param(&e.rules, "tags") else { return None };
        let tags: Vec<&str> = l.iter().filter_map(|v| if let Value::Text(t) = v { Some(t.as_str()) } else { None }).collect();
        // (there may be words for all of them together)
        let all = self.programs.tag_words(&tags).map(str::to_string);
        let each = || tags.iter().map(|&t| self.programs.tag_words(&[t]).unwrap_or(t));
        Some(all.unwrap_or_else(|| each().collect::<Vec<_>>().join(" or ")))
    }

    /// The rules as the facts line says them.
    pub(super) fn rules_text(&self, e: &Event, u: Units) -> String {
        let mut v: Vec<String> = Vec::new();
        v.extend(countries(e));
        v.extend(kind(e).map(|k| if race_no_rally(e) { "race cars, no rally cars".into() } else { format!("{k} cars") }));
        v.extend(road_and_rally(e).then(|| "road and rally cars".to_string()));
        v.extend(self.tags_text(e));
        v.extend(param_text(&e.rules, "drivetrain").map(str::to_string));
        match param_text(&e.rules, "aspiration") {
            Some("na") => v.push("no turbo".into()),
            Some("turbo") => v.push("turbo".into()),
            Some("supercharger") => v.push("supercharger".into()),
            _ => {}
        }
        match param_text(&e.rules, "tuning") {
            Some("racing_modification") => v.push("racing modification".into()),
            Some("no_racing_modification") => v.push("no racing modification".into()),
            Some("none" | "normal") => v.push("no tuning parts".into()),
            Some("tuned") => v.push("tuning parts".into()),
            Some("racing_car") => v.push("race cars".into()),
            _ => {}
        }
        match param_text(&e.rules, "tires") {
            Some("dirt") => v.push("dirt tires".into()),
            Some("snow") => v.push("dirt tires (snow)".into()),
            _ => {}
        }
        match param_text(&e.rules, "tires_max") {
            Some("sports") => v.push("no racing tires".into()),
            Some("normal") => v.push("normal tires".into()),
            _ => {}
        }
        v.extend(years(e));
        v.extend(power(e, "power_max").map(|p| format!("up to {p}")));
        v.extend(power(e, "power_min").map(|p| format!("at least {p}")));
        v.extend(weight(e, u).map(|w| format!("up to {w}")));
        v.extend(length(e, u).map(|l| format!("up to {l} long")));
        v.extend(weight_least(e, u).map(|w| format!("at least {w}")));
        v.extend(length_least(e, u).map(|l| format!("at least {l} long")));
        v.extend(makers(e).map(|m| format!("made by {m}")));
        v.extend(figure(e, "torque_max_nm", "N.m").map(|t| format!("up to {t}")));
        v.extend(figure(e, "torque_min_nm", "N.m").map(|t| format!("at least {t}")));
        v.extend(figure(e, "hp_per_tonne_max", "hp per tonne").map(|t| format!("up to {t}")));
        v.extend(figure(e, "hp_per_tonne_min", "hp per tonne").map(|t| format!("at least {t}")));
        v.extend(figure(e, "displacement_max_cc", "cc").map(|t| format!("up to {t}")));
        v.extend(figure(e, "displacement_min_cc", "cc").map(|t| format!("at least {t}")));
        v.extend(parts(e));
        v.extend(bought(e).map(|b| format!("as bought: {}", small(&self.rules_text(&b, u)))));
        let any = if param(&e.rules, "cars").is_some() { "only these cars" } else { "any car" };
        let text = if v.is_empty() { any.to_string() } else { v.join(", ") };
        text[..1].to_uppercase() + &text[1..]
    }
}

#[cfg(test)]
mod tests;
