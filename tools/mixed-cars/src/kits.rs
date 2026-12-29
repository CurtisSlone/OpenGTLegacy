//! What brand parts do to a car's lap, for the difficulty's table (`systems/game/data/ai-difficulty.tsv`).

use std::fmt::Write as _;
use std::path::Path;

use career::parts::Grade;
use game::difficulty::{Difficulty, table};
use game::events::book::Book;
use game::events::programs::{self, Programs};
use game::events::title;
use game::mixed::Rival;
use game::mixed::pick::Wants;
use game::mixed::rivals::Race;
use game::mixed::data::{Pool, PoolCar, Profile};
use game::mixed::kit::{self, Makers};
use game::mixed::pick::Dice;
use game::mixed::rivals::{self, lap_with};
use ovol::models::records::event::{Event, EventKind};
use profile_classic::load::RaceOptions;
use physics::choice::Level;

use crate::pace::{Bench, COURSES};
use crate::{Ctx, Res, leagues};

/// `kits OUT.tsv CARS SEED`: so many road cars of the pool, each with one kit of one tier by the seed: its laps on the reference
/// courses on both profiles with and without it, its power, weight and tires, and how far the table's figures are off.
pub fn write(c: &Ctx, out: &Path, count: usize, seed: u32) -> Res<()> {
    let pool = Pool::read(&c.roots);
    let mut dice = Dice::new(seed, 9);
    // (cars over the whole range of laps, as fields are drawn from it)
    let mut road: Vec<&PoolCar> = pool.cars.iter().filter(|p| p.race() == Some(false) && p.pace.iter().all(Option::is_some) && !p.estimated).collect();
    let lap = |p: &PoolCar| p.pace[1].map_or(0.0, |x| x.lap_s());
    road.sort_by(|a, b| lap(a).total_cmp(&lap(b)));
    let n = count.max(1);
    let most = table().kits.len();
    let grades = [Grade::Budget, Grade::Club, Grade::Tuned, Grade::Works];
    let cars: Vec<(&PoolCar, usize, Grade, u32)> = (0..n)
        .filter_map(|k| {
            let part = &road[road.len() * k / n..road.len() * (k + 1) / n];
            let car = part.get(dice.below(part.len()))?;
            let grade = grades[dice.below(grades.len())];
            Some((*car, 1 + dice.below(most), grade, seed ^ k as u32))
        })
        .collect();
    let bench = Bench::new(c, &COURSES.map(str::to_string))?;
    let rows = c.each(&cars, |m, &(car, kits, grade, seed)| -> Res<String> {
        let stock = m.raced(car).ok_or("it cannot race")?;
        let by = Makers::draw(&[grade], &mut Dice::new(seed, 1)).ok_or("no makers")?;
        let from = std::time::Instant::now();
        let t = kit::fit(m, car, &stock, &by, kits, seed, "")?.ok_or("offered no part")?;
        let ms = from.elapsed().as_secs_f64() * 1e3;
        let (plain, _) = m.build(&car.id, 0, RaceOptions::default())?;
        let with = m.of_garage(&car.root, &kit::owned(m.shop()?, &car.id, &t.serials)?, 0, RaceOptions::default())?;
        let (a, b) = (bench.times(c, &plain.entry), bench.times(c, &with.entry));
        let mut row = format!(
            "{}\t{kits}\t{}\t{}\t{}\t{}\t{}\t{}\t{ms:.0}",
            car.id, grade.name(), stock.hp(), t.raced.hp(), stock.kg, t.raced.kg, t.tires
        );
        for p in Profile::ALL {
            let sum = |t: [Option<u32>; 2]| t[0].zip(t[1]).map(|(a, b)| f64::from(a + b) / 4000.0);
            let (Some(x), Some(y)) = (sum(a[p as usize]), sum(b[p as usize])) else { return Err("a lap was not finished".into()) };
            let told = lap_with(&table().gains[p as usize], &stock, &t);
            let _ = write!(row, "\t{x:.2}\t{y:.2}\t{:.4}", x * told / y - 1.0);
        }
        let _ = write!(row, "\t{}", t.serials.join(" "));
        Ok(row)
    })?;
    let mut t = String::from(
        "car\tkits\ttier\thp\thp_with\tkg\tkg_with\ttires\tfit_ms\tclassic\tclassic_with\tclassic_off\t\
         modern\tmodern_with\tmodern_off\tparts\n",
    );
    for (x, r) in cars.iter().zip(rows) {
        match r {
            Ok(r) => t.push_str(&(r + "\n")),
            Err(e) => println!("{}: {e}", x.0.id),
        }
    }
    std::fs::write(out, t).map_err(|e| format!("{}: {e}", out.display()))
}

/// `rivals OUT.tsv [SEEDS [WORD]]` (only events with WORD in their id): the fields of the difficulty setting for every event the game offers, GT2's, the other titles' and the leagues', on
/// Normal and Hard and two levels: how many cars, how many with parts, how quick, and every car that breaks a rule of its event as it races.
pub fn rivals(c: &Ctx, out: &Path, seeds: u32, word: &str) -> Res<()> {
    let (book, pool) = (Book::with(&c.roots, &Programs::default()), Pool::read(&c.roots));
    let hall = |e: &&Event| matches!(e.kind, EventKind::Race | EventKind::Series | EventKind::Endurance | EventKind::Rally | EventKind::Challenge);
    let mut work: Vec<(&Event, Difficulty, Level)> = Vec::new();
    for e in book.events.iter().filter(hall).filter(|e| e.id.contains(word) && book.not_yet(e).is_none() && !e.races.is_empty()) {
        for d in [Difficulty::Normal, Difficulty::Hard] {
            work.extend([Level::Classic, Level::Professional].map(|l| (e, d, l)));
        }
    }
    let rows = c.each(&work, |m, &(e, d, l)| -> Res<(String, Vec<String>)> {
        let p = crate::drivers::profile(l);
        let by = d.field(Some(l)).ok_or("no such level")?;
        let code = Book::code(e).ok_or("no code")?;
        let native = (!code.is_content()).then(|| code.round(u8::from(e.races.len() > 1)));
        if native.is_some() && e.kind == EventKind::Rally {
            return Ok((String::new(), Vec::new()));
        }
        let count = if native.is_some() { 5 } else { usize::from(title::cars(&e.races[0])).saturating_sub(1) };
        let tires = if native.is_some() { game::mixed::entry::Tires::Stock } else { title::tires(e) };
        let want = if native.is_some() { Wants::of(e, &pool) } else { Wants::of_title(e, &pool) };
        let (mut wrong, mut tuned, mut had, mut twice) = (Vec::new(), 0, 0, 0);
        let (mut first, mut last, mut ms) = (Vec::new(), Vec::new(), 0.0f64);
        for seed in 1..=seeds {
            let race = Race { by, own: count, count, seed, profile: p, player: None, parts: true };
            let from = std::time::Instant::now();
            let field = rivals::for_event(m, &c.data, &c.roots, &pool, e, native.as_deref(), &race)?;
            ms = ms.max(from.elapsed().as_secs_f64() * 1e3);
            let Some(field) = field.map(|f| f.field) else {
                wrong.push(format!("seed {seed}: no field, the one from before races"));
                continue;
            };
            had += field.len();
            if field.len() != count {
                wrong.push(format!("seed {seed}: {} cars of {count}", field.len()));
            }
            let mut laps: Vec<f64> = Vec::new();
            let mut ids: Vec<&str> = Vec::new();
            for f in &field {
                let Rival::Car { id, parts, .. } = f else { continue };
                let car = pool.cars.iter().find(|k| k.id == *id).ok_or("a car the pool does not have")?;
                let raced = if parts.is_empty() { m.raced_on(car, tires) } else { Some(m.of_garage(&car.root, &kit::owned(m.shop()?, id, parts)?, 0, RaceOptions::default())?.raced) };
                let Some(r) = raced else {
                    wrong.push(format!("seed {seed}: {id} cannot race"));
                    continue;
                };
                let no = if programs::is_own(&e.id) { leagues::breaks(e, car, &r) } else { want.as_ref().ok().filter(|w| !w.admits(car) || !w.admits_raced(&r)).map(|_| "a rule") };
                let (n, hp) = (parts.len(), r.hp());
                wrong.extend(no.map(|w| format!("seed {seed}: {id} with {n} parts ({hp} hp, {} kg) breaks {w}", r.kg)));
                let lap = car.pace[p as usize].map_or(f64::NAN, |x| x.lap_s());
                laps.push(if parts.is_empty() { lap } else { lap * m.lap_with(id, parts, p)? });
                tuned += usize::from(!parts.is_empty());
                twice += usize::from(ids.contains(&id.as_str()));
                ids.push(id);
            }
            if laps.windows(2).any(|w| w[0] < w[1] - 0.3) {
                wrong.push(format!("seed {seed}: not the quickest in front: {laps:.1?}"));
            }
            first.extend(laps.last().copied());
            last.extend(laps.first().copied());
        }
        let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len().max(1) as f64;
        let row = format!("{}\t{}\t{}\t{count}\t{had}\t{tuned}\t{twice}\t{:.2}\t{:.2}\t{ms:.0}\t{}\n", e.id, d.word(), l.key(), mean(&first), mean(&last), wrong.len());
        Ok((row, wrong.into_iter().map(|w| format!("{} {} {}: {w}", e.id, d.word(), l.key())).collect()))
    })?;
    let mut t = String::from("event\tsetting\tlevel\tplaces\tcars\ttuned\ttwice\tfirst\tlast\tms\twrong\n");
    for (x, r) in work.iter().zip(rows) {
        match r {
            Ok((row, wrong)) => {
                t.push_str(&row);
                wrong.iter().for_each(|w| println!("{w}"));
            }
            Err(e) => println!("{} {} {}: {e}", x.0.id, x.1.word(), x.2.key()),
        }
    }
    std::fs::write(out, t).map_err(|e| format!("{}: {e}", out.display()))
}
