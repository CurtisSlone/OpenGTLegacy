//! AI-FIX: GT2's AI recovery made to
//! work under modern physics. Only with `ModernGlobals::ai_recovery` (modern's defaults generation 7); classic physics
//! never runs any of it, and GT2's line follower (`800377E0`, [`super::driver`]) is unchanged when it is off.
//!
//! GT2's recovery (car+0x7B4: 0 normal, 3 reversing, 4 recovering) was built around the classic wall sweep and wall
//! response. Under modern it deadlocks; the helpers here are the AI layer's answers:
//!
//! * **A** (in modern's tick and [`super::systems::controls_stage`]): the wall result as proximity (every corner
//!   touching a wall, both front bits for a nose-in), and the AI step still runs inside the reaction time.
//! * **B** [`FixCar::rear_exit`]: state 4 reversing with a rear corner on a wall at a crawl: drive forward toward the
//!   line for [`TURN_S`] (the steering toward the line forward is the opposite lock of the reverse): a three-point
//!   turn. A front corner on a wall ends the forward leg.
//! * **D** [`crawl_steer`]: under GT2's 2 km/h no-steer line, the recovery states still steer (1.5 x the heading
//!   error, capped, as GT2 steers a car that is not driving forward), so the wheels are turned when the car moves.
//! * **C** [`FixCar::progress`]: no progress along the course for `ModernGlobals::ai_reset_s` (15 s) while racing:
//!   the car is put back on its line behind, facing the route, at a free spot ([`super::systems`]'s reset; log line
//!   `ai: car N reset after S s`).
//!
//! * **E** [`FixCar::way_ahead`] (on both physics; `Race::reversing_ends`): GT2's reversing state
//!   ends once its own rule for driving forward has held for [`WAY_S`] with the nose off the wall.
//!
//! The timers live in the modern strategy's state (`ModernPhysics::ai_fix`), not in GT2's car record.
//!
//! **C on classic physics too**, on imported courses only ([`OwnAi`]): GT2's AI has no way out
//! of a nose-in wedge, and their walls stand closer than its own courses'. A, B and D stay modern's.

use classic_core::units::CourseDistanceQ;

/// 5 km/h in GT2's speed units (m/s Q12 x 3.6: 1138 per km/h).
pub const KMH5: i32 = 5690;
/// B: how long a state-4 car must crawl backward with a rear corner on a wall before the forward leg (s).
pub const PINNED_S: f64 = 0.75;
/// B: the forward leg of the three-point turn (s).
pub const TURN_S: f64 = 1.5;
/// C: the progress along the course that restarts the stuck clock (m).
pub const PROGRESS_M: i32 = 10;
/// C: how far behind the stuck point the reset puts the car first, and each further step back when that spot is
/// taken (m).
pub const RESET_BACK_M: i32 = 15;
pub const RESET_STEP_M: i32 = 15;
pub const RESET_TRIES: i32 = 5;
/// C: no other car within this distance of the reset point (m).
pub const RESET_GAP_M: f64 = 12.0;
/// C: when every spot is taken, try again after this long (s).
pub const RESET_RETRY_S: f64 = 1.0;

/// C's wait as both physics have it (`ModernGlobals::ai_reset_s`'s default, s).
pub const RESET_S: f64 = 15.0;

/// E: how long GT2's rule for driving forward must hold before the reversing state ends (s).
pub const WAY_S: f64 = 0.5;
/// E: how far past the edge of that rule's window counts as inside it (2 degrees): the car hangs on the edge.
pub const WAY_EDGE: i32 = 23;

/// How far off its way a reversing car may point and still be told to drive forward, at speed `sp` (m/s Q12; 4,096 a
/// turn): 10 degrees at rest, up to 60 at 30 km/h backward (GT2's 800377E0).
pub fn forward_window(sp: i32) -> i32 {
    if sp >= 0 {
        113
    } else if sp > -34140 {
        113 - classic_core::math::div32(568 * sp, 34140)
    } else {
        682
    }
}

/// What the driver gets beside GT2's rules for one car's step.
pub struct Helpers<'a> {
    /// The car's timers.
    pub car: &'a mut FixCar,
    /// The step's length, s.
    pub dt: f64,
    /// A, B and D (modern's `ai_recovery`).
    pub recovery: bool,
    /// E (`Race::reversing_ends`).
    pub way_ahead: bool,
}

/// What the AI's cars get on an imported course beside GT2's own rules (`Race::own_ai`; None on GT2's courses and in
/// recordings from before).
#[derive(Clone, PartialEq)]
pub struct OwnAi {
    /// C on classic physics: how long a car makes no progress before it is put back, s (0: never). Modern has its own
    /// (`ModernGlobals::ai_reset_s`).
    pub reset_s: f64,
    /// C's clocks, by car (classic physics), and the time of the stretches each has crawled over one after the other, s
    /// ([`CRAWL_S`]).
    pub cars: Vec<(FixCar, f64)>,
    /// Cars put back, counted (classic physics).
    pub resets: u64,
    /// C for a car on its way into, through or out of the pits too, on both physics: it goes on on the circuit
    /// (`pit-rescue`). Off in recordings from before.
    pub pits: bool,
    /// The AI brakes for the node after the next one too, not for the next alone as GT2's does, on both physics
    /// (`early-braking`). Off in recordings from before.
    pub brake_two: bool,
    /// The pits' second version (`pits-open`): the last-lap test of a stop reads the car's own
    /// distance as GT2's does, so a stop just past the lap line on the lap before the last is served; and a player's
    /// car that stands in the pits under the game's driver is put back as an AI car is. Off in recordings from before.
    pub pits_two: bool,
}

impl std::fmt::Debug for OwnAi {
    /// As the derived form; `pits`, `brake_two` and `pits_two` only when on (so the dumps, and the hashes, of recordings from before stay).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("OwnAi");
        d.field("reset_s", &self.reset_s).field("cars", &self.cars).field("resets", &self.resets);
        if self.pits {
            d.field("pits", &self.pits);
        }
        if self.brake_two {
            d.field("brake_two", &self.brake_two);
        }
        if self.pits_two {
            d.field("pits_two", &self.pits_two);
        }
        d.finish()
    }
}

impl Default for OwnAi {
    fn default() -> Self {
        OwnAi { reset_s: RESET_S, cars: Vec::new(), resets: 0, pits: false, brake_two: false, pits_two: false }
    }
}

/// On classic, [`PROGRESS_M`] in this time or more (s; under 2 m/s) is no progress: a car that has spun with its tail to
/// the wall backs along the course for minutes at under 2 km/h, where GT2's AI does not steer (Laguna Seca, 2,940 m).
pub const CRAWL_S: f64 = 5.0;

/// One AI car's helper state.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct FixCar {
    /// B: seconds crawling backward with a rear corner on a wall in state 4.
    pub pinned_s: f64,
    /// B: seconds left of the forward leg.
    pub forward_s: f64,
    /// C: the course distance of the last progress mark, once set.
    pub mark: Option<CourseDistanceQ>,
    /// C: seconds since the mark.
    pub stuck_s: f64,
    /// E: seconds GT2's rule for driving forward has held while the car reverses.
    pub way_s: f64,
}

impl std::fmt::Debug for FixCar {
    /// As the derived form; `way_s` only when it runs (so the dumps, and the hashes, of recordings from before stay).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("FixCar");
        d.field("pinned_s", &self.pinned_s).field("forward_s", &self.forward_s);
        d.field("mark", &self.mark).field("stuck_s", &self.stuck_s);
        if self.way_s != 0.0 {
            d.field("way_s", &self.way_s);
        }
        d.finish()
    }
}

impl FixCar {
    /// B, one AI step of a racing car: `recovery` the state after GT2's update, `s3` GT2's drive direction (1
    /// forward, -1 reverse), `wr` the wall result, `sp` the speed (m/s Q12). True: drive forward this step.
    pub fn rear_exit(&mut self, dt: f64, recovery: u8, s3: i32, wr: u8, sp: i32) -> bool {
        if self.forward_s > 0.0 {
            if wr & 3 != 0 {
                self.forward_s = 0.0;
            } else {
                self.forward_s -= dt;
                return true;
            }
        }
        if recovery == 4 && s3 == -1 && wr & 12 != 0 && sp.abs() < KMH5 {
            self.pinned_s += dt;
            if self.pinned_s >= PINNED_S {
                self.pinned_s = 0.0;
                self.forward_s = TURN_S - dt;
                return true;
            }
        } else {
            self.pinned_s = 0.0;
        }
        false
    }

    /// B's timers cleared (the car is not racing).
    pub fn idle(&mut self) {
        self.pinned_s = 0.0;
        self.forward_s = 0.0;
    }

    /// E, one AI step of a car in GT2's reversing state: `aerr` how far its heading is off its way (4,096 a turn), `wr` the
    /// wall result, `sp` the speed. True: it is done reversing. (GT2 ends the state within 10 degrees or on a rear hit
    /// only, while a car rolling back is told to drive forward already at a little more: it slows, is told to reverse
    /// again, and goes to and fro on the spot.)
    pub fn way_ahead(&mut self, dt: f64, aerr: i32, wr: u8, sp: i32) -> bool {
        if wr & 3 == 0 && sp.abs() < KMH5 && aerr < forward_window(sp) + WAY_EDGE {
            self.way_s += dt;
            if self.way_s >= WAY_S {
                self.way_s = 0.0;
                return true;
            }
        } else {
            self.way_s = 0.0;
        }
        false
    }

    /// C, one AI step of a racing car at course distance `d` on a course `length` long (0: unknown; `wraps`: a
    /// circuit): true when the car has made no progress for `limit` seconds. `crawled` (classic only): the time of its
    /// last stretches counts too while each took [`CRAWL_S`] or more.
    pub fn progress(
        &mut self,
        dt: f64,
        d: CourseDistanceQ,
        length: i32,
        wraps: bool,
        limit: f64,
        mut crawled: Option<&mut f64>,
    ) -> bool {
        let Some(m) = self.mark else {
            self.mark = Some(d);
            self.stuck_s = 0.0;
            return false;
        };
        let mut delta = d.0.wrapping_sub(m.0);
        if wraps && length > 0 {
            delta = delta.rem_euclid(length);
            if delta >= length / 2 {
                delta -= length;
            }
        }
        if delta >= PROGRESS_M << 16 {
            if let Some(c) = &mut crawled {
                **c = if self.stuck_s >= CRAWL_S { **c + self.stuck_s } else { 0.0 };
            }
            self.mark = Some(d);
            self.stuck_s = 0.0;
            return false;
        }
        self.stuck_s += dt;
        limit > 0.0 && self.stuck_s + crawled.map_or(0.0, |c| *c) >= limit
    }

    /// C's clock restarted (not racing, or after a reset).
    pub fn unmark(&mut self) {
        self.mark = None;
        self.stuck_s = 0.0;
    }
}

/// D: the steering GT2 gives a car that is not driving forward (`mul12_32(err, 6153)`: 1.5 x the heading error, capped
/// at 341), for a crawling car: flipped when it is about to reverse (as GT2 flips it for a car rolling backward).
pub fn crawl_steer(err: i32, s3: i32) -> i32 {
    let s = if err < -227 {
        -341
    } else if err >= 228 {
        341
    } else {
        classic_core::math::mul12_32(err, 6153)
    };
    if s3 == -1 { -s } else { s }
}

// what a race saved in the middle keeps (`physics::kept`)
engine_storage::keep!(FixCar { pinned_s, forward_s, mark, stuck_s, way_s });
engine_storage::keep!(OwnAi { cars, resets; skip reset_s, pits, brake_two, pits_two });

#[cfg(test)]
mod tests;
