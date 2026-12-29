use super::*;

#[test]
fn draws_and_clips() {
    let w = 20;
    let mut px = vec![0u8; 3 * w * 8];
    draw(&mut px, w, 0, 0, 1, "1#zzz", [255, 255, 255]);
    // '1': row 0 is 0x04, the middle column
    assert_eq!(&px[3 * 2..3 * 3], &[255, 255, 255]);
    assert_eq!(&px[0..3], &[0, 0, 0]);
}
