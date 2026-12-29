//! Every GT Mode event's field against its rules.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use career::param_text;
use career::entry::Progress;
use game::mixed::data::{Pool, PoolCar, Profile};
use game::mixed::pick::Wants;
use game::mixed::{Rival, draw};
use ovol::models::records::event::Event;
use ovol::models::records::gt2_classic::EventSource;
use ovol::models::records::value::Value;

use crate::{Ctx, Res};

/// A GT Mode event with opponents: its content record and GT2's.
pub struct Race {
    pub event: Event,
    pub native: String,
    pub name: String,
}

/// The events the game's halls offer whose races have opponents (one line for a championship: its field is drawn
/// once). `rallies`: those a developer's ghost is driven in are left out and counted.
pub fn races(c: &Ctx) -> (Vec<Race>, usize) {
    let book = game::events::book::Book::read(&c.roots);
    let (mut v, mut rallies) = (Vec::new(), 0);
    for e in &book.events {
        let Some(native) = param_text(&e.params, "native_id").and_then(game::race::EventCode::new) else { continue };
        let first = native.round(u8::from(e.races.len() > 1)).to_string();
        let Some(ev) = c.data.event(EventSource::GtMode, &first) else { continue };
        if ev.licence.is_some() || ev.cars.len() < 2 {
            continue;
        }
        if ev.rules.rally != 0 {
            rallies += 1;
            continue;
        }
        v.push(Race { name: book.event_name(e), event: e.clone(), native: first });
    }
    (v, rallies)
}

/// Everything won and held.
struct Done;
impl Progress for Done {
    fn best_place(&self, _: &str) -> Option<u32> {
        Some(1)
    }
    fn holds(&self, _: &str) -> bool {
        true
    }
}

/// Whether the career's own entry check (the player's car's) lets the car in; a listed model stands for its maker.
fn enters(e: &Event, p: &PoolCar, raced: &game::mixed::entry::Raced, pool: &Pool) -> Res<()> {
    let listed = match career::param(&e.rules, "cars") {
        Some(Value::List(l)) => l
            .iter()
            .filter_map(|v| if let Value::Text(t) = v { Some(t.as_str()) } else { None })
            .find(|t| pool.makers.get(*t) == Some(&p.maker)),
        _ => None,
    };
    let car = career::entry::Entrant {
        car: listed.unwrap_or(&p.id),
        drivetrain: p.layout.map_or("", menu::garage::layout_word),
        power: raced.hp(),
        turbo: raced.turbo,
        racing_modification: p.race() == Some(true),
        tuning_parts: false,
        tires: &[],
        // (GT2's events ask for nothing else)
        ..Default::default()
    };
    career::entry::may_enter(e, &[], Some(&car), &Done).map_err(|r| format!("{}: {}: {r:?}", e.id, p.id))
}

#[derive(Default)]
struct Row {
    fit: usize,
    /// Drawn from the pool, GT2's own pick.
    got: [usize; 2],
    /// By title.
    titles: BTreeMap<String, usize>,
    /// The pace windows' use: how far each car was from its place, summed.
    apart: f64,
    worst: f64,
    wrong: Vec<String>,
    theme: String,
}

pub fn write(c: &Ctx, out: &Path, seeds: u32) -> Res<()> {
    let pool = Pool::read(&c.roots);
    let (races, rallies) = races(c);
    let mut t = String::from(
        "event\tname\trules\ttheme\tprofile\tcars_that_may\tfrom_pool\tgt2s_own\tgt1\tgt2\tgt3\tgt4\tmean_apart\tworst_apart\n",
    );
    let work: Vec<(&Race, Profile)> = races.iter().flat_map(|r| Profile::ALL.map(|p| (r, p))).collect();
    let rows = c.each(&work, |m, (r, profile)| -> Res<Row> {
        let mut row = Row::default();
        let want = Wants::of(&r.event, &pool)?.of_listed(&c.data, &r.native, &pool);
        row.theme = want.theme.join(" ");
        for p in &pool.cars {
            row.fit += usize::from(
                want.admits(p) && p.pace[*profile as usize].is_some() && m.raced(p).is_some_and(|x| want.admits_raced(&x)),
            );
        }
        for seed in 1..=seeds {
            let d = draw(m, &c.data, &pool, &r.event, &r.native, seed, *profile)?;
            let picks = game::mixed::listed_picks(&c.data, &r.native, seed)?;
            if d.field.len() != picks.len() {
                row.wrong.push(format!("{}: {} cars for {} places", r.event.id, d.field.len(), picks.len()));
            }
            let mut ids = Vec::new();
            for (f, pick) in d.field.iter().zip(&picks) {
                let Rival::Car { id, .. } = f else {
                    row.got[1] += 1;
                    continue;
                };
                row.got[0] += 1;
                let p = pool.cars.iter().find(|p| p.id == *id).ok_or("a car not of the pool")?;
                let raced = m.raced(p).ok_or("a car that cannot race")?;
                let theme = pool.themes.of_event(r.event.group.as_deref().unwrap_or(""));
                if !theme.is_empty() && !pool.themes.of_car(id).iter().any(|t| theme.contains(t)) {
                    row.wrong.push(format!("{}: {id} is not of its theme {}", r.event.id, theme.join(" ")));
                }
                row.wrong.extend(enters(&r.event, p, &raced, &pool).err());
                if ids.contains(id) {
                    row.wrong.push(format!("{}: {id} twice", r.event.id));
                }
                ids.push(id.clone());
                *row.titles.entry(p.title.clone()).or_default() += 1;
                let (a, b) = (p.pace[*profile as usize], pool.figures.listed(EventSource::GtMode, *pick, *profile));
                let far = a.zip(b).map_or(0.0, |(a, b)| a.apart(&b));
                row.apart += far;
                row.worst = row.worst.max(far);
            }
        }
        Ok(row)
    })?;
    let mut sum = [[0usize; 2]; 2];
    let mut full = [0usize; 2];
    let mut wrong = 0;
    for ((r, p), row) in work.iter().zip(rows) {
        let row = match row {
            Ok(x) => x,
            Err(e) => {
                println!("{} {}: GT2's own field: {e}", r.event.id, p.name());
                continue;
            }
        };
        for w in &row.wrong {
            println!("WRONG {w}");
        }
        wrong += row.wrong.len();
        let k = *p as usize;
        sum[k][0] += row.got[0];
        sum[k][1] += row.got[1];
        full[k] += usize::from(row.got[1] == 0);
        let rules: Vec<String> = r
            .event
            .rules
            .iter()
            .filter(|p| p.name != "power_unit" && p.name != "requires_place")
            .map(|p| match &p.value {
                Value::List(l) => format!("{} models", l.len()),
                v => format!("{} {v:?}", p.name),
            })
            .collect();
        let n = |t: &str| row.titles.get(t).copied().unwrap_or(0);
        let _ = writeln!(
            t,
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:.4}\t{:.4}",
            r.event.id,
            r.name,
            rules.join(", "),
            row.theme,
            p.name(),
            row.fit,
            row.got[0],
            row.got[1],
            n("gt1"),
            n("gt2"),
            n("gt3"),
            n("gt4"),
            row.apart / row.got[0].max(1) as f64,
            row.worst,
        );
    }
    std::fs::write(out, t).map_err(|e| format!("{}: {e}", out.display()))?;
    for title in ["gt1", "gt2", "gt3", "gt4"] {
        let of = || pool.cars.iter().filter(|p| p.title == title);
        let line = |p: &PoolCar| pool.figures.cars.get(&p.id);
        println!(
            "{title}: {} cars in the pool; kind derived {}, unset {}; year derived {}, unset {}; cannot race {}; pace estimated {}",
            of().count(),
            of().filter(|p| line(p).is_some_and(|l| l.kind.is_some())).count(),
            of().filter(|p| p.kind.is_none()).count(),
            of().filter(|p| line(p).is_some_and(|l| l.year.is_some())).count(),
            of().filter(|p| p.year.is_none()).count(),
            of().filter(|p| p.pace == [None; 2]).count(),
            of().filter(|p| p.estimated).count(),
        );
    }
    println!("{} events with opponents, {rallies} ghost rallies left alone, {seeds} seeds", races.len());
    for p in Profile::ALL {
        let k = p as usize;
        println!("{}: {} places from the pool, {} GT2's own; {} events all from the pool", p.name(), sum[k][0], sum[k][1], full[k]);
    }
    println!("{wrong} wrong");
    if wrong > 0 { Err(format!("{wrong} wrong")) } else { Ok(()) }
}
