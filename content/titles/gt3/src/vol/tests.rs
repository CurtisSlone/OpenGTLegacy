use super::*;

#[test]
fn trailer_end() {
    // stream ... crc, size 0x00012300 (bytes 00 23 01 00), then padding
    let mut b = vec![1u8, 2, 3, 9, 9, 9, 9, 0x00, 0x23, 0x01, 0x00];
    assert_eq!(gzip_end(&b, 0x12300), Some(11));
    b.extend([0u8; 5]);
    assert_eq!(gzip_end(&b, 0x12300), Some(11));
    assert_eq!(gzip_end(&b, 0x12301), None);
    assert_eq!(gzip_end(&[0u8; 8], 0), None);
    assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
}
