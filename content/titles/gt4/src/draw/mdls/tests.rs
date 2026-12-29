use super::*;

#[test]
fn clamp_modes_repeat_on_0_and_3() {
    // WMS bits 0..1, WMT bits 2..3 (the MINU / MAXU fields above them do not count)
    assert_eq!(clamp_wrap(0), [Wrap::Repeat; 2]);
    assert_eq!(clamp_wrap(1 | 1 << 2), [Wrap::Clamp; 2]);
    assert_eq!(clamp_wrap(2 | 3 << 2), [Wrap::Clamp, Wrap::Repeat]);
    assert_eq!(clamp_wrap(3 | 1 << 2 | 0x3FF << 4), [Wrap::Repeat, Wrap::Clamp]);
    let set = Tex1 {
        clamps: vec![1 | 1 << 2],
        ..Tex1::default()
    };
    assert_eq!(set.wrap(0), [Wrap::Clamp; 2]);
    assert_eq!(set.wrap(1), [Wrap::Clamp; 2]);
}
