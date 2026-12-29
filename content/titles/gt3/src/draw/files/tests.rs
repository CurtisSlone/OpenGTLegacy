use super::*;

/// A damaged count is an error, not a request for its memory.
#[test]
fn a_color_table_longer_than_the_file_is_an_error() {
    let mut b = vec![0u8; 0x30];
    b[..4].copy_from_slice(b"Tex1");
    b[0x20] = 0x28;
    assert!(Tex1::parse(&Rd(&b), 0).is_ok_and(|t| t.colors == Some(Vec::new())));
    b[0x28..0x2C].fill(0xFF);
    assert!(Tex1::parse(&Rd(&b), 0).is_err());
}
