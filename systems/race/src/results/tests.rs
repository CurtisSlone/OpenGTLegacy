use super::*;
use core::num::NonZeroU8;

fn place(p: u8) -> Place {
    Place(NonZeroU8::new(p).unwrap())
}

#[test]
fn lap_table_records_best_and_shift() {
    let mut t = LapTable {
        current: LapRecord::CLEARED,
        best: LapRecord::CLEARED,
        best_lap: -1,
        ..Default::default()
    };
    t.split(0, RaceTimeMs(30_000));
    t.record(1, RaceTimeMs(100_000), Mph100(12_000), false);
    assert_eq!((t.laps_recorded, t.best_lap, t.entries.len()), (1, 0, 1));
    assert_eq!(t.entries[0].splits[0], Some(RaceTimeMs(30_000)));
    assert_eq!(t.current, LapRecord::CLEARED);
    // a lap number equal to the laps recorded is ignored
    t.record(1, RaceTimeMs(1), Mph100(0), false);
    assert_eq!(t.entries.len(), 1);
    t.record(2, RaceTimeMs(90_000), Mph100(0), true); // penalized: no time, not best
    assert_eq!((t.entries[1].time, t.best_lap), (None, 0));
    for lap in 4..14 {
        t.record(lap, RaceTimeMs(95_000), Mph100(0), false);
    }
    assert_eq!(t.entries.len(), 10);
}

#[test]
fn points_by_place() {
    assert_eq!(points_for(place(1), &CLASSIC_POINTS), 8);
    assert_eq!(points_for(place(7), &CLASSIC_POINTS), 0);
}
