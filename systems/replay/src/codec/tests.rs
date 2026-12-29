use super::*;

fn round(v: &[i32], turn: bool) -> (u8, usize) {
    let (mode, bytes) = encode_column(v, turn);
    assert_eq!(decode_column(mode, &bytes, v.len(), turn).unwrap(), v, "mode {mode}");
    (mode, bytes.len())
}

#[test]
fn columns_come_back_as_they_went_in() {
    // nothing, one value, a constant
    assert_eq!(round(&[], false).0, 0);
    assert_eq!(round(&[-7], false), (0, 1));
    assert_eq!(round(&[5; 1000], false), (0, 1));
    // a steady speed: second steps of zero, a few bytes whatever the length
    let line: Vec<i32> = (0..1000).map(|k| 1_000_000 + 3413 * k).collect();
    let (mode, len) = round(&line, false);
    assert_eq!(mode, 2);
    assert!(len < 12, "{len}");
    // the extremes and a jump between them
    round(&[i32::MIN, i32::MAX, 0, -1, i32::MAX, i32::MIN], false);
    // a switch that changes twice: runs of zeros
    let mut sw = vec![0; 500];
    sw[100..130].fill(1);
    let (_, len) = round(&sw, false);
    assert!(len < 12, "{len}");
}

#[test]
fn a_turn_column_steps_the_short_way_round() {
    // a wheel rolling 0.3 of a turn a sample, through the seam
    let spin: Vec<i32> = (0..600).map(|k| (k * 1229) % TURN).collect();
    let (mode, len) = round(&spin, true);
    assert_eq!(mode, 2);
    assert!(len < 12, "{len}");
    // backward through the seam
    round(&[10, 4090, 4000, 5, 0, 4095], true);
}

#[test]
fn damaged_columns_are_errors() {
    let v: Vec<i32> = (0..50).map(|k| k * k).collect();
    let (mode, bytes) = encode_column(&v, false);
    // cut short, a wrong count, bytes left over, a mode nobody writes
    assert!(decode_column(mode, &bytes[..bytes.len() - 1], v.len(), false).is_err());
    assert!(decode_column(mode, &bytes, v.len() + 1, false).is_err());
    assert!(decode_column(mode, &bytes, v.len() - 1, false).is_err());
    assert!(decode_column(3, &bytes, v.len(), false).is_err());
    // a run longer than the column
    assert!(decode_column(1, &[0, 200], 5, false).is_err());
    // a varint that never ends, and one past 32 bits
    assert!(decode_column(1, &[0x80, 0x80, 0x80, 0x80, 0x80, 0x80], 1, false).is_err());
    assert!(decode_column(1, &[0xFF, 0xFF, 0xFF, 0xFF, 0x7F], 1, false).is_err());
}
