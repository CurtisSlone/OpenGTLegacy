use super::*;

#[test]
fn a_key_gives_gt2s_code() {
    assert_eq!(code_of("bb001--s"), Some(0x0001_0073));
    assert_eq!(code_of("en004-5s"), Some(0x3004_4073));
    assert_eq!(code_of("yo008-5w"), Some(0x8008_4077));
    assert_eq!(code_of("xx001--s"), None);
    assert_eq!(code_of("bb001"), None);
    assert_eq!(code_in(0x3004_4073 | 2 << 8), code_of("en004-5s"));
    assert_eq!(code_in(3 << 8), None);
}

#[test]
fn a_wheel_goes_over_the_pictures_corner_only() {
    let mut img = Image { width: 64, height: 50, rgba: vec![1; 64 * 50 * 4] };
    let hub = Hub { code: 1, rgba: Arc::new(vec![9; 48 * 48 * 4]) };
    assert!(lay(&mut img, &hub));
    let at = |x: usize, y: usize| img.rgba[(y * 64 + x) * 4];
    assert_eq!([at(0, 0), at(47, 47), at(48, 0), at(0, 48)], [9, 9, 1, 1]);
    let mut small = Image { width: 32, height: 64, rgba: vec![1; 32 * 64 * 4] };
    assert!(!lay(&mut small, &hub));
}
