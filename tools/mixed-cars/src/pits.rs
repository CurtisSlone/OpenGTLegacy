//! The pit lanes of the courses endurance events are raced on: which courses they are, what the
//! record of each has, and the course as plain text for a picture from above.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use course::course::{AiNodeDef, Course};
use course::line_check::{WallIndex, sample};
use course::present::{PresentOptions, fit_scale, in_route_order, present, present_at};
use game::events::book::Book;
use game::events::title;
use game::mixed::data::{Pool, Profile};
use game::mixed::entry::Maker;
use game::mixed::title as fields;
use game::pad::Controls;
use game::race::{DriveRequest, EventCode, RaceMode, RaceSession, TireChoice};
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::course::Physics;
use ovol::models::records::event::{Event, EventKind};
use course::pits::Lane;
use physics::PhysicsModel;
use profile_classic::ai::lines::AiLines;
use profile_classic::classic::ClassicTables;
use profile_classic::components::race::AiLine;
use race::components::RaceState;
use profile_classic::components::race::Recovery;

use crate::titles::{controls, entry};
use crate::{Ctx, Res};

/// The courses of every endurance event of GT1, GT3 and GT4 with the events on them, by course ID.
pub fn endurance(book: &Book) -> BTreeMap<String, Vec<String>> {
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for e in book.events.iter().filter(|e| title::is_title(&e.id) && e.kind == EventKind::Endurance) {
        for r in &e.races {
            let laps = match (r.laps, title::minutes(r)) {
                (_, Some(m)) => format!("{m}min"),
                (Some(n), None) => format!("{n}laps"),
                _ => "-".into(),
            };
            let on = if title::not_yet(e).is_none() { "" } else { " not yet" };
            for id in r.course.iter().chain(&r.courses) {
                out.entry(id.clone()).or_default().push(format!("{} {laps}{on}", e.id));
            }
        }
    }
    out
}

pub fn record(c: &Ctx, id: &str) -> Res<Physics> {
    let key = Key { id: id.into(), kind: Kind::Physics.tag(), sub: 0 };
    c.roots
        .iter()
        .find_map(|r| ovol::io::Ovol::shared(r).ok()?.read_record::<Physics>(&key))
        .ok_or_else(|| format!("{id}: no record"))?
        .map_err(|e| format!("{id}: {e}"))
}

/// The course with every line its record has, the pit's as stored.
pub fn raw(c: &Ctx, id: &str) -> Res<Course> {
    if let Some(stem) = id.strip_prefix("gt2-") {
        return profile_classic::load::read_course(&c.gt2, stem).map_err(|e| e.0);
    }
    let p = record(c, id)?;
    let p = in_route_order(&p);
    let o = PresentOptions::default();
    Ok(present_at(&p, fit_scale(&p, o.scale, o.range), &o).course)
}

/// A line against the road and walls: its length, samples off the road, under 1 m from a wall, spans across a wall.
fn against(c: &Course, w: &WallIndex, l: &[AiNodeDef], closed: bool) -> String {
    let r = course::line_check::check(c, w, l, closed, true);
    format!("{}/{}/{}/{} {:.1}m", r.points, r.off_road, r.near_wall, r.crossings, r.min_clear_m)
}

pub fn list(c: &Ctx, out: &Path, only: Option<&str>) -> Res<()> {
    let book = Book::read(&c.roots);
    let mut on = endurance(&book);
    if let Some(w) = only.filter(|w| w.starts_with("gt")) {
        on = w.split(',').map(|i| (i.to_string(), Vec::new())).collect();
    }
    let mut t = String::from("course\tlength_m\tline3\tline4\tpit_faces\tline3_pts/off/near/cross\tline4\tboxes\tevents\n");
    let ids: Vec<(&String, &Vec<String>)> = on.iter().collect();
    let rows = c.each(&ids, |_, (id, ev)| -> Res<String> {
        let k = raw(c, id)?;
        let w = WallIndex::new(&k);
        let n = |x: usize| k.ai_lines[x].as_ref().map_or(0, Vec::len);
        let pit = k.sections.iter().flat_map(|s| &s.faces).filter(|f| f.zone & 2 != 0).count();
        let l = |x: usize, closed| k.ai_lines[x].as_ref().map_or("-".into(), |l| against(&k, &w, l, closed));
        let read =
            profile_classic::ai::lines::build_from_course(&k, &c.data.tables.line_fallback, &c.data.tables.classic, [0; 10]);
        let d = read.lines[4].as_ref().map_or("-".into(), |l| {
            let v = l.nodes[..l.count].iter().map(|n| format!("{:.0}", f64::from(n.distance.0) / 65536.0));
            v.collect::<Vec<_>>().join(" ")
        });
        Ok(format!(
            "{id}\t{:.0}\t{}\t{}\t{pit}\t{}\t{}\t{d}\t{}",
            f64::from(k.length) / 65536.0,
            n(3),
            n(4),
            l(3, !k.point_to_point),
            l(4, false),
            ev.join(", ")
        ))
    })?;
    for ((id, _), r) in ids.iter().zip(rows) {
        match r {
            Ok(r) => {
                println!("{r}");
                let _ = writeln!(t, "{r}");
            }
            Err(e) => println!("WRONG {id}: {e}"),
        }
    }
    std::fs::write(out, t).map_err(|e| format!("{}: {e}", out.display()))
}

/// The course as a race with a pit lane has it.
pub fn presented(c: &Ctx, id: &str) -> Res<course::present::Presented> {
    present(&record(c, id)?, &PresentOptions { pit_lane: true, ..Default::default() })
}

/// The lane as GT2's AI reads it in its whole numbers: how far the points it steers at stray from the line between the
/// marks, and how near they come to a wall; the same of the way from 25 m before each box to it on line 4.
fn as_read(k: &Course, l: &Lane, read: &AiLines, t: &ClassicTables) -> String {
    let walls = WallIndex::new(k);
    let way: Vec<_> = l.between(0, l.marks.len() - 1).collect();
    let mut scratch = Vec::new();
    let mut over = |from: f64, to: f64, f: &dyn Fn(i32) -> Option<(i32, i32)>| {
        let (mut stray, mut clear) = ((0.0f64, 0.0), (10.0f64, 0.0));
        let mut d = from;
        while d < to {
            if let Some((x, z)) = f((d * 65536.0) as i32) {
                let p = [f64::from(x) / 4096.0, f64::from(z) / 4096.0];
                let apart = |s: &course::pits::Step| (s.p[0] - p[0]).hypot(s.p[1] - p[1]);
                let Some(s) = way.iter().min_by(|a, b| apart(a).total_cmp(&apart(b))) else { break };
                // (samples are 2 m apart: the part along the line is at most 1 m)
                let off = (apart(s).powi(2) - 1.0).max(0.0).sqrt();
                let c = walls.clearance(p, s.height, 10.0, &mut scratch);
                if off > stray.0 {
                    stray = (off, d);
                }
                if c < clear.0 {
                    clear = (c, d);
                }
            }
            d += 1.0;
        }
        (stray, clear)
    };
    let lap = f64::from(read.course_length.0);
    let (a, b) = (l.at_m[0], l.at_m[l.at_m.len() - 1]);
    let line = over(a, b, &|d| read.point(t, AiLine::PitLine, 0, (f64::from(d) % lap) as i32));
    let boxes = over(l.at_m[3] - 25.0, l.at_m[8] + 5.0, &|d| read.pit_point(d));
    format!(
        "read: {:.1} m off it at {:.0}, {:.1} m from a wall at {:.0}; boxes {:.1} m from the line, {:.1} m from a wall at {:.0}",
        line.0.0, line.0.1, line.1.0, line.1.1, boxes.0.0, boxes.1.0, boxes.1.1
    )
}

/// The lane's bends tighter than `most` m: from and to (course distance), the tightest radius, the zone (`p`: pit).
fn bends(l: &Lane, most: f64) -> String {
    let n = l.way.len();
    let mut out: Vec<(f64, f64, f64, bool)> = Vec::new();
    for k in l.marks[0]..=l.marks[l.marks.len() - 1] {
        let (s, r) = (&l.way[k % n], course::pits::radius(&l.way, k));
        let d = s.d + if k >= n { l.way[n - 1].d - l.way[0].d } else { 0.0 };
        match out.last_mut() {
            Some(b) if r < most && d - b.1 < 5.0 => (b.1, b.2, b.3) = (d, b.2.min(r), b.3 || s.pit),
            _ if r < most => out.push((d, d, r, s.pit)),
            _ => {}
        }
    }
    let last = l.marks[l.marks.len() - 1];
    let off = (l.marks[8]..=last).rev().find(|&k| l.way[k % n].pit).map_or(0, |z| (last - z) * 2);
    format!("[{off} m past the zone] ") + &out.iter().map(|b| format!("{:.0}-{:.0} R{:.0}{}", b.0, b.1, b.2, if b.3 { "p" } else { "" })).collect::<Vec<_>>().join(", ")
}

/// The pit lane of every imported course that has one on the disc (`only`: the endurance events', or IDs with commas),
/// or what is wrong with it.
pub fn lanes(c: &Ctx, out: &Path, only: Option<&str>) -> Res<()> {
    let on = endurance(&Book::read(&c.roots));
    let ids: Vec<String> = match only {
        None => with_lines(c)?,
        Some("endurance") => on.into_keys().collect(),
        Some(w) => w.split(',').map(str::to_string).collect(),
    };
    let rows = c.each(&ids, |_, id| -> Res<(bool, String)> {
        let pr = presented(c, id)?;
        Ok(match &pr.pits {
            Err(e) => (false, format!("{id}\tnone\t{e}")),
            Ok(l) => {
                let t = &c.data.tables;
                let read = profile_classic::ai::lines::build_from_course(&pr.course, &t.line_fallback, &t.classic, [0; 10]);
                let four = read.lines[4].as_ref().ok_or("no line 4")?;
                let strays = as_read(&pr.course, l, &read, &t.classic);
                let ground: Vec<i8> = four.nodes[..four.count].iter().map(|n| n.surface).collect();
                (true, format!(
                    "{id}\tlane\t{}\t{strays}\t{}\t{}\tground {ground:?}",
                    l.summary(),
                    bends(l, 60.0),
                    l.at_m.iter().map(|d| format!("{d:.0}")).collect::<Vec<_>>().join(" ")
                ))
            }
        })
    })?;
    let mut t = String::new();
    let mut n = 0;
    for (id, r) in ids.iter().zip(rows) {
        let (ok, r) = r.unwrap_or_else(|e| (false, format!("{id}\tWRONG\t{e}")));
        n += usize::from(ok);
        println!("{r}");
        let _ = writeln!(t, "{r}");
    }
    println!("{n} of {} with a lane", ids.len());
    std::fs::write(out, t).map_err(|e| format!("{}: {e}", out.display()))
}

/// The imported courses whose record has both pit lines.
fn with_lines(c: &Ctx) -> Res<Vec<String>> {
    let mut out = Vec::new();
    for r in c.roots.iter().skip(1) {
        let o = ovol::io::Ovol::open(r).map_err(|e| format!("{}: {e}", r.display()))?;
        for (_, v) in &o.volumes {
            for row in (0..v.index.len()).map(|k| v.index.row(k)).filter(|r| r.kind == Kind::Physics.tag()) {
                let id = v.index.id(row.id).to_string();
                let p: Physics = v.read_record_row(&row).map_err(|e| format!("{id}: {e}"))?;
                if [3, 4].iter().all(|k| p.ai_lines.iter().any(|l| l.kind == *k && !l.nodes.is_empty())) {
                    out.push(id);
                }
            }
        }
    }
    out.sort();
    out.dedup();
    Ok(out)
}

/// Course `k` as text, meters in the AI nodes' frame: `F` road triangles (surface, pit zone), `W` walls, `S` sections,
/// `G` grid, `L kind` the lines' samples, `N kind` their nodes.
pub fn text(k: &Course) -> String {
    const U: f64 = 65536.0;
    let mut t = String::new();
    for s in &k.sections {
        let o = s.centre.map(|x| f64::from(x & (0xFFC0_0000u32 as i32)));
        let p = |i: u16| {
            let v = s.vertices.get(usize::from(i)).copied().unwrap_or_default();
            [(o[0] + f64::from(v.x) * 1024.0) / U, -(o[2] + f64::from(v.z) * 1024.0) / U]
        };
        for f in &s.faces {
            let q: Vec<[f64; 2]> = f.v[..if f.quad { 4 } else { 3 }].iter().map(|&i| p(i)).collect();
            let _ = write!(t, "F {} {}", f.surface, f.zone >> 1 & 1);
            for k in if f.quad { vec![0, 1, 3, 2] } else { vec![0, 1, 2] } {
                let _ = write!(t, " {:.2} {:.2}", q[k][0], q[k][1]);
            }
            t.push('\n');
        }
        for w in &s.walls {
            let (a, b) = (p(w.a), p(w.b));
            let _ = writeln!(t, "W {:.2} {:.2} {:.2} {:.2}", a[0], a[1], b[0], b[1]);
        }
        let (a, n) = (s.plane_point, s.plane_normal);
        let _ = writeln!(
            t,
            "S {:.1} {:.2} {:.2} {:.3} {:.3}",
            f64::from(s.distance) / U,
            f64::from(a[0]) / U,
            -f64::from(a[2]) / U,
            f64::from(n[0]) / 4096.0,
            -f64::from(n[2]) / 4096.0
        );
    }
    for g in &k.grid_slots {
        let _ = writeln!(t, "G {:.2} {:.2}", f64::from(g[0]) / U, -f64::from(g[2]) / U);
    }
    for (n, l) in k.ai_lines.iter().enumerate() {
        let Some(l) = l.as_ref().filter(|_| n != 5) else { continue };
        let _ = write!(t, "L {n}");
        for s in sample(l, n != 4 && !k.point_to_point) {
            let _ = write!(t, " {:.2} {:.2}", s.p[0], s.p[1]);
        }
        let _ = write!(t, "\nN {n}");
        for a in l {
            let _ = write!(t, " {:.2} {:.2}", f64::from(a.x) / 4096.0, f64::from(a.z) / 4096.0);
        }
        t.push('\n');
    }
    t
}

/// [`text`] of each course of `ids` (commas) in the folder `dir`, as the record has it and as a race does (`-race`).
pub fn dump(c: &Ctx, dir: &Path, ids: &str) -> Res<()> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let ids: Vec<String> = match ids {
        "endurance" => endurance(&Book::read(&c.roots)).into_keys().collect(),
        _ => ids.split(',').map(str::to_string).collect(),
    };
    let write = |f: String, k: &Course| std::fs::write(dir.join(f), text(k)).map_err(|e| e.to_string());
    let one = |id: &String| {
        write(format!("{id}.txt"), &raw(c, id)?)?;
        let pr = presented(c, id)?;
        write(format!("{id}-race.txt"), &pr.course)?;
        // line 3 as GT2 reads it: course distance, place
        let t = &c.data.tables;
        let read = profile_classic::ai::lines::build_from_course(&pr.course, &t.line_fallback, &t.classic, [0; 10]);
        let Ok(l) = &pr.pits else { return Ok(()) };
        let mut rows = String::new();
        for d in l.at_m[0] as i32..l.at_m[l.at_m.len() - 1] as i32 {
            let at = (i64::from(d) << 16) % i64::from(read.course_length.0);
            if let Some((x, z)) = read.point(&t.classic, AiLine::PitLine, 0, at as i32) {
                let _ = writeln!(rows, "{d}\t{:.2}\t{:.2}", f64::from(x) / 4096.0, f64::from(z) / 4096.0);
            }
        }
        std::fs::write(dir.join(format!("{id}-read.tsv")), rows).map_err(|e| e.to_string())
    };
    for r in c.each(&ids, |_, id| one(id))? {
        if let Err(e) = r {
            println!("WRONG {e}");
        }
    }
    Ok(())
}

/// What one car did in a trial.
#[derive(Clone, Default)]
struct Ran {
    /// The clock at each lap line, s, and whether the lap had time in the pits.
    laps: Vec<(f64, bool)>,
    stops: usize,
    /// Times it took the way into the pits and drove on the road again after.
    entries: usize,
    back: usize,
    /// The longest way through the pits from entry to road, s, the stop in it.
    longest_s: f64,
    /// Seconds it stood still in the pits without its stop, and elsewhere (recovering, or wedged).
    stood_pit_s: f64,
    stood_s: f64,
    /// It is in the pits still, or stands, at the end.
    stuck: bool,
    finish: Option<f64>,
}

/// The race of an endurance event on `course`, or, where none of them can be raced yet, Arcade's Single Race there with
/// tire wear.
fn session(
    c: &Ctx,
    m: &mut Maker<'_>,
    (book, pool): (&Book, &Pool),
    course: &str,
    (p, wear, seed): (Profile, bool, u32),
) -> Res<(String, RaceSession)> {
    let here = |e: &&Event| e.kind == EventKind::Endurance && e.races.iter().any(|r| r.course.as_deref() == Some(course));
    let controls = Controls { pit_lanes: wear, ..controls(p, true) };
    let on = |req: &DriveRequest| c.race(req, &controls);
    if let Some(e) = book.events.iter().filter(here).find(|e| title::not_yet(e).is_none()) {
        let count = usize::from(title::cars(title::race_of(e, 0)?)) - 1;
        let field = fields::draw_on(m, &c.roots, pool, e, count, seed, p, true)?.field;
        let car = entry(e, pool, p).ok_or("no car to enter it with")?;
        let code = EventCode::new(&e.id).ok_or("no code")?;
        let req = DriveRequest {
            course: Some(course.into()),
            car: Some(car.id.clone()),
            mode: RaceMode::Event { code, seed, round: 0 },
            field: Some(field),
            ..Default::default()
        };
        return Ok((e.id.clone(), on(&req)?));
    }
    let req = DriveRequest {
        course: Some(course.into()),
        car: Some("gt2-dvpgn".into()),
        mode: RaceMode::Single { laps: 255, level: race::field::Level::Normal, seed },
        tires: if wear { TireChoice::On } else { TireChoice::Off },
        ..Default::default()
    };
    Ok(("single race, 255 laps".into(), on(&req)?))
}

/// The race driven by the AI, the player's car too, until the first car has driven `km` or all have finished.
/// The first cars off their way in the pits have every car's last 40 s written into `trail-N.tsv` files beside `trail`.
fn drive(s: &mut RaceSession, km: f64, lap_m: f64, trail: &Path) -> Vec<Ran> {
    s.model.set_autopilot(true);
    let n = s.model.world().cars.laps.rows.len();
    let mut out = vec![Ran::default(); n];
    let (mut since, mut timer, mut lap) = (vec![None; n], vec![0u16; n], vec![0i16; n]);
    let mut pitted = vec![false; n];
    let (mut still, mut off) = (vec![0.0; n], vec![0.0; n]);
    let mut rows: std::collections::VecDeque<String> = Default::default();
    let mut trails = 0;
    let mut last = s.model.race().clock;
    let mut first_home = None;
    while last < 14.0 * 3600.0 {
        s.model.tick(&[physics::DriverInput::default()]);
        let now = s.model.race().clock;
        let (w, dt) = (s.model.world(), now - last);
        last = now;
        for k in 0..n {
            let (r, l, o) = (&w.cars.race_state.rows[k], &w.cars.laps.rows[k], &mut out[k]);
            if l.lap > lap[k] {
                (lap[k], pitted[k]) = (l.lap, {
                    o.laps.push((now, pitted[k]));
                    false
                });
            }
            if l.finish_time.is_some() {
                o.finish = o.finish.or(Some(now));
                continue;
            }
            let pits = matches!(r.state, RaceState::PitEntry | RaceState::PitLane | RaceState::PitExit);
            pitted[k] |= pits;
            match (pits, since[k]) {
                (true, None) => {
                    since[k] = Some(now);
                    o.entries += 1;
                }
                (false, Some(t)) => {
                    since[k] = None;
                    o.back += 1;
                    o.longest_s = o.longest_s.max(now - t);
                }
                _ => {}
            }
            if r.pit_timer > 0 && timer[k] == 0 {
                o.stops += 1;
                if o.stops == 9 {
                    println!("  again and again: {}", standing(w, k, now));
                    let _ = std::fs::write(trail.with_extension("again.tsv"), rows.iter().cloned().collect::<String>());
                }
            }
            timer[k] = r.pit_timer;
            let stands = now > 15.0 && r.pit_timer == 0 && f64::from(w.cars.body.rows[k].speed.0).abs() < 2000.0;
            still[k] = if stands { still[k] + dt } else { 0.0 };
            let wild = pits && w.cars.ai.rows[k].recovery != Recovery::Normal;
            off[k] = if wild { off[k] + dt } else { 0.0 };
            if off[k] >= 3.0 && off[k] - dt < 3.0 && trails < 3 {
                trails += 1;
                let _ = std::fs::write(trail.with_extension(format!("{trails}.tsv")), rows.iter().cloned().collect::<String>());
            }
            let minute = !pits && stands && o.stood_s % 60.0 + dt >= 60.0 && o.stood_s < 300.0;
            if still[k] >= 15.0 && still[k] - dt < 15.0 || minute {
                println!("  {}", standing(w, k, now));
            }
            if stands && pits {
                o.stood_pit_s += dt;
            } else if stands {
                o.stood_s += dt;
            }
        }
        if (now * 10.0) as u64 != ((now - dt) * 10.0) as u64 {
            rows.push_back((0..n).map(|k| now_at(w, k, now)).collect());
            if rows.len() > 400 {
                rows.pop_front();
            }
        }
        let home = w.cars.laps.rows.iter().filter(|l| l.finish_time.is_some()).count();
        if home > 0 && first_home.is_none() {
            first_home = Some(now);
        }
        let done = lap.iter().max().is_some_and(|&l| f64::from(l) * lap_m >= km * 1000.0);
        if home == n || done || first_home.is_some_and(|t| now > t * 1.25 + 30.0) {
            break;
        }
    }
    for k in 0..n {
        out[k].stuck = still[k] > 30.0 || since[k].is_some_and(|t| last - t > 300.0);
    }
    out
}

/// A trail's row: clock, car, state, line, recovery, place, heading, km/h, course distance, walls touched.
fn now_at(w: &profile_classic::World<profile_classic::Classic>, k: usize, now: f64) -> String {
    let c = &w.cars;
    let (b, a) = (&c.body.rows[k], &c.ai.rows[k]);
    format!(
        "{now:.1}\t{k}\t{:?}\t{:?}\t{:?}\t{:.2}\t{:.2}\t{}\t{:.0}\t{:.1}\t{}\n",
        c.race_state.rows[k].state,
        a.line,
        a.recovery,
        f64::from(b.position.x.0) / 4096.0,
        f64::from(b.position.y.0) / 4096.0,
        b.heading.0 & 0xFFF,
        f64::from(b.speed.0) / 4096.0 * 3.6,
        f64::from(c.progress.rows[k].distance.0) / 65536.0,
        c.contacts.rows[k].wall_result
    )
}

/// Where car `k` stands in the pits and what holds it.
fn standing(w: &profile_classic::World<profile_classic::Classic>, k: usize, now: f64) -> String {
    let c = &w.cars;
    let (b, r) = (&c.body.rows[k], &c.race_state.rows[k]);
    let at = |i: usize| [c.body.rows[i].position.x.0, c.body.rows[i].position.y.0].map(|x| f64::from(x) / 4096.0);
    let p = at(k);
    let near = (0..c.body.rows.len()).filter(|&i| i != k).map(|i| ((at(i)[0] - p[0]).hypot(at(i)[1] - p[1]), i));
    let near = near.min_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or((0.0, 0));
    let lane = w.race.ai_lines.lines[4].as_ref();
    let mark = |i: usize| lane.and_then(|l| l.nodes.get(i)).map_or(0.0, |n| f64::from(n.distance.0) / 65536.0);
    let bx = usize::from(r.pit_box_node);
    format!(
        "at {now:.0} s car {k} stands in {:?} at {:.1} m ({:.1}, {:.1}) heading {} (its box {bx} at {:.1} m, {:?}), line {:?}, recovery {:?}, walls {}, car {} at {:.1} m, tires' grip {:?} of 4096",
        r.state,
        f64::from(c.progress.rows[k].distance.0) / 65536.0,
        p[0],
        p[1],
        b.heading.0 & 0xFFF,
        mark(bx),
        lane.and_then(|l| l.nodes.get(bx)).map(|n| (n.x.0 / 4096, n.z.0 / 4096, n.heading & 0xFFF)),
        c.ai.rows[k].line,
        c.ai.rows[k].recovery,
        c.contacts.rows[k].wall_result,
        near.1,
        near.0,
        c.tires.rows[k].wear_grip.0.map(|g| g.0)
    )
}

fn middle(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(0.0)
}

/// `mixed-cars pits races OUT.tsv KM [IDS | endurance [SEEDS]]`: on every endurance course the first event of it driven
/// by the AI for `km` kilometers (0: to the finish) on both physics, with its pit lane and tire wear and as it was
/// without: stops, the way back to the road, cars that stand, laps.
pub fn races(c: &Ctx, out: &Path, km: &str, ids: Option<&str>, seeds: u32) -> Res<()> {
    let km: f64 = km.parse().map_err(|_| "KM: a number")?;
    let km = if km == 0.0 { f64::MAX } else { km };
    let (book, pool) = (Book::read(&c.roots), Pool::read(&c.roots));
    let ids: Vec<String> = match ids {
        None | Some("endurance") => endurance(&book).into_keys().collect(),
        Some(w) => w.split(',').map(str::to_string).collect(),
    };
    let mut work = Vec::new();
    for id in &ids {
        for p in Profile::ALL {
            for seed in 1..=seeds {
                work.extend([(id, p, true, seed), (id, p, false, seed)]);
            }
        }
    }
    let rows = c.each(&work, |m, (id, p, wear, seed)| -> Res<(String, Vec<Ran>)> {
        let (what, mut s) = session(c, m, (&book, &pool), id, (*p, *wear, *seed))?;
        let lap_m = f64::from(s.model.world().race.timing.length.0) / 65536.0;
        let trail = out.with_file_name(format!("trail-{id}-{}-{seed}", p.name()));
        let ran = drive(&mut s, km, lap_m, &trail);
        println!("{id} {} {}: done at {:.0} s", p.name(), if *wear { "pits" } else { "no wear" }, s.model.race().clock);
        Ok((what, ran))
    })?;
    let mut t = String::from(
        "course\trace\tphysics\tpits\tseed\tcar\tlaps\tstops\tentries\tback\tlongest_s\tstood_pit_s\tstood_s\tstuck\tfinish_s\tlap_s\tpit_lap_s\n",
    );
    for ((id, p, wear, seed), r) in work.iter().zip(rows) {
        let (what, ran) = match r {
            Ok(r) => r,
            Err(e) => {
                println!("WRONG {id} {}: {e}", p.name());
                continue;
            }
        };
        let lap_times = |r: &Ran, pit: bool| {
            let of = |w: &[(f64, bool)]| (w[1].1 == pit && w[0].1 <= pit).then_some(w[1].0 - w[0].0);
            middle(r.laps.windows(2).filter_map(of).collect())
        };
        for (k, r) in ran.iter().enumerate() {
            let _ = writeln!(
                t,
                "{id}\t{what}\t{}\t{}\t{seed}\t{k}\t{}\t{}\t{}\t{}\t{:.1}\t{:.1}\t{:.1}\t{}\t{}\t{:.2}\t{:.2}",
                p.name(),
                if *wear { "on" } else { "off" },
                r.laps.len(),
                r.stops,
                r.entries,
                r.back,
                r.longest_s,
                r.stood_pit_s,
                r.stood_s,
                u8::from(r.stuck),
                r.finish.map_or("-".into(), |t| format!("{t:.0}")),
                lap_times(r, false),
                lap_times(r, true)
            );
        }
        let sum = |f: &dyn Fn(&Ran) -> usize| ran.iter().map(f).sum::<usize>();
        let laps: Vec<f64> = ran.iter().map(|r| lap_times(r, false)).collect();
        println!(
            "{id}\t{}\t{}\tstops {} of {} entries, {} back, longest {:.0} s, stood in the pits {:.0} s, elsewhere {:.0} s, {} stuck, lap {:.1} s, {} laps",
            p.name(),
            if *wear { "pits" } else { "none" },
            ran.iter().map(|r| r.stops.to_string()).collect::<Vec<_>>().join("+"),
            sum(&|r| r.entries),
            sum(&|r| r.back),
            ran.iter().map(|r| r.longest_s).fold(0.0, f64::max),
            ran.iter().map(|r| r.stood_pit_s).sum::<f64>(),
            ran.iter().map(|r| r.stood_s).sum::<f64>(),
            sum(&|r| usize::from(r.stuck)),
            middle(laps),
            ran.iter().map(|r| r.laps.len()).max().unwrap_or(0)
        );
    }
    std::fs::write(out, t).map_err(|e| format!("{}: {e}", out.display()))
}
