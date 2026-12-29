//! What is known of each car that can be an opponent. No rule is here.
//!
//! Three sources, kept apart: the installed catalogs (maker, name, drivetrain, kind, year); the shipped figures file
//! ([`Figures`]), which holds only numbers and tags of the game's own, keyed by content ID; and the car as raced (its
//! power, weight and turbo), read from its presented set-up when a pick needs it ([`super::entry::Maker::raced`]).
//!
//! **The figures file** (`data/mixed-cars.tsv`, tab separated; `tools/mixed-cars` writes it):
//!
//! ```text
//! version 2                     of this format
//! tool mixed-cars 2             what measured it
//! courses highway laguna 2      the two reference courses, the laps on each
//! profile modern ...            what the profile was when measured (information)
//! fit classic road A0 B0 A1 B1  the estimate: ln(ms) = A + B ln(hp per tonne), per reference course
//! car ID C0 C1 M0 M1 [kind=road|race] [year=N]     ms on each course, classic then modern; x: did not finish;
//!                               the tags: derived here where the catalog has none
//! listed N C0 C1 M0 M1          GT2's opponent record N (GT Mode, from 1) on its own set-up
//! arcade N C0 C1 M0 M1          GT2's Arcade opponent record N, the same
//! ```

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use engine_core::units::hp;
use ovol::models::records::car::CarKind;
use ovol::models::records::gt2_classic::EventSource;
use ovol::models::records::spec::Layout;

use super::climbs::Climbs;
use super::themes::Themes;

/// The shipped figures.
const FILE: &str = include_str!("../../data/mixed-cars.tsv");

/// The format this build reads.
pub const VERSION: u32 = 2;

/// The physics a figure was measured on (progressive physics: a step is one more).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Profile {
    Classic,
    Modern,
}

impl Profile {
    pub const ALL: [Profile; 2] = [Profile::Classic, Profile::Modern];

    pub fn of(c: &physics::PhysicsChoice) -> Profile {
        match c.model {
            physics::ModelKind::Classic => Profile::Classic,
            physics::ModelKind::Modern => Profile::Modern,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Profile::Classic => "classic",
            Profile::Modern => "modern",
        }
    }
}

/// The tag of a car made for rallies.
pub const RALLY: &str = "rally";

/// The reference courses a figure has.
pub const COURSES: usize = 2;

/// A car's pace: the natural logarithm of its time (ms) on each reference course.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pace(pub [f64; COURSES]);

impl Pace {
    /// The mean lap on the reference courses, s (a figure is of two laps on each).
    pub fn lap_s(&self) -> f64 {
        self.0.iter().map(|x| x.exp()).sum::<f64>() / (1000.0 * 2.0 * COURSES as f64)
    }

    /// How far two cars are apart: the larger of the two courses' differences, as a fraction of the time (about).
    pub fn apart(&self, o: &Pace) -> f64 {
        (0..COURSES).map(|k| (self.0[k] - o.0[k]).abs()).fold(0.0, f64::max)
    }
}

/// What was measured.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Measured {
    Pace(Pace),
    /// It did not get round: never an opponent on this profile.
    NotFinished,
}

/// A measured car's line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub pace: [Option<Measured>; 2],
    /// Derived where the catalog has none.
    pub kind: Option<CarKind>,
    pub year: Option<u16>,
}

/// `ln(ms) = a + b ln(hp per tonne)` on each reference course.
pub type Fit = [(f64, f64); COURSES];

/// The figures file, read.
#[derive(Clone, Debug, Default)]
pub struct Figures {
    pub tool: String,
    pub cars: HashMap<String, Line>,
    listed: BTreeMap<u16, Line>,
    arcade: BTreeMap<u16, Line>,
    /// By profile, then road and race cars.
    fits: [[Option<Fit>; 2]; 2],
}

impl Figures {
    /// The shipped file's (a build's own file always reads: a test holds it).
    pub fn shipped() -> Figures {
        Figures::parse(FILE).unwrap_or_else(|e| {
            crate::race::log(&format!("mixed fields: the figures file: {e}"));
            Figures::default()
        })
    }

    pub fn parse(text: &str) -> Result<Figures, String> {
        let mut f = Figures::default();
        let mut version = None;
        for (n, line) in text.lines().enumerate().filter(|(_, l)| !l.is_empty() && !l.starts_with('#')) {
            let w: Vec<&str> = line.split('\t').collect();
            let bad = || format!("line {}: {line:?}", n + 1);
            match w[0] {
                "version" => version = w.get(1).and_then(|v| v.parse::<u32>().ok()),
                "tool" => f.tool = w[1..].join(" "),
                "courses" | "profile" => {}
                "fit" => {
                    let p = Profile::ALL.iter().position(|p| Some(&p.name()) == w.get(1)).ok_or_else(bad)?;
                    let k = ["road", "race"].iter().position(|k| Some(k) == w.get(2)).ok_or_else(bad)?;
                    let v: Vec<f64> = w[3..].iter().map(|x| x.parse().map_err(|_| bad())).collect::<Result<_, _>>()?;
                    let [a0, b0, a1, b1] = v[..] else { return Err(bad()) };
                    f.fits[p][k] = Some([(a0, b0), (a1, b1)]);
                }
                "car" | "listed" | "arcade" => {
                    let id = w.get(1).ok_or_else(bad)?;
                    let l = line_of(w.get(2..).ok_or_else(bad)?).ok_or_else(bad)?;
                    match w[0] {
                        "car" => drop(f.cars.insert(id.to_string(), l)),
                        "listed" => drop(f.listed.insert(id.parse().map_err(|_| bad())?, l)),
                        _ => drop(f.arcade.insert(id.parse().map_err(|_| bad())?, l)),
                    }
                }
                _ => return Err(bad()),
            }
        }
        match version {
            Some(VERSION) => Ok(f),
            v => Err(format!("version {v:?}: this build reads {VERSION}")),
        }
    }

    /// The pace of GT2's opponent record `entry` (from 1) of GT Mode, or of the Arcade.
    pub fn listed(&self, src: EventSource, entry: u16, p: Profile) -> Option<Pace> {
        let of = if src == EventSource::Arcade { &self.arcade } else { &self.listed };
        match of.get(&entry)?.pace[p as usize]? {
            Measured::Pace(x) => Some(x),
            Measured::NotFinished => None,
        }
    }

    /// The estimate for a car that was not measured, from its power per tonne (hp) and whether it is a race car.
    pub fn estimate(&self, p: Profile, race: bool, hp_per_tonne: f64) -> Option<Pace> {
        let f = self.fits[p as usize][usize::from(race)]?;
        (hp_per_tonne.is_finite() && hp_per_tonne > 1.0).then(|| Pace(f.map(|(a, b)| a + b * hp_per_tonne.ln())))
    }
}

fn line_of(w: &[&str]) -> Option<Line> {
    let mut l = Line::default();
    let ms = |t: &str| -> Option<Option<f64>> {
        match t {
            "x" => Some(None),
            t => t.parse::<u32>().ok().filter(|n| *n > 0).map(|n| Some(f64::from(n).ln())),
        }
    };
    for (p, at) in l.pace.iter_mut().zip([0, COURSES]) {
        let t: Vec<Option<f64>> = (0..COURSES).map(|k| ms(w.get(at + k)?)).collect::<Option<_>>()?;
        *p = Some(match t[..] {
            [Some(a), Some(b)] => Measured::Pace(Pace([a, b])),
            _ => Measured::NotFinished,
        });
    }
    for t in &w[2 * COURSES..] {
        match t.split_once('=')? {
            ("kind", "road") => l.kind = Some(CarKind::Road),
            ("kind", "race") => l.kind = Some(CarKind::Race),
            ("year", y) => l.year = Some(y.parse().ok()?),
            _ => return None,
        }
    }
    Some(l)
}

/// A car of the pool.
#[derive(Clone, Debug)]
pub struct PoolCar {
    pub id: String,
    pub root: PathBuf,
    pub title: String,
    /// A `Makers` id.
    pub maker: String,
    /// The name as shown.
    pub name: String,
    /// The name's words that tell one model from another ([`model_words`]).
    pub model: Vec<String>,
    pub layout: Option<Layout>,
    /// The catalog's, else the game's derived tag.
    pub kind: Option<CarKind>,
    pub year: Option<u16>,
    /// By [`Profile`] (None: it cannot race there).
    pub pace: [Option<Pace>; 2],
    /// Its pace is estimated, not measured.
    pub estimated: bool,
    /// What it is, by the game's tags ([`Themes`]).
    pub tags: Vec<String>,
}

impl PoolCar {
    /// Made for rallies, by the game's tag.
    pub fn rally(&self) -> bool {
        self.tags.iter().any(|t| t == RALLY)
    }

    /// A race or a rally car; None: not known.
    pub fn race(&self) -> Option<bool> {
        self.kind.map(|k| matches!(k, CarKind::Race | CarKind::Rally))
    }
}

/// Every installed car that can be an opponent, with the figures.
#[derive(Clone, Debug, Default)]
pub struct Pool {
    pub cars: Vec<PoolCar>,
    /// Every catalog car's maker, the pool's and the others' (an event's list names GT2's).
    pub makers: HashMap<String, String>,
    pub figures: Figures,
    pub themes: Themes,
    pub climbs: Climbs,
}

impl Pool {
    pub fn read(roots: &[PathBuf]) -> Pool {
        Pool::with(roots, Figures::shipped())
    }

    pub fn with(roots: &[PathBuf], figures: Figures) -> Pool {
        let opened = content_library::open_roots(roots, engine_ui::log);
        let on: Vec<catalog::Root<'_>> =
            opened.iter().map(|r| catalog::Root { path: &r.path, ovol: &r.ovol }).collect();
        let inst = catalog::cars::Installed::read(&on);
        let mut p = Pool { figures, themes: Themes::shipped(), climbs: Climbs::shipped(), ..Pool::default() };
        for e in &inst.cars {
            let d = &e.description;
            let maker = d.maker.clone().unwrap_or_default();
            p.makers.insert(e.id.clone(), maker.clone());
            // (GT2's race bodies are a road car's racing modification: no cars of their own)
            let body = e.title == "gt2" && d.kind == Some(CarKind::Race) && d.variant_of.is_some();
            if e.not_in_game || body || !crate::arcade::offered(&e.id, e.mass_kg) {
                continue;
            }
            let line = p.figures.cars.get(&e.id);
            let kind = d.kind.or(line.and_then(|l| l.kind));
            let race = matches!(kind, Some(CarKind::Race | CarKind::Rally));
            let ratio = e.power_w.zip(e.mass_kg).map(|(w, kg)| hp(w) * 1000.0 / kg);
            let pace = Profile::ALL.map(|pr| match line.and_then(|l| l.pace[pr as usize]) {
                Some(Measured::Pace(x)) => Some(x),
                Some(Measured::NotFinished) => None,
                None => p.figures.estimate(pr, race, ratio?),
            });
            let name = catalog::cars::Installed::car_label(e);
            p.cars.push(PoolCar {
                model: model_words(&name, &inst.maker_name(&maker)),
                id: e.id.clone(),
                root: opened[e.root].path.clone(),
                title: e.title.clone(),
                maker,
                name,
                layout: e.layout,
                kind,
                year: d.year.or(line.and_then(|l| l.year)),
                pace,
                estimated: line.is_none(),
                tags: p.themes.of_car(&e.id).to_vec(),
            });
        }
        p
    }
}

/// One car's names across the titles and markets (the same maker's).
const SAME: [(&str, &str); 14] = [
    ("miata", "mx5"),
    ("roadster", "mx5"),
    ("eunosroadster", "mx5"),
    ("savanna", "rx7"),
    ("infini", "rx7"),
    ("fcrx7", "rx7"),
    ("fdrx7", "rx7"),
    ("gto", "3000gt"),
    ("180sx", "silvia"),
    ("240sx", "silvia"),
    ("sileighty", "silvia"),
    ("300zx", "fairlady"),
    ("altezza", "is200"),
    ("evolution", "lancer"),
];

/// A car's name as lowercase words without its maker, its year and what is in brackets: the first word tells its
/// family (`skyline`), all of them its model.
pub fn model_words(name: &str, maker: &str) -> Vec<String> {
    let mut flat = String::new();
    let mut depth = 0;
    for c in name.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            c if depth <= 0 => flat.push(c),
            _ => {}
        }
        if depth <= 0 && matches!(c, ')' | ']') {
            flat.push(' ');
        }
    }
    let plain = |w: &str| -> String { w.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect() };
    let makers: Vec<String> = maker.split([' ', '-']).map(plain).collect();
    let mut v: Vec<String> = Vec::new();
    // (GT2 writes the year against the name: `Celica'84`)
    for w in flat.replace(['\'', '`', '\u{2019}'], " '").split_whitespace() {
        let year = w.starts_with('\'') && w.len() == 3 && w[1..].bytes().all(|b| b.is_ascii_digit());
        let p = plain(w);
        if year || p.is_empty() || (v.is_empty() && (makers.contains(&p) || p == plain(maker))) {
            continue;
        }
        v.push(p);
    }
    if let Some(w) = v.first_mut()
        && let Some((_, to)) = SAME.iter().find(|(from, _)| from == w)
    {
        *w = to.to_string();
    }
    v
}

#[cfg(test)]
mod tests;
