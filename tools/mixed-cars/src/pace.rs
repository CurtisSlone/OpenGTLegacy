//! The figures file: every car's time alone, the estimate fitted to them, and the derived tags.

use std::collections::{BTreeSet, HashMap};
use std::fmt::Write as _;
use std::path::Path;

use engine_core::units::hp;
use game::mixed::data::{Figures, Pool, PoolCar, Profile};
use ovol::io::Ovol;
use ovol::models::container::{key::Key, kind::Kind};
use ovol::models::records::car::{Car, CarKind};
use ovol::models::records::gt2_classic::EventSource;
use ovol::models::records::tuning::Offered;
use race::field::Pick;
use profile_classic::load::{self, EntryCar, RaceBuild, RaceOptions};
use profile_classic::resources::DriverKind;

use crate::{Ctx, Res, VERSION, choice, run, run_on};

/// The reference courses: a fast one and a slow one.
pub const COURSES: [&str; 2] = ["highway", "laguna"];
const LAPS: u8 = 2;
/// A car this slow is no opponent.
const MINUTES: u32 = 12;

/// `[profile][course]`, ms.
pub type Times = [[Option<u32>; 2]; 2];

pub struct Bench {
    courses: Vec<course::Course>,
    build: RaceBuild,
}

impl Bench {
    pub fn new(c: &Ctx, courses: &[String; 2]) -> Res<Bench> {
        let read = |s: &String| load::read_course(&c.gt2, s).map_err(|e| format!("{s}: {}", e.0));
        let cs = courses.iter().map(read).collect::<Res<Vec<_>>>()?;
        // (an event GT2 runs with its usual AI: full grip, full throttle)
        let maker = c.maker()?;
        let (any, _) = maker.build("gt2-nr33n", 0, RaceOptions::default())?;
        let (mut build, _) =
            c.data.event_race("SND0001", any.entry, 1, RaceOptions::default()).map_err(|e| e.0)?;
        build.rules.laps = LAPS;
        Ok(Bench { courses: cs, build })
    }

    /// Car `e` alone on `physics` with a race's tires: ms on each reference course.
    pub fn on(&self, c: &Ctx, e: &EntryCar, physics: &physics::PhysicsChoice) -> [Option<u32>; 2] {
        let mut b = self.build.clone();
        b.entries = vec![EntryCar { grid: Some(0), driver: DriverKind::Ai, ..e.clone() }];
        [0, 1].map(|k| run_on(&c.data, &self.courses[k], &b, physics, 0, MINUTES, true).ok()?.first().copied().flatten())
    }

    pub fn times(&self, c: &Ctx, e: &EntryCar) -> Times {
        let mut b = self.build.clone();
        b.entries = vec![EntryCar { grid: Some(0), driver: DriverKind::Ai, ..e.clone() }];
        Profile::ALL.map(|p| {
            [0, 1].map(|k| match run(&c.data, &self.courses[k], &b, &choice(p), 0, MINUTES) {
                Ok(t) => t.first().copied().flatten(),
                Err(_) => None,
            })
        })
    }
}

/// A car's derived tags and how (for the counts).
fn tags(rec: &Car, year_by_code: &HashMap<String, u16>) -> (Option<CarKind>, Option<u16>) {
    let d = &rec.description;
    // what the title sells for the car: a road car gets engine and weight work, a race car tires and driving aids
    let sold: BTreeSet<&str> = rec.tuning.iter().flat_map(|t| &t.parts).filter(|p| p.offered == Offered::Sold).map(|p| p.kind.as_str()).collect();
    let name = catalog::cars::name_of(&d.names).unwrap_or("").to_string();
    // (a car named as a racer is one whatever is sold for it)
    let racer = ["(Racer)", "Race Car", "(D1GP)"].iter().any(|w| name.contains(w));
    let kind = match (d.kind, sold.is_empty()) {
        (Some(_), _) => None,
        _ if racer => Some(CarKind::Race),
        (None, true) => None,
        _ if sold.contains("weight_reduction") && sold.contains("muffler") => Some(CarKind::Road),
        _ if sold.iter().all(|k| matches!(*k, "asc" | "tcs" | "tires")) => Some(CarKind::Race),
        _ => None,
    };
    let code = rec.facts.as_ref().and_then(|f| f.code.as_ref());
    let year = d.year.map_or_else(
        || code.and_then(|c| year_by_code.get(c)).copied().or_else(|| year_in(&name)),
        |_| None,
    );
    (kind, year)
}

/// The year a name ends a word with: `'95`, `` `95 `` or `1995`.
fn year_in(name: &str) -> Option<u16> {
    let b: Vec<char> = name.chars().collect();
    (0..b.len()).find_map(|k| {
        let digits = |from: usize, n: usize| -> Option<u16> {
            let t: String = b.get(from..from + n)?.iter().collect();
            (t.bytes().all(|c| c.is_ascii_digit()) && b.get(from + n).is_none_or(|c| !c.is_alphanumeric())).then(|| t.parse().ok())?
        };
        match b[k] {
            '\'' | '`' => digits(k + 1, 2).map(|y| if y < 30 { 2000 + y } else { 1900 + y }),
            _ if k == 0 || !b[k - 1].is_alphanumeric() => digits(k, 4).filter(|y| (1900..2030).contains(y)),
            _ => None,
        }
    })
}

fn record(c: &PoolCar) -> Option<Car> {
    let key = Key { id: c.id.clone(), kind: Kind::Car.tag(), sub: 0 };
    Ovol::shared(&c.root).ok()?.read_record::<Car>(&key)?.ok()
}

/// Least squares of `y = a + b x`.
fn fit(p: &[(f64, f64)]) -> Option<(f64, f64, f64)> {
    let n = p.len() as f64;
    let (mx, my) = (p.iter().map(|q| q.0).sum::<f64>() / n, p.iter().map(|q| q.1).sum::<f64>() / n);
    let xx: f64 = p.iter().map(|q| (q.0 - mx).powi(2)).sum();
    if p.len() < 10 || xx <= 0.0 {
        return None;
    }
    let b = p.iter().map(|q| (q.0 - mx) * (q.1 - my)).sum::<f64>() / xx;
    let a = my - b * mx;
    let off = (p.iter().map(|q| (q.1 - a - b * q.0).powi(2)).sum::<f64>() / n).sqrt();
    Some((a, b, off))
}

/// `paceof OUT.tsv CARS`: the times of CARS (with commas) as [`write`] has them, to put in their lines of the file by hand.
pub fn of(c: &Ctx, out: &Path, courses: &[String; 2], cars: &str) -> Res<()> {
    let bench = Bench::new(c, courses)?;
    let ids: Vec<&str> = cars.split(',').collect();
    let rows = c.each(&ids, |m, id| m.build(id, 0, RaceOptions::default()).map(|(b, _)| bench.times(c, &b.entry)))?;
    let mut f = String::new();
    for (id, t) in ids.iter().zip(rows) {
        let t = t.map_err(|e| format!("{id}: {e}"))?;
        let t: Vec<String> = t.iter().flatten().map(|x| x.map_or("x".into(), |n| n.to_string())).collect();
        let _ = writeln!(f, "car\t{id}\t{}", t.join("\t"));
    }
    std::fs::write(out, f).map_err(|e| format!("{}: {e}", out.display()))
}

pub fn write(c: &Ctx, out: &Path, courses: &[String; 2]) -> Res<()> {
    let t0 = std::time::Instant::now();
    let bench = Bench::new(c, courses)?;
    // every installed car that is offered, whatever an older file says
    let pool = Pool::with(&c.roots, Figures::default());
    let years: HashMap<String, u16> = pool
        .cars
        .iter()
        .filter_map(|p| Some((p.id.strip_prefix("gt2-")?.to_string(), p.year?)))
        .collect();
    let cars = c.each(&pool.cars, |m, p| {
        let built = m.build(&p.id, 0, RaceOptions::default());
        let t = built.as_ref().ok().map(|(b, _)| bench.times(c, &b.entry));
        let tag = record(p).map(|r| tags(&r, &years)).unwrap_or_default();
        (built.map(|(b, _)| b.raced), t, tag)
    })?;
    eprintln!("{} cars in {:.0} s", cars.len(), t0.elapsed().as_secs_f64());

    // the opponents GT2's events and its Arcade's classes list, on their own set-ups
    let mut listed: BTreeSet<(bool, u16)> = BTreeSet::new();
    let arcade: BTreeSet<&str> =
        c.data.picks.iter().flat_map(|p| p.arcade_events.iter().flatten()).map(String::as_str).collect();
    for e in c.data.events.iter().filter(|e| e.licence.is_none() && e.rules.rally == 0 && e.cars.len() > 1) {
        let of_arcade = match e.source {
            EventSource::GtMode => false,
            EventSource::Arcade if arcade.contains(e.event_id.as_str()) => true,
            _ => continue,
        };
        listed.extend(e.cars.iter().take(16).map(|w| (of_arcade, w.entry as u16)).filter(|e| e.1 > 0));
    }
    let source = |arcade: bool| if arcade { EventSource::Arcade } else { EventSource::GtMode };
    let listed: Vec<(bool, u16)> = listed.into_iter().collect();
    let rivals = c.each(&listed, |_, &(arcade, entry)| {
        let src = source(arcade);
        let cat = c.data.catalog(src).ok()?;
        // (the body raced, as GT2's draw has it)
        let o = cat.opponents.get(usize::from(entry) - 1)?;
        let rm = profile_classic::field::record_parts(o).get(cardb::tune::PartKind::RacingModify);
        let part = c.data.parts_of(src).ok()?.racing_modify.get(usize::from(rm)).filter(|p| p.stage != 0);
        let body = part.map_or(o.car, |p| p.body_id as u32);
        let e = c.data.opponent_entry(src, &Pick { entry, car: o.car, body, color: 0 }, 0).ok()?;
        Some(bench.times(c, &e))
    })?;
    eprintln!("{} of GT2's opponents, {:.0} s in all", listed.len(), t0.elapsed().as_secs_f64());

    let modern = choice(Profile::Modern).modern;
    let mut f = String::from("# Mixed fields' figures: the game's own measurements by content ID.\n");
    f.push_str("# Made by tools/mixed-cars (pace); do not edit.\n");
    let _ = writeln!(f, "version\t{}\ntool\tmixed-cars\t{VERSION}", game::mixed::data::VERSION);
    let _ = writeln!(f, "courses\t{}\t{}\t{LAPS}", courses[0], courses[1]);
    let _ = writeln!(f, "profile\tmodern\tdefaults {}\trate {}", modern.generation, modern.rate);
    for p in Profile::ALL {
        for (race, word) in [(false, "road"), (true, "race")] {
            let mut line = format!("fit\t{}\t{word}", p.name());
            for (k, course) in courses.iter().enumerate() {
                let pts: Vec<(f64, f64)> = pool
                    .cars
                    .iter()
                    .zip(&cars)
                    .filter(|(p, (_, _, tag))| p.kind.or(tag.0).is_some_and(|k| (k != CarKind::Road) == race))
                    .filter_map(|(_, (raced, t, _))| {
                        let r = raced.as_ref().ok()?;
                        let ms = t.as_ref()?[p as usize][k]?;
                        Some(((hp(r.power_w) * 1000.0 / f64::from(r.kg)).ln(), f64::from(ms).ln()))
                    })
                    .collect();
                let (a, b, off) = fit(&pts).ok_or("too few cars for the estimate")?;
                eprintln!("estimate {} {word} {}: {} cars, off by {:.1}%", p.name(), course, pts.len(), off * 100.0);
                let _ = write!(line, "\t{a:.5}\t{b:.5}");
            }
            let _ = writeln!(f, "{line}");
        }
    }
    let times = |t: &Times| {
        t.iter().flatten().map(|x| x.map_or("x".to_string(), |n| n.to_string())).collect::<Vec<_>>().join("\t")
    };
    let (mut kinds, mut ys, mut out_of, mut refused) = ([0; 2], 0, 0, 0);
    let mut unset = [0; 2];
    for (p, (raced, t, tag)) in pool.cars.iter().zip(&cars) {
        // (a car that cannot be built for a race is never an opponent: no times)
        let t = &t.unwrap_or_else(|| {
            refused += 1;
            eprintln!("cannot race: {}", raced.as_ref().err().map_or(p.id.as_str(), String::as_str));
            Times::default()
        });
        let refuse = raced.is_err();
        out_of += usize::from(!refuse && t.iter().flatten().any(Option::is_none));
        let _ = write!(f, "car\t{}\t{}", p.id, times(t));
        if refuse {
            f.push('\n');
            continue;
        }
        if let Some(k) = tag.0 {
            let race = k != CarKind::Road;
            kinds[usize::from(race)] += 1;
            f.push_str(if race { "\tkind=race" } else { "\tkind=road" });
        }
        if let Some(y) = tag.1 {
            ys += 1;
            let _ = write!(f, "\tyear={y}");
        }
        f.push('\n');
        unset[0] += usize::from(p.kind.or(tag.0).is_none());
        unset[1] += usize::from(p.year.or(tag.1).is_none());
    }
    for ((arcade, e), t) in listed.iter().zip(&rivals) {
        let word = if *arcade { "arcade" } else { "listed" };
        let Some(t) = t else {
            eprintln!("no figures: opponent {word} {e}");
            continue;
        };
        let _ = writeln!(f, "{word}\t{e}\t{}", times(t));
    }
    eprintln!(
        "tags derived: {} road, {} race, {ys} years; still unset: {} kinds, {} years; {out_of} cars did not finish somewhere, \
         {refused} cannot race",
        kinds[0], kinds[1], unset[0], unset[1]
    );
    Figures::parse(&f)?;
    std::fs::write(out, f).map_err(|e| format!("{}: {e}", out.display()))
}

#[cfg(test)]
mod tests;
