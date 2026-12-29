//! The rubber band (stage K, T16; ovl0 `800421DC` with `80042368`, `80042348`,
//! `80042058`, `80042120`; two-player `80041FE4` / `80041F14`): each AI car's time scale for the next tick from its
//! gap to a reference car. Race kinds 2, 4, 12: the reference is the player (car 0) or, in neighbor mode, the car
//! next to it in the running order toward the player; kind 0: cars 0 and 1 against each other (speed-up only).

use crate::components::car::TimeScale;
use race::components::FinishState;
use race::ids::CarIndex;
use crate::resources::{BandReference, RubberBandParams};
use race::resources::RaceKind;
use crate::world::World;
use classic_core::units::{Classic, Q12};

use super::marks::{Branch, reach};

/// What the band reads of a car (this tick's, after the race flow and the rank).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BandCar {
    pub lap: i16,
    pub backward_over_line: bool,
    pub distance: i32,
    pub finished: bool,
    pub in_pit_lane: bool,
}

/// `80042348`: the lap, one less after a backward crossing of the line.
fn lap(c: &BandCar) -> i32 {
    c.lap as i32 - c.backward_over_line as i32
}

/// `80042368`: laps and course distance from `a` to the reference `r` (positive: `a` is behind), across the lap
/// line.
pub fn gap(r: &BandCar, a: &BandCar, course_length: i32) -> (i32, i32) {
    let (mut l, mut d) = (lap(r) - lap(a), r.distance.wrapping_sub(a.distance));
    if l > 0 && d < 0 {
        reach(Branch::BandLapWrap);
        l -= 1;
        d = d.wrapping_add(course_length);
    } else if l < 0 && d > 0 {
        reach(Branch::BandLapWrap);
        l += 1;
        d = d.wrapping_sub(course_length);
    }
    (l, d)
}

fn ramp(d: i32, start: i32, full: i32, strength: i32) -> i32 {
    let t = ((((d - start) as i64) << 12) / (full - start) as i64) as i32;
    t.wrapping_mul(strength) >> 12
}

/// `80042058`: speed-up of a car behind (none in the pit lane).
fn speed_up(p: &RubberBandParams, a: &BandCar, l: i32, d: i32) -> i32 {
    if a.in_pit_lane {
        reach(Branch::BandBehindPitLane);
        4096
    } else if l > 0 || d >= p.speed_full.0 {
        reach(Branch::BandBehindFull);
        p.speed_strength.0 + 4096
    } else if p.speed_start.0 < d {
        reach(Branch::BandBehindRamp);
        ramp(d, p.speed_start.0, p.speed_full.0, p.speed_strength.0) + 4096
    } else {
        reach(Branch::BandBehindNone);
        4096
    }
}

/// `80042120`: slow-down of a car ahead (`l`, `d` the lead).
fn slow_down(p: &RubberBandParams, l: i32, d: i32) -> i32 {
    if l > 0 || d >= p.slow_full.0 {
        reach(Branch::BandAheadFull);
        0x1000 - p.slow_strength.0
    } else if p.slow_start.0 < d {
        reach(Branch::BandAheadRamp);
        0x1000 - ramp(d, p.slow_start.0, p.slow_full.0, p.slow_strength.0)
    } else {
        reach(Branch::BandAheadNone);
        0x1000
    }
}

/// `800421DC`: car `a`'s time scale against reference `r`; `None` when `a` has finished (GT2 leaves it).
pub fn time_scale(p: &RubberBandParams, r: &BandCar, a: &BandCar, course_length: i32) -> Option<i16> {
    if a.finished {
        reach(Branch::BandFinishedSkipped);
        return None;
    }
    let (l, d) = gap(r, a, course_length);
    let behind = l > 0 || (l == 0 && d > 0);
    let scale = p.scale.0;
    let r = if behind {
        if p.speed_strength.0 == 0 {
            reach(Branch::BandOff);
            return Some(scale as u16 as i16);
        }
        speed_up(p, a, l, d)
    } else {
        if p.slow_strength.0 == 0 {
            reach(Branch::BandOff);
            return Some(scale as u16 as i16);
        }
        slow_down(p, -l, -d)
    };
    Some((scale.wrapping_mul(r as i16 as i32) >> 12) as i16)
}

/// `80041F14`: the two-player speed-up (no slow-down, no global scale), written whatever the finish.
fn two_player(p: &RubberBandParams, a: &BandCar, l: i32, d: i32) -> i16 {
    let v = if !a.in_pit_lane && l >= 0 {
        if l > 0 || d >= p.speed_full.0 {
            p.speed_strength.0 + 0x1000
        } else if p.speed_start.0 < d {
            ramp(d, p.speed_start.0, p.speed_full.0, p.speed_strength.0) + 0x1000
        } else {
            0x1000
        }
    } else {
        0x1000
    };
    v as i16
}

/// The (reference, banded car) pairs of this tick, in GT2's order.
pub fn pairs(
    p: &RubberBandParams,
    kind: RaceKind,
    order: &[CarIndex],
    player_place: usize,
    n: usize,
    players: usize,
) -> Vec<(usize, usize)> {
    match kind {
        RaceKind::Race | RaceKind::ArcadeRace | RaceKind::Spectate => match p.reference {
            BandReference::Player => {
                reach(Branch::BandPlayerRef);
                let first = order.get(player_place - 1).map_or(0, |c| c.0 as usize);
                (players..n).map(|a| (first, a)).collect()
            }
            BandReference::Neighbor => {
                reach(Branch::BandNeighborRef);
                let mut v = Vec::new();
                for k in 0..player_place.saturating_sub(1) {
                    v.push((order[k + 1].0 as usize, order[k].0 as usize));
                }
                for k in player_place..n {
                    v.push((order[k - 1].0 as usize, order[k].0 as usize));
                }
                // (a player's car has no band)
                v.retain(|(_, a)| *a >= players);
                v
            }
        },
        _ => Vec::new(),
    }
}

/// T16: every banded car's time scale for the next tick.
pub fn rubber_band_stage(w: &mut World<Classic>) {
    let n = w.car_count();
    let car = |i: usize| BandCar {
        lap: w.cars.laps.rows[i].lap,
        backward_over_line: w.cars.laps.rows[i].backward_over_line,
        distance: w.cars.progress.rows[i].distance.0,
        finished: w.cars.laps.rows[i].finish != FinishState::Racing,
        in_pit_lane: w.cars.ground.rows[i].in_pit_lane,
    };
    let p = w.race.rubber_band;
    let len = w.race.timing.length.0;
    let mut out: Vec<(usize, i16)> = Vec::new();
    if w.race.setup.kind == RaceKind::TwoPlayer {
        if p.speed_strength.0 != 0 && n >= 2 {
            reach(Branch::BandTwoPlayer);
            let (c0, c1) = (car(0), car(1));
            let (l, d) = gap(&c0, &c1, len);
            out.push((1, two_player(&p, &c1, l, d)));
            out.push((0, two_player(&p, &c0, -l, -d)));
        }
    } else {
        // the AI's reference is the player, of several the one in front
        let players = usize::from(w.race.split.players).clamp(1, n.max(1));
        let at = |k: usize| w.race.order.place(CarIndex(k as u16)).0.get() as usize;
        let racing = (0..players).filter(|k| !car(*k).finished).map(at).min();
        let place = racing.unwrap_or_else(|| at(0));
        for (r, a) in pairs(&p, w.race.setup.kind, &w.race.order.order, place, n, players) {
            if let Some(ts) = time_scale(&p, &car(r), &car(a), len) {
                out.push((a, ts));
            }
        }
    }
    // split screen's slow car boost: GT2's between its two players, each behind the one in front
    if let Some(p) = &w.race.split.catch_up {
        let players = usize::from(w.race.split.players).min(n);
        let cars = w.race.order.order.iter().map(|c| c.0 as usize);
        let mut racing = cars.filter(|c| *c < players && !car(*c).finished);
        if let Some(first) = racing.next() {
            let r = car(first);
            out.push((first, 4096));
            for a in racing {
                let c = car(a);
                let (l, d) = gap(&r, &c, len);
                out.push((a, two_player(p, &c, l, d)));
            }
        }
    }
    for (a, ts) in out {
        w.cars.time_scale.rows[a] = TimeScale(Q12(ts as i32));
    }
}

#[cfg(test)]
mod tests;
