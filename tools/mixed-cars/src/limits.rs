//! What a car can do and what the computer driver asks of it: its grip measured on a flat plane on each
//! level, the grip GT2's rule for a bend's speed reckons with, and its lap alone against the same line driven at that grip.

use physics::RaceParts;
use std::f64::consts::TAU;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;

use course::fixtures::flat;
use game::race::{DriveRequest, RaceMode, RaceSession};
use classic_core::units::{Ang4096, PhysLen, Vec3};
use physics::PhysicsModel;
use physics::choice::Level;
use profile_classic::course::Course;

use crate::drivers::profile;
use crate::titles::{controls, on_dirt_tires};
use crate::{Ctx, Res};

const G: f64 = 9.8;

fn fp(v: i32) -> f64 {
    f64::from(v) / 4096.0
}

/// What a car can do, m/s and m/s2.
#[derive(Clone, Default)]
pub struct Grip {
    /// The most sideways pull held for a second, at three speeds.
    side: [(f64, f64); 3],
    /// Braking in a straight line, from 160 km/h to 30.
    brake: f64,
    /// Speeding up: the pull at each 5 m/s.
    pull: Vec<f64>,
    top: f64,
}

impl Grip {
    fn side_at(&self, v: f64) -> f64 {
        let s = &self.side;
        let k = usize::from(v > s[1].0);
        let f = ((v - s[k].0) / (s[k + 1].0 - s[k].0)).clamp(0.0, 1.5);
        s[k].1 + f * (s[k + 1].1 - s[k].1)
    }

    fn pull_at(&self, v: f64) -> f64 {
        let k = (v / 5.0) as usize;
        self.pull.get(k).copied().unwrap_or(0.0)
    }
}

#[derive(Clone, Copy, Default)]
pub struct Kin {
    pub speed: f64,
    yaw: f64,
    slide: f64,
}

pub(crate) fn car_request(c: &Ctx, id: &str, course: &str, dirt: bool) -> Res<DriveRequest> {
    Ok(DriveRequest {
        course: Some(course.into()),
        car: Some(id.into()),
        mode: RaceMode::Free,
        ..if dirt { on_dirt_tires(c, id)? } else { DriveRequest::default() }
    })
}

fn session(c: &Ctx, id: &str, course: &str, level: Level, dirt: bool) -> Res<RaceSession> {
    let mut k = controls(profile(level), false);
    k.physics = profiles::choice(level);
    c.race(&car_request(c, id, course, dirt)?, &k)
}

/// A drive on the plane from `kmh` (0: from a stand): `pad` gives steering (1 full right), throttle and brake till it gives none.
pub fn run(c: &Ctx, id: &str, level: Level, dirt: bool, plane: &Arc<Course>, kmh: i32, mut pad: impl FnMut(f64, Kin) -> Option<(f64, f64, f64)>) -> Res<Vec<(f64, Kin)>> {
    let mut s = session(c, id, "testline", level, dirt)?;
    {
        let w = s.model.world_mut();
        w.race.course = Some(plane.clone());
        let t = w.race.classic_tables.clone().ok_or("no tables")?;
        let cars = &mut w.cars;
        let height = cars.ground_plane.rows[0].height.0;
        let b = &mut cars.body.rows[0];
        b.position = Vec3 { x: PhysLen(200 * 4096), y: PhysLen(-250 * 4096), z: PhysLen(b.position.z.0 - height) };
        b.heading = Ang4096(0);
        b.previous_position_xz = [b.position.x, b.position.y];
        b.basis = profile_classic::physics::classic::body::euler_to_basis(&t, b.pitch.0.into(), b.roll.0.into(), 0);
        cars.ground_plane.rows[0].height = PhysLen(0);
        let g = &mut cars.wheel_ground.rows[0];
        for k in 0..4 {
            g.ground_height.0[k] = PhysLen(g.ground_height.0[k].0 - height);
            g.probe_height.0[k] = PhysLen(g.probe_height.0[k].0 - height * 16);
        }
        cars.ground.rows[0].section_hint = 0;
    }
    let (mut out, mut t, mut on, mut last) = (Vec::new(), 0.0, false, Kin::default());
    for _ in 0..40_000 {
        let p = if on { pad(t, last) } else { Some((0.0, 0.0, 0.0)) };
        let Some((steer, throttle, brake)) = p else { break };
        let was = s.model.race().clock;
        s.model.tick(&[physics::DriverInput { steer: steer as f32, throttle: throttle as f32, brake: brake as f32, ..Default::default() }]);
        let dt = s.model.race().clock - was;
        let w = s.model.world_mut();
        if w.race.hold.holding() {
            continue;
        }
        if !on {
            if kmh > 0 {
                profile_classic::physics::classic::start::rolling_start(&mut w.cars, 0, kmh);
            }
            on = true;
            continue;
        }
        t += dt;
        let b = &w.cars.body.rows[0];
        let (vx, vy) = (fp(b.velocity.x.0), fp(b.velocity.y.0));
        let (s, k) = (f64::from(b.heading.0) * TAU / 4096.0).sin_cos();
        let (u, v) = (-vx * s + vy * k, -vx * k - vy * s);
        last = Kin { speed: vx.hypot(vy), yaw: f64::from(b.yaw_rate.0) * TAU / 524_288.0, slide: if vx.hypot(vy) > 4.0 { v.atan2(u).to_degrees() } else { 0.0 } };
        out.push((dt, last));
        if fp(b.position.x.0).abs().max(fp(b.position.y.0).abs()) > 505.0 {
            break;
        }
    }
    Ok(out)
}

/// The grip of car `id` on `surface`.
fn grip(c: &Ctx, id: &str, level: Level, dirt: bool, surface: u8) -> Res<Grip> {
    let plane = Arc::new(flat(surface));
    let mut g = Grip::default();
    for (k, kmh) in [60.0f64, 100.0, 160.0].into_iter().enumerate() {
        let hold = |v: f64| (0.3 + 0.1 * (kmh - v * 3.6)).clamp(0.0, 1.0);
        let r = run(c, id, level, dirt, &plane, kmh as i32, |t, k| (t < 9.0).then_some((-(t / 8.0).min(1.0), hold(k.speed), 0.0)))?;
        // (held for a second, while it neither slides nor has slowed by more than a sixth)
        let mut best = 0.0f64;
        let mut from = 0;
        let (mut sum, mut time) = (0.0, 0.0);
        let pull = |x: &(f64, Kin)| if x.1.slide.abs() < 20.0 && x.1.speed * 3.6 > kmh * 0.83 { x.1.speed * x.1.yaw.abs() } else { 0.0 };
        for x in &r {
            (sum, time) = (sum + pull(x) * x.0, time + x.0);
            while time > 1.0 {
                best = best.max(sum / time);
                (sum, time) = (sum - pull(&r[from]) * r[from].0, time - r[from].0);
                from += 1;
            }
        }
        g.side[k] = (kmh / 3.6, best);
    }
    let r = run(c, id, level, dirt, &plane, 165, |t, k| (t < 0.1 || (t < 20.0 && k.speed > 2.0)).then_some((0.0, 0.0, 1.0)))?;
    let part: Vec<_> = r.iter().filter(|x| (8.0..44.0).contains(&x.1.speed)).collect();
    let time: f64 = part.iter().map(|x| x.0).sum();
    g.brake = part.first().zip(part.last()).map_or(0.0, |(a, b)| (a.1.speed - b.1.speed) / time.max(0.1));
    // (the plane is 750 m long that way: a stretch from each of several speeds)
    g.pull = vec![0.0; 20];
    for from in [0, 60, 120, 180, 240, 300] {
        let r = run(c, id, level, dirt, &plane, from, |t, _| (t < 30.0).then_some((0.0, 1.0, 0.0)))?;
        // (per band: how long it was in it, the speed it came in with and the last one)
        let mut band = vec![(0.0, None::<f64>, 0.0); 20];
        for x in r.iter().skip(5) {
            let b = &mut band[((x.1.speed / 5.0) as usize).min(19)];
            *b = (b.0 + x.0, b.1.or(Some(x.1.speed)), x.1.speed);
        }
        for (k, b) in band.iter().enumerate() {
            if let (true, Some(first)) = (b.0 > 0.15 && g.pull[k] == 0.0, b.1) {
                g.pull[k] = ((b.2 - first) / b.0).max(0.0);
            }
        }
        // (where it no longer speeds up from a rolling start it is at its top)
        let end = r.last().map_or(0.0, |x| x.1.speed);
        if end * 3.6 > f64::from(from) {
            g.top = g.top.max(end);
        }
    }
    Ok(g)
}

/// The grip GT2's rule for a bend's speed comes to on a bend of `r` meters (v2 / r), for car 0 of `s` on `surface`; and the braking
/// it reckons with.
fn asked(s: &RaceSession, r: f64, surface: usize) -> (f64, f64) {
    let w = s.model.world();
    let (spec, row) = (&w.cars.spec.rows[0], &w.race.ai_table.classes[w.cars.spec.rows[0].ai.drive_class as usize & 3]);
    let on = f64::from(spec.surface_grip.grip[surface]) / 256.0;
    let a = f64::from(spec.ai.lateral_grip) / 4096.0 * on;
    let v = fp(row.corner_gain.0) * (r * a).sqrt() + fp(row.corner_offset.0);
    let v = v.min(fp(spec.ai.top_speed_estimate.0));
    // (its braking distance is (v1 - v2)(v1 + v2) g / 2 ...: `inv_decel` is 1 / the pull)
    let inverse = (f64::from(spec.ai.inv_decel) / 4096.0 / 2.0 * f64::from(spec.surface_grip.inverse[surface]) / 256.0).max(fp(spec.ai.brake_decel_term));
    (v * v / r, 1.0 / (2.0 * inverse))
}

pub fn named(levels: &str) -> Res<Vec<Level>> {
    levels.split(',').map(|l| Level::ALL.into_iter().find(|x| x.key() == l).ok_or(format!("{l}: no such level"))).collect()
}

/// `grip OUT.tsv CARS LEVELS [SURFACE [dirt]]`: what CARS (content IDs with commas) can do on a flat plane of SURFACE (0 tarmac, 5 dirt,
/// snow and ice), against what the computer driver reckons with; `dirt`: on GT Auto's dirt tires.
pub fn grips(c: &Ctx, out: &Path, cars: &str, levels: &str, surface: u8, dirt: bool) -> Res<()> {
    let levels = named(levels)?;
    let work: Vec<(&str, Level)> = cars.split(',').flat_map(|id| levels.iter().map(move |l| (id, *l))).collect();
    let rows = c.each(&work, |_, (id, l)| -> Res<String> {
        let g = grip(c, id, *l, dirt, surface)?;
        let s = session(c, id, if surface == 5 { "no_name_dirt" } else { "testline" }, *l, dirt)?;
        let at = |r: f64| asked(&s, r, usize::from(surface)).0 / G;
        Ok(format!(
            "{:.2}\t{:.2}\t{:.2}\t{:.2}\t{:.1}\t{:.2}\t{:.2}\t{:.2}\t{:.2}",
            g.side[0].1 / G, g.side[1].1 / G, g.side[2].1 / G, g.brake / G, g.top * 3.6, at(20.0), at(60.0), at(150.0), asked(&s, 60.0, surface.into()).1 / G
        ))
    })?;
    let mut t = String::from("car\tlevel\tside_60\tside_100\tside_160\tbrake\ttop\tasks_r20\tasks_r60\tasks_r150\tasks_brake\n");
    for ((id, l), r) in work.iter().zip(rows) {
        let _ = writeln!(t, "{id}\t{}\t{}", l.key(), r.unwrap_or_else(|e| e));
    }
    std::fs::write(out, t).map_err(|e| format!("{}: {e}", out.display()))
}

/// The driver's line each 2 m as bends (1 / m), m.
const STEP: f64 = 2.0;

fn bends(s: &RaceSession, c: &Ctx) -> Option<Vec<f64>> {
    let w = s.model.world();
    let lines = &w.race.ai_lines;
    let line = w.cars.ai.rows[0].line;
    let l = lines.get(line)?;
    let length = f64::from(lines.course_length.0) / 65536.0;
    let n = (length / STEP) as usize;
    let p: Vec<[f64; 2]> = (0..n)
        .filter_map(|k| {
            let d = (k as f64 * STEP * 65536.0) as i32;
            let j = l.nodes[..l.count].iter().position(|q| q.distance.0 > d).unwrap_or(0);
            lines.point(&c.data.tables.classic, line, j, d).map(|q| [fp(q.0), fp(q.1)])
        })
        .collect();
    // (the bend over 12 m each way: a car's path is no polygon)
    let m = p.len();
    let turn = |k: usize| {
        let (a, b, q) = (p[(k + m - 6) % m], p[k], p[(k + 6) % m]);
        let (u, v) = ([b[0] - a[0], b[1] - a[1]], [q[0] - b[0], q[1] - b[1]]);
        let len = (u[0].hypot(u[1]) + v[0].hypot(v[1])) / 2.0;
        (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1]) / len.max(1.0)
    };
    Some((0..m).map(turn).collect())
}

/// The flying lap of that line at `share` of the grip `g`, s.
fn ideal(k: &[f64], g: &Grip, share: f64) -> f64 {
    let n = k.len();
    let mut v: Vec<f64> = k
        .iter()
        .map(|k| {
            let mut v = 30.0f64;
            for _ in 0..20 {
                v = (g.side_at(v) * share / k.abs().max(1e-5)).sqrt().min(g.top.max(20.0));
            }
            v
        })
        .collect();
    let left = |v: f64, k: f64| (1.0 - (v * v * k.abs() / (g.side_at(v) * share)).powi(2)).max(0.0).sqrt();
    for _ in 0..2 {
        for i in (0..2 * n).rev() {
            let (a, b) = (i % n, (i + 1) % n);
            let to = v[b];
            v[a] = v[a].min((to * to + 2.0 * STEP * g.brake * share * left(to, k[b])).sqrt());
        }
        for i in 0..2 * n {
            let (a, b) = (i % n, (i + 1) % n);
            let from = v[a];
            v[b] = v[b].min((from * from + 2.0 * STEP * g.pull_at(from) * left(from, k[a])).sqrt());
        }
    }
    v.iter().map(|v| STEP / v.max(1.0)).sum()
}

/// Car 0 alone with today's driver, its bends taken at `corner` times the speed: the best of laps 2 and 3, spins, wall hits and
/// seconds over 3 m off its line.
fn alone(c: &Ctx, id: &str, course: &str, level: Level, corner: f64) -> Res<(Option<f64>, u32, u32, f64)> {
    let mut s = session(c, id, course, level, false)?;
    if corner != 1.0 {
        crate::standing::Tests { corner, ..Default::default() }.apply(&mut s);
    }
    s.model.set_autopilot(true);
    let (mut lap, mut from, mut best, mut spins, mut walls, mut off) = (1, 0.0, None::<f64>, 0, 0, 0.0);
    let (mut spun, mut hit, mut last) = (-9.0, -9.0, 0.0);
    while s.model.race().clock < 900.0 {
        s.model.tick(&[physics::DriverInput::default()]);
        let t = s.model.race().clock;
        let w = s.model.world();
        let (b, k, st) = (&w.cars.body.rows[0], &w.cars.contacts.rows[0], &w.cars.ai.rows[0]);
        let h = f64::from(b.heading.0) / 4096.0 * TAU;
        let (vx, vy) = (fp(b.velocity.x.0), fp(b.velocity.y.0));
        if vx.hypot(vy) > 3.0 && (-vx * h.sin() + vy * h.cos()) / vx.hypot(vy) < 0.5 && t > 3.0 {
            spins += u32::from(t - spun > 2.0);
            spun = t;
        }
        if (k.wall || k.wall_result != 0) && vx.hypot(vy) > 5.0 {
            walls += u32::from(t - hit > 2.0);
            hit = t;
        }
        let p = w.race.ai_lines.point(&c.data.tables.classic, st.line, usize::from(st.next_node), w.cars.progress.rows[0].distance.0);
        off += p.filter(|p| (fp(p.0) - fp(b.position.x.0)).hypot(fp(p.1) - fp(b.position.y.0)) > 3.0).map_or(0.0, |_| t - last);
        last = t;
        if w.cars.laps.rows[0].lap > lap {
            if lap > 1 {
                best = Some(best.map_or(t - from, |b: f64| b.min(t - from)));
            }
            (lap, from) = (w.cars.laps.rows[0].lap, t);
            if lap > 3 {
                break;
            }
        }
    }
    Ok((best, spins, walls, off))
}

/// `limit OUT.tsv CARS LEVELS COURSES`: each car alone: today's flying lap, with the bends taken faster and faster, and its line at
/// the car's measured grip.
pub fn limits(c: &Ctx, out: &Path, cars: &str, levels: &str, courses: &str) -> Res<()> {
    let levels = named(levels)?;
    let work: Vec<(&str, Level)> = cars.split(',').flat_map(|id| levels.iter().map(move |l| (id, *l))).collect();
    let rows = c.each(&work, |_, (id, l)| -> Res<String> {
        let g = grip(c, id, *l, false, 0)?;
        let mut t = String::new();
        for course in courses.split(',') {
            let s = session(c, id, course, *l, false)?;
            let k = bends(&s, c).ok_or("no line")?;
            let _ = write!(t, "{id}\t{}\t{course}\t{:.2}\t{:.2}", l.key(), ideal(&k, &g, 1.0), ideal(&k, &g, 0.95));
            for f in [0.9, 0.95, 1.0, 1.05, 1.1, 1.15, 1.2, 1.3] {
                let (best, spins, walls, off) = alone(c, id, course, *l, f)?;
                let _ = write!(t, "\t{}/{spins}/{walls}/{off:.0}", best.map_or("-".into(), |b| format!("{b:.2}")));
            }
            t.push('\n');
        }
        Ok(t)
    })?;
    let mut t = String::from("car\tlevel\tcourse\tideal\tideal_95\tx0.90\tx0.95\tx1.00\tx1.05\tx1.10\tx1.15\tx1.20\tx1.30\n");
    for ((id, l), r) in work.iter().zip(rows) {
        match r {
            Ok(r) => t.push_str(&r),
            Err(e) => println!("{id} {}: {e}", l.key()),
        }
    }
    std::fs::write(out, t).map_err(|e| format!("{}: {e}", out.display()))
}

/// One car alone with the game's own driver or GT2's: the best of laps 2 and 3, spins, wall hits, seconds with its middle off the
/// road, and the lap its plan reckons with. `trail`: every sample goes there.
fn laps(c: &Ctx, id: &str, course: &str, level: Level, own: bool, trail: Option<&Path>) -> Res<(Option<f64>, u32, u32, f64, f64)> {
    let mut s = session(c, id, course, level, false)?;
    crate::standing::Tests { own: own.then(|| "b".into()), ..Default::default() }.apply(&mut s);
    s.model.set_autopilot(true);
    // (GT2's is watched from the same road)
    let mut watch = computer_driver::drivers_of(&s.model.world().race.drivers).cloned();
    if !own {
        let w = s.model.world_mut();
        watch = computer_driver::Drivers::of(w, &Default::default(), false);
    }
    let mut watch = watch.ok_or("no road")?;
    let reckons = watch.cars[0].plan.lap(&watch.road, &watch.cars[0].grip);
    let (mut lap, mut from, mut best, mut spins, mut walls, mut off) = (1, 0.0, None::<f64>, 0, 0, 0.0);
    let (mut spun, mut hit, mut last) = (-9.0, -9.0, 0.0);
    let mut out = String::from("t\tlap\ts\tn\tspeed\tplan\tbend\tedge_l\tedge_r\tthrottle\tbrake\tsteer\tslide\tturned\tyaw\twall\tdoing\tsurface\tgear\ttires\tmain\n");
    while s.model.race().clock < 900.0 {
        s.model.tick(&[physics::DriverInput::default()]);
        let t = s.model.race().clock;
        let w = s.model.world();
        watch.look(w);
        let (b, k, x) = (&w.cars.body.rows[0], &w.cars.contacts.rows[0], watch.seen[0]);
        let a = &watch.road.at[x.place.k];
        let kin = computer_driver::grip::Kin::of(b);
        let speed = kin.on.hypot(kin.left);
        if speed > 3.0 && kin.on / speed < 0.5 && t > 3.0 {
            spins += u32::from(t - spun > 2.0);
            spun = t;
        }
        if (k.wall || k.wall_result != 0) && speed > 5.0 {
            walls += u32::from(t - hit > 2.0);
            hit = t;
        }
        off += if x.place.n > a.edge[0] || -x.place.n > a.edge[1] { t - last } else { 0.0 };
        if trail.is_some() {
            let ctl = &w.cars.control.rows[0];
            let doing = computer_driver::drivers_of(&w.race.drivers)
                .map_or("gt2".into(), |d| format!("{:?}", d.cars[0].me.doing));
            let _ = writeln!(out, "{t:.3}\t{}\t{:.1}\t{:.2}\t{speed:.2}\t{:.2}\t{:.0}\t{:.1}\t{:.1}\t{:.2}\t{:.2}\t{:.1}\t{:.1}\t{:.1}\t{:.3}\t{}\t{doing}\t{}\t{}\t{:.3}\t{:.2}",
                w.cars.laps.rows[0].lap, x.place.s, x.place.n, watch.cars[0].plan.at(&watch.road, x.place.s),
                if a.bend.abs() > 1e-4 { 1.0 / a.bend } else { 0.0 }, a.edge[0], a.edge[1], fp(ctl.throttle.0.into()), fp(ctl.brake.0.into()),
                s.model.cars()[0].wheels[0].steer.to_degrees(), kin.left.atan2(kin.on).to_degrees(), x.turned.to_degrees(), kin.yaw, k.wall_result, a.surface,
                w.cars.powertrain.rows[0].gear, computer_driver::hands::tires_now(w, 0), a.main);
        }
        last = t;
        if w.cars.laps.rows[0].lap > lap {
            if lap > 1 {
                best = Some(best.map_or(t - from, |b: f64| b.min(t - from)));
            }
            (lap, from) = (w.cars.laps.rows[0].lap, t);
            if lap > 3 {
                break;
            }
        }
        if w.cars.laps.rows[0].finish_time.is_some() {
            break;
        }
    }
    if let Some(p) = trail {
        std::fs::write(p, out).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    Ok((best, spins, walls, off, reckons))
}

/// `alone OUT.tsv CARS LEVELS COURSES [trail]`: each car alone on each course, GT2's driver beside the game's own.
pub fn alones(c: &Ctx, out: &Path, cars: &str, levels: &str, courses: &str, trail: bool) -> Res<()> {
    let levels = named(levels)?;
    let mut work: Vec<(&str, Level, &str)> = Vec::new();
    for course in courses.split(',') {
        for id in cars.split(',') {
            work.extend(levels.iter().map(|l| (id, *l, course)));
        }
    }
    let rows = c.each(&work, |_, (id, l, course)| -> Res<String> {
        let to = |w: &str| trail.then(|| out.with_extension(format!("{id}.{}.{course}.{w}.tsv", l.key())));
        let (a, b) = (laps(c, id, course, *l, false, to("gt2").as_deref())?, laps(c, id, course, *l, true, to("own").as_deref())?);
        let say = |r: &(Option<f64>, u32, u32, f64, f64)| format!("{}\t{}\t{}\t{:.1}", r.0.map_or("-".into(), |t| format!("{t:.2}")), r.1, r.2, r.3);
        Ok(format!("{id}\t{}\t{course}\t{}\t{}\t{:.2}\t{}\n", l.key(), say(&a), say(&b), b.4, a.0.zip(b.0).map_or("-".into(), |(x, y)| format!("{:+.1}", (y / x - 1.0) * 100.0))))
    })?;
    let mut t = String::from("car\tlevel\tcourse\tgt2\tspins\twalls\toff\town\tspins\twalls\toff\tplan\tpercent\n");
    for (w, r) in work.iter().zip(rows) {
        match r {
            Ok(r) => t.push_str(&r),
            Err(e) => println!("{} {} {}: {e}", w.0, w.1.key(), w.2),
        }
    }
    std::fs::write(out, t).map_err(|e| format!("{}: {e}", out.display()))
}

/// The time car 0 takes to be on its way again (15 m/s down the road) each time it is turned round and stopped, also near the
/// road's side: 24 places of a lap, 60 s at most each; and how often it was put back.
fn turns(c: &Ctx, id: &str, course: &str, level: Level, own: bool, log: &mut String) -> Res<(Vec<f64>, u64)> {
    let mut s = session(c, id, course, level, false)?;
    crate::standing::Tests { own: own.then(|| "b".into()), ..Default::default() }.apply(&mut s);
    s.model.set_autopilot(true);
    let mut watch = computer_driver::Drivers::of(s.model.world(), &Default::default(), false).ok_or("no road")?;
    let t = s.model.world().race.classic_tables.clone().ok_or("no tables")?;
    let mut out = Vec::new();
    let (mut n, mut since) = (0u32, None::<(f64, u64, f64, f64, f64)>);
    while s.model.race().clock < 1500.0 && n <= 24 {
        s.model.tick(&[physics::DriverInput::default()]);
        let clock = s.model.race().clock;
        let back = s.model.ai_resets();
        watch.look(s.model.world());
        let x = watch.seen[0];
        if let Some((from, was, at, side, by)) = since {
            let well = x.on > 15.0 && x.turned.abs() < 0.6;
            if std::env::var("TURNLOG").is_ok_and(|v| v == if own { "own" } else { "gt2" }) && (clock * 5.0).fract() < 0.1 {
                let w = s.model.world();
                let (b, k, ctl) = (&w.cars.body.rows[0], &w.cars.contacts.rows[0], &w.cars.control.rows[0]);
                let kin = computer_driver::grip::Kin::of(b);
                let doing = computer_driver::drivers_of(&w.race.drivers).map(|d| d.cars[0].me.doing);
                println!("#{n} t{:.1} s{:.0} n{:.1} on{:.1} side{:.1} turned{:.0} thr{:.2} br{:.2} st{:.0} wall{} gear{} rev{:?} clutch{:?} {doing:?}", clock - from, x.place.s, x.place.n, kin.on, kin.left, x.turned.to_degrees(), fp(ctl.throttle.0.into()), fp(ctl.brake.0.into()), s.model.cars()[0].wheels[0].steer.to_degrees(), k.wall_result, w.cars.powertrain.rows[0].gear, ctl.gear_request, w.cars.powertrain.rows[0].clutch);
            }
            if !well && clock - from < 60.0 && back == was {
                continue;
            }
            let _ = writeln!(log, "{id}\t{}\t{course}\t{}\t{at:.0}\t{side:.1}\t{:.0}\t{:.1}\t{}", level.key(), if own { "own" } else { "gt2" }, by.to_degrees(), clock - from, back - was);
            out.push(clock - from);
            since = None;
        }
        if clock < 12.0 + f64::from(n) * 12.0 || x.on < 20.0 {
            continue;
        }
        n += 1;
        let a = watch.road.at[x.place.k];
        // (across, turned round, or nearly; in the middle, or a car's width from the edge)
        let by = [1.6, -1.6, 3.0, 2.4, -2.4, 1.2][n as usize % 6];
        let side = [x.place.n, a.edge[0] - 2.8, -a.edge[1] + 2.8, x.place.n][n as usize % 4].clamp(-a.edge[1] + 2.8, (a.edge[0] - 2.8).max(-a.edge[1] + 2.8));
        let move_by = side - x.place.n;
        let w = s.model.world_mut();
        let b = &mut w.cars.body.rows[0];
        b.position.x.0 += (-a.way[1] * move_by * 4096.0) as i32;
        b.position.y.0 += (a.way[0] * move_by * 4096.0) as i32;
        b.previous_position_xz = [b.position.x, b.position.y];
        b.heading.0 = (f64::from(b.heading.0) + by / TAU * 4096.0) as i16 & 4095;
        (b.velocity.x.0, b.velocity.y.0, b.speed.0, b.yaw_rate.0) = (0, 0, 0, 0);
        b.basis = profile_classic::physics::classic::body::euler_to_basis(&t, b.pitch.0.into(), b.roll.0.into(), b.heading.0.into());
        since = Some((clock, back, x.place.s, side, by));
    }
    Ok((out, s.model.ai_resets()))
}

/// `turned OUT.tsv CARS LEVELS COURSES`: [`turns`] with GT2's driver and the game's own.
pub fn turned(c: &Ctx, out: &Path, cars: &str, levels: &str, courses: &str) -> Res<()> {
    let levels = named(levels)?;
    let mut work: Vec<(&str, Level, &str)> = Vec::new();
    for course in courses.split(',') {
        for id in cars.split(',') {
            work.extend(levels.iter().map(|l| (id, *l, course)));
        }
    }
    type Turned = (String, [(Vec<f64>, u64); 2]);
    let rows = c.each(&work, |_, (id, l, course)| -> Res<Turned> {
        let mut log = String::new();
        let both = [turns(c, id, course, *l, false, &mut log)?, turns(c, id, course, *l, true, &mut log)?];
        Ok((log, both))
    })?;
    let mut t = String::from("car\tlevel\tcourse\tdriver\ts\tside\tturned\tseconds\tback\n");
    let mut all = [(Vec::new(), 0), (Vec::new(), 0)];
    for (w, r) in work.iter().zip(rows) {
        match r {
            Ok((log, both)) => {
                t.push_str(&log);
                for (a, b) in all.iter_mut().zip(both) {
                    a.0.extend(b.0);
                    a.1 += b.1;
                }
            }
            Err(e) => println!("{} {} {}: {e}", w.0, w.1.key(), w.2),
        }
    }
    for (name, (mut v, back)) in ["GT2's", "own"].into_iter().zip(all) {
        v.sort_by(f64::total_cmp);
        let at = |q: f64| v.get((q * (v.len().max(1) - 1) as f64) as usize).copied().unwrap_or(0.0);
        println!("{name}: {} times turned; on its way again in {:.1} s (half), {:.1} (9 of 10), {:.1} (worst); put back {back}", v.len(), at(0.5), at(0.9), at(1.0));
    }
    std::fs::write(out, t).map_err(|e| format!("{}: {e}", out.display()))
}

/// `cost COURSE CAR LEVELS`: what a tick of an Arcade race of six takes, and what the computer driver takes of it: one more call
/// for every car, its state put back after it, over the first 60 s.
pub fn cost(c: &Ctx, course: &str, car: &str, levels: &str) -> Res<()> {
    for l in named(levels)? {
        let mut k = controls(profile(l), false);
        k.physics = profiles::choice(l);
        let req = DriveRequest {
            mode: RaceMode::Single { laps: 9, level: race::field::Level::Normal, seed: 1 },
            ..car_request(c, car, course, false)?
        };
        let mut s = c.race(&req, &k)?;
        s.model.set_autopilot(true);
        let (mut all, mut driver, mut ticks) = (0.0f64, 0.0f64, 0u32);
        while s.model.race().clock < 60.0 {
            let from = std::time::Instant::now();
            s.model.tick(&[physics::DriverInput::default()]);
            all += from.elapsed().as_secs_f64();
            let w = s.model.world_mut();
            let (ai, state) = (w.cars.ai.rows.clone(), w.cars.race_state.rows.clone());
            let fix = w.race.modern().map(|m| m.ai_fix.clone());
            let from = std::time::Instant::now();
            for i in 0..w.cars.ai.rows.len() {
                std::hint::black_box(profile_classic::ai::systems::drive_car(w, i));
            }
            driver += from.elapsed().as_secs_f64();
            (w.cars.ai.rows, w.cars.race_state.rows) = (ai, state);
            if let (Some(m), Some(f)) = (w.race.modern_mut(), fix) {
                m.ai_fix = f;
            }
            ticks += 1;
        }
        let us = |v: f64| v * 1e6 / f64::from(ticks);
        println!("{course} {}: {ticks} model ticks, {:.1} us each; the driver of all cars, called once, {:.2} us", l.key(), us(all), us(driver));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
