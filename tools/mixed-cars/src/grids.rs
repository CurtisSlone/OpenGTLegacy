//! How the cars of the imported courses stand on the grid, and their first half minute.

use std::fmt::Write as _;
use std::path::Path;

use course::present::{PresentOptions, present};
use game::mixed::data::Profile;
use game::race::{DriveRequest, RaceMode};
use ovol::models::records::course::Physics;
use physics::{DriverInput, PhysicsModel};

use crate::titles::controls;
use crate::{Ctx, Res};

/// The way from `a` to `b` in degrees, as a grid heading has it: (sin h, -cos h) in the record's x and z.
fn way(a: [f64; 2], b: [f64; 2]) -> f64 {
    (b[0] - a[0]).atan2(a[1] - b[1]).to_degrees()
}

fn turn(a: f64, b: f64) -> f64 {
    (a - b + 540.0).rem_euclid(360.0) - 180.0
}

fn apart(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// The way the race runs at `at`: the route's, from its nearest section to the next.
fn route_at(p: &Physics, at: [f64; 2]) -> f64 {
    let of = |k: usize| [0, 2].map(|i| f64::from(p.sections[k].plane_point[i]));
    let k = (0..p.sections.len()).min_by(|&a, &b| apart(of(a), at).total_cmp(&apart(of(b), at))).unwrap_or(0);
    way(of(k), of(usize::from(p.sections[k].next)))
}

/// How far the walls within 25 m of `at` run off the way `route`, by their length (a wall runs either way: the nearer one to
/// the route); None: no walls there.
fn walls_at(p: &Physics, at: [f64; 2], route: f64) -> Option<f64> {
    let (mut x, mut z) = (0.0, 0.0);
    for w in &p.walls {
        let [a, b] = [w.a, w.b].map(|v| [0, 2].map(|i| f64::from(v[i]) * p.unit_m));
        if apart(a, at).min(apart(b, at)) < 25.0 {
            let e = 2.0 * turn(way(a, b), route).to_radians();
            (x, z) = (x + apart(a, b) * e.cos(), z + apart(a, b) * e.sin());
        }
    }
    (x != 0.0 || z != 0.0).then(|| z.atan2(x).to_degrees() / 2.0)
}

/// `gridside COURSE`: the road under each grid place of a course as the game builds it, from 6 m left of the place to 6 m right: the
/// surface and the height against the place's, m.
pub fn side(c: &Ctx, course: &str) -> Res<()> {
    let req = DriveRequest { course: Some(course.into()), mode: RaceMode::Single { laps: 1, level: race::field::Level::Normal, seed: 1 }, ..DriveRequest::default() };
    let s = c.race(&req, &controls(Profile::Modern, false))?;
    let co = s.model.world().race.course.clone().ok_or("no course")?;
    let h = f64::from(co.grid_heading) / 4096.0 * std::f64::consts::TAU;
    for (k, g) in co.grid_slots.iter().enumerate() {
        let row: Vec<String> = (-12..=12)
            .map(|i| {
                // (the car faces (sin h, -cos h) in x and z: its left is (-cos h, -sin h))
                let d = -f64::from(i) * 0.5 * 65536.0;
                let at = profile_classic::course::CoursePoint { x: g[0] + (-h.cos() * d) as i32, y: g[1] + (2 << 16), z: g[2] + (-h.sin() * d) as i32 };
                let hit = co.probe(co.nearest_section(at), at);
                if hit.height == 0x7FFF_FFFF { "--".into() } else { format!("{}:{:+.2}", hit.surface, f64::from(hit.height - g[1]) / 65536.0) }
            })
            .collect();
        println!("{k} {:?} {}", g.map(|v| v >> 16), row.join(" "));
    }
    let w = s.model.world();
    for i in 0..w.car_count() {
        let (b, e) = (&w.cars.body.rows[i], &w.cars.entrant.rows[i]);
        println!("car {i} place {} at {:.1} {:.1} heading {} speed height {:.2}", e.grid.0, f64::from(b.position.x.0) / 4096.0, -f64::from(b.position.y.0) / 4096.0, b.heading.0, f64::from(b.position.z.0) / 4096.0);
    }
    // how far each place's car has come after 5 and 12 s, ten fields
    for seed in 1..=10 {
        let req = DriveRequest { mode: RaceMode::Single { laps: 3, level: race::field::Level::Normal, seed }, ..req.clone() };
        let mut s = c.race(&req, &controls(Profile::Modern, false))?;
        s.model.set_autopilot(true);
        let at = |s: &game::race::RaceSession| -> Vec<(u8, [f64; 2])> {
            let w = s.model.world();
            (0..w.car_count()).map(|i| (w.cars.entrant.rows[i].grid.0, [w.cars.body.rows[i].position.x.0, w.cars.body.rows[i].position.y.0].map(|v| f64::from(v) / 4096.0))).collect()
        };
        let from = at(&s);
        let mut row = vec![String::new(); 6];
        for t in [5.0, 12.0] {
            while s.model.race().clock < t {
                s.model.tick(&[DriverInput::default()]);
            }
            for ((g, a), (_, b)) in from.iter().zip(at(&s)) {
                let _ = write!(row[usize::from(*g).min(5)], " {:3.0}", apart(*a, b));
            }
        }
        println!("seed {seed}: {}", row.join(" |"));
    }
    Ok(())
}

/// `grids OUT.tsv [WORDS [SEEDS [SECONDS]]]`: on every imported course with one of WORDS (with commas) in its ID a race of six (a free drive
/// where the rivals have no line) as the game builds it, on both physics: how far each car on the grid is turned off the way
/// the race runs and off the walls beside it, degrees; then SECONDS (30) driven by the AI: hits on walls (over 5 m/s), cars put back,
/// cars that stand at the end, how far the six have come, the places its record has, and each car's turn off the way. `OUT.plot.tsv` has the walls, the route and the cars within 60 m,
/// to draw from.
pub fn grids(c: &Ctx, out: &Path, words: &str, seeds: u32, seconds: f64) -> Res<()> {
    let all = crate::imported::records(c, None)?;
    let work: Vec<(&(String, Physics), Profile, u32)> = all
        .iter()
        .filter(|(id, p)| words.split(',').any(|w| id.contains(w)) && p.sections.len() > 1 && !p.grid.is_empty())
        .flat_map(|r| Profile::ALL.into_iter().flat_map(move |on| (1..=seeds).map(move |seed| (r, on, seed))))
        .collect();
    let rows = c.each(&work, |_, ((id, p), on, seed)| -> Res<(String, String)> {
        let pr = present(p, &PresentOptions::default())?;
        let mode = |race: bool| if race { RaceMode::Single { laps: 2, level: race::field::Level::Normal, seed: *seed } } else { RaceMode::Free };
        let req = |race: bool| DriveRequest { course: Some(id.clone()), car: Some("gt2-dvpgn".into()), mode: mode(race), ..DriveRequest::default() };
        // (a license's layout has one car)
        let race = if id.contains("-l-") { None } else { c.race(&req(true), &controls(*on, false)).ok() };
        let (race, mut s) = match race {
            Some(s) => (true, s),
            None => (false, c.race(&req(false), &controls(*on, false))?),
        };
        let mut plot = String::new();
        let (mut off_route, mut off_walls) = (Vec::new(), Vec::new());
        let w = s.model.world();
        let mut first = None;
        for b in &w.cars.body.rows {
            let at = [f64::from(b.position.x.0) / 4096.0 + pr.origin_m[0], pr.origin_m[2] - f64::from(b.position.y.0) / 4096.0].map(|v| v / pr.scale);
            // (a car faces (sin h, cos h): h is minus GT2's car heading)
            let h = -f64::from(b.heading.0) / 4096.0 * 360.0;
            let route = route_at(p, at);
            off_route.push(turn(h, route));
            off_walls.push(walls_at(p, at, route).map(|w| turn(h, route + w)));
            let _ = writeln!(plot, "{id}\tcar\t{:.2}\t{:.2}\t{h:.1}\t0", at[0], at[1]);
            first.get_or_insert(at);
        }
        if let (Some(at), Profile::Classic, 1) = (first, *on, *seed) {
            for w in &p.walls {
                let [a, b] = [w.a, w.b].map(|v| [0, 2].map(|i| f64::from(v[i]) * p.unit_m));
                if apart(a, at).min(apart(b, at)) < 60.0 {
                    let _ = writeln!(plot, "{id}\twall\t{:.2}\t{:.2}\t{:.2}\t{:.2}", a[0], a[1], b[0], b[1]);
                }
            }
            for q in &p.sections {
                let [a, b] = [q.plane_point, p.sections[usize::from(q.next)].plane_point].map(|v| [f64::from(v[0]), f64::from(v[2])]);
                if apart(a, at) < 90.0 && apart(b, at) < 200.0 {
                    let _ = writeln!(plot, "{id}\troute\t{:.2}\t{:.2}\t{:.2}\t{:.2}", a[0], a[1], b[0], b[1]);
                }
            }
        } else {
            plot.clear();
        }
        // the first half minute
        s.model.set_autopilot(true);
        let n = off_route.len();
        let (mut hits, mut last) = (0, vec![-9.0; n]);
        let from = s.model.race().clock;
        let mut way_m = vec![0.0; n];
        let mut ticks = 0;
        while s.model.race().clock < from + seconds && ticks < 100_000 {
            let was = s.model.race().clock;
            s.model.tick(&[DriverInput::default()]);
            ticks += 1;
            let t = s.model.race().clock;
            let w = s.model.world();
            for i in 0..n {
                let v = f64::from(w.cars.body.rows[i].speed.0) / 4096.0;
                way_m[i] += v * (t - was).max(0.0);
                let k = &w.cars.contacts.rows[i];
                if (k.wall || k.wall_result != 0) && v.abs() > 5.0 {
                    hits += usize::from(t - last[i] > 2.0);
                    last[i] = t;
                }
            }
        }
        let stand = s.model.world().cars.body.rows.iter().filter(|b| b.speed.0.abs() < 6144).count();
        let most = |v: &[f64]| v.iter().copied().max_by(|a, b| a.abs().total_cmp(&b.abs())).unwrap_or(0.0);
        let walls: Vec<f64> = off_walls.iter().flatten().copied().collect();
        Ok((
            format!(
                "{}\t{:.0}\t{}\t{hits}\t{}\t{stand}\t{:.0}\t{}\t{}",
                if race { "race" } else { "alone" },
                most(&off_route),
                if walls.is_empty() { "-".into() } else { format!("{:.0}", most(&walls)) },
                s.model.ai_resets(),
                way_m.iter().sum::<f64>() / n.max(1) as f64,
                p.grid.len(),
                off_route.iter().map(|v| format!("{v:.0}")).collect::<Vec<_>>().join(" ")
            ),
            plot,
        ))
    })?;
    let (mut t, mut plot) = (String::from("course\tphysics\tseed\tdrive\toff_route\toff_walls\twall_hits\tput_back\tstand\tmeters\tplaces\tcars\n"), String::new());
    for (((id, _), on, seed), r) in work.iter().zip(rows) {
        match r {
            Ok((row, p)) => {
                let _ = writeln!(t, "{id}\t{}\t{seed}\t{row}", on.name());
                plot.push_str(&p);
            }
            Err(e) => println!("{id} {}: {e}", on.name()),
        }
    }
    let e = |e: std::io::Error| format!("{}: {e}", out.display());
    std::fs::write(out, t).map_err(e)?;
    std::fs::write(out.with_extension("plot.tsv"), plot).map_err(e)
}

#[cfg(test)]
mod tests;
