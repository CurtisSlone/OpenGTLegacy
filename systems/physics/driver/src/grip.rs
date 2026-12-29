//! What a car can do, found by driving it on a flat plane while the race loads: the race's own physics,
//! the car's own tires and parts.

use std::sync::Arc;

use course::course::Course;
use course::fixtures::flat;

use profile_classic::ai::systems::PadControls;
use profile_classic::components::car::{ClutchPhase, ControlSource, GearRequest};
use race::ids::CarIndex;
use profile_classic::ids::PerWheel;
use profile_classic::course::CourseLocator;
use profile_classic::run::{TickHooks, run_classic_tick};
use profile_classic::schedule::TickStage;
use profile_classic::world::{Cars, World};
use modern_core::state::ModernPhysics;
use classic_core::units::{Ang4096, Classic, CourseDistanceQ, Fields, PedalQ12, PhysLen, Vec3};

const TAU: f64 = std::f64::consts::TAU;
pub const G: f64 = 9.8;

/// The speeds its sideways grip is measured at, m/s.
pub const SIDE_AT: [f64; 4] = [12.0, 20.0, 32.0, 50.0];
/// The shares of that grip the front tires' angle is kept for.
const SHARES: [f64; 4] = [0.4, 0.7, 0.9, 1.0];
/// How the grip at [`SIDE_AT`] compares in the middle car, and how far one may lie from what the others say.
const USUAL: [f64; 4] = [0.95, 1.0, 1.07, 1.17];
const APART: f64 = 0.25;
/// No car holds more than this, m/s2, sideways at 20 m/s or on its brakes (the best of 1,921 cars on two sets of
/// physics: 24.0 and 19.0): one that reads more hops on the plane under GT2's rules and is thrown round. And the
/// middle car's grip, for one without a reading.
const MOST: [f64; 2] = [25.0, 20.0];
const MIDDLE: f64 = 14.5;
/// The front tires' angles of the middle car, for one whose own reading does not count.
const FRONT: [f64; 4] = [0.04, 0.07, 0.1, 0.15];
/// The steps of the table of its pull, m/s.
const PULL_M: f64 = 5.0;
/// A car this fast has got away, m/s.
pub const AWAY: f64 = 1.6;

/// One car's own figures, m/s and m/s2, on new warm tires.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Grip {
    /// The most sideways pull it holds at [`SIDE_AT`].
    pub side: [f64; 4],
    /// The front tires' angle to their way at [`SHARES`] of it, rad, at 20 and at 50 m/s.
    pub front: [[f64; 4]; 2],
    /// Its best braking, and the pedal for it.
    pub brake: f64,
    pub pedal: f64,
    /// Full throttle, each 5 m/s.
    pub pull: Vec<f64>,
    pub top: f64,
    /// Its pull from a stand to [`AWAY`] on tarmac once its clutch bites, m/s2, launched as this driver does.
    pub launch: f64,
    /// The surface it was measured on.
    pub surface: u8,
}

impl Grip {
    pub fn side_at(&self, v: f64) -> f64 {
        let k = SIDE_AT[1..3].iter().filter(|x| v > **x).count();
        let f = ((v - SIDE_AT[k]) / (SIDE_AT[k + 1] - SIDE_AT[k])).clamp(0.0, 1.6);
        (self.side[k] + f * (self.side[k + 1] - self.side[k])).max(1.0)
    }

    pub fn pull_at(&self, v: f64) -> f64 {
        let x = (v / PULL_M).max(0.0);
        let k = x as usize;
        let at = |k: usize| self.pull.get(k).copied().unwrap_or(0.0);
        at(k) + (at(k + 1) - at(k)) * (x - k as f64)
    }

    /// The front tires' angle to their way that gives `share` of its sideways grip at `v`.
    pub fn front_at(&self, share: f64, v: f64) -> f64 {
        let f = ((v - SIDE_AT[1]) / (SIDE_AT[3] - SIDE_AT[1])).clamp(0.0, 1.0);
        let at = |k: usize| self.front[0][k] + (self.front[1][k] - self.front[0][k]) * f;
        let x = share.abs().min(1.0);
        let (mut a, mut b) = ((0.0, 0.0), (SHARES[0], at(0)));
        #[allow(clippy::needless_range_loop)]
        for k in 1..4 {
            if x > b.0 {
                (a, b) = (b, (SHARES[k], at(k)));
            }
        }
        (a.1 + (b.1 - a.1) * (x - a.0) / (b.0 - a.0)) * share.signum()
    }
}

/// The hands on the plane.
#[derive(Default)]
struct Hands {
    steer: f64,
    throttle: f64,
    brake: f64,
    /// The clutch as this driver has it, not held on.
    launches: bool,
}

impl CourseLocator for Hands {
    fn course_distance(&mut self, _w: &World<Classic>, _car: CarIndex) -> CourseDistanceQ {
        CourseDistanceQ(1 << 20)
    }
}

impl PadControls for Hands {
    fn pad_controls(&mut self, car: CarIndex, w: &mut World<Classic>) {
        let clutch = !self.launches || super::hands::clutch(w, usize::from(car.0), 0.5);
        let c = &mut w.cars.control.rows[usize::from(car.0)];
        let p = |v: f64| PedalQ12((v * 4096.0) as i16);
        c.steer = Ang4096((self.steer * 4096.0 / TAU).round() as i16);
        c.throttle = p(self.throttle);
        c.brake = p(self.brake);
        c.handbrake = p(0.0);
        c.clutch_request = p(f64::from(u8::from(clutch)));
        c.engine_throttle_request = p(self.throttle);
        c.brake_demand_request = PerWheel([p(self.brake); 4]);
        c.gear_request = GearRequest::None;
        c.shift_hold_ticks = 0;
    }
}

impl TickHooks for Hands {
    fn untyped(&mut self, _stage: TickStage, _world: &mut World<Classic>) {}

    fn typed_physics(&self) -> bool {
        true
    }
}

/// Car `i`'s columns alone.
fn only(c: &Cars<Classic>, i: usize) -> Cars<Classic> {
    let mut o = Cars::<Classic>::default();
    macro_rules! take {
        ($($f:ident),*) => {$(
            if let Some(v) = c.$f.rows.get(i) {
                o.$f.rows.push(v.clone());
            }
        )*};
    }
    take!(entrant, spec, control, steering, wheel_steer, wheel_damage, effective, assist_measures, dt, time_scale,
        powertrain, wheel_spin, tires, aero, body, suspension, move_vector, contacts, surroundings, ground,
        ground_plane, wheel_ground, progress, laps, licence, race_state, ai, render, dirt, audio_inputs, rumble, hud,
        hud_message);
    o
}

/// Car `i` of `w` alone on the plane, standing. None: a world the physics does not run.
fn on_plane(w: &World<Classic>, i: usize, plane: &Arc<Course>) -> Option<World<Classic>> {
    let t = w.race.classic_tables.clone()?;
    let mut l = World::<Classic>::new(w.race.setup.clone(), w.race.rules.clone());
    // (a field that is rolling already: as its cars stood)
    l.cars = only(w.race.rolling.as_deref().and_then(|r| r.stood()).unwrap_or(&w.cars), i);
    let r = &mut l.race;
    r.tick_rate = w.race.tick_rate;
    r.surfaces = w.race.surfaces.clone();
    r.constants = w.race.constants.clone();
    r.constants.tire_wear = None;
    r.ai_table = w.race.ai_table.clone();
    r.classic_tables = Some(t.clone());
    r.course = Some(plane.clone());
    r.order.order = vec![CarIndex(0)];
    r.damper_clicks = w.race.damper_clicks.get(i).copied().into_iter().collect();
    r.rubber_band.enabled = false;
    r.hold.fields_left = Fields(0);
    r.pairs = profile_classic::physics::classic::start::pair_state_reset(1);
    r.modern = modern_core::state::modern_of(&w.race.modern).map(|m| {
        let mut g = m.globals.clone();
        g.tire_heat = false;
        Box::new(ModernPhysics::with_globals(m.rate, m.seed, g)) as Box<dyn profile_classic::hooks::Modern>
    });
    let cars = &mut l.cars;
    cars.entrant.rows[0].source = ControlSource::Ai;
    cars.entrant.rows[0].autopilot = false;
    cars.race_state.rows[0] = Default::default();
    // (heights out of range: no plane for this car, and GT2's driver has the race)
    let height = cars.ground_plane.rows[0].height.0;
    let b = &mut cars.body.rows[0];
    let z = b.position.z.0.checked_sub(height)?;
    b.position = Vec3 { x: PhysLen(200 * 4096), y: PhysLen(-250 * 4096), z: PhysLen(z) };
    (b.heading, b.pitch, b.roll) = (Ang4096(0), Ang4096(0), Ang4096(0));
    b.previous_position_xz = [b.position.x, b.position.y];
    b.basis = profile_classic::physics::classic::body::euler_to_basis(&t, 0, 0, 0);
    let p = &mut cars.ground_plane.rows[0];
    (p.height, p.pitch, p.roll) = (PhysLen(0), Ang4096(0), Ang4096(0));
    p.basis = profile_classic::physics::classic::body::euler_to_basis(&t, 0, 0, 0);
    let g = &mut cars.wheel_ground.rows[0];
    for k in 0..4 {
        let ground = g.ground_height.0[k].0;
        g.ground_height.0[k] = PhysLen(0);
        g.probe_height.0[k] = PhysLen(g.probe_height.0[k].0.checked_sub(ground.checked_mul(16)?)?);
        g.surface.0[k].0 = plane.sections.first()?.faces.first()?.surface;
    }
    cars.ground.rows[0].section_hint = 0;
    cars.ground.rows[0].in_pit_lane = false;
    Some(l)
}

/// The sideways grip at the four speeds, each near what the others say: a car that snaps round or hops on the plane
/// reads three times its grip at one speed, one that cannot keep up the speed next to none.
fn agreed(side: [f64; 4]) -> [f64; 4] {
    let as_one: Vec<f64> = side.iter().zip(USUAL).map(|(x, u)| x.max(0.1) / u).filter(|x| *x < MOST[0]).collect();
    let near = |a: f64, b: f64| (a / b).max(b / a) <= 1.0 + APART;
    let backed = |x: f64| as_one.iter().filter(|y| near(x, **y)).count();
    // (where no two agree: the one nearest 1 g)
    let far = |x: f64| libm::log(x / G).abs();
    let by = as_one
        .iter()
        .copied()
        .reduce(|a, b| if (backed(b), -far(b)) > (backed(a), -far(a)) { b } else { a })
        .unwrap_or(MIDDLE);
    core::array::from_fn(|k| side[k].clamp(by * USUAL[k] * (1.0 - APART), by * USUAL[k] * (1.0 + APART)))
}

/// How a car moves, its own frame: forward, to the left, turning to the left; m/s, rad/s.
#[derive(Clone, Copy, Debug, Default)]
pub struct Kin {
    pub on: f64,
    pub left: f64,
    pub yaw: f64,
}

impl Kin {
    pub fn of(b: &profile_classic::components::car::RigidBody<Classic>) -> Kin {
        let m = |v: i32| f64::from(v) / 4096.0;
        let h = f64::from(b.heading.0) * TAU / 4096.0;
        let (s, c) = (libm::sin(h), libm::cos(h));
        let (x, y) = (m(b.velocity.x.0), m(b.velocity.y.0));
        Kin { on: -x * s + y * c, left: -x * c - y * s, yaw: f64::from(b.yaw_rate.0) * TAU / 524_288.0 }
    }
}

/// A drive on the plane from `v` m/s: `hands` sets them by the time and how the car moves, until it says no.
fn drive(start: &World<Classic>, v: f64, mut hands: impl FnMut(&mut Hands, f64, Kin) -> bool) {
    let mut w = start.clone();
    if v > 0.5 {
        profile_classic::physics::classic::start::rolling_start(&mut w.cars, 0, (v * 3.6).round() as i32);
    }
    let mut h = Hands::default();
    let dt = 1.0 / f64::from(w.race.tick_rate.0.max(1));
    let mut t = 0.0;
    while t < 30.0 && hands(&mut h, t, Kin::of(&w.cars.body.rows[0])) {
        run_classic_tick(&mut w, &mut h, None);
        w.events.events.clear();
        t += dt;
        let b = &w.cars.body.rows[0].position;
        if b.x.0.abs().max(b.y.0.abs()) > 505 * 4096 {
            break;
        }
    }
}

/// [`Grip::launch`]: at full throttle on the plane, the time it is slower than [`AWAY`] with its clutch no more let go.
fn launch(start: &World<Classic>) -> f64 {
    let mut w = start.clone();
    let mut h = Hands { throttle: 1.0, launches: true, ..Hands::default() };
    let dt = 1.0 / f64::from(w.race.tick_rate.0.max(1));
    let (mut t, mut s) = (0.0, 0.0);
    while t < 12.0 && Kin::of(&w.cars.body.rows[0]).on < AWAY {
        run_classic_tick(&mut w, &mut h, None);
        w.events.events.clear();
        t += dt;
        s += if w.cars.powertrain.rows[0].clutch == ClutchPhase::Declutched { 0.0 } else { dt };
    }
    if t < 12.0 { AWAY / s.max(dt) } else { 0.0 }
}

/// Car `i`'s figures on `surface`.
pub fn measure(w: &World<Classic>, i: usize, surface: u8) -> Option<Grip> {
    let plane = Arc::new(flat(surface));
    let start = on_plane(w, i, &plane)?;
    let g = &start.cars.spec.rows[0].geometry;
    let to_front = f64::from(g.front_axle_distance.0).abs() / 4096.0;
    let dt = 1.0 / f64::from(w.race.tick_rate.0.max(1));
    let lock = (f64::from(start.cars.spec.rows[0].steering.limit.0) * TAU / 4096.0).clamp(0.1, 0.5);
    let mut out = Grip { surface, ..Grip::default() };
    let mut all: [Vec<(f64, f64)>; 4] = Default::default();
    for (k, v) in SIDE_AT.into_iter().enumerate() {
        // the front tires' angle to their way is drawn up slowly at that speed
        let mut seen: Vec<(f64, f64)> = Vec::new();
        drive(&start, v, |h, t, k| {
            let way = libm::atan2(k.left + k.yaw * to_front, k.on.max(1.0));
            let angle = lock * 1.3 * t / 6.0;
            h.steer = (way + angle).clamp(-0.6, 0.6);
            h.throttle = (0.3 + 0.35 * (v - k.on)).clamp(0.0, 1.0);
            h.brake = 0.0;
            let speed = k.on.hypot(k.left);
            let well = k.left.abs() < 0.36 * k.on && speed > 0.85 * v && speed < 1.15 * v;
            seen.push((angle, if well { speed * k.yaw } else { 0.0 }));
            t < 6.0
        });
        // (held for 0.6 s)
        let wide = ((0.6 / dt) as usize).max(1);
        all[k] = seen
            .windows(wide.min(seen.len().max(1)))
            .map(|s| (s[s.len() / 2].0, s.iter().map(|x| x.1).sum::<f64>() / s.len() as f64))
            .collect();
        out.side[k] = all[k].iter().map(|x| x.1).fold(0.0, f64::max);
    }
    let read = out.side;
    out.side = agreed(read);
    for (j, k) in [1, 3].into_iter().enumerate() {
        for (n, share) in SHARES.into_iter().enumerate() {
            out.front[j][n] = all[k]
                .iter()
                .find(|x| x.1 >= out.side[k] * share * 0.995)
                .filter(|_| out.side[k] == read[k])
                .map_or(FRONT[n], |x| x.0);
        }
    }
    for pedal in [0.5, 0.7, 0.85, 1.0] {
        let (mut first, mut last) = (None, (0.0, 0.0));
        drive(&start, 45.0, |h, t, k| {
            (h.throttle, h.brake) = (0.0, if t > 0.1 { pedal } else { 0.0 });
            if k.on < 42.0 && k.on > 10.0 {
                first = first.or(Some((t, k.on)));
                last = (t, k.on);
            }
            t < 12.0 && k.on > 10.0
        });
        let a = first.map_or(0.0, |f: (f64, f64)| (f.1 - last.1) / (last.0 - f.0).max(0.1));
        if a > out.brake * 1.01 {
            (out.brake, out.pedal) = (a, pedal);
        }
    }
    if out.brake > MOST[1] {
        out.brake = out.side[1] * 0.9;
    }
    if w.race.slow_cars {
        // (on tarmac whatever the course is made of: on ice every car gets away slowly)
        out.launch = launch(&on_plane(w, i, &Arc::new(flat(0)))?);
    }
    (out.pull, out.top) = pulls(&start, false);
    // (some of the weakest do not get away with the clutch held on, or are not at 5 m/s in 12 s)
    let weak = w.race.weak_cars && out.pull[1] <= LEAST;
    if weak {
        (out.pull, out.top) = pulls(&start, true);
    }
    let fine = out.side.iter().all(|x| *x > 1.0)
        && out.brake > 1.0
        && (out.pull[1] > LEAST || weak && out.pull[0] > LEAST);
    fine.then_some(out)
}

/// The least pull that is a reading, m/s2.
const LEAST: f64 = 0.1;

/// [`Grip::pull`] and [`Grip::top`]. `weak`: from a stand with the clutch as this driver has it, with time for the
/// engine to rev up before it bites, and for longer.
fn pulls(start: &World<Classic>, weak: bool) -> (Vec<f64>, f64) {
    let dt = 1.0 / f64::from(start.race.tick_rate.0.max(1));
    let (mut pull, mut top) = (vec![0.0; 24], 0.0f64);
    let mut seen = vec![false; pull.len()];
    let mut rising = false;
    for from in [0.0, 17.0, 34.0, 50.0, 67.0, 84.0] {
        let mut band = vec![(0.0, None::<f64>, 0.0); pull.len()];
        let mut end = 0.0;
        // (the fastest yet, and when)
        let mut best = (0.0, 0.0);
        drive(start, from, |h, t, k| {
            (h.throttle, h.brake, h.launches) = (1.0, 0.0, weak && from == 0.0);
            end = k.on;
            if t > 0.4 {
                let b = &mut band[((k.on / PULL_M) as usize).min(23)];
                *b = (b.0 + dt, b.1.or(Some(k.on)), k.on);
            }
            if k.on > best.0 + 0.05 {
                best = (k.on, t);
            }
            // (no faster for 2.5 s, a change of gear is shorter: its top)
            let waits = weak && best.0 == 0.0 && t < 12.0;
            t < if weak { 30.0 } else { 12.0 } && (waits || t - best.1 < 2.5)
        });
        let still = end > best.0 - 0.1;
        for (k, b) in band.iter().enumerate() {
            if let (true, Some(first)) = (b.0 > 0.15 && !seen[k], b.1) {
                (pull[k], seen[k]) = (((b.2 - first) / b.0).max(0.0), true);
            }
        }
        if end > from {
            top = top.max(best.0);
            rising = still;
        } else {
            // (the drive before was still speeding up: its top lies between the two)
            if rising {
                top = top.max(end);
            }
            break;
        }
    }
    // (a weak car's drives leave steps between them)
    for k in 1..seen.len() {
        if let (false, Some(b)) = (seen[k], (k..seen.len()).find(|b| seen[*b])) {
            pull[k] = pull[k - 1] + (pull[b] - pull[k - 1]) / (b + 1 - k) as f64;
        }
    }
    if pull[0] < pull[1] {
        pull[0] = pull[1];
    }
    (pull, top)
}

#[cfg(test)]
mod tests;
