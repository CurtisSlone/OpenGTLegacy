//! Lap tables and the race result's points (`80013824`, resident `8005E2D4`, `8005E58C`).
//! The payout is `career::payout`.

use crate::ids::Place;
use crate::marks::{Branch, reach};
use crate::resources::{LapRecord, LapTable};
use classic_core::units::{Mph100, RaceTimeMs};

/// Laps kept in a lap table.
pub const LAP_TABLE_ENTRIES: usize = 10;
/// The lap count's cap.
pub const LAP_COUNT_CAP: u16 = 999;
/// Classic championship points by place (`8002F478`).
pub const CLASSIC_POINTS: [u8; 6] = [8, 6, 4, 3, 2, 1];

impl LapRecord {
    /// The cleared "lap being driven" record (`8005DCD8`).
    pub const CLEARED: LapRecord = LapRecord {
        time: None,
        splits: [None; 3],
        top_speed: Mph100(0),
    };
}

impl LapTable {
    /// A table as race init clears it (`8005E20C`; not in replays): no laps, no best (index -1), no total.
    pub fn cleared() -> LapTable {
        LapTable {
            place: None,
            laps_recorded: 0,
            entries: Vec::new(),
            best_lap: -1,
            best: LapRecord::CLEARED,
            current: LapRecord::CLEARED,
            total: None,
        }
    }

    /// `8005E2D4`: record lap `lap` (the lap just completed) with its time, top speed and penalty flag.
    pub fn record(&mut self, lap: i16, time: RaceTimeMs, top_speed: Mph100, penalized: bool) {
        if self.laps_recorded as i32 == lap as i32 {
            reach(Branch::LapTableDuplicate);
            return;
        }
        reach(Branch::LapTablePlayer);
        let mut entry = self.current;
        entry.time = if penalized {
            reach(Branch::LapTablePenalty);
            None
        } else {
            Some(time)
        };
        entry.top_speed = top_speed;
        self.entries.push(entry);
        if self.entries.len() > LAP_TABLE_ENTRIES {
            reach(Branch::LapTableShift);
            self.entries.remove(0);
        }
        // a new best: a time, and (unsigned) below the best's (no best yet = the largest)
        if let Some(t) = entry.time
            && self.best.time.is_none_or(|b| t.0 < b.0)
        {
            reach(Branch::LapTableBest);
            self.best_lap = self.laps_recorded as i16;
            self.best = entry;
        }
        let c = self.laps_recorded + 1;
        self.laps_recorded = if c > LAP_COUNT_CAP {
            reach(Branch::LapTableCap);
            LAP_COUNT_CAP
        } else {
            c
        };
        self.current = LapRecord::CLEARED;
    }

    /// `8001374C`: a split of the lap being driven.
    pub fn split(&mut self, sector: u8, time: RaceTimeMs) {
        reach(Branch::SplitPlayerTable);
        if let Some(s) = self.current.splits.get_mut(sector as usize) {
            *s = Some(time);
        }
    }
}

/// Championship points by place (any number of cars: places past the table get 0).
pub fn points_for(place: Place, table: &[u8]) -> u8 {
    table.get(place.0.get() as usize - 1).copied().unwrap_or(0)
}

#[cfg(test)]
mod tests;
