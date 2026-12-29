use super::*;

#[test]
fn one_arrow_two_colorings() {
    let (w, h, px, idle, hover) = sheet();
    assert_eq!(px.len(), (w * h * 4) as usize);
    // the tip is outline, opaque; a texel outside the arrow is transparent
    assert_eq!(&px[0..4], &[0, 0, 0, 255]);
    assert_eq!(px[(10 * 4) + 3], 0);
    // the same shape, the fill light when idle and orange on hover
    let at = |x: usize, y: usize| {
        let i = (y * w as usize + x) * 4;
        [px[i], px[i + 1], px[i + 2]]
    };
    let dx = hover.rect[0] as usize;
    assert_eq!(at(1, 2), FILL);
    assert_eq!(at(dx + 1, 2), HOVER);
    assert_eq!(idle.rect[2], hover.rect[2]);
    assert_eq!(idle.hot, hover.hot);
}
