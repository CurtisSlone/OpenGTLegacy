use super::*;

use ovol::models::records::ui2d::{Glyph, Kern};

fn font() -> Font {
    let g = |code, advance| Glyph {
        code,
        images: Vec::new(),
        advance,
        cell_offset: None,
    };
    Font {
        name: "f".into(),
        digit_cell: None,
        glyphs: vec![g(0x20, 10), g(0x2F, 6), g(0x41, 12), g(0x56, 11)],
        kerning: vec![Kern {
            left: 0x41,
            right: 0x56,
            adjust: -2,
        }],
        missing: None,
    }
}

#[test]
fn pens_use_the_fonts_advances_and_kerning_only() {
    let f = font();
    let (p, end) = pens(&f, "AV A", None);
    // A then V kerned (12 - 2), the space its own 10, nothing added between letters
    assert_eq!(p, vec![(0x41, 0), (0x56, 10), (0x20, 21), (0x41, 31)]);
    assert_eq!(end, 43);
    assert_eq!(end, measure(&f, "AV A", TextLayout::Proportional { spacing: 0 }));
    // one space each side of a separator: two space advances, not four
    let (_, w) = pens(&f, "A / A", None);
    assert_eq!(w, 12 + 10 + 6 + 10 + 12);
    // a narrower word space changes the spaces only
    let (p, w) = pens(&f, "AV A", Some(4));
    assert_eq!(p[3], (0x41, 25));
    assert_eq!(w, 37);
}

#[test]
fn race_times() {
    assert_eq!(race_time(Some(0)), "0:00.000");
    assert_eq!(race_time(Some(211_429)), "3:31.429");
    assert_eq!(race_time(Some(3_599_999)), "59:59.999");
    assert_eq!(race_time(Some(3_600_000)), "1:00:00.0");
    assert_eq!(race_time(None), "--:--:---");
}
