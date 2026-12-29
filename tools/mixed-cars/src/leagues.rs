//! The leagues' own events: the cars that may enter each, its fields on both physics against its
//! rules, with every title and with one, two or all of the others than GT2 left out, and every round driven to the finish by the AI.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use career::entry::power_limit;
use career::{param, param_int, param_text};
use game::events::book::Book;
use game::events::programs::{self, OwnEvent, Programs};
use game::events::title;
use game::mixed::data::{Pool, PoolCar, Profile};
use game::mixed::entry::{Maker, Raced};
use game::mixed::{Rival, title as fields};
use game::race::{DriveRequest, EventCode, RaceMode};
use ovol::models::records::event::Event;
use ovol::models::records::value::Value;

use crate::titles::{Driven, controls, drive, on_dirt_tires};
use crate::{Ctx, Res};

/// The words of a list rule.
fn words<'a>(e: &'a Event, rule: &str) -> Vec<&'a str> {
    let Some(Value::List(l)) = param(&e.rules, rule) else { return Vec::new() };
    l.iter().filter_map(|v| if let Value::Text(t) = v { Some(t.as_str()) } else { None }).collect()
}

/// The rule of `e` that car `c`, as it races, breaks (None: it may enter). Read from the event again and not from what
/// the draw asks for, so that it checks the draw.
pub(crate) fn breaks(e: &Event, c: &PoolCar, r: &Raced) -> Option<&'static str> {
    let int = |n| param_int(&e.rules, n);
    let text = |n| param_text(&e.rules, n);
    let year = |ok: &dyn Fn(i64) -> bool| c.year.is_some_and(|y| ok(y.into()));
    let tag = |t: &str| c.tags.iter().any(|x| x == t);
    let (tags, not, countries) = (words(e, "tags"), words(e, "not_tags"), words(e, "countries"));
    let checks = [
        ("kind", text("car_kind").is_none_or(|k| c.race() == Some(k == "race"))),
        ("drivetrain", text("drivetrain").is_none_or(|d| c.layout.is_some_and(|l| menu::garage::layout_word(l) == d))),
        ("aspiration", text("aspiration").is_none_or(|a| r.turbo == (a == "turbo"))),
        ("power", power_limit(e, "power_max").is_ok_and(|l| l.is_none_or(|p| r.hp() <= p))),
        ("weight", int("weight_max_kg").is_none_or(|w| i64::from(r.kg) <= w)),
        ("year", int("year_min").is_none_or(|y| year(&|of| of >= y)) && int("year_max").is_none_or(|y| year(&|of| of <= y))),
        ("country", countries.is_empty() || countries.iter().any(|w| tag(&format!("country={}", w.to_lowercase())))),
        ("tags", tags.is_empty() || tags.iter().any(|t| tag(t))),
        ("not_tags", !not.iter().any(|t| tag(t))),
        // (the rallies without a `car_kind` are for road and rally cars, whatever the tags say)
        ("circuit race car", not.is_empty() || text("car_kind").is_some() || c.race() != Some(true) || tag("rally")),
    ];
    checks.into_iter().find(|x| !x.1).map(|x| x.0)
}

/// The value a share `q` of the way through `v`.
fn at<T: Copy + PartialOrd>(v: &mut [T], q: f64) -> Option<T> {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    v.get((v.len().saturating_sub(1) as f64 * q).round() as usize).copied()
}

fn number(v: Option<f64>) -> String {
    v.map_or("-".into(), |x| format!("{x:.1}"))
}

/// One event's fields on `roots`: a line of the table, and what is wrong.
fn fields_of(m: &mut Maker<'_>, roots: &[PathBuf], pool: &Pool, e: &Event, p: Profile, seeds: u32) -> (String, Vec<String>) {
    let tires = title::tires(e);
    let pace = |c: &PoolCar| c.pace[p as usize].map(|x| x.lap_s());
    let mut may: Vec<(f64, &PoolCar)> = Vec::new();
    for c in &pool.cars {
        if let (Some(s), Some(r)) = (pace(c), m.raced_on(c, tires)) {
            may.extend(breaks(e, c, &r).is_none().then_some((s, c)));
        }
    }
    let [from, to] = ovol::models::records::league::PACE.map(|n| param_int(&e.params, n).unwrap_or(0) as f64 / 1000.0);
    let band: Vec<_> = may.iter().filter(|x| (from..=to).contains(&x.0)).collect();
    let names: BTreeSet<_> = band.iter().map(|x| (&x.1.maker, &x.1.model)).collect();
    let (mut laps, mut power, mut wrong) = (Vec::new(), Vec::new(), Vec::new());
    let (mut twice, mut outside, mut drawn) = (0, 0, BTreeSet::new());
    let count = e.races.first().map_or(0, |r| usize::from(title::cars(r)) - 1);
    for seed in 1..=seeds {
        let d = match fields::draw_on(m, roots, pool, e, count, seed, p, true) {
            Ok(d) => d.field,
            Err(x) => {
                wrong.push(x);
                break;
            }
        };
        if d.len() != count {
            wrong.push(format!("seed {seed}: {} cars for {count} places", d.len()));
        }
        let mut field = BTreeSet::new();
        for f in &d {
            let Rival::Car { id, .. } = f else { continue };
            let Some(c) = pool.cars.iter().find(|c| c.id == *id) else { continue };
            let (Some(s), Some(r)) = (pace(c), m.raced_on(c, tires)) else {
                wrong.push(format!("seed {seed}: {id} cannot race"));
                continue;
            };
            if let Some(rule) = breaks(e, c, &r) {
                wrong.push(format!("seed {seed}: {id} {} breaks the rule {rule}", c.name));
            }
            twice += usize::from(!field.insert(id.clone()));
            outside += usize::from(!(from..=to).contains(&s));
            drawn.insert((c.maker.clone(), c.model.clone()));
            laps.push(s);
            power.push(r.hp() as f64);
        }
    }
    let line = format!(
        "{}\t{}\t{}\t{}\t{}\t{from:.0}\t{to:.0}\t{}\t{}\t{}\t{}\t{}\t{}\t{twice}\t{outside}",
        e.id,
        p.name(),
        may.len(),
        band.len(),
        names.len(),
        number(at(&mut laps, 0.0)),
        number(at(&mut laps, 0.5)),
        number(at(&mut laps, 1.0)),
        number(at(&mut power, 0.5)),
        number(at(&mut power, 1.0)),
        drawn.len(),
    );
    (line, wrong)
}

/// The cars that may enter event `e`, the nearest to the middle of its band first, `most` of them.
pub(crate) fn by_pace<'a>(m: &mut Maker<'_>, pool: &'a Pool, e: &Event, p: Profile, most: usize) -> Vec<&'a PoolCar> {
    let pace = ovol::models::records::league::PACE;
    let mid: f64 = pace.iter().filter_map(|n| param_int(&e.params, n)).sum::<i64>() as f64 / 2000.0;
    let mut v: Vec<(f64, &PoolCar)> =
        pool.cars.iter().filter_map(|c| Some(((c.pace[p as usize]?.lap_s() - mid).abs(), c))).collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    let tires = title::tires(e);
    // (what its record says first: building a car for its power takes a while)
    let want = game::mixed::pick::Wants::of_title(e, pool).ok();
    v.into_iter().map(|x| x.1).filter(|c| want.as_ref().is_none_or(|w| w.admits(c))).filter(|c| m.raced_on(c, tires).is_some_and(|r| breaks(e, c, &r).is_none())).take(most).collect()
}

/// Whether `e` is driven on the physics of `p`: the Professional, Master and Endurance Leagues on their own only, the others on both.
fn on(e: &Event, p: Profile) -> bool {
    p == Profile::Modern || !["-pro-", "-master-", "-end-"].iter().any(|l| e.id.contains(l))
}

/// `OUT`: the fields' table. `OUT.races` (with `drive_seeds` over 0): every round driven by the AI with so many fields.
/// Only events with `word` in their id.
pub fn write(c: &Ctx, out: &Path, seeds: u32, drive_seeds: u32, word: &str) -> Res<()> {
    let programs = Programs::default();
    let mut t = String::from(
        "without\tevent\tprofile\tmay_enter\tin_band\tnames_in_band\tfrom\tto\tlap_min\tlap_mid\tlap_max\t\
         hp_mid\thp_max\tnames_drawn\ttwice\toutside_band\n",
    );
    let mut bad = 0;
    for without in ["-", "gt1", "gt3", "gt4", "gt1 gt3", "gt1 gt4", "gt3 gt4", "gt1 gt3 gt4"] {
        let roots: Vec<PathBuf> = c.roots.iter().filter(|r| !without.split(' ').any(|g| r.ends_with(g))).cloned().collect();
        let (book, pool) = (Book::with(&roots, &programs), Pool::read(&roots));
        let mut own: Vec<&Event> = book.events.iter().filter(|e| programs::is_own(&e.id) && e.id.contains(word)).collect();
        // (an event for cars with a tag none of which is installed has no field: its row says so and nobody enters it)
        own.retain(|e| {
            let none = param(&e.params, programs::NO_CARS).is_some();
            if none {
                println!("without {without}: {}: no car for it is installed, it cannot be entered", e.id);
            }
            !none
        });
        let work: Vec<(&Event, Profile)> = own.iter().flat_map(|e| Profile::ALL.map(|p| (*e, p))).collect();
        let rows = c.each(&work, |_, (e, p)| -> Res<(String, Vec<String>)> {
            // (a maker of its own: these roots are not the run's)
            let m = &mut Maker::new(&roots, &c.gt2, &c.data)?;
            Ok(fields_of(m, &roots, &pool, e, *p, seeds))
        })?;
        for ((e, p), r) in work.iter().zip(rows) {
            let (line, wrong) = r?;
            let _ = writeln!(t, "{without}\t{line}");
            let drawn = line.split('\t').nth(12).and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
            let places = e.races.first().map_or(0, |r| usize::from(title::cars(r)) - 1);
            if on(e, *p) && drawn <= places && seeds > 1 {
                println!("without {without}: {} {}: always the same field ({drawn} cars for {places} places)", e.id, p.name());
            }
            for w in wrong {
                println!("WRONG without {without}: {} {}: {w}", e.id, p.name());
                bad += 1;
            }
        }
    }
    std::fs::write(out, t).map_err(|e| format!("{}: {e}", out.display()))?;
    println!("the fields: {seeds} seeds, both physics; {bad} wrong");
    if drive_seeds == 0 {
        return Ok(());
    }

    let (book, pool) = (Book::with(&c.roots, &programs), Pool::read(&c.roots));
    let own = book.events.iter().filter(|e| programs::is_own(&e.id) && e.id.contains(word));
    let rounds = own.flat_map(|e| (1..=e.races.len() as u8).map(move |r| (e, if e.races.len() > 1 { r } else { 0 })));
    let work: Vec<(&Event, u8, Profile, u32)> =
        rounds.flat_map(|(e, r)| (1..=drive_seeds).flat_map(move |s| Profile::ALL.map(|p| (e, r, p, s)))).filter(|x| on(x.0, x.2)).collect();
    let rows = c.each(&work, |m, (e, round, p, seed)| -> Res<(String, Driven)> {
        let race = title::race_of(e, *round)?;
        let count = usize::from(title::cars(race)) - 1;
        let may = by_pace(m, &pool, e, *p, *seed as usize);
        // (a small field is always the same cars, and they drive the same race: another car for the player each time)
        let car = may.get((*seed as usize - 1) % may.len().max(1)).ok_or("no car may enter it")?;
        let field = fields::draw_on_for(m, &c.roots, &pool, e, count, *seed, *p, true, Some(&car.id))?.field;
        let req = DriveRequest {
            course: race.course.clone(),
            car: Some(car.id.clone()),
            mode: RaceMode::Event { code: EventCode::new(&e.id).ok_or("no code")?, seed: *seed, round: *round },
            field: Some(field.clone()),
            own_event: Some(OwnEvent::new((*e).clone())),
            ..if title::loose(e) { on_dirt_tires(c, &car.id)? } else { DriveRequest::default() }
        };
        let mut s = c.race(&req, &controls(*p, true))?;
        let d = drive(&mut s, 90);
        let times: Vec<String> =
            d.times.iter().map(|t| t.map_or("-".into(), |t| format!("{:.1}", f64::from(t) / 1000.0))).collect();
        let place = s.place(0).unwrap_or(0);
        let row = format!(
            "{}\t{round}\t{}\t{}\t{}\t{}\t{place}\t{}\t{}\t{}",
            e.id,
            p.name(),
            race.course.as_deref().unwrap_or("-"),
            s.laps,
            car.name,
            times.join(" "),
            game::mixed::words(&field),
            d.counts()
        );
        Ok((row, d))
    })?;
    let mut t = String::from(
        "event\tround\tprofile\tcourse\tlaps\tcar\tplace\ttimes_s_players_first\tcars\tstood\tput_back\thit_after\ttoo_fast\n",
    );
    let (mut ran, mut there, mut of) = (0, 0, 0);
    for ((e, round, p, _), r) in work.iter().zip(rows) {
        match r {
            Ok((row, d)) => {
                let _ = writeln!(t, "{row}");
                let n = d.times.iter().skip(1).flatten().count();
                (ran, there, of) = (ran + 1, there + n, of + d.times.len() - 1);
                if n + 1 < d.times.len() {
                    let on = title::race_of(e, *round).ok().and_then(|r| r.course.as_deref()).unwrap_or("-");
                    println!("{} {round} {on} {}: {n} of {} opponents finished", e.id, p.name(), d.times.len() - 1);
                }
            }
            Err(x) => {
                println!("WRONG {} {round} {}: {x}", e.id, p.name());
                bad += 1;
            }
        }
    }
    let races = out.with_extension("races.tsv");
    std::fs::write(&races, t).map_err(|e| format!("{}: {e}", races.display()))?;
    println!("{ran} races driven, {there} of {of} opponents finished");
    if bad > 0 { Err(format!("{bad} wrong")) } else { Ok(()) }
}
