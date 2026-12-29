//! When the window draws its next picture (`frame-rate`). Without a limit a window that does not wait
//! for the display (`present = immediate`, meant for a variable refresh display) draws as many pictures as the GPU
//! can make and keeps it at full load.
//!
//! A variable refresh display follows the game only below its own highest rate, so under `immediate` the limit is
//! also held a little below that ([`below`]). With vsync at a limit the display's own rate meets, the display paces
//! and this does nothing. The game's steps are not touched: they have their own thread and clock.

use std::time::{Duration, Instant};

use engine_render::Present;

/// The rate a variable refresh display of `hz` is kept under: a frame's time plus 1/3600 s, the margin commonly used
/// (240 Hz: 225, 144 Hz: 138.5, 60 Hz: 59).
pub fn below(hz: f64) -> f64 {
    3600.0 * hz / (3600.0 + hz)
}

/// The time between two pictures' starts, None: no limit. `limit` is the setting (0: none), `hz` the display's rate.
pub fn period(limit: u16, present: Present, hz: Option<f64>) -> Option<Duration> {
    if limit == 0 {
        return None;
    }
    let limit = f64::from(limit);
    let hz = hz.filter(|h| *h > 1.0);
    let rate = match (present, hz) {
        (Present::Vsync, Some(h)) if limit >= h - 1.0 => return None,
        (Present::Immediate, Some(h)) => limit.min(below(h)),
        _ => limit,
    };
    Some(Duration::from_secs_f64(1.0 / rate))
}

/// The pictures' schedule.
#[derive(Clone, Copy, Debug, Default)]
pub struct Pace {
    period: Option<Duration>,
    /// The next picture's time (None: now).
    next: Option<Instant>,
}

impl Pace {
    pub fn set(&mut self, period: Option<Duration>) {
        if self.period != period {
            *self = Pace { period, next: None };
        }
    }

    /// The limit in pictures a second.
    pub fn rate(&self) -> Option<f64> {
        self.period.map(|p| 1.0 / p.as_secs_f64())
    }

    /// How long until the next picture may start (zero: now).
    pub fn wait(&self, now: Instant) -> Duration {
        self.next.map_or(Duration::ZERO, |n| n.saturating_duration_since(now))
    }

    /// A picture starts at `now`. One a little late does not move the ones after it, so the rate holds; one more than
    /// a period late starts the schedule again instead of drawing the missed ones in a row.
    pub fn drew(&mut self, now: Instant) {
        self.next = self.period.map(|p| {
            let planned = self.next.map_or(now, |n| n.min(now)) + p;
            if planned > now { planned } else { now + p }
        });
    }
}

#[cfg(test)]
mod tests;
