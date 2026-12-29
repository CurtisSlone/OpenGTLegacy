//! A license test's grade and what is kept of it (GT2: `8004DCA0`).
//!
//! * A run that passed is graded by its time: the first target it is **under** (a time equal to the target misses
//!   it): 0 gold, 1 silver, 2 bronze.
//! * The fourth target ("kids") gives no medal: while the test has no result, a time under it counts one near miss,
//!   and at the test's `near_miss_limit` the test is passed (grade 3).
//! * The best grade, time and the time's top speed are kept. A license is held when all its tests have a grade
//!   ([`crate::payout::license_held`]).

use ovol::models::records::event::Event;

use crate::{param_int, param_text};

/// The grade of a test passed by its near misses (after gold, silver and bronze).
pub const PASSED: u32 = 3;

/// What is kept of one test.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TestResult {
    /// The best grade (0 gold, 1 silver, 2 bronze, 3 passed; None: not passed).
    pub grade: Option<u32>,
    /// The near misses counted so far.
    pub near_misses: u8,
    /// The best time of a run that passed the drive, ms, and the top speed in it, 0.01 mph.
    pub best: Option<(u32, u32)>,
}

/// What a test asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Targets {
    /// The times to be under, ms, best first: gold, silver, bronze and the near miss.
    pub ms: Vec<u32>,
    /// The near misses that pass the test.
    pub near_miss_limit: u8,
}

impl Targets {
    /// Those of test `e` (None: it has no targets, or in a unit not known here).
    pub fn of(e: &Event) -> Option<Targets> {
        let race = e.races.first()?;
        if race.targets.is_empty() || param_text(&race.params, "target_unit") != Some("gt2_mss_hh") {
            return None;
        }
        // (minutes x 100 + seconds) x 100 + hundredths
        let ms = |v: &i64| {
            let v = u32::try_from(*v).ok()?;
            Some((v / 10_000 * 60 + v / 100 % 100) * 1000 + v % 100 * 10)
        };
        let limit = param_int(&race.params, "near_miss_limit").and_then(|n| u8::try_from(n).ok());
        Some(Targets { ms: race.targets.iter().map(ms).collect::<Option<_>>()?, near_miss_limit: limit.unwrap_or(0) })
    }

    /// The first target `time` is under.
    pub fn under(&self, time: u32) -> Option<u32> {
        self.ms.iter().position(|t| time < *t).map(|k| k as u32)
    }

    /// The medal of `time` (0 gold, 1 silver, 2 bronze).
    pub fn medal(&self, time: u32) -> Option<u32> {
        self.under(time).filter(|g| *g < PASSED)
    }

    /// `old` after a run that passed the drive in `time` with the top speed `top`.
    pub fn after(&self, old: TestResult, time: u32, top: u32) -> TestResult {
        let mut new = old;
        let mut grade = self.medal(time);
        if self.under(time) == Some(PASSED) && old.grade.is_none() {
            new.near_misses = old.near_misses.saturating_add(1);
            if self.near_miss_limit > 0 && new.near_misses >= self.near_miss_limit {
                grade = Some(PASSED);
            }
        }
        new.grade = match (old.grade, grade) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        if old.best.is_none_or(|(t, _)| time < t) {
            new.best = Some((time, top));
        }
        new
    }
}

/// A grade's word.
pub fn grade_name(grade: u32) -> &'static str {
    match grade {
        0 => "Gold",
        1 => "Silver",
        2 => "Bronze",
        _ => "Passed",
    }
}

#[cfg(test)]
mod tests;
