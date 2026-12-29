//! The four styles: one row of numbers each.

/// How an opponent races. One driver; only these numbers differ.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Style {
    Cautious,
    #[default]
    Balanced,
    Assertive,
    Aggressive,
}

impl Style {
    pub const ALL: [Style; 4] = [Style::Cautious, Style::Balanced, Style::Assertive, Style::Aggressive];

    /// Its letter in a recording.
    pub fn letter(self) -> char {
        match self {
            Style::Cautious => 'c',
            Style::Balanced => 'b',
            Style::Assertive => 's',
            Style::Aggressive => 'a',
        }
    }

    pub fn from_letter(c: char) -> Option<Style> {
        Style::ALL.into_iter().find(|s| s.letter() == c)
    }

    /// Its row.
    pub fn row(self) -> Row {
        let row = |gap, behind, early, margin, bends, give_up, leaves| Row {
            gap,
            behind,
            early,
            margin,
            bends,
            give_up,
            leaves,
            rubs: false,
        };
        match self {
            Style::Cautious => row(2.0, 0.32, 0.06, 0.07, 80.0, 0.75, 8.0),
            Style::Balanced => row(1.5, 0.2, 0.03, 0.05, 24.0, 0.5, 6.0),
            Style::Assertive => row(1.2, 0.14, 0.01, 0.04, 10.0, 0.35, 4.0),
            Style::Aggressive => Row { rubs: true, ..row(0.95, 0.1, 0.0, 0.03, 0.0, 0.2, 2.0) },
        }
    }
}

/// How near the limit a race's opponents drive, on top of their styles. Both in percent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Push {
    /// What is left of each style's margin in bends ([`Row::margin`]).
    pub bend: u8,
    /// How much of its best braking a car counts on.
    pub brake: u8,
}

impl Default for Push {
    /// As the styles are.
    fn default() -> Self {
        Push { bend: 100, brake: 90 }
    }
}

/// A style's numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    /// The gap to the side it leaves a car, m.
    pub gap: f64,
    /// The time it stays behind a car it cannot pass, s.
    pub behind: f64,
    /// How much earlier it brakes within 1.5 s of a car (a share of the distance).
    pub early: f64,
    /// What it leaves of its speed in a bend.
    pub margin: f64,
    /// It starts a pass in bends wider than this, m.
    pub bends: f64,
    /// Beside a car ahead of it into a bend it gives way with less than this share of a car's length beside it.
    pub give_up: f64,
    /// It leaves a car that has pulled out behind it the room beside it when the gap is under this, m.
    pub leaves: f64,
    /// It may lean on a car beside it (where the race allows it at all).
    pub rubs: bool,
}

impl Row {
    /// The same style, a little different: each number within 10 percent, by the race's seed and the car.
    pub fn own(mut self, seed: u32, car: usize) -> Row {
        let mut x = u64::from(seed) << 8 | car as u64 & 0xFF;
        let mut by = || 0.9 + 0.2 * (engine_core::splitmix::next(&mut x) >> 11) as f64 / (1u64 << 53) as f64;
        for v in [&mut self.gap, &mut self.behind, &mut self.early, &mut self.margin, &mut self.leaves] {
            *v *= by();
        }
        self
    }
}

#[cfg(test)]
mod tests;
