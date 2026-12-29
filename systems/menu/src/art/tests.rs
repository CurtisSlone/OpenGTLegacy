use super::*;

fn img(w: u32, h: u32) -> Image {
    Image {
        width: w,
        height: h,
        rgba: (0..w * h).flat_map(|i| [i as u8, 0, 0, 255]).collect(),
    }
}

#[test]
fn auto_picks_cover_for_big_and_center_for_small() {
    assert_eq!(Fit::Auto.resolve((300, 200), (450, 400)), Fit::Cover);
    assert_eq!(Fit::Auto.resolve((32, 32), (450, 400)), Fit::Center);
}

#[test]
fn center_scales_by_whole_numbers() {
    let out = fit_into(&img(2, 2), (7, 5), Fit::Center);
    // scale 2: a 4 x 4 block at (1.5, 0.5): (0, 0) and (6, 4) clear, (2, 1) the first texel
    assert_eq!(out.rgba[3], 0);
    assert_eq!(out.rgba[(4 * 7 + 6) * 4 + 3], 0);
    assert_eq!(out.rgba[(7 + 2) * 4 + 3], 255);
}

#[test]
fn crop_outside_is_none() {
    assert!(crop(&img(4, 4), 2, 2, 3, 1).is_none());
    assert_eq!(crop(&img(4, 4), 1, 1, 2, 2).map(|c| c.rgba[0]), Some(5));
}
