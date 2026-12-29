//! The other titles' events: every one the game offers built as the game builds it, and a
//! sample of them driven to the finish by the game's AI, the player's car too.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use career::param;
use game::events::book::{Book, Facts};
use game::events::title;
use game::garage::shop::{Buy, DIRT, Shop};
use game::garage::{Came, Garage, OwnedCar};
use game::mixed::data::{Pool, PoolCar, Profile};
use game::mixed::{Rival, title as fields};
use game::pad::Controls;
use game::race::{DriveRequest, EventCode, RaceMode, RaceSession};
use ovol::models::records::event::{Event, EventKind, Race};
use ovol::models::records::value::Value;
use physics::PhysicsModel;
use cardb::shop::Item;

use crate::{Ctx, Res, choice};

/// The other titles' events a hall would list: the licenses and the coffee breaks are not.
fn listed(book: &Book) -> Vec<&Event> {
    let hall = |e: &&Event| {
        use EventKind::*;
        title::is_title(&e.id) && matches!(e.kind, Race | Series | Endurance | Rally | Challenge)
    };
    book.events.iter().filter(hall).collect()
}

/// The car an event is entered with here: of the cars its rule lists, else of its opponents, the one of middle pace.
pub fn entry<'a>(e: &Event, pool: &'a Pool, p: Profile) -> Option<&'a PoolCar> {
    let rule: Vec<&str> = match param(&e.rules, "cars") {
        Some(Value::List(l)) => l.iter().filter_map(|v| if let Value::Text(t) = v { Some(t.as_str()) } else { None }).collect(),
        _ => Vec::new(),
    };
    let of = |ids: Vec<&str>| {
        let mut v: Vec<(f64, &PoolCar)> = pool
            .cars
            .iter()
            .filter(|c| ids.contains(&c.id.as_str()))
            .filter_map(|c| c.pace[p as usize].map(|t| (t.0[0], c)))
            .collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        v.get(v.len() / 2).map(|x| x.1)
    };
    of(rule).or_else(|| of(fields::named(e)))
}

pub(crate) fn controls(p: Profile, mixed: bool) -> Controls {
    Controls { physics: choice(p), mixed_fields: mixed, ..Controls::default() }
}

/// Car `id` from the garage on the dirt tires GT Auto sells it, as a rally's request has it.
pub(crate) fn on_dirt_tires(c: &Ctx, id: &str) -> Res<DriveRequest> {
    let shop = Shop::open(&c.roots)?.rally_tires(true);
    let mut g = Garage::test(&[id]);
    let item = Item::of("tires", DIRT).ok_or("no dirt tires")?;
    // (bought as a player buys them: the shop has to offer them)
    if !g.cars[0].owns(item) {
        g.progress.credits = 1_000_000;
        g.buy_part(&shop, 0, item, Buy::Only, 1).map_err(|e| format!("{id}: {e}"))?;
    }
    g.cars[0] = shop.for_race(&g.cars[0], true).map_err(|e| format!("{id}: {e}"))?;
    g.drive_request("-")
}

fn built(c: &Ctx, e: &Event, round: u8, car: &str, field: Vec<Rival>, p: Profile) -> Res<RaceSession> {
    let code = EventCode::new(&e.id).ok_or("no code")?;
    let race = title::race_of(e, round)?;
    let req = DriveRequest {
        course: race.course.clone().or_else(|| race.courses.first().cloned()),
        car: Some(car.into()),
        mode: RaceMode::Event { code, seed: 1, round },
        field: Some(field),
        ..if title::loose(e) { on_dirt_tires(c, car)? } else { DriveRequest::default() }
    };
    // (the request's words are what a recording holds)
    let words = req.words();
    let again = DriveRequest::parse(&words.split(' ').collect::<Vec<_>>())?;
    if again != req {
        return Err(format!("its words read back differently: {words}"));
    }
    c.race(&req, &controls(p, true))
}

/// Every offered event: its fields on `seeds` seeds with the option on and off, and every round's race built on both
/// physics.
pub fn write(c: &Ctx, out: &Path, seeds: u32) -> Res<()> {
    let (book, pool) = (Book::read(&c.roots), Pool::read(&c.roots));
    let all = listed(&book);
    let mut why: BTreeMap<(String, String), usize> = BTreeMap::new();
    for e in &all {
        let w = book.not_yet(e).unwrap_or_else(|| "offered".into());
        *why.entry((e.id[..3].to_string(), w)).or_default() += 1;
    }
    for ((t, w), n) in &why {
        println!("{t}: {n}: {w}");
    }
    let work: Vec<(&Event, Profile)> =
        all.iter().filter(|e| book.not_yet(e).is_none()).flat_map(|e| Profile::ALL.map(|p| (*e, p))).collect();
    let mut t = String::from("event\tname\tprofile\trounds\tlaps\tcars\tlike\tlisted\tfrom_pool\town\trepeats\tmean_apart\tworst_apart\twrong\n");
    let rows = c.each(&work, |m, (e, p)| -> (String, Vec<String>) {
        let mut wrong = Vec::new();
        let count = e.races.first().map_or(0, |r| usize::from(title::cars(r)) - 1);
        let named = fields::named(e);
        let (mut pooled, mut own, mut repeats, mut apart, mut worst) = (0, 0, 0, 0.0f64, 0.0f64);
        let mut first = None;
        for (seed, mixed) in (1..=seeds).flat_map(|s| [(s, true), (s, false)]) {
            let d = match fields::draw_on(m, &c.roots, &pool, e, count, seed, *p, mixed) {
                Ok(d) => d,
                Err(x) => {
                    wrong.push(x);
                    break;
                }
            };
            let ids: Vec<&str> =
                d.field.iter().filter_map(|f| if let Rival::Car { id, .. } = f { Some(id.as_str()) } else { None }).collect();
            if ids.len() != count {
                wrong.push(format!("seed {seed}: {} cars for {count} places", ids.len()));
            }
            if mixed {
                let base = fields::draw_on(m, &c.roots, &pool, e, count, seed, *p, false).map(|d| d.field).unwrap_or_default();
                for (id, b) in ids.iter().zip(&base) {
                    let Rival::Car { id: b, .. } = b else { continue };
                    let pace = |id: &str| pool.cars.iter().find(|x| x.id == id).and_then(|x| x.pace[*p as usize]);
                    let far = pace(id).zip(pace(b)).map_or(0.0, |(a, b)| a.apart(&b));
                    apart += far;
                    worst = worst.max(far);
                    if id == b { own += 1 } else { pooled += 1 }
                }
            } else if ids.iter().any(|id| !named.contains(id)) {
                wrong.push(format!("seed {seed}: a car the event does not name"));
            }
            for (k, id) in ids.iter().enumerate() {
                repeats += usize::from(mixed && ids[..k].contains(id));
            }
            first.get_or_insert(d.field);
        }
        match (entry(e, &pool, *p), first) {
            (Some(car), Some(field)) => {
                let series = e.races.len() > 1;
                for round in 1..=e.races.len() as u8 {
                    let round = if series { round } else { 0 };
                    match built(c, e, round, &car.id, field.clone(), *p) {
                        Ok(s) => {
                            // (a race by the clock has no laps of its own)
                            let want = title::race_of(e, round).map_or(Some(0), |r| r.laps);
                            let laps = want.is_none_or(|n| u32::from(s.laps) == n) || s.laps == 1;
                            if s.field.len() != count + 1 || !laps {
                                wrong.push(format!("round {round}: {} cars, {} laps", s.field.len(), s.laps));
                            }
                        }
                        Err(x) => wrong.push(format!("round {round}: {x}")),
                    }
                }
            }
            (None, _) => wrong.push("no car to enter it with".into()),
            _ => {}
        }
        let laps: Vec<String> = e.races.iter().map(|r| r.laps.unwrap_or(0).to_string()).collect();
        let row = format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{pooled}\t{own}\t{repeats}\t{:.4}\t{worst:.4}\t{}",
            e.id,
            book.event_name(e),
            p.name(),
            e.races.len(),
            laps.join(","),
            count + 1,
            title::like(e),
            named.len(),
            apart / f64::from((pooled + own).max(1)),
            wrong.join("; ")
        );
        (row, wrong)
    })?;
    let mut bad = 0;
    for ((e, p), (row, wrong)) in work.iter().zip(rows) {
        let _ = writeln!(t, "{row}");
        for w in wrong {
            println!("WRONG {} {}: {w}", e.id, p.name());
            bad += 1;
        }
    }
    std::fs::write(out, t).map_err(|e| format!("{}: {e}", out.display()))?;
    println!("{} events offered, each on both physics, {seeds} seeds; {bad} wrong", work.len() / 2);
    Ok(())
}

/// The events driven: all of GT1's, the first 10 of GT3's and 20 of GT4's when they are taken evenly from those of at
/// most `LAPS` laps.
const LAPS: u32 = 12;

fn sample<'a>(book: &'a Book, only: Option<&str>) -> Vec<&'a Event> {
    let mut v = Vec::new();
    for (t, n) in [("gt1-", usize::MAX), ("gt3-", 10), ("gt4-", 20)] {
        let short = |e: &&Event| e.races.first().and_then(|r| r.laps).is_some_and(|l| l <= LAPS);
        let of: Vec<&Event> = listed(book)
            .into_iter()
            .filter(|e| e.id.starts_with(t) && book.not_yet(e).is_none())
            .filter(|e| t == "gt1-" || short(e))
            .filter(|e| only.is_none_or(|o| e.id.contains(o)))
            .collect();
        let n = n.min(of.len());
        v.extend((0..n).map(|k| of[k * of.len() / n]));
    }
    v
}

/// A race driven to its end by the AI.
#[derive(Default)]
pub(crate) struct Driven {
    /// The finish times, ms, the player's first (None: not finished a quarter of the winner's time after it, or in the
    /// time given).
    pub times: Vec<Option<u32>>,
    /// How often a car stood for [`STAND_S`], and how often one was put back on the road.
    pub stood: u32,
    pub back: u64,
    /// Those put back that another car ran into within [`AFTER_S`].
    pub hit: u32,
    /// How often an opponent came to a bend more than a tenth faster than its AI wants to take it.
    pub fast: u32,
}

impl Driven {
    /// The four counts with tabs between.
    pub fn counts(&self) -> String {
        format!("{}\t{}\t{}\t{}", self.stood, self.back, self.hit, self.fast)
    }
}

/// Under this a car stands, m/s; it counts after so many seconds, as in [`crate::stuck`].
const STAND_MPS: f64 = 1.5;
const STAND_S: f64 = 5.0;
const AFTER_S: f64 = 3.0;

/// Race `s` driven to the finish by the AI, the player's car too, for `minutes` of the race's clock at most.
pub(crate) fn drive(s: &mut RaceSession, minutes: u32) -> Driven {
    s.model.set_autopilot(true);
    let n = s.model.cars().len();
    let (mut stands, mut was) = (vec![None::<f64>; n], vec![[0i32; 2]; n]);
    // until when a car counts as just put back
    let (mut fresh, mut d) = (vec![0.0; n], Driven::default());
    // the bend each car's AI comes to next: its line and node, and the speed it wants there
    let mut to = vec![None; n];
    // (counted in GT2's ticks too: the clock can stand once the race is over)
    let mut ticks = 0u32;
    while s.model.race().clock < f64::from(minutes) * 60.0 && ticks < minutes * 60 * 31 {
        ticks += 1;
        s.model.tick(&[physics::DriverInput::default()]);
        let t = s.model.race().clock;
        let back = s.model.ai_resets();
        let w = s.model.world();
        for i in 0..n {
            let (b, done) = (&w.cars.body.rows[i], w.cars.laps.rows[i].finish_time.is_some());
            let at = [b.position.x.0, b.position.y.0];
            if back > d.back && (f64::from(at[0] - was[i][0]).hypot(f64::from(at[1] - was[i][1]))) > 6.0 * 4096.0 {
                fresh[i] = t + AFTER_S;
            } else if t < fresh[i] && w.cars.contacts.rows[i].car {
                (d.hit, fresh[i]) = (d.hit + 1, 0.0);
            }
            was[i] = at;
            let ai = &w.cars.ai.rows[i];
            if let Some((line, node, want)) = to[i] {
                let there = line == ai.line && node != ai.next_node;
                d.fast += u32::from(there && i > 0 && t > 8.0 && !done && b.speed.0 > want / 10 * 11);
            }
            to[i] = (ai.next_kind.code() != 0).then_some((ai.line, ai.next_node, ai.speed_next.0));
            if f64::from(b.speed.0).abs() / 4096.0 > STAND_MPS || t < 8.0 || done {
                stands[i] = None;
            } else if t - *stands[i].get_or_insert(t) >= STAND_S {
                (d.stood, stands[i]) = (d.stood + 1, Some(f64::MAX));
            }
        }
        d.back = back;
        if w.cars.laps.rows.iter().all(|l| l.finish_time.is_some()) {
            break;
        }
        let first = w.cars.laps.rows.iter().filter_map(|l| l.finish_time).map(|t| t.0).min();
        if first.is_some_and(|f| t > f64::from(f) * 1.25e-3 + 30.0) {
            break;
        }
    }
    d.times = s.model.world().cars.laps.rows.iter().map(|l| l.finish_time.map(|t| t.0)).collect();
    d
}

/// Every course the events are raced on, one lap with the first event that has it: whether six AI cars get round.
pub fn courses(c: &Ctx, out: &Path, only: Option<&str>) -> Res<()> {
    let (book, pool) = (Book::read(&c.roots), Pool::read(&c.roots));
    let mut first: BTreeMap<&str, (&Event, u8)> = BTreeMap::new();
    for e in listed(&book).into_iter().filter(|e| matches!(e.kind, EventKind::Race | EventKind::Series | EventKind::Endurance | EventKind::Rally)) {
        for (k, r) in e.races.iter().enumerate() {
            for id in r.course.iter().chain(&r.courses).filter(|id| only.is_none_or(|o| id.contains(o))) {
                first.entry(id).or_insert((e, if e.races.len() > 1 { k as u8 + 1 } else { 0 }));
            }
        }
    }
    let work: Vec<(&str, &Event, u8, Profile)> =
        first.iter().flat_map(|(id, (e, k))| Profile::ALL.map(|p| (*id, *e, *k, p))).collect();
    let rows = c.each(&work, |m, (_, e, round, p)| -> Res<(Vec<Option<u32>>, f64)> {
        let count = usize::from(title::cars(title::race_of(e, *round)?)) - 1;
        let field = fields::draw_on(m, &c.roots, &pool, e, count, 1, *p, false)?.field;
        let car = entry(e, &pool, *p).ok_or("no car to enter it with")?;
        let mut s = built(c, e, *round, &car.id, field, *p)?;
        // once round: the clock at each car's second lap (its finish where the race has one)
        s.model.set_autopilot(true);
        let mut times = vec![None; count + 1];
        while s.model.race().clock < 25.0 * 60.0 && times.iter().any(Option::is_none) {
            s.model.tick(&[physics::DriverInput::default()]);
            let ms = (s.model.race().clock * 1000.0) as u32;
            for (t, l) in times.iter_mut().zip(&s.model.world().cars.laps.rows) {
                if t.is_none() && (l.lap >= 2 || l.finish_time.is_some()) {
                    *t = Some(ms);
                }
            }
            let first = times.iter().flatten().min().copied();
            if first.is_some_and(|t| f64::from(ms) > f64::from(t) * 1.4 + 30_000.0) {
                break;
            }
        }
        Ok((times, s.model.race().clock))
    })?;
    let mut t = String::from("course\tevent\tprofile\tfinished\ttimes_s\n");
    for ((id, e, _, p), r) in work.iter().zip(rows) {
        let line = match r {
            Ok((times, clock)) => {
                let n = times.iter().flatten().count();
                let t = |t: &Option<u32>| t.map_or("-".into(), |t| format!("{:.1}", f64::from(t) / 1000.0));
                if n < times.len() {
                    println!("{id} {}: {n} of {} cars got round in {clock:.0} s", p.name(), times.len());
                }
                format!("{n}/{}\t{}", times.len(), times.iter().map(t).collect::<Vec<_>>().join(" "))
            }
            Err(x) => {
                println!("{id} {}: {x}", p.name());
                format!("-\t{x}")
            }
        };
        let _ = writeln!(t, "{id}\t{}\t{}\t{line}", e.id, p.name());
    }
    println!("{} courses", work.len() / 2);
    std::fs::write(out, t).map_err(|e| format!("{}: {e}", out.display()))
}

/// The sample's first races driven by the AI to the finish, the player's car by the AI as well, on both physics, the
/// field mixed and the title's own. `only` a word of the IDs; `all`: every race of every offered event, mixed; `long`:
/// those of 30 laps and more, up to ten hours of the race's clock (the others get an hour and a half); `rally`: the
/// rallies on `seeds` seeds, the field mixed and the title's own, and how far the rival and the player's car are apart;
/// `on=IDS`: every race on those courses (with commas), each with `seeds` mixed fields.
pub fn races(c: &Ctx, out: &Path, only: Option<&str>, seeds: u32) -> Res<()> {
    let (book, pool) = (Book::read(&c.roots), Pool::read(&c.roots));
    let first = |e: &Event| u8::from(e.races.len() > 1);
    let long = only == Some("long");
    let work: Vec<(&Event, u8, Profile, bool, u32)> = if only == Some("rally") {
        let on = listed(&book).into_iter().filter(|e| e.kind == EventKind::Rally && book.not_yet(e).is_none());
        let each = (1..=seeds).flat_map(|s| Profile::ALL.into_iter().flat_map(move |p| [(p, true, s), (p, false, s)]));
        let each: Vec<_> = each.collect();
        on.flat_map(|e| each.iter().map(move |(p, mixed, s)| (e, 0, *p, *mixed, *s))).collect()
    } else if let Some(ids) = only.and_then(|o| o.strip_prefix("on=")) {
        let ids: Vec<&str> = ids.split(',').collect();
        let on = listed(&book).into_iter().filter(|e| book.not_yet(e).is_none());
        let rounds = on.flat_map(|e| (first(e)..=(e.races.len() as u8).max(1) * first(e)).map(move |r| (e, r)));
        let there = |r: &Race| r.course.as_ref().or(r.courses.first()).is_some_and(|c| ids.contains(&c.as_str()));
        let rounds = rounds.filter(|(e, r)| title::race_of(e, *r).is_ok_and(there));
        rounds.flat_map(|(e, r)| (1..=seeds).flat_map(move |s| Profile::ALL.map(|p| (e, r, p, true, s)))).collect()
    } else if long || only == Some("all") {
        let on = listed(&book).into_iter().filter(|e| book.not_yet(e).is_none());
        let rounds = on.flat_map(|e| (first(e)..=(e.races.len() as u8).max(1) * first(e)).map(move |r| (e, r)));
        let rounds = rounds.filter(|(e, r)| !long || title::race_of(e, *r).is_ok_and(|r| r.laps.is_none_or(|n| n >= 30)));
        rounds.flat_map(|(e, r)| Profile::ALL.map(|p| (e, r, p, true, 1))).collect()
    } else {
        let of = |e| Profile::ALL.into_iter().flat_map(move |p| [(e, first(e), p, true, 1), (e, first(e), p, false, 1)]);
        sample(&book, only).into_iter().flat_map(of).collect()
    };
    let rows = c.each(&work, |m, (e, round, p, mixed, seed)| -> Res<(String, Driven, usize)> {
        let count = usize::from(title::cars(title::race_of(e, 1)?)) - 1;
        let field = fields::draw_on(m, &c.roots, &pool, e, count, *seed, *p, *mixed)?.field;
        let car = entry(e, &pool, *p).ok_or("no car to enter it with")?;
        let mut s = built(c, e, *round, &car.id, field.clone(), *p)?;
        let d = drive(&mut s, if long { 600 } else { 90 });
        let place = s.place(0).unwrap_or(0) as usize;
        let t = |t: &Option<u32>| t.map_or("-".into(), |t| format!("{:.1}", f64::from(t) / 1000.0));
        let row = format!(
            "{}\t{round}\t{}\t{}\t{}\t{}\t{}\t{}\t{place}\t{}\t{}\t{}",
            e.id,
            book.event_name(e),
            p.name(),
            if *mixed { "mixed" } else { "own" },
            s.course_stem,
            s.laps,
            car.name,
            d.times.iter().map(t).collect::<Vec<_>>().join(" "),
            game::mixed::words(&field),
            d.counts()
        );
        Ok((row, d, place))
    })?;
    let mut t = String::from("event\tround\tname\tprofile\tfield\tcourse\tlaps\tcar\tplace\ttimes_s_players_first\tcars\tstood\tput_back\thit_after\ttoo_fast\n");
    let mut sum: BTreeMap<(usize, bool), [usize; 8]> = BTreeMap::new();
    // two-car races: how much later than the player's car the rival finishes, a share of the time
    let mut apart: BTreeMap<(usize, bool), Vec<f64>> = BTreeMap::new();
    for ((e, round, p, mixed, _), r) in work.iter().zip(rows) {
        match r {
            Ok((row, d, place)) => {
                let times = &d.times;
                let _ = writeln!(t, "{row}");
                let s = sum.entry((*p as usize, *mixed)).or_default();
                s[0] += 1;
                s[1] += times.iter().skip(1).filter(|t| t.is_some()).count();
                s[2] += times.len() - 1;
                s[3] += place;
                s[4] += d.stood as usize;
                s[5] += d.back as usize;
                s[6] += d.hit as usize;
                s[7] += d.fast as usize;
                if let [Some(me), Some(rival)] = times[..] {
                    let off = (f64::from(rival) - f64::from(me)) / f64::from(me);
                    apart.entry((*p as usize, *mixed)).or_default().push(off);
                }
                let n = times.iter().flatten().count();
                if n < times.len() {
                    let of = title::race_of(e, *round).ok().and_then(|r| r.course.as_deref()).unwrap_or("-");
                    let field = if *mixed { "mixed" } else { "own" };
                    println!("{} {round} {of} {} {field}: {n} of {} cars finished", e.id, p.name(), times.len());
                }
            }
            Err(x) => println!("WRONG {} {}: {x}", e.id, p.name()),
        }
    }
    std::fs::write(out, t).map_err(|e| format!("{}: {e}", out.display()))?;
    for ((p, mixed), s) in sum {
        println!(
            "{} {}: {} races, {} of {} opponents finished, the player's car's mean place {:.1}; cars stood {} times, {} put back, {} of them hit \
             within {AFTER_S} s; {} bends reached too fast",
            Profile::ALL[p].name(),
            if mixed { "mixed" } else { "own" },
            s[0],
            s[1],
            s[2],
            s[3] as f64 / s[0] as f64,
            s[4],
            s[5],
            s[6],
            s[7]
        );
    }
    for ((p, mixed), mut v) in apart {
        v.sort_by(f64::total_cmp);
        let at = |q: usize| v[(v.len() - 1) * q / 100] * 100.0;
        println!(
            "{} {}: the rival after the player's car: {:.1}% at the least, {:.1}% 10th, {:.1}% middle, {:.1}% 90th, {:.1}% most",
            Profile::ALL[p].name(),
            if mixed { "mixed" } else { "own" },
            at(0),
            at(10),
            at(50),
            at(90),
            at(100)
        );
    }
    Ok(())
}

/// Who may enter: every pool car as it comes against every offered event's rules (licenses and events to win first
/// left out). One line an event: how many may enter, by title, and what the others are told.
pub fn entries(c: &Ctx, out: &Path) -> Res<()> {
    let (book, pool) = (Book::read(&c.roots), Pool::read(&c.roots));
    let shop = game::garage::shop::Shop::open(&c.roots)?;
    let ask: Vec<(String, Option<String>, bool, u64)> =
        pool.cars.iter().map(|c| (c.id.clone(), None, false, 0)).collect();
    let rows = menu::garage::rows_of(&c.roots, &ask);
    let mut facts = Vec::new();
    for (car, row) in pool.cars.iter().zip(&rows) {
        match Facts::of(&shop, &OwnedCar::stock(&car.id, Came::Bought), Some(row)) {
            Ok(f) => facts.push((car, f)),
            Err(e) => println!("{}: {e}", car.id),
        }
    }
    let f = |g: &dyn Fn(&Facts) -> bool| facts.iter().filter(|x| g(&x.1)).count();
    println!(
        "{} cars: no weight {}, length {}, year {}, country {}, kind {}, open {}; on racing tires {}, supercharged {}",
        facts.len(),
        f(&|x| x.weight_kg.is_none()),
        f(&|x| x.known.length_mm.is_none()),
        f(&|x| x.known.year.is_none()),
        f(&|x| x.known.country.is_none()),
        f(&|x| x.known.kind.is_none()),
        f(&|x| x.known.open.is_none()),
        f(&|x| x.tires == Some(career::entry::TireClass::Racing)),
        f(&|x| x.known.supercharger)
    );
    let mut t = String::from("event\tname\tmay enter\tgt1\tgt2\tgt3\tgt4\tits own cars\tof them may\trefused\n");
    let garage = Garage::default();
    let (mut none, mut shut) = (0, 0);
    for e in listed(&book).into_iter().filter(|e| book.not_yet(e).is_none()) {
        let mut open = e.clone();
        (open.license, open.requires) = (None, Vec::new());
        let own = fields::named(e);
        let (mut by, mut mine, mut why) = ([0; 4], [0; 2], BTreeMap::<String, u32>::new());
        for (car, f) in &facts {
            let listed = own.contains(&car.id.as_str());
            mine[0] += u32::from(listed);
            match book.may_enter(&open, &garage, Some(f), menu::garage::Units::Metric) {
                Ok(()) => {
                    let k = ["gt1-", "gt2-", "gt3-", "gt4-"].iter().position(|t| car.id.starts_with(t));
                    by[k.ok_or("a car of no title")?] += 1;
                    mine[1] += u32::from(listed);
                }
                Err(w) => *why.entry(w).or_default() += 1,
            }
        }
        let n: u32 = by.iter().sum();
        none += u32::from(n == 0);
        shut += u32::from(mine[0] > 0 && mine[1] == 0);
        let why: Vec<String> = why.iter().map(|(w, n)| format!("{n} {w}")).collect();
        let _ = writeln!(
            t,
            "{}\t{}\t{n}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            e.id,
            book.event_name(e),
            by[0],
            by[1],
            by[2],
            by[3],
            mine[0],
            mine[1],
            why.join(" ")
        );
    }
    println!("{none} events no car may enter as it comes; {shut} none of its own opponents may");
    std::fs::write(out, t).map_err(|e| format!("{}: {e}", out.display()))
}
