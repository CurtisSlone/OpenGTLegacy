use super::*;

#[test]
fn each_unit_is_read_from_its_own_nibbles() {
    let mut s = vec![0u8; SOUND_BYTES];
    // the first group: no filter; left shift 0, right shift 4 in the first pair, the second pair the other way round
    s[4..8].copy_from_slice(&[0, 4, 4, 0]);
    for j in 0..28 {
        s[16 + j * 4] = 0x21; // left 1, right 2
        s[17 + j * 4] = 0xF7; // left 7, right -1
    }
    let mut out = Vec::new();
    Xa::default().sector(&s, &mut out);
    assert_eq!(out.len(), FRAMES);
    assert!(out[..28].iter().all(|f| *f == [0x1000, 0x200]));
    assert!(out[28..56].iter().all(|f| *f == [0x700, -0x1000]));
    assert!(out[56..].iter().all(|f| *f == [0, 0]));
}

#[test]
fn the_history_goes_on_over_sectors() {
    // filter 1 (60/64 of the sample before), one value at the start: it dies away over the groups
    let mut s = vec![0u8; SOUND_BYTES];
    for g in 0..GROUPS {
        for k in [4, 6, 8, 10] {
            s[g * GROUP + k] = 0x10;
        }
    }
    s[16] = 7;
    let mut xa = Xa::default();
    let mut out = Vec::new();
    xa.sector(&s[..GROUP], &mut out);
    assert_eq!((out.len(), out[0][0]), (112, 0x7000));
    assert_eq!(i32::from(out[1][0]), (0x7000 * 60 + 32) >> 6);
    let last = i32::from(out[111][0]);
    s[16] = 0;
    xa.sector(&s[..GROUP], &mut out);
    assert_eq!(i32::from(out[112][0]), (last * 60 + 32) >> 6);
}

#[test]
fn the_coding_byte() {
    assert_eq!(Coding::of(0x01), Some(Coding { rate: 37_800 }));
    assert_eq!(Coding::of(0x05), Some(Coding { rate: 18_900 }));
    assert_eq!((Coding::of(0x00), Coding::of(0x11)), (None, None));
}
