use super::*;

#[test]
fn the_views_cover_the_window_without_overlap() {
    for (w, h) in [(1920.0, 1080.0), (1367.0, 767.0)] {
        for n in 1..=4 {
            let v = rects(n, w, h);
            assert_eq!(v.len(), n);
            let area: f32 = v.iter().chain(&spare(n, w, h)).map(|r| r[2] * r[3]).sum();
            assert_eq!(area, w * h, "{n} views of {w} x {h}");
        }
    }
    assert_eq!(rects(2, 1920.0, 1080.0)[1], [0.0, 540.0, 1920.0, 540.0]);
    assert_eq!(rects(4, 1920.0, 1080.0)[3], [960.0, 540.0, 960.0, 540.0]);
}

#[test]
fn the_standings_fit_their_quarter() {
    for n in 1..=16 {
        assert!(56.0 + board_rows(540.0, n).0 * n as f32 <= 540.0 - 16.0 + 0.01, "{n} rows");
    }
    assert_eq!(board_rows(540.0, 6), (48.0, "sub"));
    assert_eq!(board_rows(540.0, 16).1, "small-label");
}
