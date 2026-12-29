use super::*;

const ID: [[i64; 3]; 3] = [[4096, 0, 0], [0, 4096, 0], [0, 0, 4096]];

#[test]
fn within_range_wide_is_gt2() {
    for &v in &[
        [65536, -52428, 1 << 26],
        [0x07FF_FFFF, -0x07FF_FFFF, 12345],
        [-(1 << 27), (1 << 27) - 1, 0],
    ] {
        assert_eq!(
            split_product_with(&ID, v, [1, 2, 3], false),
            split_product_with(&ID, v, [1, 2, 3], true)
        );
    }
}

#[test]
fn past_range_wide_is_exact() {
    // 3,000 m in x: GT2 folds, wide math keeps it
    let x = 3000 << 16;
    assert_eq!(split_product_with(&ID, [x, 0, -x], [0; 3], true), [x, 0, -x]);
    assert_ne!(split_product_with(&ID, [x, 0, 0], [0; 3], false)[0], x);
    assert_eq!(wide_correction_with(4096 * 7, true), 0);
    assert_eq!(wide_correction_with(4096 * 11, true), (4096 * 11 - 32767) << 12);
}
