//! The race clock (stage H, `8003D114`).
//!
//! 1/3000 s units: +100 a tick at 30 Hz (+50 on the unseen 60 Hz path), stopped while the race hold runs; the time
//! trial (kind 6) starts it at car 0's first lap line. Line times are `(clock + fraction) / 3` ms, truncated.

use crate::marks::{Branch, reach};
use crate::resources::{RaceClock, RaceHold, RaceKind, TickRate};
use classic_core::units::{ClockUnits, RaceTimeMs};

/// 2 hours of clock (0x01499700 = 21,600,000 units).
pub const TIME_LIMIT: ClockUnits = ClockUnits(0x0149_9700);

/// `m` minutes of clock.
pub const fn minutes(m: u16) -> ClockUnits {
    ClockUnits(m as u32 * 180_000)
}

impl RaceClock {
    /// The units added per tick: 3000 / tick rate (100 at 30 Hz, 50 at 60 Hz; GT2 knows those two and takes 100 for
    /// any other). WORLD-120: the modern world's rates that divide 3000 (120, 150, 300, 600: 25, 20, 10, 5 units).
    pub const fn step(rate: TickRate) -> u32 {
        match rate.0 {
            60 => 50,
            120 => 25,
            150 => 20,
            300 => 10,
            600 => 5,
            _ => 100,
        }
    }

    /// Stage H: one tick of the clock (after the lap lines, so a line crossed this tick is timed from the clock at
    /// the tick's start: H8).
    pub fn tick(&mut self, hold: &RaceHold, kind: RaceKind, car0_lap: i16, rate: TickRate) {
        if hold.holding() {
            reach(Branch::ClockHeld);
            return;
        }
        if kind == RaceKind::TimeTrial && car0_lap == 0 {
            reach(Branch::ClockWaitsForFirstLap);
            return;
        }
        reach(if rate.0 == 60 {
            Branch::ClockStep60
        } else {
            Branch::ClockStep30
        });
        self.units = ClockUnits(self.units.0.wrapping_add(Self::step(rate)));
    }

    /// The 2-hour limit (`8003D0E4`): armed and more than 2 h of clock; or more than `own`, the limit of a race by the
    /// clock that is not GT2's ([`crate::world::Flow::time_limit`]).
    pub fn past_time_limit(&self, own: Option<ClockUnits>) -> bool {
        let past = self.time_limit_armed && self.units.0 > own.unwrap_or(TIME_LIMIT).0;
        if past {
            reach(Branch::TimeLimitPassed);
        }
        past
    }

    /// The time of a line crossed `fraction` units after the tick's start: `(u32)(clock + fraction) / 3` ms.
    pub fn line_time(&self, fraction: i32) -> RaceTimeMs {
        RaceTimeMs(self.units.0.wrapping_add(fraction as u32) / 3)
    }
}

#[cfg(test)]
mod tests;
