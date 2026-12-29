//! The game's own computer driver: one driver for every opponent of a race, its styles four rows of numbers.
//!
//! What it reads: Classic's world ([`World`]): each car's body, spec, tires, progress and race state, the course
//! with its lines and walls, the rolling start and the pit lane's line. From the modern core it reads the tire heat,
//! and it builds a core of the race's own settings to measure each car on a flat plane as the race loads
//! ([`grip`]).
//!
//! What it returns: GT2's driver command for a car and a step ([`Drivers::drive`]), through `profile-classic`'s
//! [`OwnDrivers`] hook, which the race flow calls. [`road::Road`] also serves as the line a big grid is lined up
//! along ([`race::grid::GridRoad`]).
//!
//! Its limits: it drives only a car that races or cools down after the finish. The grid, the pits and recovery
//! by reset stay with GT2's driver ([`profile_classic::ai::driver`]). It runs in Classic's world only, with
//! lengths and speeds read from GT2's integer units into meters and seconds. [`Drivers::of`] gives None for a
//! course without a line or a car that cannot be measured, and GT2's driver then has the race.
//!
//! * [`road`]: the line the cars drive and the room beside it, worked out once from a course.
//! * [`grip`]: what a car can do, measured on a flat plane.
//! * [`plan`]: the speed for each place of the line.
//! * [`traffic`]: the place across the road and the speed the other cars leave.
//! * [`hands`]: steering and pedals for a step, and getting going again after a spin.
//! * [`style`]: the four styles and how near the limit a race's opponents drive.
//!
//! It depends on `profile-classic` (the world, the hook, GT2's command), `modern-core` (the measuring core, tire
//! heat), `race` (race state, the grid's road), `course` (the probe, the walls, the flat plane), `classic-core`
//! (GT2's quantities), `engine-core` (the styles' random numbers) and `engine-storage` (the saved state).

pub mod grip;
pub mod hands;
pub mod plan;
pub mod road;
pub mod style;
pub mod traffic;

use std::sync::Arc;

use classic_core::units::Classic;
use engine_storage::keep::{In, Keep, Out, Shape, Why, get_each};
use profile_classic::components::race::AiLine;
use profile_classic::hooks::OwnDrivers;
use profile_classic::world::World;
use race::components::RaceState;

use grip::{Grip, Kin};
use plan::Plan;
use road::{Place, Road};
pub use style::Style;
use style::{Push, Row};

/// The newest way this driver drives, as a recording's start file names it (`computer-driver`; 0: GT2's driver).
/// 2: on paved courses it starts no pass in a bend ([`traffic::Race::waits`]).
pub const DRIVER: u8 = 2;

/// Who drives how, for a race.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Styles {
    /// By car: the players' cars first (driven by it on autopilot and after the finish only), then the opponents.
    pub cars: Vec<Style>,
    /// The race's seed: no two of a style are twins.
    pub seed: u32,
    /// The way they drive ([`DRIVER`]).
    pub version: u8,
    /// How near the limit the opponents drive: the cars from the `people`th on.
    pub push: Push,
    pub people: usize,
}

/// The fastest a quicker opponent comes to its pit entry, km/h, and how hard it brakes for it, m/s2.
const ENTRY_KMH: f64 = 120.0;
const ENTRY_BRAKE: f64 = 3.5;

/// One car's driver.
#[derive(Clone, Debug, PartialEq)]
pub struct Driver {
    pub row: Row,
    pub grip: Grip,
    pub plan: Plan,
    /// Each surface's grip against the one it was measured on.
    pub on: [f64; 8],
    pub me: hands::Hands,
    /// Only for measuring how the others get on with a player (`mixed-cars driver`, `--test player=`): the others
    /// take it for a person's car, it takes no notice of them, keeps this far left of the line, m, and stops when
    /// told.
    pub acts: Option<(f64, bool)>,
}

/// What every driver sees of a car.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Seen {
    pub place: Place,
    pub p: [f64; 2],
    /// Along the road and to the left of it, m/s; the rubber band's time in it.
    pub on: f64,
    pub left: f64,
    /// How hard it brakes, m/s2 (0: it does not), over the last tenth of a second.
    pub slows: f64,
    /// Which way it points against the road, rad.
    pub turned: f64,
    /// Half of what it takes along the road, and across it.
    pub half: [f64; 2],
    /// It is on the road and can be hit.
    pub there: bool,
    /// A person drives it.
    pub person: bool,
}

/// The drivers of a race.
#[derive(Clone, PartialEq)]
pub struct Drivers {
    pub road: Arc<Road>,
    pub cars: Vec<Driver>,
    pub seen: Vec<Seen>,
    /// Leaning on a car is allowed here (Professional's and Master's physics).
    pub rubs: bool,
    /// They wait for a straight to start a pass: the second version, on a paved course. On dirt and snow waiting
    /// gains nothing, and on a course that is all bends a much faster car never gets by.
    pub waits: bool,
    /// A car comes to its pit entry no faster than [`ENTRY_KMH`]: where the opponents are quicker than the styles
    /// alone make them. Faster than that, GT2's driver, which has the car from there, meets the wall or misses
    /// the mouth.
    pub eases: bool,
}

impl std::fmt::Debug for Drivers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Drivers({} cars, {} stations)", self.cars.len(), self.road.at.len())
    }
}

impl Drivers {
    /// For a race just built, its physics chosen, before its first tick. None: no line to drive, or a car that
    /// will not drive on the plane; GT2's driver then has the race.
    pub fn of(w: &World<Classic>, styles: &Styles, rubs: bool) -> Option<Drivers> {
        let (course, t) = (w.race.course.as_deref()?, w.race.classic_tables.as_deref()?);
        let road = Arc::new(Road::of(course, &w.race.ai_lines, t)?);
        let mut count = [0u32; 8];
        for a in &road.at {
            count[usize::from(a.surface & 7)] += 1;
        }
        let most = (0..7u8).max_by_key(|k| (count[usize::from(*k)], 7 - k)).unwrap_or(0);
        let mut cars: Vec<Driver> = Vec::with_capacity(w.car_count());
        for i in 0..w.car_count() {
            let same = (0..i).find(|&j| w.cars.spec.rows[j] == w.cars.spec.rows[i]);
            let grip = match same {
                Some(j) => cars[j].grip.clone(),
                None => grip::measure(w, i, most)?,
            };
            let mut row = styles.cars.get(i).copied().unwrap_or_default().row().own(styles.seed, i);
            let push = if i < styles.people { Push::default() } else { styles.push };
            row.margin *= f64::from(push.bend) / 100.0;
            let on = plan::surfaces(&w.cars.spec.rows[i], &grip);
            let plan = Plan::with(&road, &grip, &on, row.margin, f64::from(push.brake) / 100.0);
            cars.push(Driver { plan, row, grip, on, me: Default::default(), acts: None });
        }
        Some(Drivers {
            road,
            seen: vec![Seen::default(); cars.len()],
            cars,
            rubs,
            waits: styles.version >= 2 && most <= 1,
            eases: styles.push != Push::default(),
        })
    }

    /// Every car's place on the road, once before the drivers of a step.
    pub fn look(&mut self, w: &World<Classic>) {
        let m = |v: i32| f64::from(v) / 4096.0;
        let dt = 1.0 / f64::from(w.race.sim_rate().0.max(1));
        for i in 0..w.car_count().min(self.seen.len()) {
            let b = &w.cars.body.rows[i];
            let p = [m(b.position.x.0), m(b.position.y.0)];
            let was = self.seen[i];
            let mut place = self.road.near(was.place.k, p);
            if place.n.abs() > 25.0 || was == Seen::default() || road::len(road::sub(p, was.p)) > 10.0 {
                place = self.road.find(p, f64::from(w.cars.progress.rows[i].distance.0) / 65536.0);
            }
            let a = self.road.at[place.k];
            let k = Kin::of(b);
            let h = f64::from(b.heading.0) * std::f64::consts::TAU / 4096.0;
            let f = [-libm::sin(h), libm::cos(h)];
            let time = f64::from(w.cars.time_scale.rows[i].0.0 as i16) / 4096.0;
            let v = [f[0] * k.on - f[1] * k.left, f[1] * k.on + f[0] * k.left];
            let turned = libm::atan2(a.way[0] * f[1] - a.way[1] * f[0], road::dot(a.way, f));
            let g = &w.cars.spec.rows[i].geometry;
            let long = (m(g.box_half_length.0) + m(g.box_half_width.0)) / 2.0;
            let wide = f64::from(g.frontal_width.0 as i16) / 4096.0;
            let (s, c) = (libm::sin(turned).abs(), libm::cos(turned).abs());
            let e = &w.cars.entrant.rows[i];
            let on = road::dot(v, a.way) * time;
            let slows = if was == Seen::default() {
                0.0
            } else {
                was.slows + ((was.on - on) / dt - was.slows) * (dt / 0.1).min(1.0)
            };
            self.seen[i] = Seen {
                place,
                p,
                on,
                slows: slows.clamp(0.0, 15.0),
                left: road::dot(v, road::left(a.way)) * time,
                turned,
                half: [long * c + wide * s, long * s + wide * c],
                there: !e.ghost && !w.cars.ground.rows[i].in_pit_lane,
                person: !e.ai_controlled() && !e.autopilot || self.cars[i].acts.is_some(),
            };
        }
    }

    /// Whether this driver has car `i` now.
    pub fn takes(&self, w: &World<Classic>, i: usize) -> bool {
        let r = &w.cars.race_state.rows[i];
        // (an open course's road starts at its line: GT2's driver steers a rolling start's cars up to it)
        if !self.road.closed && w.race.rolling.as_deref().is_some_and(|x| x.holds(i)) {
            return false;
        }
        i < self.cars.len()
            && w.race.hold.fields_left.0 == 0
            && r.pit_timer == 0
            && matches!(r.state, RaceState::Racing | RaceState::CoolDown)
    }

    /// GT2's driver has car `i`.
    pub fn leaves(&mut self, i: usize) {
        if let Some(c) = self.cars.get_mut(i) {
            c.me = Default::default();
        }
    }

    /// Car `i` is to stop in the pits and near where GT2's driver takes it in, so many meters on: on the line by
    /// then.
    fn pits(&self, w: &World<Classic>, i: usize) -> Option<f64> {
        const NEAR_M: f64 = 350.0;
        let lane = w.race.ai_lines.get(AiLine::PitLane).filter(|_| w.cars.race_state.rows[i].pit_request)?;
        let m = |d: i32| f64::from(d) / 65536.0;
        let to = (m(lane.nodes[0].distance.0) - m(w.cars.progress.rows[i].distance.0))
            .rem_euclid(self.road.length.max(1.0));
        (to < NEAR_M).then_some(to)
    }

    /// Car `i`'s command for a step of `dt` s (its own time).
    pub fn drive(&mut self, w: &World<Classic>, i: usize, dt: f64) -> profile_classic::commands::AiCommand<Classic> {
        let time = f64::from(w.cars.time_scale.rows[i].0.0 as i16) / 4096.0;
        let rolls = w.race.rolling.as_deref().filter(|r| r.holds(i));
        let wish = if let Some(r) = rolls {
            // (in the file of a rolling start: on the line, no thought of the others)
            hands::Wish { cap: r.file.speed(), ..Default::default() }
        } else {
            let pits = self.pits(w, i);
            let race = traffic::Race { rubs: self.rubs, pits: pits.is_some(), waits: self.waits };
            let mut wish = traffic::wish(&self.road, &mut self.cars[i], &self.seen, i, time.max(0.1), dt, race);
            if let Some(to) = pits.filter(|_| self.eases) {
                let v = ENTRY_KMH / 3.6;
                wish.cap = wish.cap.min((v * v + 2.0 * ENTRY_BRAKE * to).sqrt() * time);
            }
            wish
        };
        let calm = w.cars.race_state.rows[i].state == RaceState::CoolDown;
        let seen = self.seen[i];
        hands::step(w, i, &self.road, &mut self.cars[i], &seen, &wish, dt, calm)
    }
}

/// The game's own drivers of a race, read back from where the race holds them ([`World::race`]'s `drivers`). None:
/// GT2's driver has the race.
pub fn drivers_of(held: &Option<Box<dyn OwnDrivers>>) -> Option<&Drivers> {
    held.as_deref()?.as_any().downcast_ref()
}

/// [`drivers_of`], to change them.
pub fn drivers_of_mut(held: &mut Option<Box<dyn OwnDrivers>>) -> Option<&mut Drivers> {
    held.as_deref_mut()?.as_any_mut().downcast_mut()
}

/// The fields and kinds of what a saved race keeps of the drivers ([`OwnDrivers::keep`]), a line each, sorted by
/// type.
pub fn kept_shape() -> Vec<String> {
    let mut s = Shape::default();
    hands::Hands::shape(&mut s);
    Seen::shape(&mut s);
    s.lines.into_values().flatten().collect()
}

/// The game's own drivers as the classic race flow calls them.
impl OwnDrivers for Drivers {
    fn look(&mut self, w: &World<Classic>) {
        Drivers::look(self, w);
    }

    fn takes(&self, w: &World<Classic>, i: usize) -> bool {
        Drivers::takes(self, w, i)
    }

    fn leaves(&mut self, i: usize) {
        Drivers::leaves(self, i);
    }

    fn drive(&mut self, w: &World<Classic>, i: usize, dt: f64) -> profile_classic::commands::AiCommand<Classic> {
        Drivers::drive(self, w, i, dt)
    }

    fn keep(&self, cars: &'static str, seen: &'static str, o: &mut Out) {
        let me: Vec<_> = self.cars.iter().map(|c| c.me).collect();
        o.each(cars, &me);
        o.each(seen, &self.seen);
    }

    fn take_up(&mut self, seen: bool, i: &mut In<'_>) -> Result<(), Why> {
        if seen {
            return get_each(&mut self.seen, i);
        }
        let mut me: Vec<_> = self.cars.iter().map(|c| c.me).collect();
        get_each(&mut me, i)?;
        self.cars.iter_mut().zip(me).for_each(|(c, me)| c.me = me);
        Ok(())
    }

    fn sound(&self) -> bool {
        self.seen.iter().all(|s| s.place.k < self.road.at.len())
    }

    fn clone_box(&self) -> Box<dyn OwnDrivers> {
        Box::new(self.clone())
    }

    fn eq_dyn(&self, other: &dyn OwnDrivers) -> bool {
        other.as_any().downcast_ref::<Drivers>() == Some(self)
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

engine_storage::keep!(Seen { place, p, on, left, slows, turned, half, there, person });

#[cfg(test)]
mod tests;
