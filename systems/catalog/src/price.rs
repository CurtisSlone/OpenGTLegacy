//! The price rule for cars whose record has no price: a twin's price, else the middle price of the three most
//! similar cars. Against the cars that have a price, its typical miss is 18 %.
//!
//! The results are worked out from the installed catalogs each time and are kept apart from the records'
//! (`Car.description.price`): [`Computed`] says where a price came from, and nothing writes it to OVol.
//!
//! A body of another car (a racing modification, GT1's Arcade copies) and a car with no power or mass get none.

use std::collections::{BTreeMap, HashMap};

use ovol::models::records::car::CarKind;

use crate::cars::{CarEntry, name_of};
use crate::sale::worth;

/// Where a computed price came from, by content ID.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum From {
    /// The same model in other titles (their median when several).
    Twins(Vec<String>),
    /// The most similar cars, nearest first (their middle price).
    Similar(Vec<String>),
}

/// A price made by the rule, credits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Computed {
    pub price: u32,
    pub from: From,
}

/// How many similar cars are looked at.
const SIMILAR: usize = 3;

/// A car's facts as the rule reads them.
pub(crate) struct Facts<'a> {
    pub(crate) car: &'a CarEntry,
    pub(crate) price: Option<u32>,
    /// Power (W) and mass (kg), when it has both.
    spec: Option<(f64, f64)>,
    pub(crate) maker: &'a str,
    pub(crate) year: Option<i32>,
    pub(crate) racing: bool,
    pub(crate) model: Option<String>,
}

impl<'a> Facts<'a> {
    pub(crate) fn of(car: &'a CarEntry) -> Facts<'a> {
        let d = &car.description;
        let spec = car.power_w.zip(car.mass_kg).filter(|(p, m)| *p > 0.0 && *m > 0.0);
        let maker = d.maker.as_deref().unwrap_or("");
        let name = name_of(&d.names).unwrap_or("");
        Facts {
            car,
            price: worth(&car.title, d),
            spec,
            maker,
            year: d.year.filter(|y| *y != 0).map(i32::from).or_else(|| name_year(name)),
            racing: matches!(d.kind, Some(CarKind::Race | CarKind::Rally)),
            model: model_key(maker, name),
        }
    }
}

/// The place and two digits of a short year in `name`: `'83`, `` `01``, with or without a space after the mark.
fn short_year(chars: &[char], at: usize) -> Option<(usize, i32)> {
    if !matches!(chars.get(at)?, '`' | '\'' | '\u{2019}') {
        return None;
    }
    let from = at + 1 + usize::from(chars.get(at + 1).is_some_and(|c| c.is_whitespace()));
    let digit = |k: usize| chars.get(k).and_then(|c| c.to_digit(10)).map(|d| d as i32);
    let year = digit(from)? * 10 + digit(from + 1)?;
    let ends = chars.get(from + 2).is_none_or(|c| !c.is_alphanumeric() && *c != '_');
    ends.then_some((from + 2, year))
}

fn name_year(name: &str) -> Option<i32> {
    let chars: Vec<char> = name.chars().collect();
    let (_, y) = (0..chars.len()).find_map(|k| short_year(&chars, k))?;
    Some(if y >= 30 { 1900 + y } else { 2000 + y })
}

/// The model's name with the maker, the year and the punctuation taken out, for finding it in another title.
fn model_key(maker: &str, name: &str) -> Option<String> {
    let mut n = name.to_lowercase();
    if n == "-" {
        return None;
    }
    let plain = maker.replace('-', " ");
    let words: &[&str] = match maker {
        "mercedes-benz" => &["mercedes-benz", "mercedes"],
        "mg-rover" => &["mg", "rover"],
        "tommykaira" => &["tommykaira", "tommy kaira"],
        _ => &[plain.as_str()],
    };
    for w in words {
        if let Some(rest) = n.strip_prefix(*w).filter(|_| !w.is_empty()).and_then(|r| r.strip_prefix(' ')) {
            n = rest.to_string();
            break;
        }
    }
    let chars: Vec<char> = n.chars().collect();
    let (mut k, mut out) = (0, String::new());
    while k < chars.len() {
        if let Some((end, _)) = short_year(&chars, k) {
            k = end;
            continue;
        }
        if chars[k].is_ascii_alphanumeric() {
            out.push(chars[k]);
        }
        k += 1;
    }
    (!out.is_empty()).then_some(out)
}

/// How unlike two cars are: squared differences of log power, log mass and the model year (30 years = 1), 4 when only
/// one is a race or rally car, 0.1 for another maker.
fn distance(a: &Facts<'_>, b: &Facts<'_>, (ap, am): (f64, f64), (bp, bm): (f64, f64)) -> f64 {
    let sq = |x: f64| x * x;
    let mut d = sq((ap / bp).ln()) + sq((am / bm).ln());
    if let (Some(x), Some(y)) = (a.year, b.year) {
        d += sq(f64::from(x - y) / 30.0);
    }
    if a.racing != b.racing {
        d += 4.0;
    }
    if a.maker != b.maker {
        d += 0.1;
    }
    d
}

fn median(mut v: Vec<u32>) -> f64 {
    v.sort_unstable();
    let n = v.len();
    let at = |k: usize| v.get(k).copied().map_or(0.0, f64::from);
    if n % 2 == 1 { at(n / 2) } else { (at((n / 2).saturating_sub(1)) + at(n / 2)) / 2.0 }
}

/// Two significant figures under 100,000, three from there: a price that looks like one.
fn round_price(p: f64) -> u32 {
    if p <= 0.0 {
        return 0;
    }
    let digits = if p < 100_000.0 { 2 } else { 3 };
    let scale = 10f64.powi(p.log10().floor() as i32 - digits + 1);
    ((p / scale).round_ties_even() * scale) as u32
}

/// The rule's price for every car of `cars` that has a spec and no price of its own, by content ID.
pub fn computed(cars: &[CarEntry]) -> HashMap<String, Computed> {
    let facts: Vec<Facts<'_>> = cars.iter().map(Facts::of).collect();
    let needs = |f: &Facts<'_>| f.price.is_none() && f.car.description.variant_of.is_none() && f.spec.is_some();
    let mut by_model: BTreeMap<(&str, &str), Vec<&Facts<'_>>> = BTreeMap::new();
    for f in facts.iter().filter(|f| f.price.is_some()) {
        if let Some(m) = &f.model {
            by_model.entry((f.maker, m)).or_default().push(f);
        }
    }
    let mut out = HashMap::new();
    for f in facts.iter().filter(|f| needs(f)) {
        let Some(spec) = f.spec else { continue };
        let twins: Vec<&&Facts<'_>> = f
            .model
            .as_deref()
            .and_then(|m| by_model.get(&(f.maker, m)))
            .into_iter()
            .flatten()
            .filter(|t| t.car.title != f.car.title)
            .filter(|t| f.year.zip(t.year).is_none_or(|(a, b)| a == b))
            .collect();
        let ids = |v: &[&&Facts<'_>]| v.iter().map(|t| t.car.id.clone()).collect::<Vec<_>>();
        let prices = |v: &[&&Facts<'_>]| median(v.iter().filter_map(|t| t.price).collect());
        let made = if twins.is_empty() {
            let mut near: Vec<(f64, &&Facts<'_>)> = Vec::new();
            let all: Vec<&Facts<'_>> = facts.iter().filter(|o| o.price.is_some()).collect();
            for o in &all {
                if let Some(s) = o.spec {
                    near.push((distance(f, o, spec, s), o));
                }
            }
            near.sort_by(|(a, x), (b, y)| a.total_cmp(b).then_with(|| x.car.id.cmp(&y.car.id)));
            let near: Vec<&&Facts<'_>> = near.into_iter().take(SIMILAR).map(|(_, o)| o).collect();
            if near.is_empty() {
                continue;
            }
            Computed {
                price: round_price(prices(&near)),
                from: From::Similar(ids(&near)),
            }
        } else {
            Computed {
                price: round_price(prices(&twins)),
                from: From::Twins(ids(&twins)),
            }
        };
        out.insert(f.car.id.clone(), made);
    }
    out
}

#[cfg(test)]
mod tests;
