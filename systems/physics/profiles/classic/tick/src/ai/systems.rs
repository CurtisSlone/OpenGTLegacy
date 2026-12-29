//! The `Ai` system's parts of the classic tick on the world: T5 (the pit timer's countdown, then per car the driver's
//! command and the controls stage applying it), T12 (the race-state and pit step, per car in the running order after
//! the race flow's lap lines) and T16 ([`super::rubber_band::rubber_band_stage`]).
//!
//! The AI needs the course's AI lines and the classic tables ([`ai_context`]); a world without them (the level-1
//! slice, whose capture holds neither) leaves every car's controls to the runner's hooks and skips the pit step.

use crate::commands::AiCommand;
use crate::components::car::{ControlInput, ControlSource, GearRequest};
use crate::components::race::AiLine;
use race::components::RaceState;
use race::ids::CarIndex;
use race::finish::finish_car;
use crate::world::{Cars, Race, World};
use classic_core::units::{Classic, CourseDistanceQ, PedalQ12};

use super::driver::{AiCar, AiContext, CarView, drive_with};
use super::marks::{Branch, reach};
use super::race_state::{PitInputs, finish_lines, pit_step};

/// The AI's view of the race, when the world has what the AI needs.
pub fn ai_context(race: &Race<Classic>) -> Option<AiContext<'_>> {
    let tables = race.classic_tables.as_deref()?;
    if race.ai_lines.lines.iter().all(|l| l.is_none()) {
        return None;
    }
    Some(AiContext {
        lines: &race.ai_lines,
        fallback: &race.ai_table.line_fallback,
        table: &race.ai_table,
        tables,
        clock: race.clock.units,
        hold_fields: race.hold.fields_left.0 as u16,
        rate: race.tick_rate,
        tire_wear_on: race.constants.tire_wear.is_some(),
        one_speed: race.slow_cars,
        brake_two: race.own_ai.as_ref().is_some_and(|a| a.brake_two),
        dirt_course: race.timing.dirt,
    })
}

/// Whether the AI code drives car `i` this tick: an AI car, or a player's car whose race state is not racing and
/// that is not held by a pit timer (`8003E070`).
pub fn driven_by_ai(cars: &Cars<Classic>, i: usize) -> bool {
    let rs = &cars.race_state.rows[i];
    match cars.entrant.rows[i].source {
        ControlSource::Ai => true,
        // a ghost is control type 0 like a player: the AI takes it over off the racing state too
        ControlSource::Player(_) | ControlSource::Replay(_) | ControlSource::Ghost => {
            cars.entrant.rows[i].autopilot || (rs.state != RaceState::Racing && rs.pit_timer == 0)
        }
    }
}

/// One car's view for the AI.
pub fn car_view<'a>(cars: &'a Cars<Classic>, i: usize, frozen: bool) -> CarView<'a> {
    CarView {
        spec: &cars.spec.rows[i],
        body: &cars.body.rows[i],
        powertrain: &cars.powertrain.rows[i],
        tires: &cars.tires.rows[i],
        contacts: &cars.contacts.rows[i],
        surroundings: &cars.surroundings.rows[i],
        ground: &cars.ground.rows[i],
        distance: cars.progress.rows[i].distance,
        dt: cars.dt.rows[i].dt,
        control: &cars.control.rows[i],
        ai_controlled: cars.entrant.rows[i].ai_controlled(),
        frozen,
    }
}

/// The controls stage for an AI command (written as is: no steering limit; the AI's own engine throttle and brake
/// demand; no handbrake; the reverse request and the shift-timer bump for the gear step).
pub fn apply_command(c: &mut ControlInput<Classic>, cmd: &AiCommand<Classic>) {
    c.steer = cmd.steer;
    c.throttle = cmd.throttle;
    c.brake = cmd.brake;
    c.handbrake = PedalQ12(0);
    c.clutch_request = cmd.clutch_request;
    c.engine_throttle_request = cmd.engine_throttle;
    c.brake_demand_request = cmd.brake_demand;
    c.gear_request = if cmd.reverse {
        GearRequest::Reverse
    } else {
        GearRequest::None
    };
    c.shift_hold_ticks = cmd.shift_hold_ticks;
}

/// The pad path of the controls stage (the input inventory's, round 2): the runner's hooks until then.
pub trait PadControls {
    fn pad_controls(&mut self, car: CarIndex, world: &mut World<Classic>);

    /// A player's car the AI drives this tick (not racing, no pit timer): GT2 still runs the player code's display
    /// step `8003DFCC` on the record before the AI call.
    fn pad_display(&mut self, _car: CarIndex, _world: &mut World<Classic>) {}
}

/// GT2's control fields as the AI driver finds them: [`ControlInput`]'s steering and pedals, with the engine
/// throttle and clutch request A9 left ([`crate::components::car::Powertrain`]) and the brake demand after the
/// assists ([`crate::components::car::EffectiveControl`]).
pub fn last_tick_controls(cars: &Cars<Classic>, i: usize) -> ControlInput<Classic> {
    let pt = &cars.powertrain.rows[i];
    ControlInput {
        clutch_request: pt.clutch_request,
        engine_throttle_request: pt.engine_throttle,
        brake_demand_request: cars.effective.rows[i].brake_demand,
        ..cars.control.rows[i]
    }
}

/// The game's own driver's command for car `i` (the `computer-driver` crate), when the race has it and the car
/// races. GT2's state for the car is kept
/// on its line at the car's place, for what else reads it and for GT2's driver to take over (the pits, the stop).
fn own_driver(w: &mut World<Classic>, i: usize) -> Option<AiCommand<Classic>> {
    if !w.race.drivers.as_deref()?.takes(w, i) {
        // (it starts anew from where it gets the car back)
        w.race.drivers.as_deref_mut()?.leaves(i);
        return None;
    }
    let mut d = w.race.drivers.take()?;
    let dt = 1.0 / f64::from(w.race.sim_rate().0.max(1)) * f64::from(w.cars.time_scale.rows[i].0.0 as i16) / 4096.0;
    let cmd = d.drive(w, i, dt);
    w.race.drivers = Some(d);
    if w.race.sub.first() {
        let cx = ai_context(&w.race)?;
        let mut st = w.cars.ai.rows[i];
        st.recovery = crate::components::race::Recovery::Normal;
        if let Some(line) = super::lines::first_line(cx.lines, cx.fallback, 6) {
            let v = car_view(&w.cars, i, false);
            super::driver::switch_line(&v, &cx, &mut st, line);
        }
        w.cars.ai.rows[i] = st;
    }
    Some(cmd)
}

/// The AI command of car `i` (its AI state and race state updated), or `None` when the world has no AI context.
pub fn drive_car(w: &mut World<Classic>, i: usize) -> Option<AiCommand<Classic>> {
    if let Some(cmd) = own_driver(w, i) {
        return Some(cmd);
    }
    let World { cars, race, .. } = w;
    let cx = ai_context(race)?;
    let frozen = race.hold.fields_left.0 != 0;
    let mut ai = cars.ai.rows[i];
    let mut rs = cars.race_state.rows[i];
    // the driver starts from the car's fields as last tick left them: the steering and pedals of the controls, the
    // engine throttle and clutch request as A9 left them and wheel 0's brake demand after the assists
    let last = last_tick_controls(cars, i);
    // AI-FIX (modern's `ai_recovery`): the car's helper state, copied out and back
    let dt = 1.0 / race.sim_rate().0.max(1) as f64;
    let recovery = race.modern.as_deref().is_some_and(|m| m.ai_recovery());
    // and the way out of GT2's reversing state, on classic for imported courses only
    let way_ahead = race.reversing_ends && (race.modern.is_some() || race.own_ai.is_some());
    let mut fx = match (race.modern.as_deref(), race.own_ai.as_deref()) {
        (Some(m), _) if recovery || way_ahead => Some(m.ai_fix().get(i).copied().unwrap_or_default()),
        (None, Some(a)) if way_ahead => Some(a.cars.get(i).map(|c| c.0).unwrap_or_default()),
        _ => None,
    };
    let cmd = {
        let mut v = car_view(cars, i, frozen);
        v.control = &last;
        drive_with(
            &v,
            &cx,
            &mut AiCar {
                state: &mut ai,
                race: &mut rs,
            },
            fx.as_mut().map(|car| super::recovery_fix::Helpers { car, dt, recovery, way_ahead }),
        )
    };
    if brake_log_on() {
        brake_log(cars, race, i, &ai);
    }
    cars.ai.rows[i] = ai;
    cars.race_state.rows[i] = rs;
    if let Some(f) = fx {
        *watched(race, i).0 = f;
    }
    Some(cmd)
}

/// GT3-SPEC-AI diagnostics: `PSX_AI_BRAKE_LOG=1` prints a line on stderr each time an AI-driven car starts braking for
/// a node (its segment mode turns to braking): the race clock, the car, its line and next node, its course distance
/// (m), speed and the node's target speed (km/h). Reads only; nothing changes.
fn brake_log_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("PSX_AI_BRAKE_LOG").is_ok_and(|v| v == "1"))
}

fn brake_log(
    cars: &Cars<Classic>,
    race: &Race<Classic>,
    i: usize,
    after: &crate::components::race::AiState<Classic>,
) {
    use crate::components::race::SegmentMode as M;
    let before = cars.ai.rows[i].mode;
    let braking = |m: M| matches!(m, M::Braking | M::BrakingInArc);
    if braking(after.mode) && !braking(before) {
        let kmh = |q: i32| q as f64 / 4096.0 * 3.6;
        eprintln!(
            "ai brake: clock {} car {i} line {:?} node {} at {:.1} m, {:.1} -> {:.1} km/h",
            race.clock.units.0,
            after.line,
            after.next_node,
            cars.progress.rows[i].distance.0 as f64 / 65536.0,
            kmh(cars.body.rows[i].speed.0),
            kmh(after.speed_next.0)
        );
    }
}

/// AI-FIX C (modern's `ai_recovery`, and classic's [`super::recovery_fix::OwnAi`] on an imported course;
/// recovery_fix.rs): an AI car racing with no progress along the course for `ai_reset_s` is put back on its line
/// behind, facing the route, where no other car is near (the grid's placement on the road, `80032AB8`; the modern
/// strategy takes the moved car over at its next tick). Called once per AI step of the car.
fn stuck_watch(w: &mut World<Classic>, i: usize) {
    let (limit, skip_pit_face) = match (w.race.modern.as_deref(), w.race.own_ai.as_deref()) {
        (Some(m), _) if m.ai_recovery() => m.ai_reset(),
        (None, Some(a)) => (a.reset_s, false),
        _ => return,
    };
    if limit <= 0.0 {
        return;
    }
    let dt = 1.0 / w.race.sim_rate().0.max(1) as f64;
    // the pit race states are not Racing: those cars only with `OwnAi::pits`, and none that has finished; generation 7
    // and older also skipped a racing car on a pit-lane face
    let state = w.cars.race_state.rows[i].state;
    let in_pits = matches!(state, RaceState::PitEntry | RaceState::PitLane | RaceState::PitExit)
        && w.cars.laps.rows[i].finish_time.is_none()
        && w.race.own_ai.as_deref().is_some_and(|a| a.pits);
    // (a player's car in the pits is the game's to drive, and the pad does nothing there: `OwnAi::pits_two`)
    let players = in_pits && w.race.own_ai.as_deref().is_some_and(|a| a.pits_two);
    let ai = w.cars.entrant.rows[i].ai_controlled();
    let racing = (ai || players)
        && (state == RaceState::Racing || in_pits)
        && w.cars.race_state.rows[i].pit_timer == 0
        && w.race.hold.fields_left.0 == 0
        && !(skip_pit_face && w.cars.ground.rows[i].in_pit_lane);
    let length = w.race.timing.length.0;
    // (an open course's cars start behind its line, at the end of its length: over the line is progress there too.
    // Without it the clock took every car for one that stands, 15 s after the start)
    let wraps = w.race.rescue_checks_place || !w.race.course.as_deref().is_some_and(|c| c.point_to_point);
    let d = w.cars.progress.rows[i].distance;
    let (f, own) = watched(&mut w.race, i);
    if !racing {
        f.unmark();
        own.into_iter().for_each(|s| *s = 0.0);
        return;
    }
    let crawled = own.as_deref().copied().unwrap_or(0.0);
    if !f.progress(dt, d, length, wraps, limit, own) {
        return;
    }
    let s = f.stuck_s + crawled;
    let at = w.race.clock.units.0 as f64 / 3000.0;
    if reset_on_line(w, i) {
        if in_pits {
            // it is on the circuit now; one that has not had its stop comes again next lap
            let rs = &mut w.cars.race_state.rows[i];
            rs.state = RaceState::Racing;
            rs.pit_request &= state != RaceState::PitExit;
            // (a player has the car back: the pit's message goes, as on the other ways out)
            if !ai && let Some(m) = w.cars.hud_message.rows.get_mut(i) {
                *m = Default::default();
            }
        }
        let (f, own) = watched(&mut w.race, i);
        *f = Default::default();
        own.into_iter().for_each(|s| *s = 0.0);
        match (w.race.modern.as_deref_mut(), w.race.own_ai.as_deref_mut()) {
            (Some(m), _) => m.count_ai_reset(),
            (None, Some(a)) => a.resets += 1,
            _ => {}
        }
        eprintln!(
            "ai: car {i} reset after {s:.1} s (race clock {at:.1} s, course distance {:.0} m)",
            d.0 as f64 / 65536.0
        );
    } else {
        // every spot behind is taken: try again shortly
        watched(&mut w.race, i).0.stuck_s = limit - crawled - super::recovery_fix::RESET_RETRY_S;
    }
}

/// Car `i`'s clocks, where the physics that runs keeps them; classic's also how long it has crawled.
fn watched(race: &mut Race<Classic>, i: usize) -> (&mut super::recovery_fix::FixCar, Option<&mut f64>) {
    if let Some(m) = race.modern.as_deref_mut() {
        let fix = m.ai_fix_mut();
        if fix.len() <= i {
            fix.resize(i + 1, Default::default());
        }
        return (&mut fix[i], None);
    }
    let cars = &mut race.own_ai.get_or_insert_default().cars;
    if cars.len() <= i {
        cars.resize(i + 1, Default::default());
    }
    let (f, crawled) = &mut cars[i];
    (f, Some(crawled))
}

/// AI-FIX C: car `i` on its course's main line (GT2's fallback row 6, as the grid) `RESET_BACK_M` behind its course
/// distance (further back in `RESET_STEP_M` steps while another car is within `RESET_GAP_M`), facing along the line,
/// at rest in gear 1, its AI on that line from there. A circuit's spot never moves back over the lap line, but a
/// car put right on it can come to stand just behind: with `Race::rescue_keeps_laps` it is then a car that went back over
/// the line, as GT2 has them, and its next crossing is no lap; a point-to-point course's never before its start. False when no spot
/// is free or the course has no line.
pub fn reset_on_line(w: &mut World<Classic>, i: usize) -> bool {
    use super::recovery_fix::{RESET_BACK_M, RESET_GAP_M, RESET_STEP_M, RESET_TRIES};
    let (Some(course), Some(t)) = (w.race.course.clone(), w.race.classic_tables.clone()) else {
        return false;
    };
    let Some(cx) = ai_context(&w.race) else { return false };
    let Some(line) = super::lines::first_line(cx.lines, cx.fallback, 6) else {
        return false;
    };
    let Some(l) = cx.lines.get(line) else { return false };
    let n = l.nodes.len();
    if n == 0 {
        return false;
    }
    let d = w.cars.progress.rows[i].distance.0;
    let floor = (1 << 16).min(d.max(0));
    let checked = w.race.rescue_checks_place;
    // the line at `a`: the section to look for the road from, the place and the way it faces
    let on_line = |a: i32| {
        let j = l.nodes.iter().position(|nd| nd.distance.0 >= a).unwrap_or(n - 1);
        let (x0, z0) = cx.lines.point(&t, line, j, a)?;
        let (x1, z1) = cx.lines.point(&t, line, j, a.wrapping_add(10 << 16))?;
        // (past the last node `j` is the one kept after it, the block's next bytes: section 0 when the line is the
        // block's last, as on nearly every course, else part of the next line. `gt2-maxspeed` has 65414 there,
        // of 124 sections)
        let section = match l.nodes[j].section as u16 {
            _ if checked => course.section_at(CourseDistanceQ(a)),
            s if usize::from(s) < course.sections.len() => s,
            _ => l.node_at(a).map_or(0, |k| l.nodes[k].section as u16),
        };
        Some((section, x0, z0, x1.wrapping_sub(x0), z1.wrapping_sub(z0)))
    };
    // (the way a car faces is the line's 10 m on, which an open course's last 10 m do not have: there it leads to the start)
    let ahead = |a: i32| !course.point_to_point || course.length - a > 10 << 16;
    let on_its_place = |a: i32| on_line(a).filter(|s| ahead(a) && is_at(&course, a, s)).or_else(|| on_road(&course, a));
    let free = |at: &Spot| {
        (0..w.car_count()).filter(|&o| o != i).all(|o| {
            let p = &w.cars.body.rows[o].position;
            let (dx, dz) = ((p.x.0 - at.1) as f64 / 4096.0, (p.y.0 - at.2) as f64 / 4096.0);
            dx.hypot(dz) >= RESET_GAP_M
        })
    };
    let mut spot = None;
    let mut any = false;
    for k in 0..RESET_TRIES {
        let a = (d - ((RESET_BACK_M + k * RESET_STEP_M) << 16)).max(floor);
        let at = if checked { on_its_place(a) } else { on_line(a) };
        any |= at.is_some();
        spot = at.filter(&free);
        // (GT2's lines: a search that misses goes on to the next spot even at the floor)
        if spot.is_some() || (a == floor && (checked || at.is_some())) {
            break;
        }
    }
    if checked && !any {
        // no road behind it (it stands at the very start of one): where it stands; on a course that has none there either,
        // a license's that is cut off, the line's place as ever
        spot = on_its_place(d).or_else(|| on_line((d - (RESET_BACK_M << 16)).max(floor))).filter(&free);
    }
    let Some((section, x, z, sin, cos)) = spot else {
        return false;
    };
    let kind = w.race.setup.kind.code();
    crate::physics::classic::start::on_ground(&mut w.cars, i, &course, &t, kind, section, x, z, sin, cos);
    if w.race.rescue_keeps_laps && !course.point_to_point {
        let to = w.cars.progress.rows[i].distance;
        race::laps::set_down(&mut w.cars.laps.rows[i], CourseDistanceQ(d), to);
    }
    let b = &mut w.cars.body.rows[i];
    b.velocity = Default::default();
    b.yaw_rate = Default::default();
    b.speed = Default::default();
    w.cars.powertrain.rows[i].gear = 1;
    if w.race.modern.is_none() {
        // (modern starts the car again from its place; classic's own state goes on)
        crate::physics::classic::start::stand(w, i);
    }
    // the AI on the line from the new distance, out of any recovery state
    let cx = ai_context(&w.race).expect("AI context");
    let mut st = w.cars.ai.rows[i];
    st.recovery = crate::components::race::Recovery::Normal;
    {
        let v = car_view(&w.cars, i, false);
        super::driver::switch_line(&v, &cx, &mut st, line);
    }
    w.cars.ai.rows[i] = st;
    true
}

/// A place to put a car: the section to look for its road from, where (physics frame) and the way it faces.
type Spot = (u16, i32, i32, i32, i32);

/// Whether a car put at `s` stands on a road and has `a` as its course distance, within the few meters a line gains or
/// loses in a bend. A line whose nodes lie far apart, or end before the course does, can lead over the grass or over
/// another part of the course.
pub(crate) fn is_at(course: &crate::course::Course, a: i32, &(section, x, z, ..): &Spot) -> bool {
    crate::physics::classic::start::distance_at(course, section, x, z).is_some_and(|at| {
        let by = (i64::from(at.0) - i64::from(a)).abs();
        let by = if course.point_to_point { by } else { by.min(i64::from(course.length) - by) };
        by <= i64::from(race::laps::SET_DOWN_M) << 16
    })
}

/// The middle of the road at `a`, between the start planes of its section and the next, if a car put there is at `a`.
fn on_road(course: &crate::course::Course, a: i32) -> Option<Spot> {
    let k = course.section_at(CourseDistanceQ(a));
    let s = course.sections.get(usize::from(k))?;
    let on = course.sections.get(usize::from(s.next))?;
    // (an open course's road before its start is at its end in the distances)
    let round = |m: i32| i64::from(m.rem_euclid(course.length.max(1)));
    let (gone, span) = (round(a - s.distance), round(on.distance - s.distance));
    let way = |i: usize| i64::from(on.plane_point[i]) - i64::from(s.plane_point[i]);
    let (dx, dz, part) = if span > 0 && way(0).abs() + way(2).abs() <= 2 * span {
        (way(0), way(2), (gone << 12) / span)
    } else {
        // (an open course's last section: its next is the first, far away; straight on from its plane)
        (i64::from(s.plane_normal[0]) << 8, i64::from(s.plane_normal[2]) << 8, gone >> 8)
    };
    let at = |i: usize, d: i64| ((i64::from(s.plane_point[i]) + ((d * part) >> 12)) >> 4) as i32;
    // (the physics frame's z is the course's turned round)
    let spot = (k, at(0, dx), -at(2, dz), (dx >> 8) as i32, (-dz >> 8) as i32);
    is_at(course, a, &spot).then_some(spot)
}

/// T5: the pit timers count down (GT2's stage A first loop), then per car in car order the AI's command applied by
/// the controls stage, or the pad path.
pub fn controls_stage<H: PadControls>(w: &mut World<Classic>, hooks: &mut H) {
    crate::rolling::step(w);
    // (WORLD-120: the pit timer counts GT2's 30 Hz ticks: once per GT2 tick, at its first world tick)
    if w.race.sub.first() {
        for rs in w.cars.race_state.rows.iter_mut() {
            if rs.pit_timer != 0 {
                rs.pit_timer -= 1;
            }
        }
    }
    let ready = ai_context(&w.race).is_some();
    // 8003E070's input loop sets car+0x729 for every car (the player code's display step clears it)
    for st in w.cars.steering.rows.iter_mut() {
        st.full_throttle = true;
    }
    if let Some(mut d) = w.race.drivers.take() {
        d.look(w);
        w.race.drivers = Some(d);
    }
    for i in 0..w.car_count() {
        if ready && driven_by_ai(&w.cars, i) {
            // CONTACT (modern only): an AI car inside its reaction time after a hit keeps last tick's controls; AI-FIX
            // (`ai_recovery`): its driver still runs (the recovery state sees the wall result), the command dropped
            if w.cars.entrant.rows[i].ai_controlled() && w.race.modern.as_ref().is_some_and(|m| m.reacting(i)) {
                if w.race.modern.as_ref().is_some_and(|m| m.ai_recovery()) {
                    let rs = w.cars.race_state.rows[i];
                    let _ = drive_car(w, i);
                    w.cars.race_state.rows[i] = rs;
                    stuck_watch(w, i);
                }
                continue;
            }
            if !w.cars.entrant.rows[i].ai_controlled() {
                reach(Branch::PlayerAutoDriven);
                hooks.pad_display(CarIndex(i as u16), w);
            }
            let mut cmd = drive_car(w, i).expect("AI context");
            crate::rolling::hold(w, i, &mut cmd);
            apply_command(&mut w.cars.control.rows[i], &cmd);
            stuck_watch(w, i);
        } else {
            // (the player has the car: a clock from a stop before does not carry over to the next one)
            if !driven_by_ai(&w.cars, i) && w.race.own_ai.as_deref().is_some_and(|a| a.pits_two) {
                let (f, own) = watched(&mut w.race, i);
                f.unmark();
                own.into_iter().for_each(|s| *s = 0.0);
            }
            hooks.pad_controls(CarIndex(i as u16), w);
        }
    }
}

/// How close behind a car on its way into a narrow mouth another may not be, m: it brakes there from 200 km/h to 100 on the
/// racing line, where GT2's AI lifts for a car ahead and does not brake.
const CLEAR_BEHIND_M: i32 = 60;

/// Whether car `i` should stay out a lap more ([`PitInputs::way_in_taken`]): another car is on its way in and not in the lane
/// yet, or one the AI drives races beside it or close behind. (A player cannot keep it out.)
fn way_in_taken(cars: &Cars<Classic>, i: usize, length: i32) -> bool {
    let at = |k: usize| cars.progress.rows[k].distance.0;
    (0..cars.race_state.rows.len()).any(|j| {
        if j == i || cars.entrant.rows[j].ghost {
            return false;
        }
        match cars.race_state.rows[j].state {
            RaceState::PitEntry => !cars.ground.rows[j].in_pit_lane,
            RaceState::Racing => {
                let behind = (at(i) - at(j) + (10 << 16)).rem_euclid(length.max(1));
                driven_by_ai(cars, j) && behind < (CLEAR_BEHIND_M + 10) << 16
            }
            _ => false,
        }
    })
}

/// T12, the `Ai` part: the race-state and pit step of every car in the running order, with this tick's and last
/// tick's course distances and race states (`prev`, `before`: before the race flow's step, whose finish may have
/// set a car's state: the AI then puts it on its line first, as GT2's finish does through `8003692C`).
pub fn race_state_stage(w: &mut World<Classic>, prev: &[CourseDistanceQ], before: &[RaceState]) {
    let World { cars, race, events, .. } = w;
    // A9's retire check raised these this tick (car+0x7B9 bit 3)
    for e in &events.events {
        if let race::events::Event::PitRequested { car } = e {
            reach(Branch::PitRequestFolded);
            cars.race_state.rows[car.0 as usize].pit_request = true;
        }
    }
    let Some(cx) = ai_context(race) else { return };
    if !cx.lines.has(AiLine::PitLane) {
        // no pit step (80036C50 returns before it), but a finish this tick still puts the car on its line: GT2's
        // finish (80036A78) sets the race state through 8003692C whatever the course (a Machine Test's or a
        // license's course has no pit lane)
        reach(Branch::NoPitLaneStep);
        let frozen = race.hold.fields_left.0 != 0;
        for &car in &race.order.order {
            let i = car.0 as usize;
            let now = cars.race_state.rows[i].state;
            if now == before[i] {
                continue;
            }
            reach(Branch::FinishLinesNoPitLane);
            let mut ai = cars.ai.rows[i];
            let mut rs = cars.race_state.rows[i];
            {
                let v = car_view(cars, i, frozen);
                finish_lines(
                    &v,
                    &cx,
                    &mut AiCar {
                        state: &mut ai,
                        race: &mut rs,
                    },
                    before[i],
                    now,
                );
            }
            cars.ai.rows[i] = ai;
            cars.race_state.rows[i] = rs;
        }
        return;
    }
    let frozen = race.hold.fields_left.0 != 0;
    let in_turn = cx.lines.hints.as_ref().is_some_and(|h| h.in_turn);
    for &car in &race.order.order {
        let i = car.0 as usize;
        // (WORLD-120: a car on its pit timer steps the pit once per GT2 tick, the tick the timer moved: its timed
        // branches (new tires at one second left) read GT2's tick count)
        if !race.sub.first()
            && cars.race_state.rows[i].pit_timer != 0
            && cars.race_state.rows[i].state == RaceState::PitLane
            && before[i] == RaceState::PitLane
        {
            continue;
        }
        let lp = cars.laps.rows[i];
        let tires = &cars.tires.rows[i];
        // (the car's own new-tire start)
        let new_tire = race
            .constants
            .tire_wear
            .map_or(0, |t| t.for_car(cars.spec.rows[i].tire_wear.cold_start).new_tire_start);
        let p = PitInputs {
            laps: race.setup.laps,
            new_tire_wear: new_tire,
            lap: lp.lap,
            moved_backward: lp.wrong_way,
            backward_over_line: lp.backward_over_line,
            finish: lp.finish,
            low_grip: tires.low_grip,
            tires_used: tires.wear.0.iter().any(|&wr| wr != new_tire),
            wheel_damaged: cars.wheel_damage.rows[i].misalignment.0.iter().any(|&m| m != 0),
            // (a partial world without the steering or the HUD columns: the AI fixture's)
            full_throttle: cars.steering.rows.get(i).is_none_or(|s| s.full_throttle),
            own_distance: race.own_ai.as_deref().is_some_and(|a| a.pits_two),
            way_in_taken: in_turn && !cars.entrant.rows[i].ghost && way_in_taken(cars, i, cx.lines.course_length.0),
        };
        let mut ai = cars.ai.rows[i];
        let mut rs = cars.race_state.rows[i];
        let mut msg = cars.hud_message.rows.get(i).copied().unwrap_or_default();
        let out = {
            let v = car_view(cars, i, frozen);
            let mut c = AiCar {
                state: &mut ai,
                race: &mut rs,
            };
            let now = c.race.state;
            if now != before[i] {
                finish_lines(&v, &cx, &mut c, before[i], now);
            }
            pit_step(
                &v,
                &cx,
                &mut c,
                &p,
                cars.progress.rows[i].distance,
                prev[i],
                &mut msg,
                events,
                car,
            )
        };
        cars.ai.rows[i] = ai;
        cars.race_state.rows[i] = rs;
        if let Some(m) = cars.hud_message.rows.get_mut(i) {
            *m = msg;
        }
        // the stop's two changes to the car, where GT2 makes them (inside the step)
        if out.stop_started {
            crate::physics::classic::pit::stop_start(cars, i, race.tick_rate);
        }
        if out.tires_changed {
            crate::physics::classic::pit::tire_service(cars, i, race.constants.tire_wear.as_ref());
        }
        if out.finish_from_pit {
            // the finish waited for the pit lane's end (finish.rs): the race state now
            finish_car(
                &mut cars.laps.rows[i],
                &mut cars.race_state.rows[i],
                race.timing.point_to_point,
                race.setup.kind,
            );
        }
        if out.low_grip_cleared {
            // GT2 clears car+0x7B9 bit 2 inside the step (the tires' flag;applied here, it was only
            // announced)
            cars.tires.rows[i].low_grip = false;
            events.push(race::events::Event::PitBoxLeft { car });
        }
    }
}

#[cfg(test)]
mod tests;
