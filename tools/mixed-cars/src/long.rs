//! The Endurance League's races driven whole by the AI on the league's physics: who finishes, stops,
//! what the tires have left, the memory the game takes, and the race saved on the way and gone on with to the same end.

use std::fmt::Write as _;
use std::path::Path;
use std::time::Instant;

use game::events::book::Book;
use game::events::leagues::SetPhysics;
use game::events::programs::{OwnEvent, Programs};
use game::events::title;
use game::mixed::data::{Pool, Profile};
use game::mixed::title as fields;
use game::pad::Controls;
use game::race::{DriveRequest, EventCode, RaceMode, RaceSession, build_on};
use game::saved::SavedRace;
use menu::events::Hall;
use ovol::models::records::event::Event;
use physics::PhysicsModel;

use crate::{Ctx, Res};

/// What to drive: the words of the events' IDs with commas, the wear speeds (`-`: the league's own), how many seeds, how often
/// the race is saved and gone on with, and the minutes after which it is broken off (0: it is driven whole).
pub struct Ask<'a> {
    pub words: &'a str,
    pub wear: &'a str,
    pub seeds: u32,
    pub saves: u32,
    pub minutes: u32,
}

/// One car's race.
#[derive(Clone, Default)]
struct Car {
    /// Each stop: the lap, the clock, and the grip of its worst tire before it (of 1).
    stops: Vec<(i16, f64, f64)>,
    least: f64,
    stood: f64,
}

/// The memory the program has in use, MB.
fn memory() -> f64 {
    let text = std::fs::read_to_string("/proc/self/statm").unwrap_or_default();
    text.split(' ').nth(1).and_then(|n| n.parse::<f64>().ok()).unwrap_or(0.0) * 4096.0 / 1e6
}

/// How much of the race has been driven, of 1.
fn share(s: &RaceSession) -> f64 {
    let w = s.model.world();
    match s.minutes {
        Some(m) => s.model.race().clock / (f64::from(m) * 60.0),
        None => w.cars.laps.rows.iter().map(|l| f64::from(l.lap - 1)).fold(0.0, f64::max) / f64::from(s.laps.max(1)),
    }
}

/// The race as it is, for a comparison: all it keeps and every car's time.
fn end(s: &RaceSession) -> Res<(Vec<u8>, Vec<Option<u32>>)> {
    let state = s.model.keep().ok_or("a race that cannot be kept")?;
    Ok((state, s.model.world().cars.laps.rows.iter().map(|l| l.finish_time.map(|t| t.0)).collect()))
}

/// Saved, read back and gone on with in the same race built again.
fn again(c: &Ctx, s: &RaceSession, said: &mut Vec<String>) -> Res<RaceSession> {
    let t = Instant::now();
    let bytes = SavedRace::of(s, Hall::LongRaces, None, 0).ok_or("it cannot be saved")?.encode()?;
    let wrote = t.elapsed();
    let t = Instant::now();
    let saved = SavedRace::decode(&bytes.0).map_err(|e| e.to_string())?;
    let mut new = build_on(&c.roots, &c.roots[0], &c.gt2, &c.data, &saved.request, &Controls::default())?;
    let (how, told) = saved.restore(&mut new)?;
    if told.is_some() {
        return Err(how);
    }
    new.model.set_autopilot(true);
    if said.is_empty() {
        let ms = |d: std::time::Duration| d.as_secs_f64() * 1e3;
        said.push(format!("{} bytes, written in {:.1} ms, read and built in {:.0} ms", bytes.0.len(), ms(wrote), ms(t.elapsed())));
    }
    Ok(new)
}

/// Whether the race is over for everybody, or for long enough after the first.
fn over(s: &RaceSession, minutes: u32) -> bool {
    let t = s.model.race().clock;
    let laps = &s.model.world().cars.laps.rows;
    let first = laps.iter().filter_map(|l| l.finish_time).map(|t| t.0).min();
    laps.iter().all(|l| l.finish_time.is_some())
        || first.is_some_and(|f| t > f64::from(f) * 1e-3 + 1200.0)
        || (minutes > 0 && t > f64::from(minutes) * 60.0)
}

/// The hours a page is for: `Under 2 Hours`, `2 to 4 Hours`.
fn hours(page: &str) -> Option<(f64, f64)> {
    let w: Vec<&str> = page.strip_suffix(" Hours")?.split(' ').collect();
    match w[..] {
        ["Under", n] => Some((0.0, n.parse::<f64>().ok()? - 0.2)),
        [a, "to", b] => Some((a.parse().ok()?, b.parse().ok()?)),
        _ => None,
    }
}

fn middle(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(0.0)
}

fn one(c: &Ctx, e: &Event, field: Vec<game::mixed::Rival>, car: &str, seed: u32, wear: &str, ask: &Ask<'_>) -> Res<String> {
    let controls = Controls::default();
    let mut set = SetPhysics::of(Hall::LongRaces, &controls).ok_or("the league has no physics")?;
    if wear != "-" {
        set.choice.modern.set += &format!(",wear_scale={wear}");
        set.choice.modern.check()?;
    }
    let race = title::race_of(e, 0)?;
    let req = DriveRequest {
        course: race.course.clone(),
        car: Some(car.into()),
        mode: RaceMode::Event { code: EventCode::new(&e.id).ok_or("no code")?, seed, round: 0 },
        field: Some(field),
        own_event: Some(OwnEvent::new(e.clone())),
        league: Some(set),
        ..DriveRequest::default()
    };
    let mut s = build_on(&c.roots, &c.roots[0], &c.gt2, &c.data, &req, &controls)?;
    s.endurance = true;
    if s.model.world().race.ai_lines.lines[4].is_none() || s.model.world().race.constants.tire_wear.is_none() {
        return Err("no tire wear, or no pit lane".into());
    }
    s.model.set_autopilot(true);
    let n = s.model.world().car_count();
    let (mut cars, mut timer) = (vec![Car { least: 1.0, ..Car::default() }; n], vec![0u16; n]);
    let mut mem = vec![memory()];
    let mut beside: Option<(RaceSession, u64)> = None;
    let mut said = Vec::new();
    let (mut tick, mut on_stop, mut hour) = (0u64, false, 0u32);
    let from = Instant::now();
    while !over(&s, ask.minutes) {
        s.model.tick(&[physics::DriverInput::default()]);
        tick += 1;
        let (t, w) = (s.model.race().clock, s.model.world());
        let mut players = false;
        for k in 0..n {
            let (r, l, car) = (&w.cars.race_state.rows[k], &w.cars.laps.rows[k], &mut cars[k]);
            if l.finish_time.is_some() {
                continue;
            }
            let grip = w.cars.tires.rows[k].wear_grip.0.iter().map(|g| f64::from(g.0) / 4096.0).fold(1.0, f64::min);
            if r.pit_timer > 0 && timer[k] == 0 {
                car.stops.push((l.lap, t, car.least));
                car.least = 1.0;
                players |= k == 0;
            } else if r.pit_timer == 0 {
                car.least = car.least.min(grip);
                let still = t > 15.0 && f64::from(w.cars.body.rows[k].speed.0).abs() < 2000.0;
                car.stood += if still { 1.0 / 30.0 } else { 0.0 };
            }
            timer[k] = r.pit_timer;
        }
        if t >= f64::from(hour) * 3600.0 {
            mem.push(memory());
            println!("{} {wear} {seed}: {hour} h, {:.0} % driven, {:.0} MB, {:.0} s", e.id, share(&s) * 100.0, memory(), from.elapsed().as_secs_f64());
            hour += 1;
        }
        // in the middle of the race, as the player's stop begins (and where no stop comes in time, on the road)
        if ask.saves > 0 && beside.is_none() && tick.is_multiple_of(if players { 1 } else { 30 }) {
            let (at, middle) = (share(&s), 1.0 / f64::from(ask.saves + 1));
            if at >= middle * 1.3 || (players && at >= middle * 0.7) {
                beside = Some((again(c, &s, &mut said)?, tick));
                on_stop = players;
                said.push(format!("saved at {:.0} % of the race, {}", at * 100.0, if players { "as the player's stop began" } else { "on the road" }));
            }
        }
    }
    mem.push(memory());
    let took = from.elapsed();
    let (clock, back) = (s.model.race().clock, s.model.ai_resets());
    let (state, times) = end(&s)?;
    let laps: Vec<i16> = s.model.world().cars.laps.rows.iter().map(|l| l.lap).collect();
    let (all, place) = (s.laps, s.place(0).unwrap_or(0));
    let field = s.request.field.as_deref().map(game::mixed::words).unwrap_or_default();
    drop(s);
    // the race gone on with, saved again as often as asked, to the same tick
    let mut same = "-".to_string();
    if let Some((mut f, at)) = beside {
        let mut next = 2;
        for _ in at..tick {
            f.model.tick(&[physics::DriverInput::default()]);
            if next <= ask.saves && share(&f) >= f64::from(next) / f64::from(ask.saves + 1) {
                f = again(c, &f, &mut said)?;
                next += 1;
            }
        }
        let (b, t) = end(&f)?;
        same = if b == state && t == times { "the same".into() } else { "ANOTHER END".into() };
    }
    let first = times.iter().flatten().min().copied().unwrap_or(0);
    let ended: Vec<String> = times.iter().zip(&laps).map(|(t, l)| t.map_or(format!("lap {l}"), |t| format!("{:.1}", f64::from(t) / 1000.0))).collect();
    let finished = times.iter().flatten().count();
    // (the stints a stop ended, in laps and in minutes)
    let (mut stint, mut mins, mut worst, mut each) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for c in &cars {
        let (mut lap, mut t) = (0, 0.0);
        for x in &c.stops {
            stint.push(f64::from(x.0 - lap));
            mins.push((x.1 - t) / 60.0);
            worst.push(x.2);
            (lap, t) = (x.0, x.1);
        }
        each.push(c.stops.len().to_string());
    }
    let left = cars.iter().map(|c| c.least).fold(1.0, f64::min);
    let ends = |v: &[f64]| (v.iter().copied().fold(f64::MAX, f64::min).min(9999.0), v.iter().copied().fold(0.0, f64::max));
    let ((a, b), (p, q), (g, _)) = (ends(&stint), ends(&mins), ends(&worst));
    let stood: f64 = cars.iter().map(|c| c.stood).sum();
    println!(
        "{} on {} wear {wear} seed {seed}: {finished} of {n} finished in {:.0} s, {back} put back, stood {stood:.0} s, stops {}, stints {a:.0}/{:.0}/{b:.0} laps {p:.0}/{:.0}/{q:.0} min, grip at a stop {g:.3}/{:.3}, at the end {left:.3}; memory {}; {}; {same}; computed in {:.0} s",
        e.id,
        race.course.as_deref().unwrap_or("-"),
        f64::from(first) / 1000.0,
        each.join("+"),
        middle(stint.clone()),
        middle(mins.clone()),
        middle(worst.clone()),
        mem.iter().map(|m| format!("{m:.0}")).collect::<Vec<_>>().join(" "),
        said.join(", "),
        took.as_secs_f64()
    );
    if let Some((from, to)) = e.group.as_deref().and_then(hours).filter(|_| ask.minutes == 0) {
        let took = f64::from(first) / 3.6e6;
        // (a race by the clock ends at the next line, and a lap can take ten minutes)
        if took < from * 0.97 || took > to + 0.2 {
            return Err(format!("{} on {}: {took:.2} hours, on the page {:?}", e.id, race.course.as_deref().unwrap_or("-"), e.group));
        }
    }
    if ask.saves > 0 && same != "the same" {
        return Err(format!("{} {wear} {seed}: {same}", e.id));
    }
    let mut row = String::new();
    let _ = write!(
        row,
        "{}\t{}\t{wear}\t{seed}\t{all}\t{clock:.0}\t{car}\t{place}\t{finished}/{n}\t{}\t{}\t{back}\t{stood:.0}\t{}\t{a:.0}\t{:.0}\t{b:.0}\t{:.0}\t{g:.3}\t{:.3}\t{left:.3}\t{}\t{same}\t{on_stop}\t{field}",
        e.id,
        race.course.as_deref().unwrap_or("-"),
        ended.join(" "),
        laps.iter().map(i16::to_string).collect::<Vec<_>>().join(" "),
        each.join("+"),
        middle(stint),
        middle(mins),
        middle(worst),
        mem.iter().map(|m| format!("{m:.0}")).collect::<Vec<_>>().join(" ")
    );
    Ok(row)
}

/// `mixed-cars long OUT.tsv WORDS [WEAR [SEEDS [SAVES [MINUTES]]]]`
pub fn write(c: &Ctx, out: &Path, ask: &Ask<'_>) -> Res<()> {
    let programs = Programs::default();
    let (book, pool) = (Book::with(&c.roots, &programs), Pool::read(&c.roots));
    let words: Vec<&str> = ask.words.split(',').collect();
    let of = |e: &&Event| programs.hall_of(&e.id) == Some(Hall::LongRaces);
    let events = book.events.iter().filter(of).filter(|e| words.iter().any(|w| e.id.contains(w)));
    let wear: Vec<&str> = ask.wear.split(',').collect();
    let wear = &wear;
    let work: Vec<(&Event, u32, &str)> =
        events.flat_map(|e| (1..=ask.seeds).flat_map(move |s| wear.iter().map(move |w| (e, s, *w)))).collect();
    let rows = c.each(&work, |m, (e, seed, wear)| -> Res<String> {
        let count = usize::from(title::cars(title::race_of(e, 0)?)) - 1;
        let may = crate::leagues::by_pace(m, &pool, e, Profile::Modern, *seed as usize);
        let car = may.get((*seed as usize - 1) % may.len().max(1)).ok_or("no car may enter it")?;
        let field = fields::draw_on_for(m, &c.roots, &pool, e, count, *seed, Profile::Modern, true, Some(&car.id))?.field;
        one(c, e, field, &car.id, *seed, wear, ask)
    })?;
    let mut t = String::from(
        "event\tcourse\twear\tseed\tlaps\tclock_s\tcar\tplace\tfinished\ttimes_s\tlaps_each\tput_back\tstood_s\tstops\tstint_min\tstint_mid\tstint_max\tstint_mid_min\tgrip_least\tgrip_mid\tgrip_end\tmemory_mb\tgone_on\ton_stop\tfield\n",
    );
    let mut bad = 0;
    for ((e, seed, wear), r) in work.iter().zip(rows) {
        match r {
            Ok(row) => {
                let _ = writeln!(t, "{row}");
            }
            Err(x) => {
                bad += 1;
                println!("WRONG {} {wear} {seed}: {x}", e.id);
            }
        }
    }
    std::fs::write(out, t).map_err(|e| format!("{}: {e}", out.display()))?;
    if bad > 0 { Err(format!("{bad} wrong")) } else { Ok(()) }
}
