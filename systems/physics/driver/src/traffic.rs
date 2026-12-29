//! The other cars. Every car has a place across the road, left of one common line, so keeping clear of
//! another is a matter of two numbers: which place to go for, and how fast the cars in the way let it drive.
//! Speeds here are the road's, the rubber band's time in them.

use super::hands::{Doing, Wish};
use super::road::Road;
use super::{Driver, Seen};

/// What a driver keeps in mind about the others.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mind {
    /// The place across the road it has chosen, and for how long it has kept it, s.
    pub to: f64,
    pub kept: f64,
    /// How long a car ahead has held it up, s.
    pub held: f64,
    /// The side it leaves open for a car that has shown its nose there (1 left, -1 right), and for how much longer, s.
    pub open: f64,
    pub open_s: f64,
    /// How long it has waited for cars that come by, s.
    pub waited: f64,
    /// It leans on the car beside it, for so much longer, s; below 0: how long until it may again.
    pub rub: f64,
}

/// What the race lets a driver do now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Race {
    /// Leaning on a car (Professional's and Master's physics).
    pub rubs: bool,
    /// The car is near its pit entry and has to be on the line there.
    pub pits: bool,
    /// It waits for a straight to start a pass (the drivers' second version).
    pub waits: bool,
}

/// A rub: how long it lasts, how long until the next, s, how hard it moves over, m/s (4 km/h), and how far into
/// the other's side it aims, m.
const RUB_S: f64 = 1.5;
const RUB_REST_S: f64 = 20.0;
const RUB_SPEED: f64 = 1.1;
const RUB_IN: f64 = 0.15;

/// The time a driver takes to see that the car ahead brakes, s.
const SEES: f64 = 0.25;
/// What of its braking it counts on behind another car.
const BRAKES: f64 = 0.6;
/// The room it keeps to the road's edge and to a wall beside its own half width, m.
const EDGE: f64 = 0.15;
const WALL: f64 = 0.6;

/// The second version starts a pass in bends wider than this only, m: pulled out in one, a car is slower than on
/// the line, and is not near enough for the straight after it.
const NO_PASS_M: f64 = 250.0;

/// Another car as this one sees it.
#[derive(Clone, Copy)]
struct Other {
    /// From middle to middle along the road, ahead of this one, m.
    ahead: f64,
    /// Where it is across the road, and where it will be in a moment.
    n: f64,
    soon: f64,
    on: f64,
    slows: f64,
    /// Both cars' halves along the road, and across it.
    long: f64,
    wide: f64,
    /// Its own half width.
    half: f64,
    /// The gap to its side it is left.
    gap: f64,
    person: bool,
    /// It stands, or is turned across.
    wreck: bool,
}

/// How far right and left of the line a car `half` wide may be now: the road's room here, and that further on
/// (`s` seconds of it) as far as it can still move over by then.
pub fn bounds(road: &Road, from: usize, v: f64, s: f64, half: f64) -> [f64; 2] {
    let (mut lo, mut hi) = (-20.0f64, 20.0f64);
    let (mut k, mut gone) = (from, 0.0);
    let v = v.max(5.0);
    while gone <= (v * s).max(15.0) {
        let a = &road.at[k];
        let t = gone / v;
        // (it may be nearer to the road's end than to a wall's when there is still time to move over)
        let (e, w) = ((t - 0.5).max(0.0) * 3.0, (t - 1.0).max(0.0) * 1.1);
        hi = hi.min((a.edge[0] - EDGE + e).min(a.wall[0] - WALL + w) - half);
        lo = lo.max(-(a.edge[1] - EDGE + e).min(a.wall[1] - WALL + w) + half);
        let j = road.next(k);
        if j == k {
            break;
        }
        gone += road.ahead(a.s, road.at[j].s).max(0.5);
        k = j;
    }
    // (the line itself can always be driven)
    [lo.min(0.0), hi.max(0.0)]
}

/// The sharpest bend of the next `m` meters.
fn sharpest(road: &Road, from: usize, m: f64) -> f64 {
    let (mut k, mut gone, mut most) = (from, 0.0, 0.0f64);
    while gone <= m {
        most = if road.at[k].bend.abs() > most.abs() { road.at[k].bend } else { most };
        let j = road.next(k);
        if j == k {
            break;
        }
        gone += road.ahead(road.at[k].s, road.at[j].s).max(0.5);
        k = j;
    }
    most
}

/// What car `i` makes of the others this step.
pub fn wish(road: &Road, d: &mut Driver, seen: &[Seen], i: usize, time: f64, dt: f64, race: Race) -> Wish {
    let me = seen[i];
    let mut out = Wish { to: 0.0, ..Wish::default() };
    let row = d.row;
    let v = me.on.max(0.0);
    let brake = d.grip.brake * BRAKES * time * time;
    let far = (v * v / (2.0 * brake) + 30.0).clamp(60.0, 260.0);
    let mut others = [None::<Other>; 16];
    let mut n = 0;
    for (j, o) in seen.iter().enumerate() {
        if j == i || !o.there || n == others.len() || d.acts.is_some() {
            continue;
        }
        let mut ahead = road.ahead(me.place.s, o.place.s);
        if road.closed && ahead > road.length / 2.0 {
            ahead -= road.length;
        }
        if ahead > far || ahead < -60.0 {
            continue;
        }
        let wreck = o.on < 4.0 || o.turned.abs() > 0.9;
        others[n] = Some(Other {
            ahead,
            n: o.place.n,
            soon: o.place.n + (o.left * 0.5).clamp(-1.5, 1.5),
            on: o.on.max(0.0),
            slows: o.slows,
            long: me.half[0] + o.half[0],
            wide: me.half[1] + o.half[1],
            half: o.half[1],
            gap: row.gap + if o.person { 0.4 } else { 0.0 },
            person: o.person,
            wreck,
        });
        n += 1;
    }
    let mind = &mut d.me.traffic;
    if d.me.doing != Doing::Driving {
        // before it drives off across the road it lets the others by
        let comes = others[..n].iter().flatten().any(|o| {
            let by = -o.ahead - o.long;
            by > 0.0 && by < 15.0 + o.on * 1.5 && o.on > 8.0
        });
        let stands = me.on.abs() < 2.0 && !matches!(d.me.doing, Doing::Sliding(_));
        if comes && stands && mind.waited < 3.0 {
            mind.waited += dt;
            out.waits = true;
        } else if !comes {
            mind.waited = 0.0;
        }
        (mind.to, mind.kept, out.to) = (me.place.n, 0.0, me.place.n);
        return out;
    }
    mind.rub = if mind.rub > 0.0 {
        let left = mind.rub - dt;
        if left > 0.0 { left } else { -RUB_REST_S }
    } else {
        (mind.rub + dt).min(0.0)
    };
    // (into the pits it goes from the course's own line, where GT2's driver takes over)
    let home = if race.pits { road.at[me.place.k].main } else { 0.0 };
    if n == 0 {
        mind.kept += dt;
        if let Some((side, stands)) = d.acts {
            out.waits = stands;
            let [lo, hi] = bounds(road, me.place.k, v, 3.0, me.half[1]);
            out.to = side.clamp(lo, hi);
        }
        out.to += home;
        mind.to = out.to;
        out.side_speed = 1.8;
        return out;
    }
    // the places it may go for
    // (with a slow car in front only as far as just past it: it can go back over after)
    let past = others
        .iter()
        .flatten()
        .filter(|o| o.ahead > 0.0 && o.on < 0.6 * v)
        .map(|o| (o.ahead + 2.0 * o.long) / v.max(5.0))
        .fold(5.0, f64::min);
    let edge = bounds(road, me.place.k, v, past.max(1.0), me.half[1]);
    let [mut lo, mut hi] = edge;
    let mut squeezed = false;
    mind.open_s = (mind.open_s - dt).max(0.0);
    let mut behind = false;
    // a fight for a bend: side to side with a car as fast, the next bend not far, the other with room on its far side
    let ahead = sharpest(road, me.place.k, v * 2.5);
    let fights = race.rubs
        && row.rubs
        && !race.pits
        && v > 15.0
        && ahead.abs() > 1.0 / 250.0
        && (ahead * v * v).abs() > 3.0;
    let mut leans = None;
    for (k, o) in others[..n].iter().enumerate().filter_map(|(k, o)| Some((k, o.as_ref()?))) {
        let side = (o.n - me.place.n).signum();
        let room = if side > 0.0 { edge[1] - o.n } else { o.n - edge[0] };
        let level = o.ahead.abs() < o.long * 0.5 && (o.on - v).abs() < 1.5 && !o.wreck;
        if fights
            && mind.rub >= 0.0
            && level
            && room > 0.8
            && (o.n - me.place.n).abs() < o.wide + 2.0
            && leans.is_none()
        {
            leans = Some(k);
        }
    }
    match leans {
        Some(_) if mind.rub == 0.0 => mind.rub = RUB_S,
        None if mind.rub > 0.0 => mind.rub = -RUB_REST_S,
        _ => {}
    }
    if let Some(o) = leans.and_then(|k| others[k].as_mut()) {
        o.gap = -RUB_IN;
    }
    let others = &others[..n];
    for o in others.iter().flatten() {
        let beside = o.ahead < o.long + 0.5
            && o.ahead > -(o.long + 1.0 + (o.on - v).max(0.0) * if o.person { 1.6 } else { 0.8 });
        // (one that has pulled out close behind it is given the room already, and keeps it for a while)
        let close = o.ahead <= 0.0 && o.ahead > -(o.long + row.leaves + if o.person { 2.0 } else { 0.0 });
        let side = (o.n - me.place.n).signum();
        if close && !beside {
            if (o.n - me.place.n).abs() > o.wide - 0.3 && mind.open_s == 0.0 {
                (mind.open, mind.open_s) = (side, 3.0);
            }
            behind = true;
        }
        let room = 2.0 * o.half + me.half[1] + 0.3 * o.gap;
        if beside {
            if side > 0.0 {
                hi = hi.min(o.n.min(o.soon) - o.wide - o.gap).min(edge[1] + me.half[1] - room);
            } else {
                lo = lo.max(o.n.max(o.soon) + o.wide + o.gap).max(edge[0] - me.half[1] + room);
            }
        } else if close && mind.open_s > 0.0 {
            if mind.open > 0.0 {
                hi = hi.min(edge[1] + me.half[1] - room);
            } else {
                lo = lo.max(edge[0] - me.half[1] + room);
            }
        }
    }
    if !behind {
        mind.open_s = 0.0;
    }
    // inside another for the next bend with enough of its car beside it: the other has to leave the room, and does
    let turn = sharpest(road, me.place.k, v * 3.0);
    let holds = others.iter().flatten().any(|o| {
        let beside = o.ahead.abs() < o.long * (1.0 - row.give_up * 0.3);
        !o.person && !o.wreck && beside && turn.abs() > 1.0 / 400.0 && (me.place.n - o.n) * turn.signum() > o.wide * 0.8
    });
    if lo > hi && holds {
        let m = me.place.n.clamp(edge[0], edge[1]);
        (lo, hi) = (m, m);
    }
    if lo > hi {
        squeezed = true;
        // (the road ahead has no room for it beside the other: it keeps clear of that car, as long as the road here
        // lets it, and drops back)
        let here = bounds(road, me.place.k, v, 1.5, me.half[1]);
        let m = if lo > edge[0] && hi < edge[1] { (lo + hi) / 2.0 } else if lo > edge[0] { lo } else { hi };
        let m = m.clamp(here[0], here[1]);
        (lo, hi) = (m, m);
    }
    // what it could drive here by itself
    let place = me.place.s + v;
    let free = d.plan.at(road, place).min((v / time + d.grip.pull_at(v / time) * 1.5).max(8.0)) * time;
    let bend = sharpest(road, me.place.k, v * 1.5);
    let narrow = bend.abs() > 1.0 / row.bends.max(if race.waits { NO_PASS_M } else { 1.0 });
    let mut tries = [0.0; 2 + 32];
    let mut m = 2;
    tries[0] = home;
    tries[1] = mind.to;
    for o in others.iter().flatten() {
        if o.ahead > -o.long {
            // (no new pass in a bend tighter than its style likes)
            if narrow && !o.wreck && o.ahead > o.long && (o.n - me.place.n).abs() < o.wide {
                continue;
            }
            (tries[m], tries[m + 1]) = (o.soon + o.wide + o.gap, o.soon - o.wide - o.gap);
            m += 2;
        }
    }
    // the way it crosses to the next place costs time, and so does a tighter way round the bend
    let (kept, held) = (mind.kept, mind.held);
    let cost = |c: f64, keeps: bool| -> f64 {
        let mut all = 0.05 * (c - me.place.n).abs()
            + if race.pits { 1.0 } else { 0.04 } * (c - home).abs()
            + (1.0 - (1.0 - bend * c).clamp(0.3, 1.5).sqrt()).max(-0.05);
        if keeps {
            all -= if kept < 1.0 { 0.35 } else { 0.1 };
        }
        for o in others.iter().flatten() {
            if o.ahead <= o.long * 0.5 {
                continue;
            }
            let apart = (c - o.soon).abs() - o.wide;
            let gap = (o.ahead - o.long).max(0.0);
            // (in its way only when it comes up to it within four seconds, or runs close behind)
            let closing = (v - o.on).max((held - 0.5).clamp(0.0, 3.0)).min((free - o.on).max(0.0));
            if closing * 6.0 < gap - row.behind * v - 4.0 && !o.wreck {
                continue;
            }
            let near = (1.0 - gap / far).clamp(0.0, 1.0);
            if apart < 0.35 {
                all += (closing.max(0.0) / free.max(5.0) * 20.0 + 0.1) * near;
            } else if apart < o.gap {
                all += 0.3 * (1.0 - apart / o.gap) * near;
            }
            // another car between here and there
            let crosses = (me.place.n - o.n) * (c - o.n) < 0.0;
            if crosses && gap < (v - o.on).max(0.0) * 1.5 + 3.0 {
                all += 2.0;
            }
        }
        all
    };
    if let Some(o) = leans.and_then(|k| others[k].as_ref()) {
        // (up against the other, and slowly)
        let side = (o.n - me.place.n).signum();
        tries[1] = o.n - side * (o.wide - RUB_IN);
        m = 2;
    }
    let mut best = (f64::MAX, 0.0, false);
    for (k, t) in tries[..m].iter().enumerate() {
        let c = t.clamp(lo, hi);
        let x = if leans.is_some() && k == 1 { f64::MIN } else { cost(c, k == 1) };
        if x < best.0 {
            best = (x, c, k == 1);
        }
    }
    if best.2 || (best.1 - mind.to).abs() < 0.5 {
        mind.kept += dt;
    } else {
        mind.kept = 0.0;
    }
    mind.to = best.1;
    out.to = best.1;
    out.side_speed = if leans.is_some() { RUB_SPEED } else { 1.7 };
    // and the speed the cars ahead leave it
    for o in others.iter().flatten() {
        if o.ahead < o.long * 0.3 {
            continue;
        }
        let gap = o.ahead - o.long;
        let apart = (me.place.n - o.n).abs().min((me.place.n - o.soon).abs()) - o.wide;
        let then = (out.to - o.soon).abs() - o.wide;
        // how far it has to go over to be clear of it on the side it goes for
        let side = (out.to - o.soon).signum();
        let over = ((o.soon + side * (o.wide + 0.25) - me.place.n) * side)
            .max((o.n + side * (o.wide + 0.25) - me.place.n) * side);
        if gap <= 0.0 {
            // its nose beside the other's tail: into a bend, or with too little room, it lifts
            let beside = -gap / o.long.max(1.0);
            let tight = (squeezed || apart < 0.3) && o.gap > 0.0;
            // (a person may not have seen it: it draws back behind)
            let back = o.person && beside < 0.6 && bend.abs() > 1.0 / 250.0;
            if holds && o.gap > 0.0 && apart > 0.0 {
                continue;
            }
            if tight || back || (beside < row.give_up && bend.abs() > 1.0 / 250.0) {
                out.lift = out.lift.min(if tight || back { 0.2 } else { 0.8 });
                if tight || back {
                    out.cap = out.cap.min((o.on - 4.0).max(2.0));
                }
            }
            continue;
        }
        if over <= 0.0 && then > 0.25 {
            continue;
        }
        // (held up for a while it comes close, to have a go)
        let close = if o.person { 1.0 } else { 1.0 - (mind.held - 0.5).clamp(0.0, 1.0) * 0.9 };
        let sees = if o.person { SEES + 0.1 } else { SEES * close };
        // (in a tight bend the corners come closer than the middles say)
        let room = gap - if o.person { 1.8 + 100.0 * bend.abs().min(0.02) } else { 1.0 };
        // it can stop behind it even if the other brakes as hard as it can
        let all = d.grip.brake * time * time;
        let (mine, theirs) = if o.wreck {
            (brake, 0.0)
        } else {
            (all * 0.95, o.on * o.on * if o.person { 0.95 / 1.1 } else { 1.0 })
        };
        let safe = -mine * sees + (mine * mine * sees * sees + theirs + 2.0 * mine * room.max(0.0)).max(0.0).sqrt();
        let mut cap = if room > 0.0 { safe.max(0.5 * room.min(4.0)) } else { (o.on - 1.0 + room).max(0.0) };
        if then > 0.25 {
            // it is going by: only until it is clear of the other's width
            let speed = if o.wreck { 3.2 } else { 1.8 };
            out.side_speed = out.side_speed.max(speed);
            let clear = over.max(0.0) / speed * 1.3 + 0.35;
            // (one that brakes goes less far in that time)
            let goes = if o.slows * clear > o.on {
                o.on * o.on / (2.0 * o.slows.max(0.1))
            } else {
                o.on * clear - 0.5 * o.slows * clear * clear
            };
            cap = cap.max((room.max(0.0) + goes) / clear);
        } else if !o.wreck {
            // it stays behind: its style's time
            let keep = (row.behind * close + if o.person { 0.2 } else { 0.0 }) * v;
            cap = cap.min(o.on + (room - keep) * 0.7).max((o.on - 4.0).max(0.0));
        }
        out.cap = out.cap.min(cap);
    }
    // (within a second and a half of a car ahead a careful driver brakes a little sooner)
    if others.iter().flatten().any(|o| o.ahead > o.long && o.ahead - o.long < 1.5 * v) {
        out.early = row.early;
    }
    let could = (d.plan.at(road, me.place.s + v * 0.1) * time - 0.3).min(v + d.grip.pull_at(v / time) * 0.4);
    let mind = &mut d.me.traffic;
    mind.held = if out.cap < could { (mind.held + dt).min(6.0) } else { (mind.held - dt).max(0.0) };
    out
}

engine_storage::keep!(Mind { to, kept, held, open, open_s, waited, rub });

#[cfg(test)]
mod tests;
