use super::*;

fn image(width: u32, height: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Image {
    let rgba = (0..height).flat_map(|y| (0..width).map(move |x| (x, y))).flat_map(|(x, y)| f(x, y)).collect();
    Image { width, height, rgba }
}

#[test]
fn the_buttons_come_out_of_gt2s_backgrounds() {
    let img = image(512, 504, |x, _| match x {
        0..100 => [240, 130, 20, 255],
        100..300 => [90, 90, 90, 255],
        _ => [200, 205, 200, 255],
    });
    let t = toned(img, Tone::Back);
    assert_eq!((t.width, t.height), (512, 310));
    let at = |x: usize| t.rgba[x * 4];
    assert_eq!((at(50), at(400)), (0, 255), "orange is black, the lightest gray white");
    assert!((80..140).contains(&at(200)), "{}", at(200));
}

#[test]
fn line_drawings_become_white_lines() {
    let dark = toned(image(4, 1, |x, _| if x == 0 { [0, 0, 0, 255] } else { [255, 255, 255, 255] }), Tone::Dark);
    assert_eq!(dark.rgba[..8], [255, 255, 255, 255, 255, 255, 255, 0]);
    let light = toned(image(8, 8, |x, _| if x == 4 { [230, 230, 240, 255] } else { [10, 10, 60, 255] }), Tone::Light);
    assert_eq!((light.width, light.height), (4, 4));
    assert_eq!(light.rgba[3], 0);
    assert_eq!(light.rgba[2 * 4 + 3], 255);
    // an empty picture stays one
    assert_eq!(toned(image(0, 0, |_, _| [0; 4]), Tone::Photo).rgba.len(), 0);
}

#[test]
fn pictures_fit_or_fill_their_box() {
    assert_eq!(place([0.0, 0.0, 100.0, 50.0], Fit::Inside, 50.0, 50.0), ([25.0, 0.0, 50.0, 50.0], [0.0, 0.0, 50.0, 50.0]));
    assert_eq!(place([0.0, 0.0, 100.0, 50.0], Fit::Cover, 50.0, 50.0), ([0.0, 0.0, 100.0, 50.0], [0.0, 12.5, 50.0, 25.0]));
}
