//! A rolling start for any race with a field, the Classic profile's part: the cars put on their way
//! to the start line in one file along the course's main line, in grid order and at one speed, and the held cars
//! driven at the file's speed. Each car's state at speed (gear, revs, wheels, clutch, turbo) is GT2's own rolling
//! start's ([`crate::physics::classic::start::rolling_start`]). The file itself (who is held, the autopilot at the
//! line, the lights, the clock that waits) is the race flow's (`race::rolling`). A race without it
//! ([`Race::rolling`](crate::world::Race) None) is as before.

use crate::ai::{driver, lines, systems};
use crate::commands::AiCommand;
use crate::course::Course;
use crate::ids::PerWheel;
use crate::physics::classic::start;
use crate::world::{Cars, World};
use classic_core::units::{Classic, PedalQ12};
use race::world::RaceWorld;

/// The speed on a straight, km/h.
const KMH: f64 = 100.0;
/// The slowest the field comes (a car too slow for it sets its own), km/h.
const LEAST_KMH: f64 = 45.0;
/// The share of the slowest car's top speed the field keeps to.
const OF_TOP: f64 = 0.7;
/// How long before the line the first car starts, s, and the least it starts before it, m.
const LEAD_S: f64 = 3.5;
const LEAST_LEAD_M: f64 = 25.0;
/// From one car to the next, m, and the least of it where the road is short.
const GAP_M: f64 = 13.0;
const LEAST_GAP_M: f64 = 10.0;
/// How hard the bends before and just after the line are taken, m/s2: on a paved road, on a loose one.
const SIDE: [f64; 2] = [3.0, 1.8];
/// How far past the line the bends count, m.
const PAST_M: i32 = 80;
/// km/h in 1/4096 m/s, as GT2 has it.
const KMH_Q12: f64 = 1138.0;
const METER: f64 = 65536.0;

/// The field on its way to the line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rolling {
    /// The file (the race flow's).
    pub file: race::rolling::Rolling,
    /// By car: the throttle that keeps its speed, 0..1.
    keeps: Vec<f64>,
    /// The cars as they stood on the grid, until the first step: the computer driver measures their grip after this start is made.
    stood: Option<Box<Cars<Classic>>>,
}

impl Rolling {
    /// Car `i` is still held in the file.
    pub fn holds(&self, i: usize) -> bool {
        self.file.holds(i)
    }

    /// The cars as they stood on the grid, before the race's first step.
    pub fn stood(&self) -> Option<&Cars<Classic>> {
        self.stood.as_deref()
    }
}

/// A place on the main line: section, x, z (physics frame), the way it faces.
type Spot = (u16, i32, i32, i32, i32);

/// The main line `m` meters from the start line, when a car put there stands on the road at that distance.
fn spot(w: &World<Classic>, course: &Course, m: f64) -> Option<Spot> {
    let t = w.race.classic_tables.as_deref()?;
    let s = start::line_placement(&w.race, course, t, m.round() as i32)?;
    let a = ((m * METER) as i64).rem_euclid(i64::from(course.length.max(1))) as i32;
    (systems::is_at(course, a, &s) && (s.3, s.4) != (0, 0) && start::has_road(course, s.0, s.1, s.2, s.3, s.4)).then_some(s)
}

/// The speed for the road from `back` m before the line to a little past it, km/h.
fn speed_for(w: &World<Classic>, course: &Course, back: i32) -> f64 {
    let Some(t) = w.race.classic_tables.as_deref() else { return LEAST_KMH };
    const STEP: i32 = 10;
    let way = |m: i32| {
        let s = start::line_placement(&w.race, course, t, m)?;
        Some(libm::atan2(f64::from(s.4), f64::from(s.3)))
    };
    let side = SIDE[usize::from(w.race.timing.dirt)];
    let mut v = KMH / 3.6;
    let mut m = -back;
    while m < PAST_M {
        // (over 30 m: a line's corner points are no bends)
        if let (Some(a), Some(b)) = (way(m), way(m + 3 * STEP)) {
            let d = b - a;
            let turn = libm::atan2(libm::sin(d), libm::cos(d)).abs();
            v = v.min((side * f64::from(3 * STEP) / turn.max(1e-3)).sqrt());
        }
        m += STEP;
    }
    (v * 3.6).max(LEAST_KMH)
}

/// Puts the field of a race just built on its way to the line. `kmh`: the event's own speed for it (0: the game's own).
/// Err: why the race has a standing start after all; nothing is changed then.
pub fn start(w: &mut World<Classic>, kmh: u8) -> Result<(), String> {
    let n = w.car_count();
    let course = w.race.course.clone().ok_or("no course")?;
    let t = w.race.classic_tables.clone().ok_or("no tables")?;
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&i| (w.cars.entrant.rows[i].grid.0, i));
    let top = w.cars.spec.rows.iter().map(|s| f64::from(s.ai.top_speed_estimate.0)).fold(f64::MAX, f64::min) / KMH_Q12;
    let own = if kmh > 0 { f64::from(kmh) } else { KMH };
    let mut found = None;
    for (part, gap) in [(1.0, GAP_M), (0.7, GAP_M), (0.7, LEAST_GAP_M), (0.4, LEAST_GAP_M)] {
        let file = gap * (n - 1) as f64;
        let back = own / 3.6 * LEAD_S + file;
        let v = own.min(speed_for(w, &course, back as i32)).min(top * OF_TOP).max(5.0);
        let lead = (v / 3.6 * LEAD_S * part).max(LEAST_LEAD_M);
        // (a short circuit: the file's end stays clear of the line's other side)
        if !course.point_to_point && f64::from(course.length) / METER < lead + file + 100.0 {
            continue;
        }
        let at: Option<Vec<Spot>> = (0..n).map(|k| spot(w, &course, -(lead + gap * k as f64))).collect();
        if let Some(at) = at {
            found = Some((at, v, gap, lead));
            break;
        }
    }
    let Some((at, v, gap_m, lead)) = found else { return Err("no room on the road before the line".into()) };
    let kmh = v.round().max(5.0) as i32;
    let kind = w.race.setup.kind.code();
    let stood = Some(Box::new(w.cars.clone()));
    for (&i, p) in order.iter().zip(&at) {
        start::on_ground(&mut w.cars, i, &course, &t, kind, p.0, p.1, p.2, p.3, p.4);
        w.cars.laps.rows[i].lap = 0;
        w.cars.laps.rows[i].sector = 0;
        if let Some(cx) = systems::ai_context(&w.race)
            && let Some(line) = lines::first_line(cx.lines, cx.fallback, 6)
        {
            let mut st = w.cars.ai.rows[i];
            driver::switch_line(&systems::car_view(&w.cars, i, false), &cx, &mut st, line);
            w.cars.ai.rows[i] = st;
        }
        start::rolling_start(&mut w.cars, i, kmh);
        start::pose(&mut w.cars, i);
    }
    let after = w.cars.entrant.rows.iter().map(|e| e.autopilot).collect();
    let file = race::rolling::Rolling::new(kmh, gap_m, order, after);
    for e in w.cars.entrant.rows.iter_mut() {
        e.autopilot |= !e.ai_controlled();
    }
    // the race's flow from the new places: no hold, the lights' count until the first player is over the line
    w.race.setup.standing_start = false;
    let first = file.order().iter().position(|&i| w.cars.entrant.rows[i].player().is_some()).unwrap_or(0);
    race::rolling::lights(&mut w.flow(), &file, lead, first);
    w.race.rolling = Some(Box::new(Rolling { file, keeps: vec![0.2; n], stood }));
    Ok(())
}

/// How far car `i` is from the start line, m (below 0: over it).
fn to_line(w: &World<Classic>, i: usize) -> f64 {
    race::rolling::to_line(w.cars.progress.rows[i].distance, w.race.timing.length)
}

/// Every step before the cars' controls: the cars over the line go free, and the lights count on (the race
/// flow's step); the cars as they stood are let go.
pub fn step(w: &mut World<Classic>) {
    let Some(r) = w.race.rolling.as_deref_mut() else { return };
    r.stood = None;
    let first = w.race.sub.first();
    if !race::rolling::step(w, first) {
        w.race.rolling = None;
    }
}

/// A held car's pedals: the field's speed, and its place behind the car in front. The steering stays its driver's.
pub fn hold(w: &mut World<Classic>, i: usize, cmd: &mut AiCommand<Classic>) {
    let Some(mut r) = w.race.rolling.take() else { return };
    if r.holds(i) {
        let dt = 1.0 / f64::from(w.race.sim_rate().0.max(1));
        let speed = f64::from(w.cars.body.rows[i].speed.0) / 4096.0;
        let mut want = r.file.speed();
        let order = r.file.order();
        let k = order.iter().position(|&o| o == i).unwrap_or(0);
        if let Some(&front) = k.checked_sub(1).and_then(|k| order.get(k)) {
            let off = to_line(w, i) - to_line(w, front) - r.file.gap_m();
            // (a car that is over the line already is waited for, not caught up with)
            want += (off * 0.4).clamp(-5.0, if r.holds(front) { 3.0 } else { 0.0 });
        }
        let by = want - speed;
        r.keeps[i] = (r.keeps[i] + by * 0.15 * dt).clamp(0.0, 0.8);
        let throttle = if by > -1.0 { (r.keeps[i] + by * 0.25).clamp(0.0, 1.0) } else { 0.0 };
        let brake = ((-by - 1.0) * 0.12).clamp(0.0, 0.5);
        let p = |v: f64| PedalQ12((v * 4096.0).round() as i16);
        cmd.throttle = p(throttle);
        cmd.engine_throttle = p(throttle);
        cmd.brake = p(brake);
        cmd.brake_demand = PerWheel([p(brake); 4]);
        cmd.clutch_request = p(1.0);
        cmd.reverse = false;
        // (in the gear it has)
        cmd.shift_hold_ticks = 1;
    }
    w.race.rolling = Some(r);
}
