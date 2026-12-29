//! Whether the cars stand on the road at the start: the road under every grid place, and the first
//! seconds of a race against it.

use std::fmt::Write as _;
use std::path::Path;

use course::course::{Course, CoursePoint};
use game::mixed::data::Profile;
use game::race::{DriveRequest, RaceMode, RaceSession};
use ovol::io::Ovol;
use ovol::models::container::{key::Key, kind::Kind};
use ovol::models::records::catalog::{CATALOG_ID, Catalog};
use physics::{DriverInput, PhysicsModel};

use crate::titles::controls;
use crate::{Ctx, Res};

/// GT2's height where a probe finds no road.
const MISS: i32 = 0x7FFF_FFFF;
const UNITS: f64 = 65536.0;
/// A car's wheels from its place: half a track and half a wheelbase, m.
const WHEELS: [[f64; 2]; 4] = [[-0.75, 1.3], [0.75, 1.3], [-0.75, -1.3], [0.75, -1.3]];
/// How far behind its place a car's middle stands, m (a usual front overhang from the middle).
const OVERHANG: f64 = 2.2;
/// A car whose height over its wheels' road changes by more than this, m, is a fault.
const OFF_M: f64 = 0.25;

/// The road at `p` nearest its height, m, looked for from section `hint`.
fn road(c: &Course, hint: u16, p: CoursePoint) -> Option<f64> {
    let h = c.probe(hint, p).height;
    (h != MISS).then(|| f64::from(h) / UNITS)
}

/// Grid place `k`: the wheels a car there has on no road, and how far the place's height, the lowest and the highest of the
/// others' road are from the road at its middle, m.
fn place(c: &Course, k: usize) -> Option<(usize, Option<f64>, f64, f64)> {
    let g = *c.grid_slots.get(k)?;
    if g == [0; 3] {
        return None;
    }
    let h = f64::from(c.grid_heading) / 4096.0 * std::f64::consts::TAU;
    // (the car faces (sin h, -cos h) in x and z, its right is (cos h, sin h))
    let back = if c.grid_back { OVERHANG } else { 0.0 };
    let at = |r: f64, f: f64| CoursePoint {
        x: g[0] + ((h.cos() * r + h.sin() * (f - back)) * UNITS) as i32,
        y: g[1].saturating_add(UNITS as i32),
        z: g[2] + ((h.sin() * r - h.cos() * (f - back)) * UNITS) as i32,
    };
    let mid = at(0.0, 0.0);
    let hint = c.nearest_section(mid);
    let own = f64::from(g[1]) / UNITS;
    let w: Vec<f64> = WHEELS.iter().filter_map(|[r, f]| road(c, hint, at(*r, *f))).map(|h| h - own).collect();
    let ends = |f: fn(f64, f64) -> f64| w.iter().copied().reduce(f).unwrap_or(0.0);
    Some((4 - w.len(), road(c, hint, mid).map(|h| h - own), ends(f64::min), ends(f64::max)))
}

/// A car's first seconds.
struct Car {
    grid: u8,
    /// Wheel ticks without road.
    none: u32,
    /// Its height over its wheels' road: the first, the lowest and the highest, m.
    first: f64,
    low: f64,
    high: f64,
    /// The furthest its height went in one tick, m.
    step: f64,
    z: f64,
}

/// The cars' first `seconds` from the moment they are put there (the count-down with them).
fn watch(s: &mut RaceSession, seconds: f64) -> Vec<Car> {
    let Some(c) = s.model.world().race.course.clone() else { return Vec::new() };
    let mut v: Vec<Car> = Vec::new();
    let mut ticks = 0;
    s.model.set_autopilot(true);
    while ticks < 20_000 {
        let w = s.model.world();
        for i in 0..w.car_count() {
            let (b, o) = (&w.cars.body.rows[i], &w.cars.suspension.rows[i].offset.0);
            let hint = w.cars.ground.rows[i].section_hint.max(0) as u16;
            let z = f64::from(b.position.z.0) / 4096.0;
            let hits: Vec<f64> = o
                .iter()
                .filter_map(|o| {
                    let p = CoursePoint {
                        x: b.position.x.0.wrapping_add(o.x.0) << 4,
                        y: b.position.z.0.wrapping_add(o.z.0) << 4,
                        z: (b.position.y.0.wrapping_add(o.y.0) << 4).wrapping_neg(),
                    };
                    road(&c, hint, p)
                })
                .collect();
            if v.len() == i {
                v.push(Car { grid: w.cars.entrant.rows[i].grid.0, none: 0, first: f64::NAN, low: f64::MAX, high: f64::MIN, step: 0.0, z });
            }
            let k = &mut v[i];
            k.none += 4 - hits.len() as u32;
            k.step = k.step.max((z - k.z).abs());
            k.z = z;
            if !hits.is_empty() {
                let over = z - hits.iter().sum::<f64>() / hits.len() as f64;
                if k.first.is_nan() {
                    k.first = over;
                }
                (k.low, k.high) = (k.low.min(over), k.high.max(over));
            }
        }
        if s.model.race().clock >= seconds {
            break;
        }
        s.model.tick(&[DriverInput::default()]);
        ticks += 1;
    }
    v
}

/// `drops OUT.tsv [WORDS [CAR [SEEDS [SECONDS]]]]`: on every installed course with one of WORDS (with commas) in its ID, every
/// grid place's road under a car's middle and wheels, and the cars' first SECONDS (3) of a race of six (a free drive where the
/// rivals have no line) on both physics: wheel ticks on no road, and each car's height over its wheels' road. Prints the faults.
pub fn drops(c: &Ctx, out: &Path, words: &str, car: &str, seeds: u32, seconds: f64) -> Res<()> {
    let mut ids: Vec<String> = Vec::new();
    for r in &c.roots {
        let o = Ovol::open(r).map_err(|e| format!("{}: {e}", r.display()))?;
        let key = Key { id: CATALOG_ID.into(), kind: Kind::Catalog.tag(), sub: 0 };
        for (_, cat) in o.read_each::<Catalog>(&key) {
            ids.extend(cat.map_err(|e| e.to_string())?.courses.into_iter().map(|l| l.id));
        }
    }
    ids.retain(|id| words.split(',').any(|w| id.contains(w)));
    ids.sort();
    ids.dedup();
    let work: Vec<(&String, Profile, u32)> =
        ids.iter().flat_map(|id| Profile::ALL.into_iter().flat_map(move |p| (1..=seeds).map(move |s| (id, p, s)))).collect();
    let rows = c.each(&work, |_, (id, on, seed)| -> Res<(String, usize)> {
        let req = |mode| DriveRequest {
            course: Some(id.trim_start_matches("gt2-").to_string()),
            car: Some(car.into()),
            mode,
            ..DriveRequest::default()
        };
        let single = RaceMode::Single { laps: 1, level: race::field::Level::Normal, seed: *seed };
        let (kind, mut s) = match c.race(&req(single), &controls(*on, false)) {
            Ok(s) => ("race", s),
            Err(_) => ("alone", c.race(&req(RaceMode::Free), &controls(*on, false))?),
        };
        let co = s.model.world().race.course.clone().ok_or("no course")?;
        let mut t = String::new();
        let mut bad = 0;
        for i in 0..co.grid_slots.len() {
            let Some((none, mid, low, high)) = place(&co, i) else { continue };
            // (the place's own height is not used: a car takes the road's)
            let fault = none > 0 || mid.is_none();
            bad += usize::from(fault);
            let mid = mid.map_or("-".into(), |m| format!("{m:+.2}"));
            let _ = writeln!(t, "{id}\t{}\t{seed}\tplace\t{}\t{none}\t{mid}\t{low:+.2}\t{high:+.2}\t-\t{}", on.name(), i + 1, if fault { "FAULT" } else { "ok" });
        }
        for r in watch(&mut s, seconds) {
            let fault = r.none > 0 || r.first.is_nan() || (r.low - r.first) < -OFF_M || (r.high - r.first) > OFF_M;
            bad += usize::from(fault);
            let _ = writeln!(
                t,
                "{id}\t{}\t{seed}\t{kind}\t{}\t{}\t{:+.2}\t{:+.2}\t{:+.2}\t{:.2}\t{}",
                on.name(),
                r.grid + 1,
                r.none,
                r.first,
                r.low,
                r.high,
                r.step,
                if fault { "FAULT" } else { "ok" }
            );
        }
        Ok((t, bad))
    })?;
    let mut t = String::from("course\tphysics\tseed\twhat\tgrid\tno_road\tmiddle\tlow\thigh\tstep\tverdict\n");
    let mut n = 0;
    for ((id, on, _), r) in work.iter().zip(rows) {
        match r {
            Ok((row, bad)) => {
                t.push_str(&row);
                n += usize::from(bad > 0);
            }
            Err(e) => println!("{id} {}: {e}", on.name()),
        }
    }
    println!("{} courses, {} drives, {n} with a fault", ids.len(), work.len());
    std::fs::write(out, t).map_err(|e| format!("{}: {e}", out.display()))
}

/// `holes OUT.tsv [WORDS]`: what of each imported course's road the race cannot find: the record's triangles that were placed
/// nowhere, and those whose own middle finds no face (m² seen from above); and the points within 8 m of the grid's places, every
/// 0.25 m, with road in the record and none in the race, and with none in either.
pub fn holes(c: &Ctx, out: &Path, words: &str) -> Res<()> {
    let all = crate::imported::records(c, None)?;
    let work: Vec<_> = all.iter().filter(|(id, p)| words.split(',').any(|w| id.contains(w)) && p.sections.len() > 1).collect();
    let rows = c.each(&work, |_, (_, p)| -> Res<String> {
        let pr = course::present::present(p, &course::present::PresentOptions::default())?;
        let co = &pr.course;
        let at = |k: u32| -> [f64; 3] { std::array::from_fn(|a| f64::from(p.road_points[k as usize][a]) * p.unit_m * pr.scale - pr.origin_m[a]) };
        let tris: Vec<[[f64; 3]; 3]> = p.road_tris.iter().map(|t| t.map(at)).collect();
        let point = |q: [f64; 3]| CoursePoint { x: (q[0] * UNITS) as i32, y: (q[1] * UNITS) as i32, z: (q[2] * UNITS) as i32 };
        let found = |q: [f64; 3], near: f64| co.faces_under(point(q), &mut ()).iter().any(|f| (f64::from(f.2) / UNITS - q[1]).abs() < near);
        let cross = |a: [f64; 3], b: [f64; 3], q: [f64; 3]| (b[0] - a[0]) * (q[2] - a[2]) - (b[2] - a[2]) * (q[0] - a[0]);
        let (mut lost, mut area, mut big) = (0, 0.0, 0.0f64);
        for t in &tris {
            let mid = std::array::from_fn(|a| (t[0][a] + t[1][a] + t[2][a]) / 3.0);
            let m2 = cross(t[0], t[1], t[2]).abs() / 2.0;
            if m2 > 1e-4 && !found(mid, 0.5) {
                (lost, area, big) = (lost + 1, area + m2, big.max(m2));
            }
        }
        // (the record's road at a point, within 2 m of the height)
        let near: Vec<&[[f64; 3]; 3]> = tris
            .iter()
            .filter(|t| co.grid_slots.iter().any(|g| t.iter().any(|v| (v[0] - f64::from(g[0]) / UNITS).hypot(v[2] - f64::from(g[2]) / UNITS) < 80.0)))
            .collect();
        let (mut ours, mut disc) = (std::collections::BTreeSet::new(), std::collections::BTreeSet::new());
        for g in co.grid_slots.iter().filter(|g| **g != [0; 3]) {
            let m = g.map(|v| f64::from(v) / UNITS);
            for i in -32..=32 {
                for k in -32..=32 {
                    let cell = [(m[0] * 4.0) as i64 + i, (m[2] * 4.0) as i64 + k];
                    let q = [cell[0] as f64 / 4.0, m[1], cell[1] as f64 / 4.0];
                    if found(q, 3.0) {
                        continue;
                    }
                    let has = near.iter().any(|t| {
                        let s = [cross(t[0], t[1], q), cross(t[1], t[2], q), cross(t[2], t[0], q)];
                        (s.iter().all(|v| *v >= 0.0) || s.iter().all(|v| *v <= 0.0)) && t.iter().any(|v| (v[1] - q[1]).abs() < 3.0)
                    });
                    if has { ours.insert(cell) } else { disc.insert(cell) };
                }
            }
        }
        Ok(format!("{}\t{}\t{}\t{lost}\t{area:.1}\t{big:.1}\t{}\t{}", tris.len(), pr.report.unplaced, pr.report.turned, ours.len(), disc.len()))
    })?;
    let mut t = String::from("course\ttriangles\tunplaced\tturned\tnot_found\tnot_found_m2\tlargest_m2\tgrid_ours\tgrid_disc\n");
    for ((id, _), r) in work.iter().zip(rows) {
        let _ = writeln!(t, "{id}\t{}", r.unwrap_or_else(|e| format!("-\t{e}")));
    }
    std::fs::write(out, t).map_err(|e| format!("{}: {e}", out.display()))
}

/// `startmap OUT.tsv COURSE [PHYSICS [free | race [SECONDS]]]`: the road, the walls and the racing line within 90 m of the grid and
/// every wheel of every car for the first SECONDS (6), to draw from (the race's frame, m): `road x z y` three times, `wall x z y`
/// twice, `line x z`, `grid k x z y`, `wheel car grid tick k x z road|- body`.
pub fn map(c: &Ctx, out: &Path, id: &str, on: &str, free: bool, seconds: f64) -> Res<()> {
    let on = if on == "classic" { Profile::Classic } else { Profile::Modern };
    let mode = if free { RaceMode::Free } else { RaceMode::Single { laps: 1, level: race::field::Level::Normal, seed: 1 } };
    let req = DriveRequest { course: Some(id.trim_start_matches("gt2-").into()), car: Some("gt2-dvpgn".into()), mode, ..DriveRequest::default() };
    let mut s = c.race(&req, &controls(on, false))?;
    let co = s.model.world().race.course.clone().ok_or("no course")?;
    let g = co.grid_slots[0].map(|v| f64::from(v) / UNITS);
    let near = |v: &[f64; 3]| (v[0] - g[0]).hypot(v[2] - g[2]) < 90.0;
    let mut t = String::new();
    for sec in &co.sections {
        let at = |k: u16| -> [f64; 3] {
            let v = sec.vertices[usize::from(k)];
            let o = sec.centre.map(|c| f64::from(c & 0xFFC0_0000u32 as i32) / UNITS);
            [o[0] + f64::from(v.x) / 64.0, o[1] + f64::from(v.y) / 64.0, o[2] + f64::from(v.z) / 64.0]
        };
        for f in &sec.faces {
            let v = [f.v[0], f.v[1], f.v[2]].map(at);
            if v.iter().any(near) {
                let _ = writeln!(t, "road\t{}\t{}", f.surface, v.iter().map(|v| format!("{:.3}\t{:.3}\t{:.3}", v[0], v[2], v[1])).collect::<Vec<_>>().join("\t"));
            }
        }
        for w in &sec.walls {
            let v = [w.a, w.b].map(at);
            if v.iter().any(near) {
                let _ = writeln!(t, "wall\t-\t{}", v.iter().map(|v| format!("{:.3}\t{:.3}\t{:.3}", v[0], v[2], v[1])).collect::<Vec<_>>().join("\t"));
            }
        }
    }
    for n in co.ai_lines[6].iter().flatten() {
        let _ = writeln!(t, "line\t-\t{:.3}\t{:.3}", f64::from(n.x) / 4096.0, -f64::from(n.z) / 4096.0);
    }
    for (k, g) in co.grid_slots.iter().enumerate() {
        let g = g.map(|v| f64::from(v) / UNITS);
        let _ = writeln!(t, "grid\t{}\t{:.3}\t{:.3}\t{:.3}", k + 1, g[0], g[2], g[1]);
    }
    s.model.set_autopilot(true);
    let mut tick = 0;
    while tick < 20_000 {
        let w = s.model.world();
        for i in 0..w.car_count() {
            let b = &w.cars.body.rows[i];
            for (k, o) in w.cars.suspension.rows[i].offset.0.iter().enumerate() {
                let p = CoursePoint {
                    x: b.position.x.0.wrapping_add(o.x.0) << 4,
                    y: b.position.z.0.wrapping_add(o.z.0) << 4,
                    z: (b.position.y.0.wrapping_add(o.y.0) << 4).wrapping_neg(),
                };
                let h = road(&co, w.cars.ground.rows[i].section_hint.max(0) as u16, p).map_or("-".into(), |h| format!("{h:.3}"));
                let _ = writeln!(t, "wheel\t{i}\t{}\t{tick}\t{k}\t{:.3}\t{:.3}\t{h}\t{:.3}\t{:.3}", w.cars.entrant.rows[i].grid.0 + 1, f64::from(p.x) / UNITS, f64::from(p.z) / UNITS, f64::from(b.position.z.0) / 4096.0, s.model.race().clock);
            }
        }
        if s.model.race().clock >= seconds {
            break;
        }
        s.model.tick(&[DriverInput::default()]);
        tick += 1;
    }
    std::fs::write(out, t).map_err(|e| format!("{}: {e}", out.display()))
}
