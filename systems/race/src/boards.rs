//! The four sector boards and the leader gaps (`8003C4CC` insert, `8003CF40`'s tail, `800155C4`).
//!
//! Board s collects the times at line s (0..2 the sector lines, the last board the lap line) of one lap, earliest
//! first. A car on a later lap starts the board again. After all cars ran their lines, each new entry after the
//! first gets its gap to the first; the race kinds show car 0 its gap.

use crate::ids::CarIndex;
use crate::marks::{Branch, reach};
use crate::resources::{Board, SectorBoards};
use classic_core::units::RaceTimeMs;

impl Board {
    /// `8003C4CC`: enter `car`'s time `at` for lap `lap` (0-based).
    pub fn insert(&mut self, lap: i16, at: RaceTimeMs, car: CarIndex) {
        if self.lap < Some(lap) {
            reach(Branch::BoardNewLap);
            self.lap = Some(lap);
            self.times.clear();
            self.times.push((at, car));
            self.shown = 0;
            return;
        }
        if self.lap != Some(lap) {
            // 800156B0: an earlier lap (the license boards); nothing in a race
            reach(Branch::BoardEarlierLap);
            return;
        }
        // insertion among the entries not yet shown, by unsigned time; shown entries keep their places
        let n = self.times.len();
        let mut i = n;
        if n == self.shown {
            reach(Branch::BoardAppend);
        } else {
            reach(Branch::BoardInsertSorted);
            while i > self.shown && at.0 < self.times[i - 1].0.0 {
                i -= 1;
            }
        }
        self.times.insert(i, (at, car));
    }
}

/// One gap announced by the boards: `car`'s time minus the line's first time (ms, wrapping).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gap {
    pub car: CarIndex,
    pub board: u8,
    pub gap: i32,
}

impl SectorBoards {
    /// The boards' tail of stage G: boards `0..=n_lines` (at most 4), each new entry after the first gives a gap;
    /// then every board's entries count as shown.
    pub fn gaps(&mut self, n_lines: usize, out: &mut Vec<Gap>) {
        for (s, b) in self.boards.iter_mut().enumerate().take((n_lines + 1).min(4)) {
            if b.shown == b.times.len() {
                continue;
            }
            for j in b.shown..b.times.len() {
                if j != 0 {
                    out.push(Gap {
                        car: b.times[j].1,
                        board: s as u8,
                        gap: b.times[j].0.0.wrapping_sub(b.times[0].0.0) as i32,
                    });
                }
            }
            b.shown = b.times.len();
        }
    }
}

#[cfg(test)]
mod tests;
