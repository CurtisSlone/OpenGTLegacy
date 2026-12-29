//! Grids of more than GT2's six cars: the places behind the course's own, and how many of them there is room for.
//! The places are found along a road the caller works out ([`GridRoad`]); the grid's sizes, a placed car's first
//! lap and the shared pit stalls are the race flow's (`race::grid`).
//!
//! The first six places are the course's, untouched, but for the few courses that have two of them in one another:
//! from there on they are made too, in a race of six as well. Those behind follow its pattern: the same distance
//! from row to row and the same two sides, along the course's road instead of straight back, so a grid that reaches
//! into a bend stays on it. Each is looked at before it is used: on the road with both sides, clear of the walls,
//! level with the place in front.

use classic_core::units::Classic;
use profile_classic::ai::lines::AiLines;
use profile_classic::ai::{driver, lines, systems};
use profile_classic::classic::ClassicTables;
use profile_classic::components::race::AiLine;
use profile_classic::course::Course;
use profile_classic::physics::classic::start;
use profile_classic::world::World;
use race::grid::{GT2, GridRoad, RoadPoint};

/// The least and the most from one row to the next, m.
const ROW_M: [f64; 2] = [9.0, 18.0];
/// What a car keeps between its middle and the road's end, and a wall, m.
const FROM_EDGE_M: f64 = 1.2;
const FROM_WALL_M: f64 = 1.7;
/// Two cars nearer than this along the road stand side by side, and then this far apart, m.
const LONG_M: f64 = 6.0;
const WIDE_M: f64 = 2.6;
/// A car's length and width, m: two of the course's own places nearer than both have their cars in each other.
const CAR_M: [f64; 2] = [5.0, 2.0];
/// How much further back a place may go to find room, m, and the steps.
const FURTHER_M: f64 = 30.0;
const STEP_M: f64 = 2.0;

/// A place: along the line and to its left.
type At = (f64, f64);

/// A quarter turn to the left.
fn left(a: [f64; 2]) -> [f64; 2] {
    [-a[1], a[0]]
}

/// The point `n` m to the left of the road's line at `s`, in the place of the line it is nearest behind.
fn point(a: &RoadPoint, s: f64, n: f64, length: f64) -> [f64; 2] {
    let on = (s - a.s).rem_euclid(length.max(1.0));
    let on = if on > 10.0 { 0.0 } else { on };
    [a.p[0] + a.way[0] * on + left(a.way)[0] * n, a.p[1] + a.way[1] * on + left(a.way)[1] * n]
}

/// Whether a car can stand at `s` along the road and `n` to its left.
fn stands(road: &impl GridRoad, course: &Course, s: f64, n: f64) -> bool {
    [-2.0, 0.0, 2.0].into_iter().all(|on| {
        let a = &road.point_at(s + on);
        let room = |side: usize, n: f64| a.edge[side] - FROM_EDGE_M >= n && a.wall[side] - FROM_WALL_M >= n;
        let p = point(a, s + on, n, road.length());
        let hint = course.section_at(classic_core::units::CourseDistanceQ((a.distance * 65536.0) as i32));
        let q = |m: f64| (m * 4096.0) as i32;
        room(0, n) && room(1, -n) && start::has_road(course, hint, q(p[0]), q(p[1]), q(a.way[0]), q(a.way[1]))
    })
}

/// The places behind `own`, at most up to `most` in all.
fn behind(road: &impl GridRoad, course: &Course, own: &[At], most: usize) -> Vec<At> {
    behind_with(road, own, most, &|s, n| stands(road, course, s, n))
}

fn behind_with(road: &impl GridRoad, own: &[At], most: usize, stands: &dyn Fn(f64, f64) -> bool) -> Vec<At> {
    let (closed, length) = (road.closed(), road.length());
    let back = |a: f64, b: f64| if closed { (a - b).rem_euclid(length) } else { a - b };
    let apart = |a: f64, b: f64| if closed { back(a, b).min(back(b, a)) } else { (a - b).abs() };
    let on = |a: At| point(&road.point_at(a.0), a.0, a.1, length);
    let mut all = own.to_vec();
    let rows: Vec<f64> =
        own.windows(3).map(|w| back(w[0].0, w[2].0)).filter(|m| (1.0..60.0).contains(m)).collect();
    let row = if rows.is_empty() { 12.0 } else { rows.iter().sum::<f64>() / rows.len() as f64 };
    let row = row.clamp(ROW_M[0], ROW_M[1]);
    'places: while all.len() < most {
        let k = all.len();
        let (s, n) = all[k.saturating_sub(2)];
        let mut more = row;
        while more <= row + FURTHER_M {
            let to = s - more;
            // (its own side of the road, else nearer the line)
            for n in [n, n * 0.6, n * 0.3, 0.0] {
                let clear = all.iter().all(|o| apart(o.0, to) >= LONG_M || (o.1 - n).abs() >= WIDE_M)
                    // (a road that doubles back: far along it, and near)
                    && all
                        .iter()
                        .all(|o| libm::hypot(on(*o)[0] - on((to, n))[0], on(*o)[1] - on((to, n))[1]) >= WIDE_M);
                if clear && (closed || to > 1.0) && stands(to, n) {
                    all.push((to, n));
                    continue 'places;
                }
            }
            more += STEP_M;
        }
        break;
    }
    all.split_off(own.len())
}

/// How many of the first `n` grid places of `course`, [`GT2`] at most, stand clear of those before them.
pub fn clear_places(course: &Course, n: usize) -> usize {
    let h = f64::from(course.grid_heading) / 4096.0 * std::f64::consts::TAU;
    let (sin, cos) = (libm::sin(h), libm::cos(h));
    let g = &course.grid_slots[..course.grid_slots.len().min(n).min(GT2)];
    let in_one = |a: &[i32; 3], b: &[i32; 3]| {
        let d = [f64::from(a[0] - b[0]) / 65536.0, f64::from(a[2] - b[2]) / 65536.0];
        (d[0] * sin - d[1] * cos).abs() < CAR_M[0] && (d[0] * cos + d[1] * sin).abs() < CAR_M[1]
    };
    (0..g.len()).find(|&k| g[..k].iter().any(|o| in_one(o, &g[k]))).unwrap_or(g.len())
}

/// Puts every car of a race just built whose grid place is not one of the first [`GT2`], or stands in another's, on
/// the road behind the others, before the race's physics is chosen. `road` works out the road to line up along from
/// the course, its lines and GT2's tables (None: the course has no line); it is called only when cars are to be
/// placed. Err: how many cars there is room for, when they are fewer; the race is then to be built with those. A
/// race of six or fewer is never refused: without room it keeps the course's places.
pub fn line_up<R: GridRoad>(
    w: &mut World<Classic>,
    road: impl Fn(&Course, &AiLines, &ClassicTables) -> Option<R>,
) -> Result<(), usize> {
    let n = w.car_count();
    if n > GT2 {
        return make(w, road);
    }
    // (an imported course in a race from after `grid-back`; GT2's own and older recordings keep what they had)
    let Some(course) = w.race.course.as_deref().filter(|c| c.grid_back && n > 1) else { return Ok(()) };
    let used = w.cars.entrant.rows.iter().map(|e| usize::from(e.grid.0) + 1).max().unwrap_or(0);
    if clear_places(course, used) < used.min(GT2) {
        let _ = make(w, road);
    }
    Ok(())
}

/// [`line_up`]'s work: the cars past the course's clear places. Changes nothing with Err.
fn make<R: GridRoad>(
    w: &mut World<Classic>,
    road: impl Fn(&Course, &AiLines, &ClassicTables) -> Option<R>,
) -> Result<(), usize> {
    let n = w.car_count();
    let (Some(course), Some(t)) = (w.race.course.clone(), w.race.classic_tables.clone()) else { return Err(GT2) };
    let Some(road) = road(&course, &w.race.ai_lines, &t) else { return Err(GT2) };
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&i| (w.cars.entrant.rows[i].grid.0, i));
    // (from the first place in another's on they are made, so the grid keeps its order)
    let clear = clear_places(&course, GT2);
    let (kept, made): (Vec<usize>, Vec<usize>) =
        order.into_iter().partition(|&i| usize::from(w.cars.entrant.rows[i].grid.0) < clear);
    let own: Vec<At> = (kept.iter())
        .map(|&i| {
            let p = &w.cars.body.rows[i].position;
            let p = [f64::from(p.x.0) / 4096.0, f64::from(p.y.0) / 4096.0];
            road.place_of(p, f64::from(w.cars.progress.rows[i].distance.0) / 65536.0)
        })
        .collect();
    if own.is_empty() {
        return Err(GT2);
    }
    let places = behind(&road, &course, &own, n);
    if places.len() < made.len() {
        return Err((own.len() + places.len()).max(GT2));
    }
    let kind = w.race.setup.kind.code();
    for (&i, (s, side)) in made.iter().zip(places) {
        let a = road.point_at(s);
        let p = point(&a, s, side, road.length());
        let hint = course.section_at(classic_core::units::CourseDistanceQ((a.distance * 65536.0) as i32));
        let q = |m: f64| (m * 4096.0).round() as i32;
        start::on_ground(&mut w.cars, i, &course, &t, kind, hint, q(p[0]), q(p[1]), q(a.way[0]), q(a.way[1]));
        let (lap, sector) = race::grid::start_lap(&w.race.timing, w.cars.progress.rows[i].distance.0);
        (w.cars.laps.rows[i].lap, w.cars.laps.rows[i].sector) = (lap, sector);
        if let Some(cx) = systems::ai_context(&w.race)
            && let Some(line) = lines::first_line(cx.lines, cx.fallback, 6)
        {
            let mut st = w.cars.ai.rows[i];
            driver::switch_line(&systems::car_view(&w.cars, i, true), &cx, &mut st, line);
            w.cars.ai.rows[i] = st;
        }
        start::pose(&mut w.cars, i);
        let (f, kmh) = (w.race.setup.standing_start, w.race.rules.start_speed_kmh);
        if !f && kmh != 0 {
            start::rolling_start(&mut w.cars, i, i32::from(kmh));
        }
    }
    // (a pit stall is shared by the cars six apart)
    if w.race.ai_lines.has(AiLine::PitLane) {
        race::grid::share_pit_stalls(&mut w.cars.race_state.rows);
    }
    w.race.order.sort(&mut w.cars.laps.rows, &w.cars.progress.rows);
    Ok(())
}

#[cfg(test)]
mod tests;
