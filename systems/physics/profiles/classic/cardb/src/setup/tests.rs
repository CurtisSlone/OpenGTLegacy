use super::*;

#[test]
fn every_byte_has_a_field() {
    // a different value in every byte: decode then encode gives them all back
    let b: [u8; SETUP_SIZE] = std::array::from_fn(|i| (i as u8).wrapping_mul(37).wrapping_add(11));
    assert_eq!(encode(&decode(&b)), b);
}
