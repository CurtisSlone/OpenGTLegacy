use super::*;

#[test]
fn sizes() {
    let rgba: Vec<u8> = (0..5 * 3 * 4).map(|i| (i * 37) as u8).collect();
    let Pixels::Bc { format, blocks } = pixels(5, 3, &rgba, false) else {
        panic!("not BC")
    };
    assert_eq!((format, blocks.len()), (BcFormat::Bc7, 2 * 16));
    let Pixels::Bc { format, blocks } = pixels(4, 4, &[128; 64], true) else {
        panic!("not BC")
    };
    assert_eq!((format, blocks.len()), (BcFormat::Bc4, 8));
    assert!(matches!(pixels(4, 4, &[0; 3], false), Pixels::Rgba8(_)));
}
