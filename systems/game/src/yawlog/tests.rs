use super::*;

/// A tick's parts are the ledger's differences, and "other" is the yaw change they leave unexplained.
#[test]
fn a_rows_parts_add_up_to_the_yaw_change() {
    let s0 = YawSums { tires: 1.0, walls: 0.5, ..YawSums::default() };
    let s1 = YawSums { tires: 1.2, walls: 0.1, ..YawSums::default() };
    let r = row_of(Some((0.3, s0)), (0.3 + 0.2 - 0.4 + 0.05, s1, Row::default(), 2));
    assert!((r.parts[0] - 0.2).abs() < 1e-12 && (r.parts[1] + 0.4).abs() < 1e-12);
    assert!((r.parts[5] - 0.05).abs() < 1e-12, "{:?}", r.parts);
    // the first row has no parts
    assert_eq!(row_of(None, (0.3, s1, Row::default(), 2)).parts, [0.0; 6]);
}

/// Jumps close together all count, and the biggest is found, while the lines keep their half second apart.
#[test]
fn the_quiet_time_holds_back_only_the_lines() {
    let mut w = YawWatch::default();
    let mut lines = 0;
    // 60 deg/s left in a tick, held, then 120 back right, inside the quiet time
    for yaw in [0.0, 0.0, 0.0, 60.0, 60.0, 60.0, 60.0, -60.0, -60.0, -60.0, -60.0f64] {
        let row = Row { yaw: yaw.to_radians(), ..Row::default() };
        lines += w.add(row).len();
    }
    assert_eq!((w.jumps, lines), (2, 1));
    let (size, tick, _) = w.biggest.unwrap();
    assert!((size - 120.0).abs() < 1e-9 && tick == 8, "{size} at {tick}");
}

/// A summary is written once, and not for a race without the modern physics.
#[test]
fn the_summary_is_written_once() {
    let mut w = YawWatch::default();
    assert!(w.summary().is_none());
    w.ticks = 10;
    assert!(w.summary().is_some_and(|s| s.contains("10 ticks")));
    assert!(w.summary().is_none());
}
