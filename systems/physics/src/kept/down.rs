//! A saved race of another version set down: the course or a car has changed since, so the state cannot go on to the bit. The
//! race built again gets the few fields of the same bytes that mean the same on any version (the clock, the laps, the order, the tires),
//! and every car starts from rest where it was: the player in his box at the start of his stop, the others on their line.

use engine_storage::keep::{In, Why, get_each};

use super::{Held, No, TOP};
use profile_classic::ai::systems::{ai_context, car_view, reset_on_line};
use profile_classic::components::race::{AiLine, Recovery};
use race::components::{FinishState, LapProgress, RaceState};
use profile_classic::ids::PerWheel;
use profile_classic::physics::classic::{pit, start};
use race::resources::{DrivePhase, RaceClock, RaceResult, RunningOrder};
use profile_classic::world::World;
use crate::model::Physics;
use classic_core::units::{Classic, CourseDistanceQ, PhysLen, Q12, RaceTimeMs};

#[derive(Clone, Copy, Default)]
struct Place {
    distance: CourseDistanceQ,
}
engine_storage::keep!(Place { distance });

#[derive(Clone, Copy, Default)]
struct Doing {
    state: RaceState,
}
engine_storage::keep!(Doing { state });

#[derive(Clone, Copy, Default)]
struct Worn {
    wear: PerWheel<i32>,
    wear_grip: PerWheel<Q12>,
    wear_gauge: PerWheel<i8>,
    low_grip: bool,
}
engine_storage::keep!(Worn { wear, wear_grip, wear_gauge, low_grip });

#[derive(Clone, Copy, Default)]
struct Bent {
    misalignment: PerWheel<u8>,
}
engine_storage::keep!(Bent { misalignment });

/// What is taken.
#[derive(Default)]
struct Taken {
    length: i32,
    laps: Vec<LapProgress>,
    places: Vec<Place>,
    doing: Vec<Doing>,
    worn: Vec<Worn>,
    bent: Vec<Bent>,
    clock: RaceClock,
    order: RunningOrder,
    result: RaceResult,
    best: Option<RaceTimeMs>,
}

fn read(b: &[u8], cars: usize) -> Result<Taken, Why> {
    let mut t = Taken {
        laps: vec![Default::default(); cars],
        places: vec![Default::default(); cars],
        doing: vec![Default::default(); cars],
        worn: vec![Default::default(); cars],
        bent: vec![Default::default(); cars],
        ..Default::default()
    };
    let mut i = In::new(b)?;
    i.fields(&[TOP[1], TOP[5]], &mut |k, i| match k {
        0 => {
            use engine_storage::keep::Keep;
            t.length.get(i)
        }
        _ => i.fields(&["cars", "race"], &mut |k, i| match k {
            0 => i.fields(&["laps", "progress", "race_state", "tires", "wheel_damage"], &mut |k, i| match k {
                0 => get_each(&mut t.laps, i),
                1 => get_each(&mut t.places, i),
                2 => get_each(&mut t.doing, i),
                3 => get_each(&mut t.worn, i),
                _ => get_each(&mut t.bent, i),
            }),
            _ => i.fields(&["clock", "order", "result", "session_best_lap"], &mut |k, i| {
                use engine_storage::keep::Keep;
                match k {
                    0 => t.clock.get(i),
                    1 => t.order.get(i),
                    2 => t.result.get(i),
                    _ => t.best.get(i),
                }
            }),
        }),
    })?;
    Ok(t)
}

impl Physics {
    /// Sets the race of `b` ([`Physics::keep`]) down on this one, just built: for a race [`Physics::take_up`] refuses as another
    /// version's. On an error this race is as it was.
    pub fn set_down(&mut self, b: &[u8]) -> Result<(), No> {
        let (_, b) = b.split_first_chunk::<2>().ok_or(No::Broken("it is empty".into()))?;
        let mut m = Held::of(self);
        let n = m.world.car_count();
        let t = read(b, n).map_err(|w| No::Broken(w.to_string()))?;
        let fits = t.length > 0
            && t.order.order.len() == n
            && t.order.place.len() == n
            && [0, n].contains(&t.order.unranked.len())
            && (0..n).all(|c| t.order.order.iter().any(|o| usize::from(o.0) == c) && usize::from(t.order.place[c].0.get()) <= n);
        if !fits {
            return Err(No::Broken("its parts do not fit".into()));
        }
        put(&mut m, t).ok_or(No::Other("there is no place for the cars on it".into()))?;
        m.into(self);
        Ok(())
    }
}

fn put(m: &mut Held, t: Taken) -> Option<()> {
    let w = &mut m.world;
    let n = w.car_count();
    let length = w.race.course.as_deref()?.length;
    let grid: Vec<_> = (0..n).map(|k| (w.cars.body.rows[k], w.cars.progress.rows[k])).collect();
    let r = &mut w.race;
    r.clock = RaceClock { time_limit_armed: r.clock.time_limit_armed, ..t.clock };
    r.hold = Default::default();
    r.countdown = Default::default();
    r.rolling = None;
    r.phase = DrivePhase::Racing;
    r.result = t.result;
    r.session_best_lap = t.best;
    for k in 0..n {
        w.cars.laps.rows[k] = LapProgress { wrong_way: false, ..t.laps[k] };
        let x = &mut w.cars.tires.rows[k];
        (x.wear, x.wear_grip, x.wear_gauge, x.low_grip) = (t.worn[k].wear, t.worn[k].wear_grip, t.worn[k].wear_gauge, t.worn[k].low_grip);
        w.cars.wheel_damage.rows[k].misalignment = t.bent[k].misalignment;
        // (the same share of a course measured again)
        let d = i64::from(t.places[k].distance.0) * i64::from(length) / i64::from(t.length);
        w.cars.progress.rows[k].distance = CourseDistanceQ(d.clamp(0, i64::from(length) - 1) as i32);
        // (off the grid, so that none is in the way of one set down before it)
        w.cars.body.rows[k].position.x = PhysLen((1 << 28) + ((k as i32) << 20));
    }
    let boxed = in_the_box(w, 0).is_some();
    for c in t.order.order.iter().map(|c| usize::from(c.0)).filter(|&c| c != 0 || !boxed) {
        let done = t.laps[c].finish != FinishState::Racing;
        let in_pits = matches!(t.doing[c].state, RaceState::PitEntry | RaceState::PitLane | RaceState::PitExit);
        w.cars.race_state.rows[c].state = match t.doing[c].state {
            _ if done => RaceState::CoolDown,
            _ => RaceState::Racing,
        };
        w.cars.race_state.rows[c].pit_request = false;
        // (the laps and the distance are read before it is put there; no car refuses the race: one without any place, on a
        // course that has lost its line, stands on the grid)
        if !on_the_line(w, c, length) {
            (w.cars.body.rows[c], w.cars.progress.rows[c]) = grid[c];
        }
        if in_pits {
            pit::tire_service(&mut w.cars, c, w.race.constants.tire_wear.as_ref());
            w.cars.tires.rows[c].low_grip = false;
        }
        w.cars.race_state.rows[c].pit_request = w.cars.tires.rows[c].low_grip;
    }
    w.race.order = t.order;
    if w.race.modern.is_some() {
        modern_core::setup::init(w);
    }
    w.events = Default::default();
    Some(())
}

/// Car `i` at rest on the line near its distance: there, else on the first free place a little further on, which is on its side of
/// the lap line, else further back, round the whole course. False: there is none.
fn on_the_line(w: &mut World<Classic>, i: usize, length: i32) -> bool {
    let d = w.cars.progress.rows[i].distance.0;
    for k in 0..=2 * w.car_count() as i32 {
        w.cars.progress.rows[i].distance.0 = (d + k * (12 << 16)).min(length - 1);
        if reset_on_line(w, i) {
            return true;
        }
    }
    let ring = w.race.course.as_deref().is_some_and(|c| !c.point_to_point);
    for back in (1..).map(|k| k * (75 << 16)).take_while(|b| *b < length) {
        let over = d - back < 1 << 16;
        if over && !ring {
            break;
        }
        w.cars.progress.rows[i].distance.0 = if over { d - back + length } else { d - back };
        if reset_on_line(w, i) {
            // (its next crossing is then no lap)
            w.cars.laps.rows[i].backward_over_line |= over;
            return true;
        }
    }
    false
}

/// Car `i` in its pit box at the start of its stop.
fn in_the_box(w: &mut World<Classic>, i: usize) -> Option<()> {
    let (course, tables) = (w.race.course.clone()?, w.race.classic_tables.clone()?);
    let at = usize::from(w.cars.race_state.rows[i].pit_box_node);
    let lane = w.race.ai_lines.lines[4].as_ref()?;
    let node = lane.nodes.get(at)?;
    // (a little past the mark, as a car that stopped there)
    let d = node.distance.0 + (1 << 13);
    let section = u16::try_from(node.section).ok().filter(|s| usize::from(*s) < course.sections.len());
    let section = section.unwrap_or_else(|| course.section_at(CourseDistanceQ(d.rem_euclid(course.length.max(1)))));
    let (x, z) = w.race.ai_lines.pit_point(d)?;
    let (x1, z1) = w.race.ai_lines.pit_point(d + (2 << 16))?;
    let kind = w.race.setup.kind.code();
    start::on_ground(&mut w.cars, i, &course, &tables, kind, section, x, z, x1 - x, z1 - z);
    start::stand(w, i);
    pit::stop_start(&mut w.cars, i, w.race.tick_rate);
    let s = &mut w.cars.race_state.rows[i];
    (s.state, s.pit_timer, s.pit_request) = (RaceState::PitLane, 5 * w.race.tick_rate.0, true);
    let cx = ai_context(&w.race)?;
    let mut st = w.cars.ai.rows[i];
    st.recovery = Recovery::Normal;
    profile_classic::ai::driver::switch_line(&car_view(&w.cars, i, false), &cx, &mut st, AiLine::PitLane);
    w.cars.ai.rows[i] = st;
    Some(())
}
