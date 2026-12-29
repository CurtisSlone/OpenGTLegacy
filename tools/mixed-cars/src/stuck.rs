//! Where the AI's cars come to a stand on a course, and what went before: each car alone and
//! with five rivals, slow to fast, on both physics. The course's own side of it (the line against the walls, its
//! corners) is in the columns of the line.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::path::Path;

use game::mixed::data::{Pool, Profile};
use game::race::{DriveRequest, RaceMode};
use physics::PhysicsModel;

use crate::titles::controls;
use crate::{Ctx, Res};

/// Below this a car stands, m/s; it counts after [`STAND_S`].
const STAND_MPS: f64 = 1.5;
const STAND_S: f64 = 5.0;
/// How far back the approach is looked at, seconds.
const BEFORE_S: f64 = 10.0;
const LAPS: i16 = 3;
/// How far out a wall is looked for, the record's meters.
const ROOM_M: f64 = 30.0;

/// A car at one moment.
#[derive(Clone, Copy, Default)]
struct At {
    t: f64,
    /// Course distance, the record's meters.
    d: f64,
    /// From the line's point at the same distance, the record's meters.
    off: f64,
    speed: f64,
    /// The AI's target speed for the stretch it is on, m/s.
    want: f64,
    /// Radius of the line there, the record's meters (0: straight).
    radius: f64,
    wall: u8,
    /// To the nearest other car, meters.
    near: f64,
    recovery: u8,
    line: usize,
}

/// `mixed-cars stuck OUT.tsv IDS [CARS]`: IDS course IDs with commas, CARS how many cars from slow to fast.
pub fn stuck(c: &Ctx, out: &Path, ids: &str, cars: u32) -> Res<()> {
    let pool = Pool::read(&c.roots);
    let mut paced: Vec<(f64, &str)> =
        pool.cars.iter().filter_map(|k| k.pace[0].as_ref().map(|t| (t.0[0], k.id.as_str()))).collect();
    paced.sort_by(|a, b| b.0.total_cmp(&a.0));
    let cars = cars.max(1) as usize;
    let cars: Vec<&str> = (0..cars).map(|k| paced[(2 * k + 1) * paced.len() / (2 * cars)].1).collect();
    println!("cars, slow to fast: {}", cars.join(" "));
    let mut work = Vec::new();
    for id in ids.split(',') {
        for car in &cars {
            for p in Profile::ALL {
                work.extend([(id, *car, p, true), (id, *car, p, false)]);
            }
        }
    }
    let rows = c.each(&work, |_, (id, car, p, alone)| -> Res<(String, usize, usize)> { run(c, id, car, *p, *alone) })?;
    let mut t = String::from(
        "course\tcar\tphysics\tfield\twho\tat_m\toff_line_m\tnear_car_m\trecovery\tline\tfirst_touch\ttouch_m\ttouch_speed\ttouch_want\ttouch_off_m\ttouch_radius_m\tmax_over_want\tmax_off_m\n",
    );
    for ((id, car, p, alone), r) in work.iter().zip(rows) {
        let field = if *alone { "alone" } else { "field" };
        match r {
            Ok((text, round, n)) => {
                t.push_str(&text);
                let _ = writeln!(t, "{id}\t{car}\t{}\t{field}\tround\t{round}/{n}", p.name());
            }
            Err(e) => println!("{id} {car} {} {field}: {e}", p.name()),
        }
    }
    std::fs::write(out, t).map_err(|e| format!("{}: {e}", out.display()))
}

fn run(c: &Ctx, id: &str, car: &str, p: Profile, alone: bool) -> Res<(String, usize, usize)> {
    let mode = match alone {
        true => RaceMode::Free,
        false => RaceMode::Single { laps: LAPS as u8, level: race::field::Level::Normal, seed: 1 },
    };
    let req = DriveRequest { course: Some(id.into()), car: Some(car.into()), mode, ..DriveRequest::default() };
    let mut s = c.race(&req, &controls(p, false))?;
    s.model.set_autopilot(true);
    let k = s.draw.frame.map_or(1.0, |m| f64::from(m[0][0]));
    let n = s.model.cars().len();
    let mut before: Vec<VecDeque<At>> = vec![VecDeque::new(); n];
    let mut stood = vec![None::<f64>; n];
    let mut out = String::new();
    while s.model.race().clock < 900.0 {
        s.model.tick(&[physics::DriverInput::default()]);
        let t = s.model.race().clock;
        let w = s.model.world();
        if w.cars.laps.rows.iter().all(|l| l.lap > LAPS || l.finish_time.is_some()) {
            break;
        }
        let cars = s.model.cars();
        for i in 0..n {
            let (st, body) = (&w.cars.ai.rows[i], &w.cars.body.rows[i]);
            let dist = w.cars.progress.rows[i].distance.0;
            let point = w.race.ai_lines.point(&c.data.tables.classic, st.line, usize::from(st.next_node), dist);
            let (x, z) = (f64::from(body.position.x.0) / 4096.0, f64::from(body.position.y.0) / 4096.0);
            let off = point.map_or(0.0, |(a, b)| (f64::from(a) / 4096.0 - x).hypot(f64::from(b) / 4096.0 - z) / k);
            let near = (0..n).filter(|j| *j != i).map(|j| {
                let o = &w.cars.body.rows[j].position;
                (f64::from(o.x.0) / 4096.0 - x).hypot(f64::from(o.y.0) / 4096.0 - z) / k
            });
            let radius = w.race.ai_lines.get(st.line).map_or(0.0, |l| {
                let j = (usize::from(st.next_node) + l.count - 1) % l.count;
                f64::from(l.node(j).radius) / 4096.0 / k
            });
            let at = At {
                t,
                d: f64::from(dist) / 65536.0 / k,
                off,
                speed: cars[i].speed,
                want: f64::from(st.speed_here.0) / 4096.0,
                radius,
                wall: w.cars.contacts.rows[i].wall_result,
                near: near.fold(999.0, f64::min),
                recovery: st.recovery.code(),
                line: st.line as usize,
            };
            before[i].push_back(at);
            while before[i].front().is_some_and(|a| t - a.t > BEFORE_S + STAND_S) {
                before[i].pop_front();
            }
            let done = w.cars.laps.rows[i].finish_time.is_some();
            if at.speed.abs() > STAND_MPS || t < 8.0 || done {
                stood[i] = None;
                continue;
            }
            let since = *stood[i].get_or_insert(t);
            if since < 0.0 || t - since < STAND_S {
                continue;
            }
            stood[i] = Some(-1.0);
            // the first touch of the approach that ended here
            let come: Vec<&At> = before[i].iter().filter(|a| a.t <= since).collect();
            let touch = come.iter().find(|a| a.wall != 0 || a.near < 2.2);
            let z = At::default();
            let f = touch.copied().unwrap_or(&z);
            let what = touch.map_or("none", |a| if a.wall != 0 { "wall" } else { "car" });
            let upto = || come.iter().filter(|a| touch.is_none_or(|f| a.t <= f.t));
            let over = upto().map(|a| a.speed - a.want).fold(-99.0, f64::max);
            let far = upto().map(|a| a.off).fold(0.0, f64::max);
            let _ = writeln!(
                out,
                "{id}\t{car}\t{}\t{}\t{i}\t{:.0}\t{:.1}\t{:.1}\t{}\t{}\t{what}\t{:.0}\t{:.1}\t{:.1}\t{:.1}\t{:.0}\t{over:.1}\t{far:.1}",
                p.name(),
                if alone { "alone" } else { "field" },
                at.d, at.off, at.near, at.recovery, at.line, f.d, f.speed, f.want, f.off, f.radius
            );
        }
    }
    let round = s.model.world().cars.laps.rows.iter().filter(|l| l.lap > LAPS || l.finish_time.is_some()).count();
    Ok((out, round, n))
}

/// `mixed-cars follow COURSE CAR PHYSICS FROM TO`: one AI car alone over FROM to TO meters of its first two laps, every
/// tenth of a second: what it does against what its line asks; the line's nodes there first.
pub fn follow(c: &Ctx, id: &str, car: &str, p: Profile, from: f64, to: f64) -> Res<()> {
    let req = DriveRequest {
        course: Some(id.into()),
        car: Some(car.into()),
        mode: RaceMode::Free,
        ..DriveRequest::default()
    };
    let mut s = c.race(&req, &controls(p, false))?;
    s.model.set_autopilot(true);
    let k = s.draw.frame.map_or(1.0, |m| f64::from(m[0][0]));
    let fp = |v: i32| f64::from(v) / 4096.0;
    for (l, line) in s.model.world().race.ai_lines.lines.iter().enumerate() {
        let Some(line) = line else { continue };
        for (j, n) in line.nodes.iter().take(line.count).enumerate() {
            let d = f64::from(n.distance.0) / 65536.0 / k;
            if d >= from - 60.0 && d <= to {
                println!("line {l} node {j} at {d:.0} m radius {:.1} m surface {} bank {}", fp(n.radius) / k, n.surface, n.bank);
            }
        }
    }
    let at = |s: &game::race::RaceSession| f64::from(s.model.world().cars.progress.rows[0].distance.0) / 65536.0 / k;
    println!("at_m\tx\tz\toff_m\tspeed\there\tnext\tmode\tsteer\tthrottle\tbrake\twall\trecovery\tline");
    while s.model.race().clock < 900.0 && s.model.world().cars.laps.rows[0].lap < 3 {
        for _ in 0..12 {
            s.model.tick(&[physics::DriverInput::default()]);
        }
        let d = at(&s);
        if d < from || d > to {
            continue;
        }
        let w = s.model.world();
        let (st, b, car) = (&w.cars.ai.rows[0], &w.cars.body.rows[0], &s.model.cars()[0]);
        let dist = w.cars.progress.rows[0].distance.0;
        let off = w
            .race
            .ai_lines
            .point(&c.data.tables.classic, st.line, usize::from(st.next_node), dist)
            .map_or(0.0, |(x, z)| (fp(x) - fp(b.position.x.0)).hypot(fp(z) - fp(b.position.y.0)) / k);
        let place = s.draw.frame.map_or(car.draw_position, |m| {
            std::array::from_fn(|a| (car.draw_position[a] - f64::from(m[3][a])) / f64::from(m[0][0]))
        });
        println!(
            "{d:.1}\t{:.1}\t{:.1}\t{off:.1}\t{:.1}\t{:.1}\t{:.1}\t{:?}\t{:.2}\t{:.2}\t{:.2}\t{}\t{}\t{}",
            place[0],
            place[2],
            car.speed,
            fp(st.speed_here.0),
            fp(st.speed_next.0),
            st.mode,
            car.wheels[0].steer.to_degrees(),
            f64::from(w.cars.control.rows[0].throttle.0) / 4096.0,
            f64::from(w.cars.control.rows[0].brake.0) / 4096.0,
            w.cars.contacts.rows[0].wall_result,
            st.recovery.code(),
            st.line as usize
        );
    }
    Ok(())
}

/// `mixed-cars corners OUT.tsv CAR COURSES`: how wide one AI car alone runs of its line in and after each bend of its
/// second lap. COURSES with commas, GT2's own by their file names (`laguna`).
pub fn corners(c: &Ctx, out: &Path, car: &str, courses: &str) -> Res<()> {
    let work: Vec<(&str, Profile)> = courses.split(',').flat_map(|id| Profile::ALL.map(|p| (id, p))).collect();
    let rows = c.each(&work, |_, (id, p)| bends(c, id, car, *p))?;
    let mut t = String::from("course\tphysics\tbend\tat_m\tradius_m\tturn_deg\twant\tspeed\toutside_m\tinside_m\tgap_m\tother_way\twall\troom_m\tentry\tspan_before_m\n");
    for ((id, p), r) in work.iter().zip(rows) {
        match r {
            Ok(r) => t.push_str(&r),
            Err(e) => println!("{id} {}: {e}", p.name()),
        }
    }
    std::fs::write(out, t).map_err(|e| format!("{}: {e}", out.display()))
}

fn bends(c: &Ctx, id: &str, car: &str, p: Profile) -> Res<String> {
    let req = DriveRequest {
        course: Some(id.into()),
        car: Some(car.into()),
        mode: RaceMode::Free,
        ..DriveRequest::default()
    };
    let mut s = c.race(&req, &controls(p, false))?;
    s.model.set_autopilot(true);
    let k = s.draw.frame.map_or(1.0, |m| f64::from(m[0][0]));
    let fp = |v: i32| f64::from(v) / 4096.0;
    let n = s.model.world().race.ai_lines.get(s.model.world().cars.ai.rows[0].line).map_or(0, |l| l.count);
    // per node: the most outside, the most inside, the lowest speed, its target, walls, the least room outside the line
    let mut per = vec![(0.0f64, 0.0f64, 999.0f64, 0.0f64, 0u32, ROOM_M); n];
    let road = s.model.world().race.course.clone().ok_or("no course")?;
    // the speed at each node
    let mut entry = vec![None::<f64>; n];
    let walls = course::line_check::WallIndex::new(&road);
    let mut scratch = Vec::new();
    let mut nodes = Vec::new();
    while s.model.race().clock < 900.0 {
        s.model.tick(&[physics::DriverInput::default()]);
        let w = s.model.world();
        let lap = w.cars.laps.rows[0].lap;
        if lap > 2 {
            break;
        }
        if lap < 2 {
            continue;
        }
        let (st, b) = (&w.cars.ai.rows[0], &w.cars.body.rows[0]);
        let Some(l) = w.race.ai_lines.get(st.line) else { continue };
        if l.count != n {
            continue;
        }
        if nodes.is_empty() {
            nodes = l.nodes[..n].to_vec();
        }
        let dist = w.cars.progress.rows[0].distance.0;
        let at = |d: i32| w.race.ai_lines.point(&c.data.tables.classic, st.line, usize::from(st.next_node), d);
        let (Some(a), Some(q)) = (at(dist), at(dist.wrapping_add(1 << 16))) else { continue };
        let j = (usize::from(st.next_node) + n - 1) % n;
        entry[j].get_or_insert(s.model.cars()[0].speed);
        // the stretch after a bend, up to 20 m or the next one, counts to it
        let r = |j: usize| f64::from(nodes[j].radius);
        let since = f64::from(dist - nodes[j].distance.0) / 65536.0;
        let i = if r(j) == 0.0 && since < 20.0 { (j + n - 1) % n } else { j };
        let (tx, tz) = (fp(q.0 - a.0), fp(q.1 - a.1));
        let (dx, dz) = (fp(b.position.x.0 - a.0), fp(b.position.y.0 - a.1));
        let left = (tx * dz - tz * dx) / tx.hypot(tz).max(1e-6) / k;
        let wide = -left * r(i).signum();
        let m = &mut per[i];
        m.0 = m.0.max(wide);
        m.1 = m.1.max(-wide);
        m.2 = m.2.min(s.model.cars()[0].speed);
        if i == j {
            m.3 = fp(st.speed_here.0);
        }
        m.4 += u32::from(w.cars.contacts.rows[0].wall_result != 0);
        // out from the line at right angles to the first wall
        let (len, o) = (tx.hypot(tz).max(1e-6), -r(i).signum());
        let out = [-tz / len * o, tx / len * o];
        let p = [fp(a.0), fp(a.1)];
        let y = fp(b.position.z.0);
        let to = |m: f64| [p[0] + out[0] * m * k, p[1] + out[1] * m * k];
        let half = |m: &f64| walls.crosses(to(m - 0.5), to(*m), y, &mut scratch);
        m.5 = (1..=(ROOM_M * 2.0) as u32).map(|i| f64::from(i) * 0.5).find(half).unwrap_or(ROOM_M).min(m.5);
    }
    let mut t = String::new();
    for j in 0..nodes.len() {
        let r = f64::from(nodes[j].radius) / 4096.0 / k;
        if r == 0.0 || r.abs() > 80.0 || per[j].2 > 900.0 {
            continue;
        }
        let long = |a: usize, b: usize| f64::from(nodes[b].distance.0 - nodes[a].distance.0) / 65536.0 / k;
        let len = long(j, (j + 1) % n);
        let next = (1..n).map(|i| (j + i) % n).find(|&i| nodes[i].radius != 0).unwrap_or(j);
        let m = per[j];
        let _ = writeln!(
            t,
            "{id}\t{}\t{j}\t{:.0}\t{r:.1}\t{:.0}\t{:.1}\t{:.1}\t{:.1}\t{:.1}\t{:.0}\t{}\t{}\t{:.1}\t{:.1}\t{:.0}",
            p.name(),
            f64::from(nodes[j].distance.0) / 65536.0 / k,
            (len / r.abs()).to_degrees(),
            m.3, m.2, m.0, m.1,
            long((j + 1) % n, next),
            u8::from((nodes[next].radius < 0) != (nodes[j].radius < 0)),
            m.4,
            m.5,
            entry[j].unwrap_or(0.0),
            long((j + n - 1) % n, j)
        );
    }
    Ok(t)
}
