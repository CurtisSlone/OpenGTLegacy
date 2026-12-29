use super::*;

#[test]
fn a_wav_header_holds_its_sizes() {
    let b = wav(&[1, -1, 2, -2], 48_000);
    assert_eq!(&b[..4], b"RIFF");
    assert_eq!(u32::from_le_bytes([b[4], b[5], b[6], b[7]]), 36 + 8);
    assert_eq!(&b[36..40], b"data");
    assert_eq!(u32::from_le_bytes([b[40], b[41], b[42], b[43]]), 8);
    assert_eq!(b.len(), 44 + 8);
}
