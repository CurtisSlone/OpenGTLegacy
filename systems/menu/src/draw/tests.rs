use super::*;
use ovol::models::records::ui2d::{Glyph, Kern};

#[test]
fn view_letterboxes_and_inverts() {
    let v = View::fit([1920.0, 1080.0], 1280, 1024);
    assert!((v.scale - 1280.0 / 1920.0).abs() < 1e-6);
    assert_eq!(v.origin[0], 0.0);
    assert!((v.origin[1] - (1024.0 - 720.0) / 2.0).abs() < 1e-3);
    let (x, y) = v.to_design(640.0, 512.0);
    assert!((x - 960.0).abs() < 1e-3 && (y - 540.0).abs() < 1e-3);
    let w = View::fit([1920.0, 1080.0], 3840, 1080);
    assert_eq!(w.scale, 1.0);
    assert_eq!(w.origin, [960.0, 0.0]);
}

#[test]
fn the_tubes_darker_boxes() {
    let row = [100.0, 200.0, 800.0, 50.0];
    let (lit, red) = ([AMBER, [225, 49, 30], AMBER, [225, 49, 30]], [[225, 49, 30]; 4]);
    assert!(lit_box(row, &lit, None) && lit_box(row, &[AMBER; 4], None));
    // a line, a bar, what shines through and another color stay as they are
    assert!(!lit_box([0.0, 120.0, 1920.0, 2.0], &[AMBER; 4], None) && !lit_box([0.0, 0.0, 8.0, 50.0], &[AMBER; 4], None));
    assert!(!lit_box(row, &lit, Some(0.5)) && !lit_box(row, &red, None));
    let mut d = Dim(vec![row]);
    assert!(d.has([100.0, 250.0]) && d.has([500.0, 225.0]) && !d.has([500.0, 260.0]));
    d.cover([110.0, 205.0, 50.0, 10.0]);
    assert!(d.has([500.0, 225.0]), "a mark on the row leaves it");
    d.cover([90.0, 100.0, 900.0, 400.0]);
    assert!(!d.has([500.0, 225.0]), "a box over it is the new ground");
}

#[test]
fn tint_keeps_lightness_order() {
    let mut img = Image {
        width: 2,
        height: 1,
        rgba: vec![10, 10, 10, 255, 240, 200, 40, 255],
    };
    tint(&mut img, [225, 49, 30], 0.55, 0.34);
    assert!(img.rgba[4] > img.rgba[0]);
    assert_eq!(img.rgba[3], 255);
    assert!(img.rgba[4] >= img.rgba[5], "toward red");
}

#[test]
fn color_blend_keeps_the_base_lightness() {
    let c = color_blend([0.4, 0.4, 0.4], [0.88, 0.19, 0.12]);
    let l = 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2];
    assert!((l - 0.4).abs() < 0.01, "{c:?}");
    assert!(c[0] > c[1] && c[1] > c[2] - 0.05);
}

#[test]
fn pixel_art_shapes() {
    // a black-to-white gradient over 16 art pixels: stepped (multiples of 12) and rising on average
    let g = dithered([[0; 3], [240; 3], [0; 3], [240; 3]], 16, 4, 200);
    assert!(g.chunks_exact(4).all(|p| p[0] % 12 == 0 && p[3] == 200));
    let col = |x: usize| (0..4).map(|y| u32::from(g[(y * 16 + x) * 4])).sum::<u32>();
    assert!(col(0) < col(8) && col(8) < col(15), "{} {} {}", col(0), col(8), col(15));
    // a 6-pixel dot: filled center, clear corner
    let c = circle(6, 0.0, [1, 2, 3], Some([1, 2, 3]));
    assert_eq!(c[3], 0);
    assert_eq!(&c[(3 * 6 + 3) * 4..][..4], &[1, 2, 3, 255]);
    // a slash: inside along its middle, not at the far corners
    let q = quad_fill([[6.0, 0.0], [10.0, 0.0], [4.0, 20.0], [0.0, 20.0]], 10, 20, [9, 9, 9]);
    assert_eq!(q[(10 * 10 + 5) * 4 + 3], 255);
    assert_eq!(q[3], 0);
}

#[test]
fn the_background_covers_the_height_and_the_travel() {
    let l = Layout::from_json(include_str!("../../../../assets/menu/gt-menu-v2.json")).unwrap();
    let k = background_scale(&l, 2344, 967);
    let travel = l.strip.rest(l.pages.len() - 1) * l.background.rate;
    assert!(967.0 * k >= 1080.0 - 0.01);
    assert!(2344.0 * k >= 1920.0 + travel - 0.01);
}

#[test]
fn shrink_averages_boxes() {
    let img = Image {
        width: 4,
        height: 2,
        rgba: [[0, 0, 0, 255], [255, 255, 255, 255]].repeat(4).concat(),
    };
    let s = shrink(&img, 2, 1);
    assert_eq!((s.width, s.height), (2, 1));
    assert!((120..=135).contains(&s.rgba[0]), "{:?}", s.rgba);
    assert_eq!(shrink(&img, 8, 8).width, 4);
}

fn font(glyphs: &[(u32, i32)], kern: &[(u32, u32, i32)]) -> Font {
    Font {
        name: "f".into(),
        digit_cell: None,
        glyphs: glyphs
            .iter()
            .map(|&(code, advance)| Glyph {
                code,
                images: Vec::new(),
                advance,
                cell_offset: None,
            })
            .collect(),
        kerning: kern
            .iter()
            .map(|&(left, right, adjust)| Kern { left, right, adjust })
            .collect(),
        missing: Some(0),
    }
}

#[test]
fn a_dim_glyph_is_brightened_and_its_neighbors_kept() {
    let mut img = Image { width: 3, height: 1, rgba: vec![50, 50, 50, 255, 10, 10, 10, 255, 80, 80, 80, 255] };
    brighten(&mut img, [0, 0, 2, 1]);
    assert_eq!(img.rgba, [255, 255, 255, 255, 51, 51, 51, 255, 80, 80, 80, 255]);
    let bright = vec![200, 200, 200, 255];
    let mut img = Image { width: 1, height: 1, rgba: bright.clone() };
    brighten(&mut img, [0, 0, 1, 1]);
    assert_eq!(img.rgba, bright);
}

/// The spacing bug: text is set with the font's own advances scaled to the cap height and
/// nothing added; a separator is one space each side; a character the main font lacks comes from the fallback.
#[test]
fn spacing_is_the_fonts_own_scaled() {
    // like GT2's menu font: a box for missing codes, space 10, letters 10..12, no middle dot
    let menu = font(&[(0, 12), (0x20, 10), (0x2F, 6), (0x42, 12), (0x61, 10)], &[]);
    let race = font(&[(0x20, 14), (0x61, 14), (0xB7, 8)], &[(0x61, 0x61, -1)]);
    let k = 1.1;
    let set = |font, k, space| Setting { font, k, space };
    let (p, w) = pens(set(&menu, k, None), None, "Ba a");
    let want = [0.0, 12.0, 22.0, 32.0].map(|v: f32| v * k);
    for (pen, x) in p.iter().zip(want) {
        assert!((pen.x - x).abs() < 1e-4, "{p:?}");
    }
    assert!((w - 42.0 * k).abs() < 1e-4);
    // "a / a": two space advances around the slash, no tracking anywhere
    let (_, w) = pens(set(&menu, 1.0, None), None, "a / a");
    assert_eq!(w, 10.0 + 10.0 + 6.0 + 10.0 + 10.0);
    // a middle dot from the fallback, at the fallback's own scale; the rest in the menu font
    let wide = pens(set(&menu, 1.0, None), Some(set(&race, 0.5, None)), "a \u{30fb} a\u{ff65}");
    assert_eq!(wide, pens(set(&menu, 1.0, None), Some(set(&race, 0.5, None)), "a \u{b7} a\u{b7}"), "the Japanese dots");
    let (p, w) = pens(set(&menu, 1.0, None), Some(set(&race, 0.5, None)), "a \u{b7} a");
    assert_eq!(
        p.iter().map(|q| q.fallback).collect::<Vec<_>>(),
        [false, false, true, false, false]
    );
    assert_eq!(p[2].x, 20.0);
    assert_eq!(p[3].x, 24.0);
    assert_eq!(w, 10.0 + 10.0 + 4.0 + 10.0 + 10.0);
    // kerning within a run is kept
    let (p, _) = pens(set(&race, 1.0, None), None, "aa");
    assert_eq!(p[1].x, 13.0);
    // the layout's word space replaces the font's space advance only
    let (_, w) = pens(set(&menu, 1.0, Some(5)), None, "a / a");
    assert_eq!(w, 10.0 + 5.0 + 6.0 + 5.0 + 10.0);
}
