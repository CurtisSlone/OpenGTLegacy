//! The open courses: their cars start behind the line, at the end of the length.

use std::fmt::Write as _;
use std::path::Path;

use game::mixed::data::Profile;
use game::race::{DriveRequest, RaceMode};
use physics::{DriverInput, PhysicsModel};

use crate::titles::controls;
use crate::{Ctx, Res};

/// `open OUT.tsv COURSES [CARS]`: on each of COURSES (with commas) a race of six, a time trial and a free drive on both physics, all
/// driven by the AI, 10 minutes at most; with CARS (with commas) the player's car is each of them. Where the grid and the finish are, the finish
/// times, when the player's car came over the line, how often a car spun, how many cars were put back and when the first was; then a
/// race where the third car is held on its place, behind the line, until one that stands behind it has been put back (the held
/// one never is: holding it starts its clock again).
pub fn open(c: &Ctx, out: &Path, courses: &str, cars: &str) -> Res<()> {
    let modes = ["race", "time trial", "free drive", "held"];
    let work: Vec<(&str, &str, usize, Profile)> = courses
        .split(',')
        .flat_map(|id| cars.split(',').flat_map(move |car| (0..modes.len()).flat_map(move |m| Profile::ALL.map(|p| (id, car, m, p)))))
        .collect();
    let rows = c.each(&work, |_, (id, car, m, p)| -> Res<String> {
        let req = DriveRequest {
            course: Some(id.trim_start_matches("gt2-").to_string()),
            car: Some(car.to_string()),
            mode: match m {
                1 => RaceMode::TimeTrial,
                2 => RaceMode::Free,
                _ => RaceMode::Single { laps: 2, level: race::field::Level::Normal, seed: 1 },
            },
            ..DriveRequest::default()
        };
        let mut s = c.race(&req, &controls(*p, false))?;
        s.model.set_autopilot(true);
        let (mut laps, mut spins, mut round) = (Vec::new(), 0, vec![false; s.model.world().cars.body.rows.len()]);
        let meters = |v: i32| f64::from(v) / 65536.0;
        let w = s.model.world();
        let grid: Vec<String> = w.cars.progress.rows.iter().map(|r| format!("{:.0}", meters(r.distance.0))).collect();
        let (length, finish) = (meters(w.race.timing.length.0), w.race.course.as_deref().and_then(|c| c.splits.last().copied()).map_or(0.0, meters));
        let held = w.cars.body.rows.get(3).copied().filter(|_| *m == 3);
        let (mut resets, mut when, mut free) = (0, Vec::new(), held.is_none());
        while s.model.race().clock < 600.0 {
            s.model.tick(&[DriverInput::default()]);
            let (clock, back) = (s.model.race().clock, s.model.ai_resets());
            // (held: where it stood, until one behind it has been put back)
            if let (Some(b), false) = (held, free) {
                free = back > resets;
                if !free {
                    s.model.world_mut().cars.body.rows[3] = b;
                }
            }
            if back > resets {
                when.push(format!("{clock:.0}"));
                resets = back;
            }
            let w = s.model.world();
            let lap = w.cars.laps.rows[0].lap;
            if lap > 1 && laps.len() + 2 == usize::try_from(lap).unwrap_or(0) {
                laps.push(format!("{clock:.1}"));
            }
            // (a spin: more than 60 degrees between the way it points and the way it goes, over 8 m/s)
            for (b, was) in w.cars.body.rows.iter().zip(&mut round) {
                let v = [b.velocity.x.0, b.velocity.y.0].map(|v| f64::from(v) / 4096.0);
                let h = f64::from(b.heading.0) / 4096.0 * std::f64::consts::TAU;
                let l = v[0].hypot(v[1]);
                let now = l > 8.0 && (v[1] * h.cos() - v[0] * h.sin()).abs() < 0.5 * l;
                spins += usize::from(now && !*was);
                *was = now;
            }
            if w.cars.laps.rows.iter().all(|l| l.finish_time.is_some()) || clock < 0.0 {
                break;
            }
        }
        let w = s.model.world();
        let times = w.cars.laps.rows.iter().map(|l| l.finish_time.map_or("-".into(), |t| format!("{:.1}", f64::from(t.0) / 1000.0)));
        Ok(format!(
            "{length:.0}\t{finish:.0}\t{}\t{}\t{}\t{spins}\t{resets}\t{}",
            grid.join(" "),
            times.collect::<Vec<_>>().join(" "),
            if laps.is_empty() { "-".into() } else { laps.join(" ") },
            when.join(" ")
        ))
    })?;
    let mut t = String::from("course\tcar\tmode\tphysics\tlength\tfinish\tgrid\ttimes\tplayers_laps_at\tspins\tput_back\tat_s\n");
    for ((id, car, m, p), r) in work.iter().zip(rows) {
        let _ = writeln!(t, "{id}\t{car}\t{}\t{}\t{}", modes[*m], p.name(), r.unwrap_or_else(|e| e));
    }
    print!("{t}");
    std::fs::write(out, t).map_err(|e| format!("{}: {e}", out.display()))
}

/// `uses COURSES`: the installed events, the game's leagues' too, that name one of COURSES.
pub fn uses(c: &Ctx, courses: &str) -> Res<()> {
    use game::events::{book::Book, programs::Programs};
    let book = Book::with(&c.roots, &Programs::default());
    let mut n = 0;
    for e in &book.events {
        for (k, r) in e.races.iter().enumerate() {
            for id in r.course.iter().chain(&r.courses).filter(|id| courses.split(',').any(|c| c == id.as_str())) {
                println!("{} round {} ({:?}): {id}", e.id, k + 1, e.kind);
                n += 1;
            }
        }
    }
    println!("{n} of {} events' races", book.events.len());
    Ok(())
}
