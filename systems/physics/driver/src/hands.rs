//! One car's driving for a step: the place on the road it wants and the speed there, as steering and
//! pedals; and getting going again after a spin.

use profile_classic::commands::AiCommand;
use profile_classic::components::car::ClutchPhase;
use profile_classic::components::spec::CarSpec;
use profile_classic::ids::PerWheel;
use profile_classic::input::one_speed_clutch;
use profile_classic::world::World;
use classic_core::units::{Ang4096, Classic, PedalQ12};

use super::grip::{AWAY, G, Kin};
use super::road::{Road, dot, left, len, sub};
use super::{Driver, Seen, plan};

const TAU: f64 = std::f64::consts::TAU;

/// What the other cars make of it this step ([`super::traffic`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wish {
    /// The place across the road, left of the line, and how fast it may go there.
    pub to: f64,
    pub side_speed: f64,
    /// No faster than this, m/s.
    pub cap: f64,
    /// The throttle times this.
    pub lift: f64,
    /// It brakes sooner by this share of the distance.
    pub early: f64,
    /// It stands for another car's sake.
    pub waits: bool,
}

impl Default for Wish {
    fn default() -> Self {
        Wish { to: 0.0, side_speed: 2.0, cap: f64::MAX, lift: 1.0, early: 0.0, waits: false }
    }
}

/// What the car is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Doing {
    #[default]
    Driving,
    /// It spun or stands across: the time it has been at this.
    Sliding(f64),
    /// Forward, or backward, to point down the road again; the time in it, and the time it has not moved.
    Forward(f64, f64),
    Backward(f64, f64),
}

/// A driver's own state from step to step.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hands {
    pub doing: Doing,
    /// The place across the road it is moving along, and how fast.
    pub across: f64,
    pub across_speed: f64,
    /// The pull it needs beside the bend's to stay there, m/s2.
    pub lacks: f64,
    /// It has driven a step already.
    pub set: bool,
    /// How long it has pointed off the road, and stood.
    pub off_s: f64,
    pub stood_s: f64,
    pub waited_s: f64,
    /// The fastest yet along the way it tries to get going, m/s (a car that gets away slowly only: [`slow`]).
    pub got: f64,
    /// The way round it turns to point down the road again: 1 left, -1 right.
    pub round: f64,
    /// The front wheels, rad.
    pub steer: f64,
    pub pedal: f64,
    pub traffic: super::traffic::Mind,
}

/// How much of the grip a car has now against its new warm tires: wear, cold and heat, the worse axle.
pub fn tires_now(w: &World<Classic>, i: usize) -> f64 {
    let mut each = [1.0f64; 4];
    if w.race.constants.tire_wear.is_some() && !w.cars.ground.rows[i].in_pit_lane {
        for (e, g) in each.iter_mut().zip(&w.cars.tires.rows[i].wear_grip.0) {
            *e = (f64::from(g.0 as i16) / 4096.0).clamp(0.3, 1.1);
        }
    }
    if let Some(h) = modern_core::state::modern_of(&w.race.modern).and_then(|m| m.cars.get(i)).and_then(|c| c.heat) {
        for (e, t) in each.iter_mut().zip(h) {
            *e *= modern_core::car::heat_grip(t).0;
        }
    }
    ((each[0] + each[1]) / 2.0).min((each[2] + each[3]) / 2.0)
}

/// A car that pulls away with less than this, m/s2 ([`super::grip::Grip::launch`]), gets away slowly: up a hill it
/// may take longer to [`AWAY`] than a car that is stuck is given (1.6 s, so 1 m/s2).
pub const SLOW: f64 = 1.75;
/// Such a car gains while it is this much faster than before, m/s.
const GAINS: f64 = 0.1;

/// The clutch of car `i`: it bites from `share` of the revs its gears change at, and is let go under idle.
pub fn clutch(w: &World<Classic>, i: usize, share: f64) -> bool {
    let (p, spec) = (&w.cars.powertrain.rows[i], &w.cars.spec.rows[i]);
    let rpm = f64::from(p.rpm.0 as i16);
    if p.clutch == ClutchPhase::Declutched {
        rpm > f64::from(spec.drivetrain.shift_rpm.0 as u16) * share
    } else {
        rpm >= f64::from(spec.engine.idle.0 as u16)
    }
}

/// Whether car `i` is one that gets away slowly, in a race that knows of them.
fn slow(w: &World<Classic>, i: usize, grip: &super::grip::Grip) -> bool {
    w.race.slow_cars && (grip.launch < SLOW || w.cars.spec.rows[i].drivetrain.gear_count == 1)
}

#[allow(clippy::too_many_arguments)]
/// One step of car `i`: `dt` s long in the car's own time (the rubber band's in it).
pub fn step(
    w: &World<Classic>,
    i: usize,
    road: &Road,
    d: &mut Driver,
    seen: &Seen,
    wish: &Wish,
    dt: f64,
    calm: bool,
) -> AiCommand<Classic> {
    let b = &w.cars.body.rows[i];
    let spec = &w.cars.spec.rows[i];
    let kin = Kin::of(b);
    let speed = kin.on.hypot(kin.left);
    let time = (f64::from(w.cars.time_scale.rows[i].0.0 as i16) / 4096.0).max(0.1);
    let tires = tires_now(w, i);
    let me = &mut d.me;
    if !me.set {
        *me = Hands { set: true, across: seen.place.n, traffic: me.traffic, ..Hands::default() };
    }
    let wall = w.cars.contacts.rows[i].wall_result;
    // (what the wheels turn to at most)
    let lock = 0.7;
    let spin = w.cars.wheel_spin.rows[i].spin_speed.0.iter().map(|v| f64::from(v.0) / 4096.0).fold(0.0, f64::max);
    let pulls = |most: f64| if spin > speed + 5.0 { most * 0.5 } else { most };

    let launching = w.cars.powertrain.rows[i].clutch == ClutchPhase::Declutched;
    doing(me, road, seen, kin, wish, wall, launching, slow(w, i, &d.grip), dt);
    let steer;
    let (mut throttle, mut brake, mut reverse) = (0.0, 0.0, false);
    match me.doing {
        Doing::Driving => {
            follow(me, road, seen, wish, &d.grip, speed, dt);
            let a_max = plan::side(road, &d.grip, &d.on, seen.place.k, speed) * tires;
            let want = across(me, road, seen, speed, a_max, dt);
            steer = front(me, road, seen, kin, spec, &d.grip, want, a_max);
            let used = (want.abs().max(speed * kin.yaw.abs() * 0.9) / a_max).min(1.0);
            let to = target(me, road, seen, &d.plan, &d.grip, speed, tires, calm, wish.early).min(wish.cap / time);
            let a = wanted(to, road, &d.plan, seen, speed, tires, wish);
            (throttle, brake) = pedals(w, i, &d.grip, &d.on, road, seen, a, speed, used, tires);
            throttle *= wish.lift;
            // (sliding more than the tires like: off both pedals until it has gathered itself)
            let slide = libm::atan2(kin.left, kin.on.abs().max(3.0)).abs();
            if slide > 0.22 && speed > 6.0 {
                let f = (1.0 - (slide - 0.22) / 0.2).clamp(0.0, 1.0);
                throttle *= f;
                brake *= 0.3 + 0.7 * f;
            }
        }
        Doing::Sliding(_) => {
            // the wheels along the way it goes, the pedals off; the brakes once it only rolls
            steer = libm::atan2(kin.left, kin.on.abs().max(2.0)).clamp(-lock, lock);
            brake = if speed < 8.0 || kin.on < 0.0 { 0.6 } else { 0.0 };
        }
        Doing::Forward(..) => {
            steer = if seen.turned.abs() > 1.2 {
                me.round * lock
            } else {
                (heading_to(road, seen, b, 12.0) * 1.2).clamp(-lock, lock)
            };
            throttle = if speed < 4.0 { pulls(1.0) } else if speed < 9.0 { pulls(0.6) } else { 0.0 };
            if kin.on < -0.6 {
                (throttle, brake) = (0.0, 1.0);
            }
        }
        Doing::Backward(..) => {
            steer = if seen.turned.abs() > 1.2 {
                -me.round * lock
            } else {
                ((seen.turned - libm::atan2(clear(road, seen) - seen.place.n, 7.0)) * 1.4).clamp(-lock, lock)
            };
            if kin.on > 0.6 {
                brake = 1.0;
            } else {
                reverse = true;
                throttle = if speed < 5.0 { pulls(1.0) } else { 0.2 };
            }
        }
    }
    if wish.waits {
        (throttle, brake, reverse) = (0.0, 1.0, false);
    }
    // the wheels turn no faster than GT2 lets its driver's
    let rate = f64::from(spec.steering.analog_rate.0) * TAU / 4096.0 * dt;
    me.steer = (me.steer + (steer.clamp(-0.75, 0.75) - me.steer).clamp(-rate, rate)).clamp(-0.75, 0.75);
    let p = |v: f64| PedalQ12((v.clamp(0.0, 1.0) * 4096.0).round() as i16);
    let clutch = if w.race.slow_cars && spec.drivetrain.gear_count == 1 {
        one_speed_clutch(w.cars.powertrain.rows[i].clutch, p(brake).0.into(), b.speed.0) != 0
    } else {
        clutch(w, i, if me.doing == Doing::Driving { 0.75 } else { 0.5 })
    };
    AiCommand {
        steer: Ang4096((me.steer * 4096.0 / TAU).round() as i16),
        throttle: p(throttle),
        brake: p(brake),
        clutch_request: p(f64::from(u8::from(clutch))),
        engine_throttle: p(throttle),
        brake_demand: PerWheel([p(brake); 4]),
        reverse,
        // (no gear changes on half a throttle in a bend; a car that gets going needs its first)
        shift_hold_ticks: u8::from(throttle > 0.0 && throttle < 0.98 && speed > 8.0),
    }
}

/// The place across the road it can drive on at from where it stands: past a wall's end too.
fn clear(road: &Road, seen: &Seen) -> f64 {
    let [lo, hi] = super::traffic::bounds(road, seen.place.k, 5.0, 3.0, seen.half[1]);
    seen.place.n.clamp(lo * 0.8, hi * 0.8)
}

/// How far the car points from a place `m` further along the road, where it wants to be: rad, left positive.
fn heading_to(road: &Road, seen: &Seen, b: &profile_classic::components::car::RigidBody<Classic>, m: f64) -> f64 {
    let a = &road.at[road.station(seen.place.s + m)];
    let side = clear(road, seen);
    let to = sub([a.p[0] + left(a.way)[0] * side, a.p[1] + left(a.way)[1] * side], seen.p);
    let h = f64::from(b.heading.0) * TAU / 4096.0;
    let f = [-libm::sin(h), libm::cos(h)];
    libm::atan2(f[0] * to[1] - f[1] * to[0], dot(f, to))
}

/// The circle a car turns on at full lock, its radius, m.
const ROUND_M: f64 = 5.5;

/// The room beside the car to the left and the right, m: to a wall, or a little over the road's edge.
fn rooms(road: &Road, seen: &Seen) -> [f64; 2] {
    let a = &road.at[seen.place.k];
    let room = |i: usize| (a.wall[i] - 1.5).min(a.edge[i] + 1.0);
    [room(0) - seen.place.n, room(1) + seen.place.n]
}

/// Which way round it turns from where it points, and whether forward first: where the room is.
fn way_round(road: &Road, seen: &Seen, wall: u8) -> (f64, bool) {
    let off = seen.turned.abs();
    let short = -seen.turned.signum();
    let room = rooms(road, seen);
    let mut best = (f64::MIN, short, true);
    for (round, all) in [(short, off), (-short, std::f64::consts::TAU - off)] {
        // (round the long way from nearly backward only)
        if all > 4.2 {
            continue;
        }
        let need = ROUND_M * if all > 3.2 { 2.0 } else { 1.0 - libm::cos(all) };
        for on in [true, false] {
            // turning left it goes over to the right, backward the other way
            let side = usize::from((round > 0.0) == on);
            let blocked = if on { wall & 3 != 0 } else { wall & 12 != 0 };
            let good = (room[side] - need).min(1.0) + if on { 1.0 } else { 0.0 }
                - all
                - if blocked { 20.0 } else { 0.0 };
            if good > best.0 {
                best = (good, round, on);
            }
        }
    }
    (best.1, best.2)
}

/// What the car is doing next.
#[allow(clippy::too_many_arguments)]
fn doing(
    me: &mut Hands,
    road: &Road,
    seen: &Seen,
    kin: Kin,
    wish: &Wish,
    wall: u8,
    launching: bool,
    slow: bool,
    dt: f64,
) {
    let speed = kin.on.hypot(kin.left);
    let off = seen.turned.abs();
    me.off_s = if off > 1.4 { me.off_s + dt } else { 0.0 };
    // (nor is one that gets away slowly, as long as it still gains)
    let way = if matches!(me.doing, Doing::Backward(..)) { -kin.on } else { kin.on };
    let gains = slow && way > me.got + GAINS;
    if gains || slow && (speed > AWAY || wish.waits) {
        me.got = way;
    }
    let was = me.doing;
    me.stood_s = if speed < AWAY && !wish.waits && !gains { me.stood_s + dt } else { 0.0 };
    let goes = |me: &mut Hands| {
        let (round, on) = way_round(road, seen, wall);
        me.round = round;
        if on { Doing::Forward(0.0, 0.0) } else { Doing::Backward(0.0, 0.0) }
    };
    // (an engine that still comes up to speed for its clutch is no car that is stuck)
    let still = |t: f64| if speed > AWAY || wish.waits || gains { 0.0 } else if launching { t } else { t + dt };
    me.doing = match me.doing {
        Doing::Driving => {
            if me.off_s > 0.5 || (off > 1.4 && speed < 3.0) {
                Doing::Sliding(0.0)
            } else if me.stood_s > 2.5 {
                me.stood_s = 0.0;
                goes(me)
            } else {
                Doing::Driving
            }
        }
        Doing::Sliding(t) => {
            if off < 0.5 && kin.on > 4.0 {
                Doing::Driving
            } else if speed < 2.0 {
                goes(me)
            } else {
                Doing::Sliding(t + dt)
            }
        }
        Doing::Forward(t, s) => {
            let s = still(s);
            if off < 0.6 && kin.on > 3.0 {
                Doing::Driving
            } else if s > 1.6 || (wall & 3 != 0 && speed < 1.5 && t > 0.5 && off > 0.3) {
                Doing::Backward(0.0, 0.0)
            } else {
                Doing::Forward(t + dt, s)
            }
        }
        Doing::Backward(t, s) => {
            let s = still(s);
            // (round far enough for the nose to go by what stopped it)
            let round = off < 0.5
                || (off < 1.2
                    && t > 1.0
                    && kin.on < -1.0
                    && rooms(road, seen)[usize::from(seen.turned < 0.0)] > ROUND_M * (1.0 - libm::cos(off)) + 0.5);
            if (round && t > if off < 1.0 { 2.4 } else { 0.8 })
                || s > 1.6
                || t > 6.0
                || (wall & 12 != 0 && t > 0.5 && speed < 1.5)
            {
                Doing::Forward(0.0, 0.0)
            } else {
                Doing::Backward(t + dt, s)
            }
        }
    };
    if slow && std::mem::discriminant(&was) != std::mem::discriminant(&me.doing) {
        me.got = if matches!(me.doing, Doing::Backward(..)) { -kin.on } else { kin.on };
    }
    if me.doing != Doing::Driving {
        (me.across, me.across_speed, me.lacks) = (seen.place.n, 0.0, 0.0);
    }
}

/// The place across the road moves smoothly toward the one wished for.
fn follow(me: &mut Hands, road: &Road, seen: &Seen, wish: &Wish, grip: &super::grip::Grip, speed: f64, dt: f64) {
    // (a car far off what it follows starts from where it is)
    if (seen.place.n - me.across).abs() > 4.0 {
        (me.across, me.across_speed) = (seen.place.n, seen.left.clamp(-3.0, 3.0));
    }
    let a = &road.at[seen.place.k];
    let used = (speed * speed * a.bend.abs() / grip.side_at(speed)).min(1.0);
    let accel = (wish.side_speed * 1.2).min(0.35 * G * (1.0 - used * used).max(0.0).sqrt()).max(0.8);
    // (no faster across than a fifth of the speed along)
    let top = wish.side_speed.min(0.2 * speed + 0.3);
    let to = wish.to - me.across;
    let v = to.signum() * (2.0 * accel * 0.7 * to.abs()).sqrt().min(top).min(to.abs() / dt.max(1e-3));
    me.across_speed += (v - me.across_speed).clamp(-accel * dt, accel * dt);
    me.across += me.across_speed * dt;
}

/// The pull to the left the car needs to be on its way, m/s2.
fn across(me: &mut Hands, road: &Road, seen: &Seen, speed: f64, a_max: f64, dt: f64) -> f64 {
    let on = seen.on.max(1.0);
    let a = &road.at[road.station(seen.place.s + on * 0.12)];
    let n = seen.place.n;
    let bend = a.bend / (1.0 - a.bend * me.across).max(0.4);
    // a spring to the place and a damper on the way to it
    let (firm, calm) = (1.7, 2.6);
    let back = ((me.across - n) * firm * firm / calm).clamp(-0.12 * speed - 0.6, 0.12 * speed + 0.6);
    let drift = seen.left * (speed / on.max(0.5 * speed)).min(1.5);
    // (and what it always lacks to stay there)
    me.lacks = (me.lacks * (1.0 - 0.3 * dt) + 0.7 * (me.across - n).clamp(-1.0, 1.0) * dt).clamp(-2.0, 2.0);
    let pull = speed * speed * bend + calm * (me.across_speed + back - drift) + me.lacks;
    pull.clamp(-a_max, a_max)
}

/// The front wheels for a pull of `want` to the left.
#[allow(clippy::too_many_arguments)]
fn front(
    me: &Hands,
    road: &Road,
    seen: &Seen,
    kin: Kin,
    spec: &CarSpec<Classic>,
    grip: &super::grip::Grip,
    want: f64,
    a_max: f64,
) -> f64 {
    let m = |v: i32| f64::from(v).abs() / 4096.0;
    let (to_front, base) = (m(spec.geometry.front_axle_distance.0), m(spec.geometry.wheelbase.0).max(1.5));
    let speed = kin.on.hypot(kin.left);
    if speed < 7.0 {
        // at a crawl: toward a place on the road, never further round the bend than 45 degrees
        let a = &road.at[seen.place.k];
        let m = (6.0 + 0.4 * speed).min((0.8 / a.bend.abs().max(1e-4)).max(5.0));
        let to = &road.at[road.station(seen.place.s + m)];
        let at = [to.p[0] + left(to.way)[0] * me.across, to.p[1] + left(to.way)[1] * me.across];
        let d = sub(at, seen.p);
        // (its own heading from the road's way and how it is turned)
        let (s, c) = (libm::sin(seen.turned), libm::cos(seen.turned));
        let f = [a.way[0] * c - a.way[1] * s, a.way[1] * c + a.way[0] * s];
        let off = libm::atan2(f[0] * d[1] - f[1] * d[0], dot(f, d));
        return libm::atan2(2.0 * base * libm::sin(off), len(d).max(4.0)).clamp(-0.55, 0.55);
    }
    let way = libm::atan2(kin.left + kin.yaw * to_front, kin.on.max(2.0));
    let most = grip.front_at(1.0, speed);
    let turn = want / speed;
    let slip = grip.front_at((want / a_max).clamp(-1.0, 1.0), speed) + 0.25 * (turn - kin.yaw);
    (way + slip.clamp(-most * 1.1, most * 1.1)).clamp(-0.7, 0.7)
}

/// The speed it wants at its place.
#[allow(clippy::too_many_arguments)]
fn target(
    me: &Hands,
    road: &Road,
    seen: &Seen,
    plan: &plan::Plan,
    grip: &super::grip::Grip,
    speed: f64,
    tires: f64,
    calm: bool,
    early: f64,
) -> f64 {
    let ahead = seen.place.s + speed * 0.03;
    let mut v = plan.at(road, ahead);
    if early > 0.0 {
        v = v.min(plan.at(road, ahead + early * speed * speed / (2.0 * grip.brake * tires)));
    }
    v *= tires.sqrt();
    let off = me.across.abs().max(seen.place.n.abs());
    if off > 0.4 {
        // beside the line the bends are others: the speed for each, and the brakes for it
        let brake = grip.brake * 0.7 * tires;
        let n = if me.across.abs() > seen.place.n.abs() { me.across } else { seen.place.n };
        let reach = (speed * speed / (2.0 * brake)).min(300.0) + 10.0;
        let mut m = 0.0;
        while m < reach {
            let k = road.station(ahead + m);
            let bend = road.at[k].bend;
            if bend * n > 0.0 && bend.abs() > 1.0 / 600.0 {
                let there = plan.speed[k] * tires.sqrt() * (1.0 - bend * n).clamp(0.25, 1.0).sqrt();
                v = v.min((there * there + 2.0 * brake * m).sqrt());
            }
            m += 5.0;
        }
    }
    // off the road, or pointing off it: slower until it is back
    let a = &road.at[seen.place.k];
    if seen.place.n > a.edge[0] + 0.3 || -seen.place.n > a.edge[1] + 0.3 {
        v = v.min(22.0).min(v * 0.75);
    }
    if seen.turned.abs() > 0.5 {
        v = v.min(14.0);
    }
    if calm { v * 0.85 } else { v }
}

/// How hard to speed up (or brake, below 0) for that speed.
fn wanted(to: f64, road: &Road, plan: &plan::Plan, seen: &Seen, speed: f64, tires: f64, wish: &Wish) -> f64 {
    let a = 4.0 * (to - speed);
    // (while the plan slows, its own braking as well)
    let (k, j) = (seen.place.k, road.next(seen.place.k));
    let ds = road.ahead(road.at[k].s, road.at[j].s).max(0.5);
    let slows = (plan.speed[j] * plan.speed[j] - plan.speed[k] * plan.speed[k]) / (2.0 * ds) * tires;
    if slows > -0.5 || wish.cap < to {
        return a;
    }
    // (what the air and the engine take by themselves is not asked of the brakes)
    let near = ((speed - 0.97 * to) / (0.03 * to)).clamp(0.0, 1.0);
    a + (slows * 0.6).min(0.0) * near
}

/// The pedals for it.
#[allow(clippy::too_many_arguments)]
fn pedals(
    w: &World<Classic>,
    i: usize,
    grip: &super::grip::Grip,
    on: &[f64; 8],
    road: &Road,
    seen: &Seen,
    a: f64,
    speed: f64,
    used: f64,
    tires: f64,
) -> (f64, f64) {
    let left = (1.0 - used * used).max(0.0).sqrt();
    if a < -0.8 {
        let most = grip.brake * on[usize::from(road.at[seen.place.k].surface & 7)] * tires;
        let b = (-a / most).min(1.0) * grip.pedal;
        return (0.0, b.min((0.25 + 0.85 * left) * grip.pedal));
    }
    let pull = grip.pull_at(speed).max(0.3);
    // (what the tires have left beside the bend, and what the engine makes of it)
    let most = grip.pull.iter().copied().fold(0.0, f64::max) * 1.15 * tires;
    let cap = (most * (0.12 + left) / pull).min(1.0);
    let mut t = ((a + 0.8) / 2.2).clamp(0.0, 1.0).min(cap);
    // a wheel that spins: less
    let spin = w.cars.wheel_spin.rows[i].spin_speed.0.iter().map(|v| f64::from(v.0) / 4096.0).fold(0.0, f64::max);
    if speed > 4.0 {
        // (getting away they may: with the throttle cut there an engine falls out of its revs and the car crawls)
        let over = (spin - speed) / speed.max(10.0);
        let least = 1.0 - 0.85 * ((speed - 8.0) / 8.0).clamp(0.0, 1.0);
        t *= (1.0 - (over - 0.12) / 0.25).clamp(least, 1.0);
    }
    (t, 0.0)
}

engine_storage::keep_words!(Doing {
    Driving,
    Sliding(time: f64),
    Forward(time: f64, stood: f64),
    Backward(time: f64, stood: f64)
});
engine_storage::keep!(Hands {
    doing, got, across, across_speed, lacks, set, off_s, stood_s, waited_s, round, steer, pedal, traffic
});

#[cfg(test)]
mod tests;
