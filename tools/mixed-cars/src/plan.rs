//! What a league's events are planned with: every car's figures as raced, and how fast a player's car
//! gets with GT Auto's parts up to a power limit. It changes nothing.

use std::fmt::Write as _;
use std::path::Path;

use engine_core::units::whole_hp;
use game::garage::shop::Shop;
use game::garage::{Garage, OwnedCar};
use game::mixed::data::{Figures, Pool, Profile};
use physics::choice::Level;
use cardb::shop::{Item, kind_of};
use profile_classic::load::RaceOptions;

use crate::pace::{Bench, COURSES};
use crate::{Ctx, Res};

fn levels(words: &str) -> Res<Vec<Level>> {
    words.split(',').filter(|w| !w.is_empty()).map(|w| Level::parse(w).ok_or(format!("{w}: no such level"))).collect()
}

/// The mean lap of a pair of times, s.
fn lap(t: [Option<u32>; 2]) -> String {
    t[0].zip(t[1]).map_or("x".into(), |(a, b)| format!("{:.2}", f64::from(a + b) / 4000.0))
}

/// `cars OUT.tsv [LEVELS [UNDER_S]]`.
pub fn cars(c: &Ctx, out: &Path, on: &str, under_s: Option<f64>) -> Res<()> {
    let (on, mut pool) = (levels(on)?, Pool::with(&c.roots, Figures::shipped()));
    // (`under_s`: only the cars whose modern pace is under it, for a level that takes long to time)
    if let Some(s) = under_s {
        pool.cars.retain(|p| p.pace[Profile::Modern as usize].is_some_and(|t| t.lap_s() < s));
    }
    let bench = Bench::new(c, &COURSES.map(str::to_string))?;
    let rows = c.each(&pool.cars, |m, p| {
        let built = m.build(&p.id, 0, RaceOptions::default()).ok()?.0;
        let pace = Profile::ALL.map(|x| p.pace[x as usize].map_or("x".into(), |t| format!("{:.2}", t.lap_s())));
        let mut t = format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            p.id,
            p.name,
            p.maker,
            p.kind.map_or("-".into(), |k| format!("{k:?}").to_lowercase()),
            p.year.map_or("-".into(), |y| y.to_string()),
            built.raced.hp(),
            built.raced.kg,
            if built.raced.turbo { "turbo" } else { "na" },
            p.layout.map_or("-", menu::garage::layout_word),
            p.tags.join(" "),
            pace.join("\t")
        );
        for l in &on {
            let x = bench.on(c, &built.entry, &profiles::choice(*l));
            let _ = write!(t, "\t{}\t{}\t{}", lap(x), x[0].unwrap_or(0), x[1].unwrap_or(0));
        }
        Some(t)
    })?;
    let mut t = String::from("id\tname\tmaker\tkind\tyear\thp\tkg\tair\tlayout\ttags");
    for p in Profile::ALL {
        let _ = write!(t, "\t{}", p.name());
    }
    for l in &on {
        let _ = write!(t, "\ton_{0}\t{0}_{1}\t{0}_{2}", l.key(), COURSES[0], COURSES[1]);
    }
    t.push('\n');
    rows.into_iter().flatten().for_each(|r| t.push_str(&(r + "\n")));
    std::fs::write(out, t).map_err(|e| format!("{}: {e}", out.display()))
}

/// What goes on beside the engine: nothing, a street set-up, and a race car's.
const CHASSIS: [(&str, &[(&str, u8)]); 3] = [
    ("stock", &[]),
    ("sports", &[("tires", 1), ("suspension", 2), ("brakes", 1), ("weight_reduction", 1), ("transmission", 2)]),
    (
        "racing",
        &[("tires", 3), ("suspension", 3), ("brakes", 1), ("weight_reduction", 1), ("weight_reduction", 2), ("weight_reduction", 3), ("transmission", 2), ("lsd", 2)],
    ),
];

/// The engine's parts in the order they are tried: each stays on when the power is still within the limit.
const ENGINE: [(&str, u8); 15] = [
    ("turbo", 4), ("turbo", 3), ("turbo", 2), ("turbo", 1), ("na_tune", 3), ("na_tune", 2), ("na_tune", 1), ("muffler", 3), ("muffler", 2),
    ("computer", 1), ("port_polish", 1), ("engine_balance", 1), ("intercooler", 2), ("displacement", 1), ("muffler", 1),
];

/// `tuned OUT.tsv CARS LEVELS LIMITS`: each GT2 car (its ID) on each chassis with the engine as strong as the limit lets it, alone.
pub fn tuned(c: &Ctx, out: &Path, ids: &str, on: &str, limits: &str) -> Res<()> {
    let on = levels(on)?;
    let limit = |l: &str| l.parse::<f64>().map_err(|_| format!("{l}: a limit in hp"));
    let limits: Vec<f64> = limits.split(',').map(limit).collect::<Res<_>>()?;
    let bench = Bench::new(c, &COURSES.map(str::to_string))?;
    let ids: Vec<&str> = ids.split(',').collect();
    let rows = c.each(&ids, |_, id| -> Res<String> {
        let shop = Shop::open(&c.roots)?;
        let code = OwnedCar::stock(id, game::garage::Came::Test).gt2_code().ok_or(format!("{id}: not one of GT2's"))?;
        let power = |g: &Garage| shop.figures(&g.cars[0]).and_then(|f| f.power_w).map_or(0, whole_hp) as f64;
        let mut t = String::new();
        for (name, parts) in CHASSIS {
            for limit in &limits {
                let mut g = Garage::test(&[id]);
                let mut on_it = Vec::new();
                for (kind, stage) in parts {
                    let Some(item) = Item::of(kind, *stage) else { continue };
                    // (a car that is not offered one goes without)
                    if g.give_standard(&shop, 0, item, true).is_ok() {
                        on_it.push(format!("{kind}{stage}"));
                    }
                }
                if name != "stock" {
                    for (kind, stage) in ENGINE {
                        let Some(item) = Item::of(kind, stage) else { continue };
                        if on_it.iter().any(|x| x.starts_with(kind)) || kind == "turbo" && on_it.iter().any(|x| x.starts_with("na_tune")) {
                            continue;
                        }
                        if kind == "na_tune" && on_it.iter().any(|x| x.starts_with("turbo")) {
                            continue;
                        }
                        let mut with = g.clone();
                        if with.give_standard(&shop, 0, item, true).is_ok() && power(&with) <= *limit {
                            g = with;
                            on_it.push(format!("{kind}{stage}"));
                        }
                    }
                }
                let work = shop.work(&g.cars[0]).map_err(|e| format!("{id}: {e}"))?;
                let b = c.data.free_drive_tuned(code, code, &work.tune, "", RaceOptions::default(), 0).map_err(|e| e.0)?;
                let e = b.entries.first().ok_or("no entry")?;
                let tires = kind_of("tires").and_then(|k| work.fitted(&shop, &g.cars[0], k).ok()).unwrap_or(0);
                let _ = write!(t, "{id}\t{name}\t{limit:.0}\t{:.0}\t{}\t{tires}", power(&g), e.spec.body.weight.0);
                for l in &on {
                    let _ = write!(t, "\t{}", lap(bench.on(c, e, &profiles::choice(*l))));
                }
                let _ = writeln!(t, "\t{}", on_it.join(" "));
                if name == "stock" {
                    break;
                }
            }
        }
        Ok(t)
    })?;
    let mut t = String::from("car\tchassis\tlimit\thp\tkg\ttires");
    on.iter().for_each(|l| t.push_str(&format!("\t{}", l.key())));
    t.push_str("\tparts\n");
    for r in rows {
        match r {
            Ok(r) => t.push_str(&r),
            Err(e) => println!("{e}"),
        }
    }
    std::fs::write(out, t).map_err(|e| format!("{}: {e}", out.display()))
}
