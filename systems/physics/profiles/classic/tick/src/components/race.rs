//! Race components of a car: the AI driver's state (progress, lap timing and the race state are the race crate's:
//! `race::components`).

use classic_core::units::UnitSystem;

/// The AI driver's state. Writer: `Ai` (T5 driver, T12 line changes by the race-state step). GT2: CAR.AI car+0x795
/// grid rev flag, +0x7B0 pit slow, +0x7B4 recovery, +0x7B5 line, +0x7B6 next node, +0x7B7 segment mode, +0x7B8 next
/// node kind, +0x7BC / +0x7C0 target speeds. (fields named and typed.)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AiState<U: UnitSystem> {
    /// On the grid: the engine is being revved up (hysteresis between two rpm).
    pub grid_rev: bool,
    /// On the pit line's slow part or the pit lane (lookahead 20 m).
    pub pit_slow: bool,
    pub recovery: Recovery,
    pub line: AiLine,
    /// The next node of the line (`count` = past the last node, waiting for the lap line).
    pub next_node: u8,
    pub mode: SegmentMode,
    pub next_kind: crate::ai::lines::NodeKind,
    /// Target speed of this segment and of the next node.
    pub speed_here: U::Speed,
    pub speed_next: U::Speed,
}

/// The recovery state (car+0x7B4): normal driving (0), reversing (3: both front corners
/// on a wall; 10 m lookahead) and recovering toward the line (4: more than 80 degrees off; 40 m lookahead). Other
/// values are kept as read. The codes are GT2's. Its
/// `Debug` form has its own names (code 3 `Recover`, code 4 `Reverse`): the typed-state hash streams
/// it, and the recorded hashes stay valid.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Recovery {
    #[default]
    Normal,
    Reverse,
    Recover,
    Other(u8),
}

impl core::fmt::Debug for Recovery {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Recovery::Normal => f.write_str("Normal"),
            // (the hash's form: the names before AI-FIX)
            Recovery::Reverse => f.write_str("Recover"),
            Recovery::Recover => f.write_str("Reverse"),
            Recovery::Other(v) => f.debug_tuple("Other").field(v).finish(),
        }
    }
}

impl Recovery {
    pub const fn code(self) -> u8 {
        match self {
            Recovery::Normal => 0,
            Recovery::Reverse => 3,
            Recovery::Recover => 4,
            Recovery::Other(v) => v,
        }
    }
    pub const fn from_code(v: u8) -> Recovery {
        match v {
            0 => Recovery::Normal,
            3 => Recovery::Reverse,
            4 => Recovery::Recover,
            v => Recovery::Other(v),
        }
    }
}

/// The current segment's mode (car+0x7B7): the kind of the node behind the car, or braking for the next node
/// (3 on a straight, 4 in an arc) once the braking distance reaches it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SegmentMode {
    #[default]
    Straight,
    Arc1,
    Arc2,
    Braking,
    BrakingInArc,
    Other(u8),
}

impl SegmentMode {
    pub const fn code(self) -> u8 {
        match self {
            SegmentMode::Straight => 0,
            SegmentMode::Arc1 => 1,
            SegmentMode::Arc2 => 2,
            SegmentMode::Braking => 3,
            SegmentMode::BrakingInArc => 4,
            SegmentMode::Other(v) => v,
        }
    }
    pub const fn from_code(v: u8) -> SegmentMode {
        match v {
            0 => SegmentMode::Straight,
            1 => SegmentMode::Arc1,
            2 => SegmentMode::Arc2,
            3 => SegmentMode::Braking,
            4 => SegmentMode::BrakingInArc,
            v => SegmentMode::Other(v),
        }
    }
    /// GT2 copies the next node's kind byte into the mode at a node.
    pub const fn from_kind(k: crate::ai::lines::NodeKind) -> SegmentMode {
        SegmentMode::from_code(k.code())
    }
}

/// The course's AI lines: 6 main, 1 and 2 passing, 5 side selector, 3 pit line, 4 pit lane; 0 has
/// no role found (the fallback after the main line).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AiLine {
    Line0 = 0,
    Passing1 = 1,
    Passing2 = 2,
    PitLine = 3,
    PitLane = 4,
    SideSelector = 5,
    #[default]
    Main = 6,
}

impl AiLine {
    pub const fn from_code(v: u8) -> Option<AiLine> {
        Some(match v {
            0 => AiLine::Line0,
            1 => AiLine::Passing1,
            2 => AiLine::Passing2,
            3 => AiLine::PitLine,
            4 => AiLine::PitLane,
            5 => AiLine::SideSelector,
            6 => AiLine::Main,
            _ => return None,
        })
    }
}

// what a race saved in the middle keeps (`physics::kept`)
mod kept {
    use super::*;
    use classic_core::units::Classic;
    use engine_storage::{keep, keep_words};

    keep!(AiState<Classic> as AiState { grid_rev, pit_slow, recovery, line, next_node, mode, next_kind, speed_here, speed_next });
    keep_words!(Recovery { Normal, Reverse, Recover, Other(code: u8) });
    keep_words!(SegmentMode { Straight, Arc1, Arc2, Braking, BrakingInArc, Other(code: u8) });
    keep_words!(AiLine { Line0, Passing1, Passing2, PitLine, PitLane, SideSelector, Main });
}
