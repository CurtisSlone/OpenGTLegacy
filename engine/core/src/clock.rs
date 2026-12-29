//! Game time: a fixed tick at a [`Rate`] the game gives at load, counted by the game ([`TickClock`]), and the pacer
//! that turns the display's real time into ticks due and the fraction toward the next one ([`Pacer`]).
//!
//! The rate is a value, not a constant: a profile says how many ticks a second its game runs, and the clock and the
//! pacer are built with it. This crate names no rate of its own.
//!
//! The pacer keeps the time not yet spent as an exact fraction of a second, so a display at any rate (60, 75, 144 Hz,
//! or a script's simulated rate) runs exactly the rate's ticks per second of time handed in, with no drift.

/// Ticks per second of game time (at least 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rate(u64);

impl Rate {
    /// `hz` ticks a second (0 is taken as 1).
    pub const fn per_second(hz: u64) -> Rate {
        Rate(if hz == 0 { 1 } else { hz })
    }

    /// Ticks a second.
    pub const fn hz(self) -> u64 {
        self.0
    }

    /// Whole ticks in `seconds` (for spans counted in ticks: a hold, a limit).
    pub const fn ticks_in(self, seconds: u64) -> u64 {
        self.0 * seconds
    }

    /// One tick's length, seconds.
    pub const fn tick_seconds(self) -> f64 {
        1.0 / self.0 as f64
    }

    /// One tick's length.
    pub fn tick(self) -> std::time::Duration {
        std::time::Duration::from_secs_f64(self.tick_seconds())
    }

    /// A per-tick amount as a per-second amount.
    pub fn per_second_of(self, per_tick: f64) -> f64 {
        per_tick * self.0 as f64
    }

    /// A per-second amount as a per-tick amount.
    pub fn per_tick_of(self, per_second: f64) -> f64 {
        per_second / self.0 as f64
    }

    /// A count of ticks (whole or not) in seconds.
    pub fn seconds_of(self, ticks: f64) -> f64 {
        ticks / self.0 as f64
    }

    /// A span of real time (seconds) in ticks.
    pub fn ticks_of(self, seconds: f64) -> f64 {
        seconds * self.0 as f64
    }
}

/// Ticks a frame may run at most (a slow picture: the game catches up over the next frames).
pub const MAX_TICKS_PER_FRAME: u32 = 3;
/// Time behind beyond this many ticks is dropped (a stall, the window dragged): the game does not race to catch up.
pub const MAX_BEHIND_TICKS: u64 = 4;

/// The game's clock: the tick count. Only the game moves it, one tick at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TickClock {
    tick: u64,
    rate: Rate,
}

impl TickClock {
    /// A clock at tick 0 that counts `rate` ticks a second.
    pub fn new(rate: Rate) -> TickClock {
        TickClock { tick: 0, rate }
    }

    /// The clock as it stood at `tick` (a snapshot's time, read back as a clock).
    pub fn at(tick: u64, rate: Rate) -> TickClock {
        TickClock { tick, rate }
    }

    /// The rate the clock was built with.
    pub fn rate(&self) -> Rate {
        self.rate
    }

    /// Ticks run so far.
    pub fn tick(&self) -> u64 {
        self.tick
    }

    /// Game time in seconds (the time of the last tick run).
    pub fn seconds(&self) -> f64 {
        self.rate.seconds_of(self.tick as f64)
    }

    /// The time a picture drawn `alpha` (0..1) of a tick after the last tick shows, seconds.
    pub fn draw_seconds(&self, alpha: f64) -> f64 {
        self.rate.seconds_of(self.tick as f64 + alpha.clamp(0.0, 1.0))
    }

    /// One tick run.
    pub fn advance(&mut self) {
        self.tick += 1;
    }
}

/// An exact span of time: `num / den` seconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub num: u64,
    pub den: u64,
}

impl Span {
    /// One frame of a display at `hz` frames a second.
    pub fn frame(hz: u64) -> Span {
        Span { num: 1, den: hz.max(1) }
    }

    /// A real-time duration (nanoseconds).
    pub fn from_duration(d: std::time::Duration) -> Span {
        Span {
            num: u64::try_from(d.as_nanos()).unwrap_or(u64::MAX),
            den: 1_000_000_000,
        }
    }

    /// `n` ticks at `rate`.
    pub fn ticks(n: u64, rate: Rate) -> Span {
        Span { num: n, den: rate.hz() }
    }
}

fn gcd(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// Turns the display's time into ticks: time handed in accumulates; each whole tick of it is one tick due.
///
/// The fraction is kept in ticks: `acc_num / acc_den` ticks (so a tick is due when `acc_num >= acc_den`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pacer {
    rate: Rate,
    acc_num: u128,
    acc_den: u128,
    /// Ticks' worth of time dropped (stalls past [`MAX_BEHIND_TICKS`]).
    dropped: u64,
}

impl Pacer {
    /// A pacer with no time handed in, for ticks at `rate`.
    pub fn new(rate: Rate) -> Pacer {
        Pacer {
            rate,
            acc_num: 0,
            acc_den: 1,
            dropped: 0,
        }
    }

    /// The rate the pacer was built with.
    pub fn rate(&self) -> Rate {
        self.rate
    }

    /// Hands in `span` of real (or simulated) time.
    pub fn add(&mut self, span: Span) {
        if span.den == 0 || span.num == 0 {
            return;
        }
        // span in ticks: num * rate / den
        let (n, d) = (u128::from(span.num) * u128::from(self.rate.hz()), u128::from(span.den));
        let num = self.acc_num * d + n * self.acc_den;
        let den = self.acc_den * d;
        let g = gcd(num, den).max(1);
        self.acc_num = num / g;
        self.acc_den = den / g;
        let whole = self.acc_num / self.acc_den;
        let max = u128::from(MAX_BEHIND_TICKS);
        if whole > max {
            let drop = whole - max;
            self.acc_num -= drop * self.acc_den;
            self.dropped += u64::try_from(drop).unwrap_or(u64::MAX);
        }
    }

    /// The time handed in and not yet taken, in ticks (more than 1 while ticks are due: the time a tick
    /// fell due is the time handed in less this, after its take).
    pub fn pending(&self) -> f64 {
        self.acc_num as f64 / self.acc_den as f64
    }

    /// Whole ticks due.
    pub fn due(&self) -> u64 {
        u64::try_from(self.acc_num / self.acc_den).unwrap_or(u64::MAX)
    }

    /// Takes one due tick (false: none due). The caller runs the game's tick for it.
    pub fn take(&mut self) -> bool {
        if self.acc_num >= self.acc_den {
            self.acc_num -= self.acc_den;
            true
        } else {
            false
        }
    }

    /// How far toward the next tick the time handed in is, 0..1 (with ticks still due: 1).
    pub fn alpha(&self) -> f64 {
        if self.acc_num >= self.acc_den {
            1.0
        } else {
            self.acc_num as f64 / self.acc_den as f64
        }
    }

    /// The alpha `span` after the time handed in so far (the time a picture is built, later than the pass that ran
    /// the ticks), 0..1: a tick that would fall due in between is not run, so the picture holds at 1. Changes nothing.
    pub fn alpha_after(&self, span: Span) -> f64 {
        if span.den == 0 {
            return self.alpha();
        }
        let extra = span.num as f64 * self.rate.hz() as f64 / span.den as f64;
        (self.acc_num as f64 / self.acc_den as f64 + extra).clamp(0.0, 1.0)
    }

    /// The time until the next tick falls due (zero when one is due now).
    pub fn until_next(&self) -> std::time::Duration {
        let left = (1.0 - self.acc_num as f64 / self.acc_den as f64).max(0.0);
        std::time::Duration::from_secs_f64(self.rate.seconds_of(left))
    }

    /// Ticks' worth of time dropped so far.
    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    /// Forgets the time not yet spent (after a load: the game starts the next tick fresh).
    pub fn reset(&mut self) {
        self.acc_num = 0;
        self.acc_den = 1;
    }
}

#[cfg(test)]
mod tests;
