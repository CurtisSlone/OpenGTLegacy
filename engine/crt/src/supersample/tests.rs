use super::*;

fn stripes(w: usize, h: usize) -> Vec<u8> {
    // rows alternate in groups of 3: white, black: each 240p line of a 3x render is all white or all black
    (0..h)
        .flat_map(|y| vec![if (y / 3) % 2 == 0 { 255u8 } else { 0 }; w * 3])
        .collect()
}

#[test]
fn exact_three_to_one() {
    let (w, h) = (960, 720);
    let f = to_signal(&stripes(w, h), w, h, 3.0, SignalLines::L240, Average::Linear, 2.4);
    assert_eq!((f.w, f.h), (960, 240));
    assert_eq!(f.sy, 1.0);
    for y in 0..240 {
        assert_eq!(f.rgb[y * w * 3], if y % 2 == 0 { 255 } else { 0 }, "row {y}");
    }
}

#[test]
fn exact_two_to_one_and_native() {
    let (w, h) = (1280, 720);
    let rgb: Vec<u8> = (0..h)
        .flat_map(|y| vec![if y % 2 == 0 { 200u8 } else { 100 }; w * 3])
        .collect();
    let f = to_signal(&rgb, w, h, 3.0, SignalLines::L360, Average::Signal, 2.4);
    assert_eq!((f.h, f.sy), (360, 1.5));
    assert!(f.rgb.iter().all(|&v| v == 150), "2:1 mean of 200 and 100");
    let n = to_signal(&rgb, w, h, 3.0, SignalLines::Native, Average::Linear, 2.4);
    assert_eq!((n.h, n.sy), (720, 3.0));
    assert_eq!(n.rgb, rgb);
}

#[test]
fn linear_mean_of_an_edge() {
    // one white and two black rows: a third of the light, not a third of the voltage
    let w = 4;
    let mut rgb = vec![255u8; w * 3];
    rgb.extend(vec![0u8; w * 6]);
    let out = average_rows(&rgb, w, 3, 1, Average::Linear, 2.4);
    let want = ((1.0f32 / 3.0).powf(1.0 / 2.4) * 255.0 + 0.5) as u8;
    assert_eq!(out[0], want);
    assert_eq!(average_rows(&rgb, w, 3, 1, Average::Signal, 2.4)[0], 85);
}

#[test]
fn a_480_line_screen_becomes_progressive() {
    // a 512x480i screen rendered at 3x (1536x1440): 240 lines of the same picture height, progressive
    let (w, h) = (1536, 1440);
    let f = to_signal(
        &vec![128u8; w * h * 3],
        w,
        h,
        3.0,
        SignalLines::L240,
        Average::Linear,
        2.4,
    );
    assert_eq!(f.h, 240);
}
