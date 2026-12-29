//! Lap and sector lines and the wrong-way flag (stage G: `8003C6B8` from `8003CDE8`).
//!
//! Pure functions on one car's [`LapProgress`]: the course distance before and after the tick, the course's timing
//! lines and the clock at the tick's start give the new lap state and the line events, in GT2's order (board entry
//! first, then the lap or split). Integer semantics are GT2's: 32-bit wrap, C division.

use crate::components::HudMessage;
use crate::components::{FinishState, LapProgress, Penalty};
use crate::marks::{Branch, reach};
use crate::resources::{CourseTiming, RaceClock, RaceKind, TickRate};
use classic_core::units::{Classic, CourseDistanceQ, Mph100, RaceTimeMs, SpeedQ12};

/// What the lap lines need besides the car.
#[derive(Clone, Copy, Debug)]
pub struct LineContext<'a> {
    pub course: &'a CourseTiming<Classic>,
    /// The clock at the tick's start (H8).
    pub clock: RaceClock,
    pub rate: TickRate,
    pub kind: RaceKind,
}

/// Which way the car moved along the course this tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Forward,
    Backward,
}

/// A line event, in the order GT2 makes them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineEvent {
    /// A sector board entry (`8003C4CC`): the board of line `sector` on lap `lap` (0-based) at time `at`.
    Board {
        lap: i16,
        sector: u8,
        at: RaceTimeMs,
    },
    /// A lap completed (`8001555C`): `lap` is the lap just completed, `time` its lap time (wrapping difference of
    /// two truncated line times), with the lap's top speed and penalty as they stood.
    Lap {
        lap: i16,
        at: RaceTimeMs,
        time: RaceTimeMs,
        top_speed: Mph100Value,
        penalty: Penalty,
    },
    /// A sector line passed (`80015510`): the split since the last lap line.
    Split {
        sector: u8,
        time: RaceTimeMs,
        penalty: Penalty,
    },
    /// License lap / split (kind 3, `8003D2C0` / `8003D36C`; round 2).
    LicenceLap {
        lap: i16,
        at: RaceTimeMs,
    },
    LicenceSplit {
        sector: u8,
        time: RaceTimeMs,
    },
    /// The last sector line of a point-to-point course: the car finished.
    PointToPointFinish,
}

/// [`Mph100`] with `Eq` (the event enum compares exactly).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Mph100Value(pub u16);

impl From<Mph100> for Mph100Value {
    fn from(v: Mph100) -> Self {
        Mph100Value(v.0)
    }
}

/// The interpolated part of the tick before a line: `(line - d0) * step / (d1 - d0)` clock units, C division,
/// 32-bit products.
fn fraction(before_line: i32, span: i32, step: u32) -> i32 {
    before_line.wrapping_mul(step as i32) / span
}

/// `8003C6B8`: the car's lap and sector lines for a move from `d0` to `d1` (`p` holds the state before; GT2 has
/// already stored `d1` as the car's distance). `speedometer` is this tick's speed (the next lap's top speed starts
/// there). Events go to `out` in GT2's order.
pub fn lap_lines(
    p: &mut LapProgress,
    d0: CourseDistanceQ,
    d1: CourseDistanceQ,
    speedometer: Mph100,
    cx: &LineContext<'_>,
    out: &mut Vec<LineEvent>,
) -> Motion {
    let (d0, d1) = (d0.0, d1.0);
    let length = cx.course.length.0;
    let half = length / 2;
    let step = RaceClock::step(cx.rate);
    if d1 < d0 {
        // the distance went down: forward over the lap line (wrap) or moving backward
        if d1.wrapping_add(half) >= d0 {
            reach(Branch::LineMovedBackward);
            return Motion::Backward;
        }
        if p.backward_over_line {
            reach(Branch::LineBackwardFlagCleared);
            p.backward_over_line = false;
            return Motion::Forward;
        }
        let rem = length.wrapping_sub(d0);
        if p.lap == 0 && !cx.clock.first_crossing_timed {
            reach(Branch::LineFirstCrossing);
            p.lap = 1;
            return Motion::Forward;
        }
        if p.lap == 0 {
            reach(Branch::LineFirstCrossingTimed);
        }
        let frac = fraction(rem, rem.wrapping_add(d1), step);
        let old_sector = p.sector;
        p.sector = 0;
        if p.finish != FinishState::Racing {
            reach(Branch::LineFinishedCar);
            return Motion::Forward;
        }
        let t = cx.clock.line_time(frac);
        let lap_time = RaceTimeMs(t.0.wrapping_sub(p.line_time.0));
        let old = p.lap;
        p.lap = old.wrapping_add(1);
        if old != 0 {
            out.push(LineEvent::Board {
                lap: old - 1,
                sector: old_sector,
                at: t,
            });
            if cx.kind == RaceKind::Licence {
                reach(Branch::LineLicenceLap);
                out.push(LineEvent::LicenceLap { lap: old, at: t });
            } else {
                reach(Branch::LineLap);
                out.push(LineEvent::Lap {
                    lap: old,
                    at: t,
                    time: lap_time,
                    top_speed: p.lap_top_speed.into(),
                    penalty: p.penalty,
                });
                if cx.kind.lap_line_keeps_lap_state() {
                    reach(Branch::LineKind9KeepsLapState);
                } else {
                    // 8003C6B8 clears car+0x726 and +0x727 together (the counter is lap state)
                    p.penalty = Penalty::None;
                    p.off_course_ticks = 0;
                    p.lap_top_speed = speedometer;
                }
            }
        }
        if cx.kind != RaceKind::Licence {
            p.line_time = t;
        }
        return Motion::Forward;
    }
    if d0.wrapping_add(half) < d1 {
        reach(Branch::LineBackwardOverLine);
        p.backward_over_line = true;
        return Motion::Backward;
    }
    // forward, no lap line: the Machine Test marks, then the next sector line
    if let (FinishState::Racing, Some(mark)) = (p.finish, cx.kind.machine_test_mark())
        && !p.backward_over_line
        && d0 < mark
        && mark <= d1
    {
        reach(Branch::MachineTestMark);
        let t = cx
            .clock
            .line_time(fraction(mark.wrapping_sub(d0), d1.wrapping_sub(d0), step));
        out.push(LineEvent::Lap {
            lap: 1,
            at: t,
            time: RaceTimeMs(t.0.wrapping_sub(p.line_time.0)),
            top_speed: p.lap_top_speed.into(),
            penalty: p.penalty,
        });
    }
    let s = p.sector;
    let Some(line) = cx.course.sector_lines.get(s as usize).map(|l| l.0) else {
        // GT2 reads the word after the course's lines: 0 in every course file, never strictly inside (d0, d1]
        reach(Branch::SectorPastLastLine);
        return Motion::Forward;
    };
    if p.backward_over_line || p.lap == 0 || !(d0 < line && line <= d1) {
        return Motion::Forward;
    }
    if p.finish == FinishState::Racing {
        reach(Branch::SectorLine);
        let frac = fraction(line.wrapping_sub(d0), d1.wrapping_sub(d0), step);
        let t = cx.clock.line_time(frac);
        let split = RaceTimeMs(t.0.wrapping_sub(p.line_time.0));
        out.push(LineEvent::Board {
            lap: p.lap - 1,
            sector: s,
            at: t,
        });
        let n = cx.course.sector_lines.len();
        if cx.kind == RaceKind::Licence {
            reach(Branch::SectorLicence);
            out.push(LineEvent::LicenceSplit { sector: s, time: split });
        } else if cx.course.point_to_point && s as usize + 1 == n {
            reach(Branch::SectorPointToPointFinish);
            out.push(LineEvent::Lap {
                lap: 1,
                at: t,
                time: split,
                top_speed: p.lap_top_speed.into(),
                penalty: p.penalty,
            });
            p.lap = 2;
            out.push(LineEvent::PointToPointFinish);
            p.line_time = t;
        } else {
            out.push(LineEvent::Split {
                sector: s,
                time: split,
                penalty: p.penalty,
            });
        }
    } else {
        reach(Branch::SectorLineFinishedCar);
    }
    p.sector = s + 1;
    Motion::Forward
}

/// Not GT2's (the AI's rescue): a car was set down at `d1`, at or behind its place `d0`. One that
/// stands behind the lap line now and stood past it before has gone back over it, and GT2's own rule for that takes over:
/// the next crossing forward is no lap. Without it the line would count twice. It is never set down ahead, but for the odd
/// meter the road gives, so a place more than [`SET_DOWN_M`] on is one behind the line, however short the course is.
pub fn set_down(p: &mut LapProgress, d0: CourseDistanceQ, d1: CourseDistanceQ) {
    if d1.0.saturating_sub(d0.0) > SET_DOWN_M << 16 {
        p.backward_over_line = true;
    }
}

pub const SET_DOWN_M: i32 = 10;

/// The wrong-way inputs of a car (all this tick's: the speeds after stage F, the contact flags after stage B).
#[derive(Clone, Copy, Debug)]
pub struct WrongWayInputs {
    pub speed: SpeedQ12,
    pub lateral_speed: SpeedQ12,
    /// A wall or car contact this tick.
    pub contact: bool,
    pub ai_controlled: bool,
    pub racing: bool,
}

/// Speed squared (m/s x 4096)^2 >> 12 above which moving backward shows "wrong way": 7905 (about 1.39 m/s).
pub const WRONG_WAY_ON: i64 = 7905;
/// Below this moving backward clears the message: 2845 (about 0.83 m/s).
pub const WRONG_WAY_OFF: i64 = 2845;

/// The HUD message rule (`800302B4`): a message is written when its priority is non-zero or the current priority
/// is 0.
pub fn post_message(m: &mut HudMessage, kind: u8, priority: u8) {
    if priority != 0 || m.priority == 0 {
        m.kind = kind;
        m.priority = priority;
    }
}

/// `8003CDE8` after the lap lines: the backward flag and the "wrong way" message (message 1).
pub fn wrong_way(p: &mut LapProgress, msg: &mut HudMessage, motion: Motion, i: &WrongWayInputs) {
    match motion {
        Motion::Backward => {
            p.wrong_way = true;
            let sq = |v: i32| (((v as i64) * (v as i64)) >> 12) as i32 as i64;
            let v2 = sq(i.speed.0) + sq(i.lateral_speed.0);
            if v2 >= WRONG_WAY_ON {
                if !i.contact && !i.ai_controlled && i.racing {
                    reach(Branch::WrongWayMessage);
                    post_message(msg, 1, 0);
                } else {
                    reach(Branch::WrongWayKeep);
                }
            } else if v2 < WRONG_WAY_OFF {
                reach(Branch::WrongWaySlowClears);
                post_message(msg, 0, 0);
            } else {
                reach(Branch::WrongWayKeep);
            }
        }
        Motion::Forward => {
            reach(Branch::WrongWayForward);
            p.wrong_way = false;
            post_message(msg, 0, 0);
        }
    }
}

#[cfg(test)]
mod tests;
