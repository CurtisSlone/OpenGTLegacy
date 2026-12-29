//! The Arcade's Single Race: its fields for a spread of player cars, then a few races against GT2's own fields.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

use game::mixed::data::{Pool, PoolCar, Profile};
use game::mixed::entry::Maker;
use game::mixed::{Drawn, Rival, draw_arcade};
use ovol::models::records::gt2_classic::EventSource;
use race::field::{Level, Pick};
use profile_classic::load::{self, RaceBuild, RaceOptions};

use crate::{Ctx, Res, choice, run};

const LEVELS: [Level; 3] = [Level::Easy, Level::Normal, Level::Difficult];
const CLASSES: [&str; 4] = ["S", "A", "B", "C"];
/// One player car in this many of the pool.
const EVERY: usize = 9;
/// The courses the races are run on.
const COURSES: [&str; 3] = ["highway", "laguna", "s_speed"];

const SEEDS: u32 = 5;

struct Field {
    class: u8,
    build: RaceBuild,
    picks: Vec<Pick>,
    drawn: Drawn,
}

/// The race card: the player's car, the course, the level and the seed.
struct Card<'a>(&'a str, &'a str, Level, u32);

/// A race's mean time with GT2's field and with the mixed one, and the mixed field.
type Race = (Profile, [Option<f64>; 2], String);

/// The race the game would build for a card.
fn field(c: &Ctx, m: &mut Maker<'_>, pool: &Pool, card: &Card<'_>, p: Profile) -> Res<Field> {
    let &Card(id, stem, level, seed) = card;
    let player = m.build(id, 5, RaceOptions::default())?.0.entry;
    let class = c.data.player_class(&player);
    let (build, picks) =
        c.data.arcade_race(player, stem, level, class, 2, seed, RaceOptions::default()).map_err(|e| e.0)?;
    let entries: Vec<u16> = picks.iter().map(|p| p.entry).collect();
    let drawn = draw_arcade(m, pool, Some(id), &format!("gt2-{stem}"), &entries, seed, p)?;
    Ok(Field { class, build, picks, drawn })
}

#[derive(Default)]
struct Row {
    players: usize,
    /// From the pool, GT2's own.
    got: [usize; 2],
    titles: BTreeMap<String, usize>,
    cars: BTreeSet<String>,
    apart: f64,
    worst: f64,
}

pub fn write(c: &Ctx, out: &Path, seeds: u32) -> Res<()> {
    let pool = Pool::read(&c.roots);
    let wrong = fields(c, &pool, seeds)?;
    races(c, &pool, out)?;
    println!("{wrong} wrong");
    if wrong > 0 { Err(format!("{wrong} wrong")) } else { Ok(()) }
}

fn fields(c: &Ctx, pool: &Pool, seeds: u32) -> Res<usize> {
    let players: Vec<&PoolCar> = pool.cars.iter().filter(|p| p.pace != [None; 2]).step_by(EVERY).collect();
    let got = c.each(&players, |m, player| -> Res<(u8, [Row; 2], Vec<String>)> {
        let (mut rows, mut wrong, mut class) = ([Row::default(), Row::default()], Vec::new(), 0);
        for p in Profile::ALL {
            let row = &mut rows[p as usize];
            row.players = 1;
            for (level, seed) in LEVELS.iter().flat_map(|l| (1..=seeds).map(move |s| (*l, s))) {
                let f = field(c, m, pool, &Card(&player.id, "laguna", level, seed), p)?;
                class = f.class;
                let at = |why: &str| format!("{} {} seed {seed}: {why}", player.id, level.name());
                if f.drawn.field.len() != 5 || f.picks.len() != 5 {
                    wrong.push(at("not five places"));
                }
                let mut names = vec![(player.maker.clone(), player.model.clone())];
                for (r, pick) in f.drawn.field.iter().zip(&f.picks) {
                    let Rival::Car { id, .. } = r else {
                        row.got[1] += 1;
                        continue;
                    };
                    row.got[0] += 1;
                    let car = pool.cars.iter().find(|p| p.id == *id).ok_or("a car not of the pool")?;
                    if car.race() != Some(false) {
                        wrong.push(at(&format!("{id} is no road car")));
                    }
                    let name = (car.maker.clone(), car.model.clone());
                    if names.contains(&name) {
                        wrong.push(at(&format!("{id} twice, or the player's")));
                    }
                    names.push(name);
                    *row.titles.entry(car.title.clone()).or_default() += 1;
                    row.cars.insert(id.clone());
                    let target = pool.figures.listed(EventSource::Arcade, pick.entry, p);
                    let far = car.pace[p as usize].zip(target).map(|(a, b)| a.apart(&b));
                    let far = far.unwrap_or_else(|| {
                        wrong.push(at("no pace"));
                        0.0
                    });
                    row.apart += far;
                    row.worst = row.worst.max(far);
                }
            }
        }
        Ok((class, rows, wrong))
    })?;
    let mut sum: BTreeMap<(usize, u8), Row> = BTreeMap::new();
    let mut wrong = 0;
    for (player, g) in players.iter().zip(got) {
        let (class, rows, bad) = g.map_err(|e| format!("{}: {e}", player.id))?;
        wrong += bad.len();
        bad.iter().for_each(|w| println!("WRONG {w}"));
        for (k, r) in rows.into_iter().enumerate() {
            let s = sum.entry((k, class)).or_default();
            s.players += r.players;
            s.got = [s.got[0] + r.got[0], s.got[1] + r.got[1]];
            s.apart += r.apart;
            s.worst = s.worst.max(r.worst);
            s.cars.extend(r.cars);
            r.titles.into_iter().for_each(|(t, n)| *s.titles.entry(t).or_default() += n);
        }
    }
    println!("{} player cars, three levels, {seeds} seeds", players.len());
    for ((k, class), r) in &sum {
        let titles: Vec<String> = r.titles.iter().map(|(t, n)| format!("{t} {}%", n * 100 / r.got[0].max(1))).collect();
        println!(
            "{} class {}: {} players, {} places from the pool ({} cars; {}), {} GT2's own; from the place's pace {:.1}% on average, {:.1}% at most",
            Profile::ALL[*k].name(),
            CLASSES[usize::from((*class).min(3))],
            r.players,
            r.got[0],
            r.cars.len(),
            titles.join(", "),
            r.got[1],
            r.apart / r.got[0].max(1) as f64 * 100.0,
            r.worst * 100.0,
        );
    }
    Ok(wrong)
}

/// [`SEEDS`] races per class, level and course, GT2's field against the mixed one.
fn races(c: &Ctx, pool: &Pool, out: &Path) -> Res<()> {
    // (a player of each class; it stands on its brakes)
    let players = ["gt2-dvpgn", "gt2-n24vn", "gt2-gattn", "gt2-fp26n"];
    let all = (0..4).flat_map(|k| LEVELS.iter().flat_map(move |l| COURSES.map(|s| (k, *l, s))));
    let work: Vec<(usize, Level, &str, u32)> = all.flat_map(|(k, l, s)| (1..=SEEDS).map(move |n| (k, l, s, n))).collect();
    let mean = |t: &[Option<u32>]| -> Option<f64> {
        let v: Vec<f64> = t.iter().map(|t| t.map(f64::from)).collect::<Option<_>>()?;
        (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
    };
    let rows = c.each(&work, |m, &(class, level, stem, seed)| -> Res<Vec<Race>> {
        let course = load::read_course(&c.gt2, stem).map_err(|e| format!("{stem}: {}", e.0))?;
        let mut v = Vec::new();
        for p in Profile::ALL {
            let f = field(c, m, pool, &Card(players[class], stem, level, seed), p)?;
            if usize::from(f.class) != class {
                return Err(format!("{} is of class {}", players[class], f.class));
            }
            let mut mixed = f.build.clone();
            for (r, e) in f.drawn.field.iter().zip(mixed.entries.iter_mut().skip(1)) {
                if let Rival::Car { id, .. } = r {
                    *e = m.build(id, e.grid.unwrap_or(0), RaceOptions::default())?.0.entry;
                }
            }
            let own = run(&c.data, &course, &f.build, &choice(p), 1, 12)?;
            let ours = run(&c.data, &course, &mixed, &choice(p), 1, 12)?;
            v.push((p, [mean(&own), mean(&ours)], game::mixed::words(&f.drawn.field)));
        }
        Ok(v)
    })?;
    let mut t = String::from("class\tlevel\tcourse\tseed\tprofile\tgt2_ms\tmixed_ms\tchange\tmixed\n");
    let mut by: BTreeMap<(usize, usize), Vec<f64>> = BTreeMap::new();
    for ((class, level, stem, seed), r) in work.iter().zip(rows) {
        for (p, [a, b], cars) in r? {
            let (Some(a), Some(b)) = (a, b) else {
                println!("{} {} {stem} seed {seed} {}: a car did not finish", CLASSES[*class], level.name(), p.name());
                continue;
            };
            let d = b / a - 1.0;
            by.entry((p as usize, *class)).or_default().push(d * 100.0);
            let class = CLASSES[*class];
            let _ = writeln!(t, "{class}\t{}\t{stem}\t{seed}\t{}\t{a:.0}\t{b:.0}\t{d:+.4}\t{cars}", level.name(), p.name());
        }
    }
    for ((p, class), mut v) in by {
        v.sort_by(f64::total_cmp);
        let at = |part: usize| v[(v.len() - 1) * part / 10];
        let (lo, mid, hi) = (at(1), at(5), at(9));
        println!(
            "{} class {}: {} races, mixed against GT2's: median {mid:+.1}%, 10% {lo:+.1}%, 90% {hi:+.1}%",
            Profile::ALL[p].name(),
            CLASSES[class],
            v.len()
        );
    }
    std::fs::write(out, t).map_err(|e| format!("{}: {e}", out.display()))
}
