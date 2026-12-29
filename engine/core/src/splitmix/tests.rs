use super::*;

#[test]
fn the_reference_sequence() {
    // SplitMix64 from state 0: the first three outputs of the reference code
    let mut s = 0u64;
    assert_eq!(next(&mut s), 0xE220_A839_7B1D_CDAF);
    assert_eq!(next(&mut s), 0x6E78_9E6A_A1B9_65F4);
    assert_eq!(next(&mut s), 0x06C4_5D18_8009_454F);
    assert_eq!(s, 3u64.wrapping_mul(GAMMA));
}
