use super::*;

fn frame(shift: u8, filter: u8, flags: u8, nibbles: [u8; 28]) -> [u8; 16] {
    let mut f = [0u8; 16];
    f[0] = (filter << 4) | shift;
    f[1] = flags;
    for (i, pair) in nibbles.chunks(2).enumerate() {
        f[2 + i] = (pair[0] & 15) | (pair[1] << 4);
    }
    f
}

#[test]
fn filter_0_is_the_nibbles_scaled() {
    let mut n = [0u8; 28];
    n[0] = 1; // +1
    n[1] = 15; // -1
    n[2] = 7; // +7
    n[3] = 8; // -8
    let s = decode(&frame(12, 0, 0, n));
    assert_eq!(s.len(), 28);
    assert_eq!(&s[..5], &[1, -1, 7, -8, 0]);
    let s = decode(&frame(0, 0, 0, n));
    assert_eq!(&s[..4], &[4096, -4096, 28672, -32768]);
}

#[test]
fn filter_1_carries_the_last_sample() {
    let mut n = [0u8; 28];
    n[0] = 7;
    let s = decode(&frame(0, 1, 0, n));
    // 28672, then 28672 * 60 / 64 = 26880 each step decaying
    assert_eq!(s[0], 28672);
    assert_eq!(s[1], ((28672 * 60 + 32) / 64) as i16);
    assert!(s[27] > 0 && s[27] < s[1]);
}

#[test]
fn whole_frames_only_and_odd_filters_play_as_4() {
    let f = frame(4, 6, 0, [3; 28]);
    let g = frame(4, 4, 0, [3; 28]);
    assert_eq!(decode(&f), decode(&g));
    assert_eq!(decode(&f[..15]).len(), 0);
}
