//! The themes file (systems/game/data/car-themes.tsv): which theme each of GT2's themed events has, and the tags of
//! every car of the four titles. What the installs say is derived here; what they do not is set by hand in
//! `data/themes-by-hand.txt`. GT2's own opponents of an event are the check: each must carry its theme's tag.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;
use std::path::Path;

use catalog::cars::{CarEntry, Installed};
use engine_core::units::hp;
use game::mixed::data::{Figures, Pool, model_words};
use game::mixed::themes::Themes;
use ovol::models::container::{key::Key, kind::Kind};
use ovol::models::records::car::{Car, CarKind};
use ovol::models::records::gt2_classic::EventSource;
use ovol::models::records::meta::MakerKind;
use ovol::models::records::spec::Layout;
use cardb::tune::PartKind;

use crate::{Ctx, Res, VERSION};

const BY_HAND: &str = include_str!("../data/themes-by-hand.txt");

/// The words an open car is called by, and a wagon.
const OPEN: [&str; 11] = [
    "roadster", "spider", "spyder", "volante", "cabriolet", "convertible", "barchetta", "speedster", "delsol", "active top",
    "detachable top",
];
const WAGON: [&str; 8] =
    ["wagon", "wgn", "touringwgn", "swagon", "avant", "estate", "sport cross", "variant"];

/// A race car made for rallies, by its name (GT3 says it of some as well: [`Facts::rally`]).
const RALLY: [&str; 5] = ["rally car", "rally raid", "rly", "pikes peak", "dirt trial"];

/// What a tag is derived from.
struct Facts<'a> {
    country: Option<&'a str>,
    tuner: bool,
    /// A race or a rally car.
    race: bool,
    rally: bool,
    name: String,
    words: &'a [String],
    year: Option<u16>,
    length_m: f64,
    displacement_cc: f64,
    /// The rated power, hp.
    hp: f64,
    layout: Option<Layout>,
}

impl Facts<'_> {
    /// A K car: Japan's smallest class, by its year's limits of length and displacement and, from 1990, 63 hp. GT3's
    /// and GT4's records have no displacement: their length and year say it.
    fn kcar(&self) -> bool {
        let long = match self.year {
            Some(y) if y < 1976 => 3.0,
            Some(y) if y < 1990 => 3.2,
            Some(y) if y < 1998 => 3.3,
            None if self.displacement_cc <= 0.0 => return false,
            _ => 3.4,
        };
        self.country == Some("jp")
            && self.length_m > 0.0
            && self.length_m <= long
            && self.displacement_cc <= 660.0
            && self.hp <= 63.6
    }

    fn tags(&self) -> Vec<String> {
        let mut v: Vec<String> = self.country.iter().map(|c| format!("country={c}")).collect();
        let mut on = |t: &str, yes: bool| v.extend(yes.then(|| t.to_string()));
        // (GT2 calls one a road car: the name says it is none; GT4's Pikes Peak quattro is one, a concept car)
        on("rally", self.rally || RALLY.iter().any(|w| has(self.words, w)) && (self.race || has(self.words, "rally car")));
        if self.race {
            on("jgtc", self.name.contains("JGTC"));
            return v;
        }
        let k = self.kcar();
        let open = OPEN.iter().any(|w| has(self.words, w)) || has(self.words, "del sol");
        let us = self.country == Some("us");
        on("kcar", k);
        on("open", open);
        on("wagon", WAGON.iter().any(|w| has(self.words, w)));
        // (a small front-driven car with a roof)
        let small = self.length_m > 3.42 && self.length_m < 3.96 && self.year.is_none_or(|y| y >= 1980);
        on("compact", !k && !open && small && self.layout == Some(Layout::Ff));
        // (big, rear-driven, American and of those years: the Cobra is too short)
        let years = self.year.is_some_and(|y| (1964..=1974).contains(&y));
        on("muscle", us && years && self.layout == Some(Layout::Fr) && self.length_m >= 4.4 && self.hp >= 246.5);
        on("sports", !k && self.layout == Some(Layout::Mr) && self.hp >= 98.6);
        on("tuner", self.tuner);
        v
    }
}

/// Whether `words` has `pattern`'s words in a row (`*` at a word's end: any ending).
fn has(words: &[String], pattern: &str) -> bool {
    let p: Vec<&str> = pattern.split_whitespace().collect();
    let one = |w: &String, p: &&str| p.strip_suffix('*').map_or(w == p, |s| w.starts_with(s));
    p.is_empty() || words.windows(p.len()).any(|w| w.iter().zip(&p).all(|(w, p)| one(w, p)))
}

/// A line of the hand list: the tag goes on (or not) `maker`'s cars named `words`.
struct Rule {
    tag: String,
    on: bool,
    /// It is for race and rally cars; the others are for road cars.
    race: bool,
    maker: String,
    words: String,
    line: String,
}

#[derive(Default)]
struct ByHand {
    events: Vec<(String, Vec<String>)>,
    /// GT2's own cars off their event's theme: the group and the car.
    off: Vec<(String, String)>,
    rules: Vec<Rule>,
}

impl ByHand {
    fn parse(text: &str) -> Res<ByHand> {
        let mut h = ByHand::default();
        for l in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let bad = || format!("the hand list: {l:?}");
            let w: Vec<&str> = l.split_whitespace().collect();
            match w[..] {
                ["event", group, ref tags @ ..] if !tags.is_empty() => {
                    h.events.push((group.into(), tags.iter().map(|t| t.to_string()).collect()));
                }
                ["gt2", group, car, ..] => h.off.push((group.into(), car.into())),
                ["race", tag, maker, ref words @ ..] | [tag, maker, ref words @ ..] if tag.ends_with(':') => {
                    let tag = tag.trim_end_matches(':');
                    let race = w[0] == "race" || matches!(tag.trim_start_matches('-'), "jgtc" | "rally");
                    h.rules.push(Rule {
                        tag: tag.trim_start_matches('-').into(),
                        on: !tag.starts_with('-'),
                        race,
                        maker: maker.into(),
                        words: words.join(" "),
                        line: l.into(),
                    });
                }
                _ => return Err(bad()),
            }
        }
        Ok(h)
    }
}

/// A car's tags: derived, and set by hand.
#[derive(Default)]
struct Tags {
    derived: BTreeSet<String>,
    hand: BTreeSet<String>,
}

impl Tags {
    /// A race car that is no rally car, by its name or by hand, races on circuits: the game's leagues' rallies keep it
    /// out.
    fn circuit(&mut self) {
        if !self.any(&["rally".into()]) {
            self.derived.insert("racecar".into());
        }
    }

    fn any(&self, theme: &[String]) -> bool {
        theme.iter().any(|t| self.derived.contains(t) || self.hand.contains(t))
    }
}

/// `names`: where the list of the tagged cars' names goes (the installs' names: not for the repository).
pub fn write(c: &Ctx, out: &Path, names: Option<&Path>) -> Res<()> {
    let hand = ByHand::parse(BY_HAND)?;
    let figures = Figures::shipped();
    let opened = content_library::open_roots(&c.roots, engine_ui::log);
    let on: Vec<catalog::Root<'_>> = opened.iter().map(|r| catalog::Root { path: &r.path, ovol: &r.ovol }).collect();
    let inst = Installed::read(&on);
    let makers = inst.makers.as_ref().ok_or("no Makers record is installed")?;
    let makers: HashMap<&str, _> = makers.makers.iter().map(|m| (m.id.as_str(), m)).collect();
    let mut used = vec![false; hand.rules.len()];
    let mut tagged: BTreeMap<&str, (&CarEntry, String, Tags)> = BTreeMap::new();
    for e in &inst.cars {
        let d = &e.description;
        let Some(maker) = d.maker.as_deref().filter(|m| !m.is_empty()) else { continue };
        let name = Installed::car_label(e);
        let words = model_words(&name, &inst.maker_name(maker));
        let key = Key { id: e.id.clone(), kind: Kind::Car.tag(), sub: 0 };
        let rec = opened[e.root].ovol.read_record::<Car>(&key).and_then(Result::ok);
        let (length, cc) =
            rec.map(|r| (r.spec.body.length_m, r.spec.engine.rated.displacement_cc)).unwrap_or_default();
        let line = figures.cars.get(&e.id);
        let kind = d.kind.or(line.and_then(|l| l.kind));
        let of = makers.get(maker);
        let f = Facts {
            country: of.and_then(|m| m.country.as_deref()),
            tuner: of.is_some_and(|m| m.kind == MakerKind::Tuner),
            race: matches!(kind, Some(CarKind::Race | CarKind::Rally)),
            rally: kind == Some(CarKind::Rally),
            name: name.clone(),
            words: &words,
            year: d.year.or(line.and_then(|l| l.year)),
            length_m: length.unwrap_or(0.0),
            displacement_cc: cc.unwrap_or(0.0),
            hp: hp(e.power_w.unwrap_or(0.0)),
            layout: e.layout,
        };
        let mut t = Tags { derived: f.tags().into_iter().collect(), ..Tags::default() };
        for (r, used) in hand.rules.iter().zip(&mut used) {
            if (r.maker != "any" && r.maker != maker) || f.race != r.race || !has(&words, &r.words) {
                continue;
            }
            if r.on {
                *used |= !t.derived.contains(&r.tag) && t.hand.insert(r.tag.clone());
            } else {
                *used |= t.derived.remove(&r.tag) | t.hand.remove(&r.tag);
            }
        }
        // (a compact has a roof)
        if t.hand.contains("open") {
            t.derived.remove("compact");
        }
        // (the All Japan GT cars that are not GT300 cars are its GT500 cars; most have JGTC in brackets, which no rule sees)
        if t.any(&["jgtc".into()]) && !t.any(&["gt300".into()]) {
            t.hand.insert("gt500".into());
        }
        if f.race {
            t.circuit();
        }
        tagged.insert(&e.id, (e, name, t));
    }
    let stale: Vec<&str> = hand.rules.iter().zip(&used).filter(|(_, u)| !**u).map(|(r, _)| r.line.as_str()).collect();
    if !stale.is_empty() {
        return Err(format!("the hand list: no installed car (or one that has the tag anyway) for {}", stale.join("; ")));
    }
    let wrong = gt2s_own(c, &hand, &tagged)?;

    let mut f = String::from("# The themes of GT2's events and the cars' tags: the game's own, by content ID.\n");
    f.push_str("# Made by tools/mixed-cars (themes) from the installs and its data/themes-by-hand.txt; do not edit.\n");
    f.push_str("# car ID, the tags derived, the tags set by hand (-: none)\n");
    let _ = writeln!(f, "version\t{}\ntool\tmixed-cars\t{VERSION}", game::mixed::themes::VERSION);
    for (g, tags) in &hand.events {
        let _ = writeln!(f, "event\t{g}\t{}", tags.join(" "));
    }
    let words = |t: &BTreeSet<String>| {
        if t.is_empty() { "-".to_string() } else { t.iter().cloned().collect::<Vec<_>>().join(" ") }
    };
    let pool: HashSet<String> = Pool::read(&c.roots).cars.into_iter().map(|p| p.id).collect();
    let mut counts: BTreeMap<String, BTreeMap<&str, [usize; 2]>> = BTreeMap::new();
    let (mut n, mut bare) = (0, 0);
    for (id, (e, name, t)) in tagged.iter().filter(|(id, _)| pool.contains(**id)) {
        n += 1;
        bare += usize::from(t.derived.iter().chain(&t.hand).all(|t| t.starts_with("country=")));
        for (k, set) in [&t.derived, &t.hand].into_iter().enumerate() {
            for tag in set {
                let tag = tag.split('=').next().unwrap_or(tag);
                counts.entry(tag.into()).or_default().entry(&e.title).or_default()[k] += 1;
            }
        }
        if t.derived.is_empty() && t.hand.is_empty() {
            println!("no tag: {id} {name}");
            continue;
        }
        let _ = writeln!(f, "car\t{id}\t{}\t{}", words(&t.derived), words(&t.hand));
    }
    for (tag, by) in &counts {
        let one = |t: &str| by.get(t).map_or("0".into(), |[d, h]| format!("{d}+{h}"));
        println!("{tag}: gt1 {}, gt2 {}, gt3 {}, gt4 {} (derived + by hand)", one("gt1"), one("gt2"), one("gt3"), one("gt4"));
    }
    println!("{n} cars of the pool; {bare} with no tag but a country");
    Themes::parse(&f)?;
    std::fs::write(out, f).map_err(|e| format!("{}: {e}", out.display()))?;
    // (what each tag is on, to read through)
    let Some(names) = names else { return done(wrong) };
    let mut l = String::new();
    for (id, (_, name, t)) in &tagged {
        for (how, set) in [("derived", &t.derived), ("hand", &t.hand)] {
            for tag in set.iter().filter(|t| !t.starts_with("country=")) {
                let _ = writeln!(l, "{tag}\t{how}\t{id}\t{name}");
            }
        }
    }
    std::fs::write(names, l).map_err(|e| format!("{}: {e}", names.display()))?;
    done(wrong)
}

fn done(wrong: usize) -> Res<()> {
    if wrong > 0 { Err(format!("{wrong} of GT2's own opponents are off their event's theme")) } else { Ok(()) }
}

/// GT2's listed opponents of each themed event against its theme: how many are off it and not in the hand list.
fn gt2s_own(c: &Ctx, hand: &ByHand, tagged: &BTreeMap<&str, (&CarEntry, String, Tags)>) -> Res<usize> {
    let (races, _) = crate::check::races(c);
    let cat = c.data.catalog(EventSource::GtMode).map_err(|e| e.0)?;
    let mut wrong = 0;
    let mut seen = HashSet::new();
    for (group, theme) in &hand.events {
        let mut cars = BTreeSet::new();
        let of = |g: &str| g.eq_ignore_ascii_case(group);
        for r in races.iter().filter(|r| r.event.group.as_deref().is_some_and(of)) {
            let Some(ev) = c.data.event(EventSource::GtMode, &r.native) else { continue };
            for o in ev.cars.iter().filter_map(|w| cat.opponents.get(usize::from(w.entry as u16).checked_sub(1)?)) {
                let rm = profile_classic::field::record_parts(o).get(PartKind::RacingModify);
                let body = c.data.cars.racing_modify.get(usize::from(rm)).filter(|p| p.stage != 0).map(|p| p.body_id as u32);
                let id = |car| game::race_draw::car_id(car).unwrap_or_default();
                cars.insert((id(o.car), body.map(id)));
            }
        }
        if cars.is_empty() {
            return Err(format!("the hand list: GT2 has no event of group {group}"));
        }
        let tagged_as = |id: &String| tagged.get(id.as_str()).is_some_and(|t| t.2.any(theme));
        let mut off = 0;
        for (car, body) in &cars {
            if tagged_as(car) || body.as_ref().is_some_and(tagged_as) {
                continue;
            }
            off += 1;
            let name = tagged.get(car.as_str()).map_or("", |t| t.1.as_str());
            let known = hand.off.iter().any(|(g, c)| g == group && c == car);
            seen.insert((group.clone(), car.clone()));
            wrong += usize::from(!known);
            println!("{}{group} {}: {car} {name} is not", if known { "known: " } else { "WRONG " }, theme.join(" "));
        }
        println!("{group} {}: {} of GT2's {} opponents", theme.join(" "), cars.len() - off, cars.len());
    }
    match hand.off.iter().find(|o| !seen.contains(*o)) {
        Some((g, c)) => Err(format!("the hand list: {c} is not off {g}'s theme")),
        None => Ok(wrong),
    }
}

#[cfg(test)]
mod tests;
