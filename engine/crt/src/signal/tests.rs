use super::*;

#[test]
fn divisors() {
    assert_eq!(dot_divisor(320), 8);
    assert_eq!(dot_divisor(256), 10);
    assert_eq!(dot_divisor(352), 7);
    assert_eq!(dot_divisor(368), 7);
    assert_eq!(dot_divisor(512), 5);
    assert_eq!(dot_divisor(640), 4);
}

#[test]
fn supersampled_pixel_clocks() {
    // 3x renders span the same line as the source mode; a widescreen render spans the standard 2560 clocks
    assert_eq!(pixel_clocks(320, 1.0), 8.0);
    assert!((pixel_clocks(960, 3.0) * 960.0 - 2560.0).abs() < 1e-9);
    assert!((pixel_clocks(1056, 3.0) * 1056.0 - 352.0 * 7.0).abs() < 1e-9);
    assert!((pixel_clocks(1280, 3.0) * 1280.0 - 2560.0).abs() < 1e-9);
    assert!((pixel_clocks(1920, 6.0) * 1920.0 - 2560.0).abs() < 1e-9);
}

#[test]
#[allow(clippy::needless_range_loop, reason = "the loop indexes two lists by one counter")]
fn flat_gray_passes_every_cable() {
    for cable in ["rgb", "svideo", "composite"] {
        let mut p = Profile::bvm();
        p.set("cable", cable).unwrap();
        let st = SignalStage::new(&p);
        let row = vec![128u8; 320 * 3];
        let mut out = [Vec::new(), Vec::new(), Vec::new()];
        st.line(&row, 320, 8.0, 1234, &mut out);
        let mid = out[0].len() / 2;
        for c in 0..3 {
            assert!(
                (out[c][mid] - 128.0 / 255.0).abs() < 0.01,
                "{cable} {c} {}",
                out[c][mid]
            );
        }
    }
}
