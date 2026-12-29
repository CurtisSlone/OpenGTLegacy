//! The events' races run by the AI: GT2's field against the mixed one.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use engine_core::units::{disc_ps_w, hp};
use game::mixed::data::{Pool, Profile};
use game::mixed::{Rival, draw};
use ovol::models::records::gt2_classic::EventSource;
use race::field::draw_field;
use profile_classic::field::power_per_tonne;
use profile_classic::load::{self, RaceOptions};

use crate::{Ctx, Res, choice, run};

struct Got {
    course: String,
    /// GT2's field: mean power per tonne, hp.
    ratio: f64,
    /// `[profile][GT2's, mixed]`: the five times and the field's cars.
    times: [[Vec<Option<u32>>; 2]; 2],
    cars: [String; 2],
}

fn pct(v: &mut [f64], at: f64) -> f64 {
    v.sort_by(f64::total_cmp);
    if v.is_empty() { f64::NAN } else { v[((v.len() - 1) as f64 * at).round() as usize] }
}

fn mean(v: &[Option<u32>]) -> Option<f64> {
    let t: Vec<f64> = v.iter().map(|t| t.map(f64::from)).collect::<Option<_>>()?;
    (!t.is_empty()).then(|| t.iter().sum::<f64>() / t.len() as f64)
}

pub fn write(c: &Ctx, out: &Path, seeds: u32) -> Res<()> {
    let pool = Pool::read(&c.roots);
    let src = EventSource::GtMode;
    let (all, _) = crate::check::races(c);
    // (an event with no set course is run in its hall's drawn course only)
    let set = |n: &str| c.data.event(src, n).is_some_and(|e| e.course != "none");
    let work: Vec<_> =
        all.iter().filter(|r| set(&r.native)).flat_map(|r| (1..=seeds).map(move |s| (r, s))).collect();
    let rows = c.each(&work, |m, (r, seed)| -> Res<Got> {
        let ev = c.data.event(src, &r.native).ok_or("no event")?;
        let cat = c.data.catalog(src).map_err(|e| e.0)?;
        let first = draw_field(&cat, &c.data.cars, &ev.cars, &[], 6, *seed).into_iter().next().ok_or("no picks")?;
        let player = c.data.opponent_entry(src, &first, 5).map_err(|e| e.0)?;
        let (mut b, _) = c.data.event_race(&r.native, player, *seed, RaceOptions::default()).map_err(|e| e.0)?;
        let course = load::read_course(&c.gt2, &b.course_stem).map_err(|e| e.0)?;
        b.rules.laps = if course.point_to_point { 1 } else { 2 };
        // (the classic profile gives it in the disc's unit)
        let stored = b.entries.iter().skip(1).filter_map(|e| power_per_tonne(&e.spec)).sum::<f64>() / 5.0;
        let ratio = hp(disc_ps_w(stored));
        let mut g = Got { course: b.course_stem.clone(), ratio, times: Default::default(), cars: Default::default() };
        for p in Profile::ALL {
            let d = draw(m, &c.data, &pool, &r.event, &r.native, *seed, p)?;
            let mut mixed = b.clone();
            for (k, f) in d.field.iter().enumerate() {
                if let (Rival::Car { id, .. }, Some(e)) = (f, mixed.entries.get_mut(k + 1)) {
                    *e = m.build(id, e.grid.unwrap_or(0), RaceOptions::default())?.0.entry;
                }
            }
            g.cars[p as usize] = game::mixed::words(&d.field);
            g.times[p as usize] = [
                run(&c.data, &course, &b, &choice(p), 1, 12)?,
                run(&c.data, &course, &mixed, &choice(p), 1, 12)?,
            ];
        }
        Ok(g)
    })?;
    let mut t = String::from(
        "event\tseed\tcourse\thp_t\tprofile\tgt2_ms\tmixed_ms\tchange\tgt2_spread\tmixed_spread\tmixed\n",
    );
    let mut stat: BTreeMap<(usize, &str), Vec<f64>> = BTreeMap::new();
    let mut fin = [[(0, 0); 2]; 2];
    for ((r, seed), g) in work.iter().zip(rows) {
        let g = match g {
            Ok(g) => g,
            Err(e) => {
                println!("{} seed {seed}: {e}", r.event.id);
                continue;
            }
        };
        for p in Profile::ALL {
            let k = p as usize;
            for (n, t) in fin[k].iter_mut().zip(&g.times[k]) {
                n.0 += t.iter().flatten().count();
                n.1 += t.len();
            }
            let m = [0, 1].map(|f| mean(&g.times[k][f]));
            let spread = [0, 1].map(|f| {
                let t: Vec<u32> = g.times[k][f].iter().flatten().copied().collect();
                let (a, b) = (t.iter().min().copied().unwrap_or(1), t.iter().max().copied().unwrap_or(1));
                f64::from(b) / f64::from(a) - 1.0
            });
            let d = m[0].zip(m[1]).map(|(a, b)| b / a - 1.0);
            if let Some(d) = d {
                let band = match g.ratio {
                    x if x < 200.0 => "under 200",
                    x if x < 300.0 => "200 to 300",
                    x if x < 400.0 => "300 to 400",
                    x if x < 500.0 => "400 to 500",
                    x if x < 700.0 => "500 to 700",
                    _ => "over 700",
                };
                for s in ["all", band] {
                    stat.entry((k, s)).or_default().push(d);
                }
            }
            for (f, s) in ["spread, GT2's", "spread, mixed"].into_iter().enumerate() {
                stat.entry((k, s)).or_default().push(spread[f]);
            }
            let ms = |x: Option<f64>| x.map_or("-".into(), |x| format!("{x:.0}"));
            let _ = writeln!(
                t,
                "{}\t{seed}\t{}\t{:.0}\t{}\t{}\t{}\t{}\t{:.4}\t{:.4}\t{}",
                r.event.id,
                g.course,
                g.ratio,
                p.name(),
                ms(m[0]),
                ms(m[1]),
                d.map_or("-".into(), |d| format!("{d:+.4}")),
                spread[0],
                spread[1],
                g.cars[k]
            );
        }
    }
    std::fs::write(out, t).map_err(|e| format!("{}: {e}", out.display()))?;
    for p in Profile::ALL {
        let k = p as usize;
        println!("{}: finished: GT2's {} of {}, mixed {} of {}", p.name(), fin[k][0].0, fin[k][0].1, fin[k][1].0, fin[k][1].1);
        for ((_, s), v) in stat.iter_mut().filter(|((q, _), _)| *q == k) {
            let (a, b, c) = (pct(v, 0.1), pct(v, 0.5), pct(v, 0.9));
            println!("  {s}: {} races, median {:+.1}%, 10% {:+.1}%, 90% {:+.1}%", v.len(), b * 100.0, a * 100.0, c * 100.0);
        }
    }
    Ok(())
}
