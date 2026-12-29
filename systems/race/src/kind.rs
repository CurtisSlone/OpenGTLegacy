//! The race kinds' rules as predicates ("Race
//! result and points", "Finish sequence"). One place answers "does this kind do X", so the systems never compare
//! kind numbers.

use crate::resources::{MachineTest, RaceKind};

/// How the finish sequence of a kind runs: frames, stop frames that wait for
/// a press, and the last frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FinishRule {
    /// Kinds 1, 6, 7, 8, 9, 10: 198 frames, no stops (Test Run, time trial, Machine Tests, rally pre-race).
    Plain,
    /// Kind 2: stops at 315, 441, 567; a single race ends after 315, a championship race after 568.
    Race,
    /// Kind 11: a stop at 229, ends after 230.
    Rally,
    /// Kind 3: by the license result: result kind 1 stops at 146 and ends after 147, else stops at 29 and ends
    /// after 30.
    Licence,
    /// Kinds 0, 4, 5, 12: a stop at 315, ends after 316.
    Other,
}

impl RaceKind {
    /// Whether the race's laps limit applies (kinds 1, 6, 10 run up to 998 laps and finish only on a point-to-point
    /// course).
    pub const fn has_lap_limit(self) -> bool {
        !matches!(self, RaceKind::TestRun | RaceKind::TimeTrial | RaceKind::RallyPreRace)
    }

    /// Whether a finished car brakes to a stop (race state 5) instead of a cool-down lap (state 1): license,
    /// Machine Tests 400 m / 1000 m, rally. Point-to-point courses always stop.
    pub const fn finish_stops(self) -> bool {
        matches!(
            self,
            RaceKind::Licence
                | RaceKind::MachineTest(MachineTest::M400)
                | RaceKind::MachineTest(MachineTest::M1000)
                | RaceKind::Rally
        )
    }

    /// Whether the player's finish gives every car championship points (kinds 2 and 11).
    pub const fn gives_points(self) -> bool {
        matches!(self, RaceKind::Race | RaceKind::Rally)
    }

    /// Whether the 2-hour limit is armed for a 99-lap race of this kind (kinds 2, 4, 12).
    pub const fn has_time_limit(self) -> bool {
        matches!(self, RaceKind::Race | RaceKind::ArcadeRace | RaceKind::Spectate)
    }

    /// Whether car 0 sees the gap to the line's first car (kinds 2, 4, 11).
    pub const fn shows_leader_gap(self) -> bool {
        matches!(self, RaceKind::Race | RaceKind::ArcadeRace | RaceKind::Rally)
    }

    /// The lap line keeps the lap's penalty and top speed (Machine Test top speed, kind 9).
    pub const fn lap_line_keeps_lap_state(self) -> bool {
        matches!(self, RaceKind::MachineTest(MachineTest::TopSpeed))
    }

    /// A Machine Test's mark (course distance, 1/65536 m): 400 m (kind 7) or 1000 m (kind 8).
    pub const fn machine_test_mark(self) -> Option<i32> {
        match self {
            RaceKind::MachineTest(MachineTest::M400) => Some(0x0190_0000),
            RaceKind::MachineTest(MachineTest::M1000) => Some(0x03E8_0000),
            _ => None,
        }
    }

    pub const fn finish_rule(self) -> FinishRule {
        match self {
            RaceKind::TestRun | RaceKind::TimeTrial | RaceKind::MachineTest(_) | RaceKind::RallyPreRace => {
                FinishRule::Plain
            }
            RaceKind::Race => FinishRule::Race,
            RaceKind::Rally => FinishRule::Rally,
            RaceKind::Licence => FinishRule::Licence,
            RaceKind::TwoPlayer | RaceKind::ArcadeRace | RaceKind::Unnamed5 | RaceKind::Spectate => FinishRule::Other,
        }
    }
}

#[cfg(test)]
mod tests;
