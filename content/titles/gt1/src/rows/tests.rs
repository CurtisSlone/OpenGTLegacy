use super::*;

/// A damaged size is an error, not a request for its memory.
#[test]
fn a_size_the_input_does_not_fill_is_an_error() {
    assert!(lz(&[0, 1, 2, 3], u32::MAX as usize).is_err());
}
