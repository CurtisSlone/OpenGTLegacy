//! The career's money and days: credits and GT2's day counter. Kept with the
//! garage in the save (`PROG` chunk, [`super::file`]). A new career starts with GT2's new-game values (10,000 Cr.,
//! day 1) until the game's own are chosen. No upper clamp: credits stop at `i64`.

/// A new career's credits (GT2's new game).
pub const START_CREDITS: i64 = 10_000;
/// A new career's day (GT2's new game).
pub const START_DAY: u32 = 1;

/// Credits and the day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    /// Credits (never made negative by [`Progress::spend`]).
    pub credits: i64,
    /// GT2's day counter (1 at a new career).
    pub day: u32,
}

impl Default for Progress {
    fn default() -> Self {
        Progress {
            credits: START_CREDITS,
            day: START_DAY,
        }
    }
}

impl Progress {
    /// True for a never-started career (a new career's values): nothing to save or dump.
    pub fn is_new(&self) -> bool {
        *self == Progress::default()
    }

    /// Takes `cost` credits. Refused (nothing changed) when the career has fewer or the cost is negative.
    pub fn spend(&mut self, cost: i64) -> Result<(), String> {
        if cost < 0 {
            return Err(format!("career: a cost of {cost} Cr."));
        }
        if self.credits < cost {
            return Err(format!("career: {cost} Cr. needed, {} Cr. held", self.credits));
        }
        self.credits -= cost;
        Ok(())
    }

    /// Adds `amount` credits (stops at the largest `i64`). A negative amount is refused (nothing changed).
    pub fn earn(&mut self, amount: i64) -> Result<(), String> {
        if amount < 0 {
            return Err(format!("career: earn {amount} Cr."));
        }
        self.credits = self.credits.saturating_add(amount);
        Ok(())
    }

    /// Moves the day on by `n` (stops at the largest `u32`).
    pub fn advance_days(&mut self, n: u32) {
        self.day = self.day.saturating_add(n);
    }

    /// The top bar's credits text (`10,000 Cr.`, the layout's form).
    pub fn credits_text(&self) -> String {
        format!("{} Cr.", menu::garage::thousands(self.credits))
    }

    /// The top bar's day text (`Day 214`, the layout's form).
    pub fn day_text(&self) -> String {
        format!("Day {}", self.day)
    }

    /// One script or recording step (`credits N`, `day N`, `earn N`, `spend N`, `advance N`): what it did, or why
    /// it was refused (nothing changed).
    pub fn step(&mut self, step: &str) -> Result<String, String> {
        let w: Vec<&str> = step.split_whitespace().collect();
        let bad = || format!("career {step:?}: credits N | day N | earn N | spend N | advance N");
        let [word, n] = w.as_slice() else { return Err(bad()) };
        match *word {
            "credits" => self.credits = n.parse().map_err(|_| bad())?,
            "day" => self.day = n.parse().map_err(|_| bad())?,
            "earn" => self.earn(n.parse().map_err(|_| bad())?)?,
            "spend" => self.spend(n.parse().map_err(|_| bad())?)?,
            "advance" => self.advance_days(n.parse().map_err(|_| bad())?),
            _ => return Err(bad()),
        }
        Ok(format!("career: {} day {}", self.credits_text(), self.day))
    }
}

#[cfg(test)]
mod tests;
