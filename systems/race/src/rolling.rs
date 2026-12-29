//! A rolling start's race flow: the field comes to the start line in one file, in grid order and
//! at one speed, and the computer has every car until it is over the line itself, the player's too. The race clock
//! waits for the first car to cross, the start lights' count ends as the first player crosses.
//!
//! The profile puts the cars on their way and drives the held ones at the file's speed (the Classic profile's
//! `rolling`); this is the file itself: who is held, the autopilot each car gets back at the line, the lights. A
//! race without it (no [`Rolling`]) is as before.

use crate::components::LapProgress;
use crate::drive::race_init;
use crate::timers::COUNTDOWN_PAST_HOLD;
use crate::world::{Flow, RaceWorld};
use classic_core::units::{CourseDistanceQ, Fields};

/// km/h in 1/4096 m/s, as GT2 has it.
const KMH_Q12: f64 = 1138.0;
const METER: f64 = 65536.0;

/// The field on its way to the line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rolling {
    /// The speed it comes at, km/h.
    pub kmh: i32,
    /// The cars in grid order.
    order: Vec<usize>,
    /// By car: still held in the file.
    held: Vec<bool>,
    /// By car: what its autopilot is set to at the line.
    after: Vec<bool>,
    /// From one car to the next, m.
    gap_m: f64,
}

impl Rolling {
    /// The file of `order` (the cars in grid order) at `kmh`, `gap_m` apart, every car held; `after`: by car, the
    /// autopilot it gets back at the line.
    pub fn new(kmh: i32, gap_m: f64, order: Vec<usize>, after: Vec<bool>) -> Rolling {
        let n = after.len();
        Rolling {
            kmh,
            order,
            held: vec![true; n],
            after,
            gap_m,
        }
    }

    /// Car `i` is still held in the file.
    pub fn holds(&self, i: usize) -> bool {
        self.held.get(i).copied().unwrap_or(false)
    }

    /// The speed the field comes at, m/s.
    pub fn speed(&self) -> f64 {
        f64::from(self.kmh) * KMH_Q12 / 4096.0
    }

    /// The cars in grid order.
    pub fn order(&self) -> &[usize] {
        &self.order
    }

    /// From one car to the next, m.
    pub fn gap_m(&self) -> f64 {
        self.gap_m
    }

    /// The autopilot asked for while the cars come to the line: from the line on.
    pub fn autopilot(&mut self, players: usize, on: bool) {
        self.after.iter_mut().take(players).for_each(|a| *a = on);
    }
}

/// How far a car at `distance` is from the start line of a course `length` long, m (below 0: over it).
pub fn to_line(distance: CourseDistanceQ, length: CourseDistanceQ) -> f64 {
    let (d, len) = (distance.0, length.0);
    let m = f64::from(d) / METER;
    if d > len / 2 { f64::from(len) / METER - m } else { -m }
}

/// The race's flow from the file's places, once the profile has put the cars there: no hold (the time limit's
/// arming kept), and the lights' count until the first player (`first`, its place in the file) is over the line,
/// which the first car reaches `lead_m` after its start.
pub fn lights(w: &mut Flow<'_>, file: &Rolling, lead_m: f64, first: usize) {
    let armed = w.clock.time_limit_armed;
    race_init(w, Fields(0));
    w.clock.time_limit_armed = armed;
    let to_go = (lead_m + file.gap_m * first as f64) / file.speed().max(1.0) * 60.0;
    w.countdown.fields = Fields(COUNTDOWN_PAST_HOLD.0 + to_go as i32);
}

/// Every step before the cars' controls (`first`: the GT2 tick's first world tick): the cars over the line go free
/// (their autopilot back), and the lights count on. False: the start is over (every car over the line and the
/// lights out), and the profile drops it.
pub fn step<W: RaceWorld + ?Sized>(w: &mut W, first: bool) -> bool {
    let n = w.flow().cars;
    let player_of: Vec<bool> = (0..n).map(|i| w.seat(i).player.is_some()).collect();
    let mut freed = Vec::new();
    let keep = {
        let f = w.flow();
        let Some(r) = f.rolling else { return false };
        for i in 0..r.held.len() {
            if r.held[i] && f.laps[i].lap >= 1 {
                r.held[i] = false;
                freed.push((i, r.after[i]));
            }
        }
        let player = r
            .order
            .iter()
            .copied()
            .find(|&i| player_of.get(i).copied().unwrap_or(false));
        if let Some(i) = player.filter(|_| first) {
            let (now, go) = (f.countdown.fields.0, COUNTDOWN_PAST_HOLD.0);
            if r.holds(i) {
                // (never back up, and not over before the car is)
                let left = (to_line(f.progress[i].distance, f.timing.length) / r.speed().max(1.0) * 60.0) as i32;
                f.countdown.fields = Fields(now.min(go + left).max(go + f.setup.fields_per_frame.0));
            } else if now > go {
                f.countdown.fields = Fields(go);
            }
        }
        let lit = player.is_some_and(|i| !r.holds(i)) && f.countdown.fields.0 <= COUNTDOWN_PAST_HOLD.0;
        r.held.iter().any(|h| *h) || !lit
    };
    for (i, on) in freed {
        w.set_autopilot(i, on);
    }
    keep
}

/// The race clock still waits for the first car to cross the line.
pub fn clock_waits(rolling: Option<&Rolling>, laps: &[LapProgress]) -> bool {
    rolling.is_some() && laps.iter().all(|l| l.lap < 1)
}
