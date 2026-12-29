//! The leagues' races driven by the AI again, and what came before every car that stood or was put back.
//! It changes nothing by itself: the switches ([`Tests`]) are this tool's, for counter-tests.

use physics::RaceParts;
use std::fmt::Write as _;
use std::path::Path;

use game::events::book::Book;
use game::events::programs::{self, OwnEvent, Programs};
use game::events::title;
use game::mixed::data::{Pool, Profile};
use game::mixed::{Rival, title as fields};
use game::race::{DriveRequest, EventCode, RaceMode, RaceSession};
use ovol::models::records::event::Event;
use physics::PhysicsModel;
use physics::choice::Level;
use computer_driver::{DRIVER, Drivers, Style, Styles};

use crate::titles::{controls, on_dirt_tires};
use crate::{Ctx, Res, leagues};

/// How a player's car behaves that takes no notice of the others (a person in the game's cars' eyes). The opponents let
/// it by first, so that all of them come up behind it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Act {
    /// As a good driver, only blind to the others.
    Blind,
    /// Four fifths of its speed everywhere.
    Slow,
    /// Brakes from twice as far.
    Early,
    /// Goes from one side of the line to the other, 3.5 m out, every 7 s.
    Odd,
    /// Stops dead in the middle of its driving for 5 s, every 40 s.
    Stops,
}

impl Act {
    const ALL: [(&'static str, Act); 5] = [("blind", Act::Blind), ("slow", Act::Slow), ("early", Act::Early), ("odd", Act::Odd), ("stops", Act::Stops)];
}

/// The player's behavior as it goes: the opponents' own speeds while they let it by, and the player's.
#[derive(Default)]
pub struct Acting {
    /// GT2's driver gets the opponents once the player is ahead (for comparison).
    pub gt2: bool,
    kept: Vec<Vec<f64>>,
    mine: Vec<f64>,
    ahead: Option<f64>,
}

impl Acting {
    /// Before each tick at clock `t`.
    pub fn step(&mut self, act: Act, w: &mut World, t: f64) {
        let d = |w: &World, i: usize| {
            let l = &w.cars.laps.rows[i];
            let len = f64::from(w.race.timing.length.0) / 65536.0;
            f64::from(w.cars.progress.rows[i].distance.0) / 65536.0 + f64::from(l.lap - i16::from(l.backward_over_line)) * len
        };
        let first = (1..w.car_count()).all(|i| d(w, 0) > d(w, i) + 15.0);
        let Some(all) = computer_driver::drivers_of_mut(&mut w.race.drivers) else { return };
        if self.kept.is_empty() {
            self.kept = all.cars.iter().map(|c| c.plan.speed.clone()).collect();
            all.cars[1..].iter_mut().for_each(|c| c.plan.speed.iter_mut().for_each(|v| *v = v.min(12.0)));
            let c = &all.cars[0];
            self.mine = match act {
                Act::Slow => c.plan.speed.iter().map(|v| v * 0.8).collect(),
                Act::Early => computer_driver::plan::Plan::of(&all.road, &computer_driver::grip::Grip { brake: c.grip.brake * 0.5, ..c.grip.clone() }, &c.on, c.row.margin).speed,
                _ => c.plan.speed.clone(),
            };
        }
        if self.ahead.is_none() && (first || t > 60.0) {
            self.ahead = Some(t);
            for (c, k) in all.cars[1..].iter_mut().zip(&self.kept[1..]) {
                c.plan.speed.clone_from(k);
            }
            all.cars[0].plan.speed.clone_from(&self.mine);
            if self.gt2 {
                all.cars.truncate(1);
                all.seen.truncate(1);
            }
        }
        let Some(from) = self.ahead else { return };
        let t = t - from;
        let me = &mut all.cars[0];
        let side = if act != Act::Odd { 0.0 } else if ((t / 7.0) as u32).is_multiple_of(2) { 3.5 } else { -3.5 };
        me.acts = Some((side, act == Act::Stops && t % 40.0 > 35.0));
    }
}

/// What a counter-test changes in a race (nothing by default). None of it is in the game.
#[derive(Clone, Default)]
pub struct Tests {
    /// Modern's knobs by name (`modern-set`).
    pub set: String,
    /// Modern at this level's knobs, not the game's default.
    pub level: Option<Level>,
    /// The AI's speed for a bend, times this (0: as it is).
    pub corner: f64,
    /// The distance the AI brakes in, times this (0: as it is).
    pub brake: f64,
    /// How far ahead the AI looks along its line, times this (0: as it is).
    pub look: f64,
    /// The AI brakes for two nodes on GT2's own courses too.
    pub two: bool,
    /// A reversing car whose own rule says forward is done reversing ([`way_out`]).
    pub out: bool,
    /// Modern's engine is let off the clutch when a gear change leaves the gearbox under idle ([`keep_running`]).
    pub idle: bool,
    /// The cars start pointing along their line.
    pub straight: bool,
    /// The game's own driver has the cars ([`computer_driver`]), all of these styles in turn (`c`, `b`, `s`, `a`; opponents from
    /// the first letter on).
    pub own: Option<String>,
    /// With `own`: the driver as recordings with this `computer-driver` have it (0: the game's now).
    pub driver: u8,
    /// Every car drives as if alone: no contacts, nobody seen (the order by speed alone).
    pub ghosts: bool,
    /// How the player's car behaves toward the game's own driver's cars ([`Act`]).
    pub player: Option<Act>,
    /// With `player`: GT2's driver has the opponents from then on.
    pub then_gt2: bool,
    /// The difficulty of `driver`'s races (None: before the setting).
    pub hard: Option<game::difficulty::Difficulty>,
    /// In `driver` the player's car has parts up to the event's limit.
    pub tuned: bool,
    /// With `tuned`: the player brings the quickest such car of five at the quick end of the event's laps, not one of the middle.
    pub best: bool,
    /// The opponents' push in place of the difficulty's.
    pub push: Option<computer_driver::style::Push>,
    /// Not a change: this car's samples of every race, all of them, go to `OUT.trace.tsv`.
    pub trace: Option<usize>,
}

impl Tests {
    /// `corner=0.95,brake=1.2,look=0.7,two,out,idle,straight,level=amateur`, from `--test`.
    pub fn parse(&mut self, words: &str) -> Res<()> {
        for w in words.split(',') {
            let (k, v) = w.split_once('=').unwrap_or((w, ""));
            let num = || v.parse::<f64>().map_err(|_| format!("--test {w}: a number"));
            match k {
                "corner" => self.corner = num()?,
                "brake" => self.brake = num()?,
                "look" => self.look = num()?,
                "two" => self.two = true,
                "out" => self.out = true,
                "idle" => self.idle = true,
                "straight" => self.straight = true,
                "hard" => self.hard = Some(game::difficulty::Difficulty::parse(v).ok_or(format!("--test {w}: easy, normal or hard"))?),
                "tuned" => (self.tuned, self.best) = (true, v == "best"),
                "table" => game::difficulty::try_table(&std::fs::read_to_string(v).map_err(|e| format!("{v}: {e}"))?)?,
                "push" => {
                    let p = v.split_once('/').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)));
                    let (bend, brake) = p.ok_or(format!("--test {w}: push=BEND/BRAKE in percent"))?;
                    self.push = Some(computer_driver::style::Push { bend, brake });
                }
                "player" => self.player = Some(Act::ALL.into_iter().find(|(n, _)| *n == v).ok_or(format!("--test {w}: no such player"))?.1),
                "then-gt2" => self.then_gt2 = true,
                "ghosts" => self.ghosts = true,
                "own" => self.own = Some(if v.is_empty() { "b".into() } else { v.into() }),
                "driver" => self.driver = v.parse().ok().filter(|n| (1..=DRIVER).contains(n)).ok_or(format!("--test {w}: 1 to {DRIVER}"))?,
                "level" => {
                    self.level = Some(Level::ALL.into_iter().find(|l| l.key() == v).ok_or(format!("--test {w}: no such level"))?)
                }
                _ => return Err(format!("--test {w}: corner=, brake=, look=, two, out, idle, straight, ghosts, own=, driver=, hard=, table=, tuned, tuned=best, push=, player=, then-gt2 or level=")),
            }
        }
        Ok(())
    }

    /// The physics this run has for modern.
    pub fn physics(&self, c: &mut physics::PhysicsChoice) {
        if c.model != physics::choice::ModelKind::Modern {
            return;
        }
        if let Some(l) = self.level {
            *c = profiles::choice(l);
        }
        if !self.set.is_empty() {
            let comma = if c.modern.set.is_empty() { "" } else { "," };
            c.modern.set = format!("{}{comma}{}", c.modern.set, self.set);
        }
    }

    pub fn apply(&self, s: &mut RaceSession) {
        let w = s.model.world_mut();
        let by = |v: i32, f: f64| (f64::from(v) * f).round() as i32;
        if self.corner > 0.0 {
            let mut t = w.race.ai_table.clone();
            for r in t.classes.iter_mut() {
                r.corner_gain.0 = by(r.corner_gain.0, self.corner);
                r.corner_offset.0 = by(r.corner_offset.0, self.corner);
            }
            w.race.ai_table = t;
        }
        if self.brake > 0.0 {
            for c in w.cars.spec.rows.iter_mut() {
                c.ai.inv_decel = by(c.ai.inv_decel.into(), self.brake).min(i16::MAX.into()) as i16;
                c.ai.brake_decel_term = by(c.ai.brake_decel_term, self.brake);
            }
        }
        if self.look > 0.0 {
            for r in w.race.ai_table.classes.iter_mut() {
                r.lookahead_min.0 = by(r.lookahead_min.0, self.look);
                r.lookahead_max.0 = by(r.lookahead_max.0, self.look);
            }
        }
        if self.two && w.race.own_ai.is_none() && w.race.modern.is_some() {
            w.race.own_ai = Some(Box::new(profile_classic::ai::recovery_fix::OwnAi { brake_two: true, ..Default::default() }));
        }
        self.drivers(w);
        if self.ghosts {
            w.cars.entrant.rows.iter_mut().for_each(|e| e.ghost = true);
        }
        if let (true, Some(t)) = (self.straight, w.race.classic_tables.clone()) {
            for i in 0..w.car_count() {
                let Some((_, way)) = aim(w, &t, i, 2 << 16) else { continue };
                let b = &mut w.cars.body.rows[i];
                b.heading.0 = way as i16;
                b.basis = profile_classic::physics::classic::body::euler_to_basis(&t, b.pitch.0.into(), b.roll.0.into(), way);
            }
        }
    }

    /// The opponents have the game's own driver as the game deals it (`own=mix`).
    pub fn mixed(&self) -> bool {
        self.own.as_deref() == Some("mix")
    }

    /// The `computer-driver` a race of this run has. GT2's has the cars unless `own=mix`.
    pub fn version(&self) -> u8 {
        match (self.mixed(), self.driver) {
            (false, _) => 0,
            (true, 0) => DRIVER,
            (true, n) => n,
        }
    }

    /// The game's own driver put in, its styles from the letters of `own`.
    pub fn drivers(&self, w: &mut World) {
        let Some(letters) = self.own.as_ref().filter(|_| !self.mixed()) else { return };
        let of: Vec<Style> = letters.chars().filter_map(Style::from_letter).collect();
        let n = w.car_count();
        let cars = (0..n).map(|i| if i == 0 || of.is_empty() { Style::Balanced } else { of[(i - 1) % of.len()] }).collect();
        let rubs = w.race.modern().is_some_and(|m| w.race.sim_rate().0 > 60 && !m.cars.is_empty());
        let version = if self.driver == 0 { DRIVER } else { self.driver };
        let d = Drivers::of(w, &Styles { cars, seed: 1, version, ..Styles::default() }, rubs);
        w.race.drivers = d.map(|d| Box::new(d) as Box<dyn profile_classic::hooks::OwnDrivers>);
        if w.race.drivers.is_none() {
            println!("no driver of the game's own for this race");
        }
    }

    /// After each tick.
    fn tick(&self, s: &mut RaceSession, done: &mut [f64], dt: f64) {
        let w = s.model.world_mut();
        if self.idle {
            keep_running(w);
        }
        if !self.out {
            return;
        }
        let Some(t) = w.race.classic_tables.clone() else { return };
        for (i, done) in done.iter_mut().enumerate() {
            way_out(w, &t, i, done, dt);
        }
    }
}

type World = profile_classic::world::World<classic_core::units::Classic>;

/// Where car `i` aims when it looks `ahead` (course distance): the error of its heading, and the heading of its line there
/// (4,096 a turn).
fn aim(w: &World, t: &profile_classic::classic::ClassicTables, i: usize, ahead: i32) -> Option<(i32, i32)> {
    let (st, b, d) = (&w.cars.ai.rows[i], &w.cars.body.rows[i], w.cars.progress.rows[i].distance.0);
    let at = |d: i32| w.race.ai_lines.point(t, st.line, usize::from(st.next_node), d);
    let (here, to) = (at(d)?, at(d.wrapping_add(ahead))?);
    let way = t.atan2s(-(to.0 - here.0), to.1 - here.1);
    let want = t.atan2s(-(to.0 - b.position.x.0), to.1 - b.position.y.0);
    Some((classic_core::math::angle_diff(want, b.heading.0.into()), way))
}

/// The counter-test for modern's stalled engine: classic lets the clutch go when a gear change finds the gearbox turning no
/// faster than the engine's idle (GT2's 80038EE0, `ShiftAboveLimit`); modern has no such rule, its engine runs down to 0
/// rpm with the throttle shut for the change, and a car that stands then never gets it back.
fn keep_running(w: &mut World) {
    use profile_classic::components::car::ClutchPhase;
    let Some(m) = w.race.modern_mut() else { return };
    for (c, p) in m.cars.iter_mut().zip(&m.params) {
        let idle = p.engine.idle_rpm / 60.0 * std::f64::consts::TAU;
        if c.clutch == ClutchPhase::ShiftSlip && c.wheel_side_omega(p) <= idle {
            c.clutch = ClutchPhase::Declutched;
        }
    }
}

/// The counter-test for GT2's reversing state (code 3), which ends only when the car points within 10 degrees of a spot 10 m
/// on, or backs into something, while a car rolling back is told to drive forward already at a little more than that: it
/// goes to and fro on the spot. Here it ends once that has been so for half a second with the nose off the wall; the car
/// is then in GT2's recovering state (code 4), which drives forward.
fn way_out(w: &mut World, t: &profile_classic::classic::ClassicTables, i: usize, done: &mut f64, dt: f64) {
    use profile_classic::components::race::Recovery;
    let sp = w.cars.body.rows[i].speed.0;
    let near = |e: i32| e.abs() < forward_window(sp) + 23;
    let going = w.cars.ai.rows[i].recovery == Recovery::Reverse
        && w.cars.contacts.rows[i].wall_result & 3 == 0
        && sp.abs() < 5690
        && aim(w, t, i, 10 << 16).is_some_and(|a| near(a.0));
    *done = if going { *done + dt } else { 0.0 };
    if *done >= 0.5 {
        w.cars.ai.rows[i].recovery = Recovery::Recover;
        *done = 0.0;
    }
}

/// How far off its way a reversing car may point and still be told to drive forward, at speed `sp` (4,096 a m/s): 10 degrees
/// at rest, up to 60 at 30 km/h backward (GT2's 800377E0).
fn forward_window(sp: i32) -> i32 {
    if sp >= 0 {
        113
    } else if sp > -34140 {
        113 - 568 * sp / 34140
    } else {
        682
    }
}

/// One car at one moment, distances in the record's meters.
#[derive(Clone, Copy, Default)]
struct At {
    t: f64,
    lap: i16,
    d: f64,
    section: i16,
    /// To the left of its line.
    off: f64,
    speed: f64,
    /// The way it goes against the way it points, degrees.
    slide: f64,
    /// The way it points against the way of the line, degrees.
    turned: f64,
    here: f64,
    next: f64,
    radius: f64,
    mode: u8,
    gear: i32,
    throttle: f64,
    brake: f64,
    steer: f64,
    /// The corners on a wall since the last sample, and whether another car was touched.
    wall: u8,
    car: bool,
    near: f64,
    who: usize,
    recovery: u8,
    line: usize,
    height: f64,
    /// The most wheelspin (modern only).
    spin: f64,
    surface: u8,
    state: u8,
    rpm: f64,
    /// GT2's clutch phase (0: engaged).
    clutch: u8,
    put: bool,
}

const COLUMNS: &str = "t\tlap\td\tsection\toff\tspeed\tslide\tturned\there\tnext\tradius\tmode\tgear\tthrottle\tbrake\tsteer\twall\tcar\tnear\twho\trecovery\tline\theight\tspin\tsurface\tstate\trpm\tclutch\tput";

impl At {
    fn row(&self) -> String {
        format!(
            "{:.2}\t{}\t{:.1}\t{}\t{:.1}\t{:.1}\t{:.0}\t{:.0}\t{:.1}\t{:.1}\t{:.0}\t{}\t{}\t{:.2}\t{:.2}\t{:.1}\t{}\t{}\t{:.1}\t{}\t{}\t{}\t{:.2}\t{:.2}\t{}\t{}\t{:.0}\t{}\t{}",
            self.t, self.lap, self.d, self.section, self.off, self.speed, self.slide, self.turned, self.here, self.next,
            self.radius, self.mode, self.gear, self.throttle, self.brake, self.steer, self.wall, u8::from(self.car), self.near,
            self.who, self.recovery, self.line, self.height, self.spin, self.surface, self.state, self.rpm, self.clutch, u8::from(self.put)
        )
    }
}

/// Samples a second.
const RATE: f64 = 30.0;
const STAND_MPS: f64 = 1.5;
const STAND_S: f64 = 5.0;
/// How much before a stand is written, and after it, seconds.
const BEFORE_S: f64 = 20.0;
const AFTER_S: f64 = 12.0;
/// The parts of a lap its times are written for.
const PARTS: usize = 20;

/// Race `s` driven to its end: every car's samples, the finish times.
fn drive(s: &mut RaceSession, c: &Ctx, minutes: f64) -> (Vec<Vec<At>>, f64) {
    let (mut done, mut clock) = (vec![0.0; s.model.cars().len()], 0.0);
    s.model.set_autopilot(true);
    let k = s.draw.frame.map_or(1.0, |m| f64::from(m[0][0]));
    let n = s.model.cars().len();
    let length = f64::from(s.model.world().race.timing.length.0) / 65536.0 / k;
    let fp = |v: i32| f64::from(v) / 4096.0;
    let mut all = vec![Vec::new(); n];
    let (mut touch, mut last, mut resets) = (vec![(0u8, false); n], 0.0, 0);
    let mut was: Vec<[f64; 2]> = vec![[0.0; 2]; n];
    let mut ticks = 0u32;
    while s.model.race().clock < minutes * 60.0 && ticks < (minutes * 60.0 * 130.0) as u32 {
        ticks += 1;
        s.model.tick(&[physics::DriverInput::default()]);
        let t = s.model.race().clock;
        c.tests.tick(s, &mut done, t - clock);
        clock = t;
        let back = s.model.ai_resets();
        let cars = s.model.cars();
        let w = s.model.world();
        let place: Vec<[f64; 2]> = w.cars.body.rows.iter().map(|b| [fp(b.position.x.0), fp(b.position.y.0)]).collect();
        let mut put = vec![false; n];
        for i in 0..n {
            put[i] = back > resets && (place[i][0] - was[i][0]).hypot(place[i][1] - was[i][1]) > 5.0;
            let k = &w.cars.contacts.rows[i];
            // (the AI's near-wall answer counts too: a car that leans on a wall crosses it now and then only)
            touch[i].0 |= k.wall_result | if k.wall { 1 << k.wall_corner } else { 0 };
            touch[i].1 |= k.car;
        }
        (resets, was) = (back, place.clone());
        if t - last < 1.0 / RATE - 1e-6 && !put.contains(&true) {
            continue;
        }
        last = t;
        for i in 0..n {
            let (st, b, ctl) = (&w.cars.ai.rows[i], &w.cars.body.rows[i], &w.cars.control.rows[i]);
            let dist = w.cars.progress.rows[i].distance.0;
            let at = |d: i32| w.race.ai_lines.point(&c.data.tables.classic, st.line, usize::from(st.next_node), d);
            let h = f64::from(b.heading.0) / 4096.0 * std::f64::consts::TAU;
            let (f, l) = ([-h.sin(), h.cos()], [-h.cos(), -h.sin()]);
            let v = [fp(b.velocity.x.0), fp(b.velocity.y.0)];
            let (ahead, side) = (v[0] * f[0] + v[1] * f[1], v[0] * l[0] + v[1] * l[1]);
            let (mut off, mut turned) = (0.0, 0.0);
            if let (Some(a), Some(q)) = (at(dist), at(dist.wrapping_add(2 << 16))) {
                let way = [fp(q.0 - a.0), fp(q.1 - a.1)];
                let len = way[0].hypot(way[1]).max(1e-6);
                let to = [place[i][0] - fp(a.0), place[i][1] - fp(a.1)];
                off = (way[0] * to[1] - way[1] * to[0]) / len / k;
                turned = (way[0] * f[1] - way[1] * f[0]).atan2(way[0] * f[0] + way[1] * f[1]).to_degrees();
            }
            let gap = |j: usize| (place[j][0] - place[i][0]).hypot(place[j][1] - place[i][1]) / k;
            let who = (0..n).filter(|j| *j != i).min_by(|a, b| gap(*a).total_cmp(&gap(*b))).unwrap_or(i);
            let radius = w.race.ai_lines.get(st.line).map_or(0.0, |l| {
                let j = (usize::from(st.next_node) + l.count - 1) % l.count;
                fp(l.node(j).radius) / k
            });
            let m = w.race.modern().and_then(|m| m.cars.get(i));
            let (wall, car) = std::mem::take(&mut touch[i]);
            use profile_classic::components::race::SegmentMode as M;
            all[i].push(At {
                t,
                lap: w.cars.laps.rows[i].lap,
                d: f64::from(dist) / 65536.0 / k,
                section: w.cars.ground.rows[i].section_hint,
                off,
                speed: ahead,
                slide: if ahead.hypot(side) > 1.0 { side.atan2(ahead).to_degrees() } else { 0.0 },
                turned,
                here: fp(st.speed_here.0),
                next: if st.next_kind.code() == 0 { 999.0 } else { fp(st.speed_next.0) },
                radius,
                mode: match st.mode {
                    M::Straight => 0,
                    M::Arc1 | M::Arc2 => 1,
                    M::Braking => 2,
                    M::BrakingInArc => 3,
                    M::Other(_) => 4,
                },
                gear: i32::from(w.cars.powertrain.rows[i].gear),
                throttle: fp(ctl.throttle.0.into()),
                brake: fp(ctl.brake.0.into()),
                steer: cars[i].wheels[0].steer.to_degrees(),
                wall,
                car,
                near: if who == i { 999.0 } else { gap(who) },
                who,
                recovery: st.recovery.code(),
                line: st.line as usize,
                height: fp(b.position.z.0) / k,
                spin: m.map_or(0.0, |m| -m.slip.iter().copied().fold(0.0, f64::min)),
                surface: m.map_or(0, |m| m.surface.iter().copied().max().unwrap_or(0)),
                state: w.cars.race_state.rows[i].state as u8,
                rpm: cars[i].rpm,
                clutch: w.cars.powertrain.rows[i].clutch as u8,
                put: put[i],
            });
        }
        if w.cars.laps.rows.iter().all(|l| l.finish_time.is_some()) {
            break;
        }
        let first = w.cars.laps.rows.iter().filter_map(|l| l.finish_time).map(|t| t.0).min();
        if first.is_some_and(|f| t > f64::from(f) * 1.25e-3 + 30.0) {
            break;
        }
    }
    (all, length)
}

/// `trail OUT.tsv COURSE SEED LEVEL CAR SECONDS`: an Arcade race of six driven by the AI, every sample of car CAR.
pub fn trail(c: &Ctx, out: &Path, course: &str, seed: u32, level: &str, car: usize, seconds: f64) -> Res<()> {
    let level = Level::ALL.into_iter().find(|l| l.key() == level).ok_or("no such level")?;
    let req = DriveRequest {
        course: Some(course.into()),
        car: Some("gt2-dvpgn".into()),
        mode: RaceMode::Single { laps: 9, level: race::field::Level::Normal, seed },
        ..DriveRequest::default()
    };
    let mut k = controls(crate::drivers::profile(level), false);
    k.physics = profiles::choice(level);
    let mut s = c.race(&req, &k)?;
    let ids: Vec<String> = s.draw.field.iter().map(|f| f.id.clone()).collect();
    println!("the field: {}", ids.join(" "));
    let w = s.model.world();
    println!("rolling resistance by surface: {:?}", w.race.surfaces.rolling_resistance.map(|v| f64::from(v.0) / 4096.0));
    println!("car {car}'s grip by surface: {:?}", w.cars.spec.rows.get(car).map(|s| s.surface_grip.grip.map(|g| f64::from(g) / 256.0)));
    let (all, _) = drive(&mut s, c, seconds / 60.0);
    let v = all.get(car).ok_or("no such car")?;
    let t: String = std::iter::once(COLUMNS.to_string()).chain(v.iter().map(At::row)).map(|r| r + "\n").collect();
    std::fs::write(out, t).map_err(|e| format!("{}: {e}", out.display()))
}

/// The moments a car stood or was put back, and the stretch of its samples to write for each.
fn moments(v: &[At], laps: i16) -> Vec<(bool, usize, std::ops::Range<usize>)> {
    let (mut out, mut from, mut k) = (Vec::new(), None::<usize>, 0);
    let back = |k: usize, s: f64| v[..k].partition_point(|a| a.t < v[k].t - s);
    while k < v.len() {
        let a = &v[k];
        if a.put {
            out.push((true, k, back(k, BEFORE_S + 15.0)..(k + 1)));
            from = None;
        } else if a.speed.abs() > STAND_MPS || a.t < 8.0 || a.lap > laps {
            if let Some(f) = from.take()
                && a.t - v[f].t >= STAND_S
            {
                let to = v.partition_point(|x| x.t < v[f].t + AFTER_S);
                out.push((false, f, back(f, BEFORE_S)..to));
            }
        } else {
            from.get_or_insert(k);
        }
        k += 1;
    }
    out
}

/// What happened to the cars of a race: how often one went into GT2's reversing state and how often it stayed there for
/// 5 seconds, spins (over 60 degrees at speed), hits on a wall (over 5 m/s) and on a car, seconds far off the line, and how
/// often an engine was dead (under 300 rpm) for 2 seconds.
fn counts(all: &[Vec<At>]) -> String {
    let (mut n, mut stalls) = ([0usize; 6], 0);
    for v in all {
        let mut since = None::<f64>;
        let (mut spun, mut hit, mut car) = (-9.0, -9.0, -9.0);
        for (a, b) in v.iter().zip(v.iter().skip(1)) {
            if b.recovery == 3 && a.recovery != 3 {
                (n[0], since) = (n[0] + 1, Some(b.t));
            }
            if b.recovery != 3 && since.take().is_some_and(|s| b.t - s >= 5.0) {
                n[1] += 1;
            }
            // (one more only after two seconds without)
            let mut once = |is: bool, last: &mut f64, k: usize| {
                if is {
                    n[k] += usize::from(b.t - *last > 2.0);
                    *last = b.t;
                }
            };
            once(b.slide.abs() > 60.0 && a.slide.abs() > 60.0 && b.t > 3.0, &mut spun, 2);
            once(b.wall != 0 && b.speed.abs() > 5.0, &mut hit, 3);
            once(b.car, &mut car, 4);
        }
        n[5] += v.iter().filter(|a| a.off.abs() > 4.0).count();
        stalls += v.chunk_by(|a, b| (a.rpm < 300.0) == (b.rpm < 300.0)).filter(|c| c[0].rpm < 300.0 && c.len() as f64 > 2.0 * RATE).count();
    }
    format!("{}\t{}\t{}\t{}\t{}\t{:.0}\t{stalls}", n[0], n[1], n[2], n[3], n[4], n[5] as f64 / RATE)
}

/// Every hit of a car on a wall at over 5 m/s: where, how fast, how far off its line, whether it slid before, whether it
/// spun within 3 seconds after (over 45 degrees) and its lowest speed in the 5 after.
fn hits(v: &[At], key: &str) -> String {
    let (mut t, mut last) = (String::new(), -9.0);
    for (k, a) in v.iter().enumerate() {
        if a.wall == 0 || a.speed < 5.0 {
            continue;
        }
        let new = a.t - last > 2.0;
        last = a.t;
        if !new || a.t < 3.0 {
            continue;
        }
        let after = |s: f64| v[k..].iter().take_while(move |x| x.t < a.t + s);
        let slid = v[..k].iter().rev().take_while(|x| x.t > a.t - 1.0).any(|x| x.slide.abs() > 20.0);
        let car = v[..k].iter().rev().take_while(|x| x.t > a.t - 2.0).any(|x| x.car);
        let spun = after(3.0).any(|x| x.slide.abs() > 45.0 && x.speed.abs() > 2.0);
        let low = after(5.0).map(|x| x.speed).fold(999.0, f64::min);
        let _ = writeln!(
            t,
            "{key}\t{:.1}\t{}\t{:.0}\t{}\t{:.1}\t{:.1}\t{:.0}\t{:.1}\t{}\t{}\t{}\t{:.1}",
            a.t, a.lap, a.d, a.section, v[k.saturating_sub(2)].speed, v[k.saturating_sub(2)].here, a.radius, a.off, u8::from(slid), u8::from(car),
            u8::from(spun), low
        );
    }
    t
}

struct Work<'a> {
    event: &'a Event,
    round: u8,
    seed: u32,
    /// The field is drawn for this physics...
    drawn: Profile,
    /// ...and raced on this one.
    on: Profile,
}

/// `standing OUT FIELDS [WORDS [COURSE]]`: every round of the leagues' events with one of WORDS (with commas) in
/// `event/round/seed/physics/course` (`-`: all) driven with FIELDS fields; on COURSE when one is given. `as_modern`: classic
/// races modern's fields. `OUT.races.tsv`, `OUT.stands.tsv` (the moments), `OUT.before.tsv` (the samples before each) and
/// `OUT.laps.tsv` (every lap in twentieths) and `OUT.hits.tsv` (every hit on a wall).
pub fn write(c: &Ctx, out: &Path, fields_n: u32, words: &str, course: Option<&str>, as_modern: bool) -> Res<()> {
    let (mut book, pool) = (Book::with(&c.roots, &Programs::default()), Pool::read(&c.roots));
    if let Some(id) = course {
        for e in book.events.iter_mut().filter(|e| programs::is_own(&e.id)) {
            e.races.iter_mut().for_each(|r| r.course = Some(id.into()));
        }
    }
    let mut work = Vec::new();
    for e in book.events.iter().filter(|e| programs::is_own(&e.id)) {
        for r in 1..=e.races.len() as u8 {
            let round = if e.races.len() > 1 { r } else { 0 };
            let on_course = title::race_of(e, round).ok().and_then(|r| r.course.as_deref()).unwrap_or("-");
            for seed in 1..=fields_n {
                for on in Profile::ALL {
                    let name = format!("{}/{round}/{seed}/{}/{on_course}/", e.id, on.name());
                    if words == "-" || words.split(',').any(|w| w.split('+').all(|w| name.contains(w))) {
                        work.push(Work { event: e, round, seed, drawn: if as_modern { Profile::Modern } else { on }, on });
                    }
                }
            }
        }
    }
    println!("{} races", work.len());
    let rows = c.each(&work, |m, x| -> Res<[String; 6]> {
        let (e, p) = (x.event, x.drawn);
        let race = title::race_of(e, x.round)?;
        let count = usize::from(title::cars(race)) - 1;
        let field = fields::draw_on(m, &c.roots, &pool, e, count, x.seed, p, true)?.field;
        let may = leagues::by_pace(m, &pool, e, p, x.seed as usize);
        let car = may.get((x.seed as usize - 1) % may.len().max(1)).ok_or("no car may enter it")?;
        let req = DriveRequest {
            course: race.course.clone(),
            car: Some(car.id.clone()),
            mode: RaceMode::Event { code: EventCode::new(&e.id).ok_or("no code")?, seed: x.seed, round: x.round },
            field: Some(field.clone()),
            own_event: Some(OwnEvent::new(e.clone())),
            ..if title::loose(e) { on_dirt_tires(c, &car.id)? } else { DriveRequest::default() }
        };
        let mut s = c.race(&req, &controls(x.on, true))?;
        let (all, length) = drive(&mut s, c, 90.0);
        let key = format!("{}\t{}\t{}\t{}\t{}", e.id, x.round, x.seed, x.on.name(), race.course.as_deref().unwrap_or("-"));
        let w = s.model.world();
        let ids: Vec<&str> = std::iter::once(car.id.as_str())
            .chain(field.iter().map(|f| if let Rival::Car { id, .. } = f { id.as_str() } else { "-" }))
            .collect();
        let mut t: [String; 6] = Default::default();
        let times = w.cars.laps.rows.iter().map(|l| l.finish_time.map_or("-".into(), |t| format!("{:.1}", f64::from(t.0) / 1000.0)));
        let _ = writeln!(t[0], "{key}\t{}\t{length:.0}\t{}\t{}\t{}\t{}", s.laps, times.collect::<Vec<_>>().join(" "), ids.join(" "), s.model.ai_resets(), counts(&all));
        for (i, v) in all.iter().enumerate() {
            let known = pool.cars.iter().find(|k| k.id == ids[i]);
            let name = known.map_or("-", |k| k.name.as_str());
            let layout = known.and_then(|k| k.layout).map_or("-".into(), |l| menu::garage::layout_word(l).to_string());
            let spec = &w.cars.spec.rows[i];
            let raced = known.and_then(|k| m.raced_on(k, title::tires(e)));
            let figures = raced.map_or("-\t-".into(), |r| format!("{}\t{}", r.hp(), r.kg));
            let car = format!("{i}\t{}\t{name}\t{layout}\t{figures}\t{:.3}", ids[i], f64::from(spec.ai.lateral_grip) / 4096.0);
            if c.tests.trace == Some(i) {
                let id = format!("{}/{}/{}/{}/{i}", e.id, x.round, x.seed, x.on.name());
                for a in v {
                    let _ = writeln!(t[4], "{id}\t{}", a.row());
                }
            }
            t[5].push_str(&hits(v, &format!("{key}\t{i}\t{}", ids[i])));
            for (put, k, range) in moments(v, s.laps as i16) {
                let a = &v[k];
                let id = format!("{}/{}/{}/{}/{i}/{:.1}", e.id, x.round, x.seed, x.on.name(), a.t);
                let _ = writeln!(t[1], "{id}\t{key}\t{car}\t{}\t{}", if put { "put" } else { "stood" }, if put && k > 0 { v[k - 1] } else { *a }.row());
                let mut last = -1.0;
                for a in &v[range] {
                    if a.t - last >= 0.099 || a.put || a.wall != 0 || a.car {
                        let _ = writeln!(t[2], "{id}\t{}", a.row());
                        last = a.t;
                    }
                }
            }
            // every lap: when the car came to each twentieth of it, what it touched, how far off its line
            for lap in 1..=s.laps as i16 {
                let on: Vec<&At> = v.iter().filter(|a| a.lap == lap).collect();
                let (Some(first), Some(end)) = (on.first(), on.last()) else { continue };
                let mut part = [0.0f64; PARTS];
                let mut reached = 0;
                for a in &on {
                    let k = ((a.d / length * PARTS as f64) as usize).min(PARTS - 1);
                    // (a car put on the grid behind the line reads the lap's end)
                    while reached < k && k <= reached + 3 {
                        part[reached] = a.t - first.t;
                        reached += 1;
                    }
                }
                part[PARTS - 1] = end.t - first.t;
                let sum = |f: &dyn Fn(&At) -> bool| on.iter().filter(|a| f(a)).count() as f64 / RATE;
                let _ = writeln!(
                    t[3],
                    "{key}\t{car}\t{lap}\t{}\t{:.1}\t{:.1}\t{:.1}\t{:.1}",
                    part.map(|p| format!("{p:.2}")).join(" "),
                    sum(&|a| a.wall != 0),
                    sum(&|a| a.car),
                    sum(&|a| a.off.abs() > 4.0),
                    sum(&|a| a.slide.abs() > 20.0 && a.speed > 5.0),
                );
            }
        }
        Ok(t)
    })?;
    let key = "event\tround\tseed\tphysics\tcourse";
    let car = "n\tid\tname\tlayout\thp\tkg\tai_grip";
    let mut all = [
        format!("{key}\tlaps\tlength\ttimes\tcars\tput_back\treverses\treverses_5s\tspins\twall_hits\tcar_hits\toff_s\tstalls\n"),
        format!("moment\t{key}\t{car}\twhat\t{COLUMNS}\n"),
        format!("moment\t{COLUMNS}\n"),
        format!("{key}\t{car}\tlap\tparts\twall_s\tcar_s\toff_s\tslide_s\n"),
        format!("moment\t{COLUMNS}\n"),
        format!("{key}\tn\tid\tt\tlap\td\tsection\tspeed\there\tradius\toff\tslid_before\tcar_before\tspun\tlowest\n"),
    ];
    for (x, r) in work.iter().zip(rows) {
        match r {
            Ok(t) => all.iter_mut().zip(t).for_each(|(a, t)| a.push_str(&t)),
            Err(why) => println!("WRONG {} {} {}: {why}", x.event.id, x.round, x.on.name()),
        }
    }
    for (name, t) in ["races.tsv", "stands.tsv", "before.tsv", "laps.tsv", "trace.tsv", "hits.tsv"].iter().zip(all) {
        if *name == "trace.tsv" && c.tests.trace.is_none() {
            continue;
        }
        let f = out.with_extension(name);
        std::fs::write(&f, t).map_err(|e| format!("{}: {e}", f.display()))?;
    }
    Ok(())
}

/// `starts OUT.tsv [WORD]`: how the cars stand on the grid of every course with a field: their heading against the line's, the
/// way from the first car to the last against it, and how far off the line they are.
pub fn starts(c: &Ctx, out: &Path, word: &str) -> Res<()> {
    // (a license course has no line for six cars and never loads for them)
    use ovol::models::records::event::EventKind as K;
    let book = Book::with(&c.roots, &Programs::default());
    let field = |e: &&Event| matches!(e.kind, K::Race | K::Series | K::Endurance | K::Rally);
    let raced = book.events.iter().filter(field).flat_map(|e| &e.races).flat_map(|r| r.course.iter().chain(&r.courses));
    let ids: std::collections::BTreeSet<&str> = raced.map(String::as_str).filter(|id| id.contains(word)).collect();
    let ids: Vec<&str> = ids.into_iter().collect();
    let rows = c.each(&ids, |_, id| -> Res<String> {
        let req = DriveRequest {
            course: Some(id.trim_start_matches("gt2-").to_string()),
            car: Some("gt2-dvpgn".into()),
            mode: RaceMode::Single { laps: 1, level: race::field::Level::Normal, seed: 1 },
            ..DriveRequest::default()
        };
        let s = c.race(&req, &controls(Profile::Classic, false))?;
        let k = s.draw.frame.map_or(1.0, |m| f64::from(m[0][0]));
        let (w, t) = (s.model.world(), &c.data.tables.classic);
        let deg = |a: i32| f64::from(a) / 4096.0 * 360.0;
        let diff = classic_core::math::angle_diff;
        let n = w.car_count();
        let Some((_, way)) = aim(w, t, 0, 10 << 16) else { return Err("no line".into()) };
        let at = |i: usize| w.cars.body.rows[i].position;
        // (two by two or one behind the other: from the fifth car to the first is along the grid either way)
        let (a, b) = (at(0), at(n.min(5) - 1));
        let row = t.atan2s(-(b.x.0 - a.x.0), b.y.0 - a.y.0);
        let off: Vec<String> = (0..n)
            .map(|i| {
                let p = w.race.ai_lines.point(t, w.cars.ai.rows[i].line, usize::from(w.cars.ai.rows[i].next_node), w.cars.progress.rows[i].distance.0);
                p.map_or("-".into(), |p| format!("{:.1}", f64::from(p.0 - at(i).x.0).hypot(f64::from(p.1 - at(i).y.0)) / 4096.0 / k))
            })
            .collect();
        // the heading the record has and the one the course is presented with (a car faces (sin h, cos h): h is minus GT2's
        // car heading)
        let stored = crate::imported::records(c, Some(id)).ok().and_then(|r| r.into_iter().find(|r| r.0 == **id));
        let kept = w.race.course.as_deref().map_or(0, |c| c.grid_heading);
        let stored = stored.map_or("-".into(), |r| format!("{:.0}", deg(diff(-r.1.grid_heading_raw, way))));
        Ok(format!("{:.0}\t{stored}\t{:.0}\t{:.0}\t{}", deg(diff(w.cars.body.rows[0].heading.0.into(), way)), deg(diff(-kept, way)), deg(diff(row, way)), off.join(" ")))
    })?;
    let mut t = String::from("course\tcar_turned_deg\tstored_deg\tkept_deg\tgrid_turned_deg\toff_line_m\n");
    for (id, r) in ids.iter().zip(rows) {
        let _ = writeln!(t, "{id}\t{}", r.unwrap_or_else(|e| format!("-\t-\t-\t-\t{e}")));
    }
    std::fs::write(out, t).map_err(|e| format!("{}: {e}", out.display()))
}

#[cfg(test)]
mod tests;
