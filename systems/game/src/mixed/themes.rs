//! The themes of GT2's events: what an event's name asks for and GT2's rules do not check (wagons, K cars, a country),
//! and the tags of each car. Both are the game's own, by content ID, in the shipped file `data/car-themes.tsv`
//! (`tools/mixed-cars themes` writes it; tab separated):
//!
//! ```text
//! version 1             of this format
//! tool mixed-cars 2     what wrote it
//! event GROUP TAGS      the opponents of the events of GT2's group GROUP have one of these tags
//! car ID TAGS TAGS      the car's tags: derived from the installs, and set by hand (-: none)
//! ```
//!
//! Tags: `country=` and the maker's country (ISO 3166, two letters), `wagon`, `open`, `kcar`, `luxury`, `compact`,
//! `muscle`, `sports`, `tuner`, `jgtc`, `rally` (a car made for rallies; no event of GT2's asks for it, GT3's and GT4's
//! rallies do). A car with no line or without a tag is not known to be one.

use std::collections::HashMap;

/// The shipped tags.
const FILE: &str = include_str!("../../data/car-themes.tsv");

/// The format this build reads.
pub const VERSION: u32 = 1;

/// The themes file, read.
#[derive(Clone, Debug, Default)]
pub struct Themes {
    events: Vec<(String, Vec<String>)>,
    cars: HashMap<String, Vec<String>>,
}

impl Themes {
    /// The shipped file's (a build's own file always reads: a test holds it).
    pub fn shipped() -> Themes {
        Themes::parse(FILE).unwrap_or_else(|e| {
            crate::race::log(&format!("mixed fields: the themes file: {e}"));
            Themes::default()
        })
    }

    pub fn parse(text: &str) -> Result<Themes, String> {
        let mut t = Themes::default();
        let mut version = None;
        let tags = |w: &str| w.split(' ').filter(|w| *w != "-").map(str::to_string).collect::<Vec<_>>();
        for (n, line) in text.lines().enumerate().filter(|(_, l)| !l.is_empty() && !l.starts_with('#')) {
            match line.split('\t').collect::<Vec<_>>()[..] {
                ["version", v] => version = v.parse::<u32>().ok(),
                ["tool", ..] => {}
                ["event", group, w] => t.events.push((group.into(), tags(w))),
                ["car", id, derived, hand] => {
                    t.cars.insert(id.into(), [tags(derived), tags(hand)].concat());
                }
                _ => return Err(format!("line {}: {line:?}", n + 1)),
            }
        }
        match version {
            Some(VERSION) => Ok(t),
            v => Err(format!("version {v:?}: this build reads {VERSION}")),
        }
    }

    /// The tags one of which an opponent in GT2's event group `group` has (empty: no theme).
    pub fn of_event(&self, group: &str) -> &[String] {
        self.events.iter().find(|(g, _)| g.eq_ignore_ascii_case(group)).map_or(&[], |e| e.1.as_slice())
    }

    /// How many cars have tag `t`.
    pub fn cars_with(&self, t: &str) -> usize {
        self.ids_with(t).count()
    }

    /// The cars with tag `t`, in no order.
    pub fn ids_with<'a>(&'a self, t: &'a str) -> impl Iterator<Item = &'a str> {
        self.cars.iter().filter(move |c| c.1.iter().any(|x| x == t)).map(|c| c.0.as_str())
    }

    /// What car `id` is.
    pub fn of_car(&self, id: &str) -> &[String] {
        self.cars.get(id).map_or(&[], Vec::as_slice)
    }
}

#[cfg(test)]
mod tests;
