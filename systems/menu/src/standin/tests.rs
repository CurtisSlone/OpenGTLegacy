use super::*;

#[test]
fn the_stand_in_reads_every_sample_text() {
    let u = record("x", &["a".into(), "b".into()]);
    assert_eq!(u.fonts.len(), 2);
    let f = &u.fonts[0];
    for c in "Sunday Cup \u{b7} Round 2 of 3, 1,250,000 Cr. (R33) '97 13:01 L1/R1 + Add a disc!".chars() {
        assert!(f.glyph(c as u32).is_some_and(|g| g.code == c as u32), "{c:?}");
    }
    assert_eq!(hud::smooth::cap_height(f), CAP);
    assert!(f.glyphs.windows(2).all(|w| w[0].code < w[1].code));
    assert!(hud::art::rgba(&u.images[0], 0).is_some());
}
