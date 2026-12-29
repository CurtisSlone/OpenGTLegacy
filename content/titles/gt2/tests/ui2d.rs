//! GT2's 2D art built from a disc image (run with `--ignored`; needs the player's disc, read only, `GT2_DISC`
//! as in tests/disc.rs).

use std::path::PathBuf;

use ovol::format::codec::{decode_blocks, encode_blocks};
use title_disc::image::Image;
use ovol::models::records::texture::Pixels;
use ovol::models::records::ui2d::Ui2d;
use title_gt2::vol::Gt2Disc;

fn disc_path() -> PathBuf {
    std::env::var_os("GT2_DISC")
        .map(PathBuf::from)
        .expect("set GT2_DISC to the disc image")
}

#[test]
#[ignore = "needs a GT2 disc image"]
fn ui2d_from_the_disc() {
    let img = Image::open(&disc_path()).expect("disc image");
    let gt2 = Gt2Disc::open(&img).expect("GT2.VOL");
    let u = title_gt2::ui2d::build(&gt2).expect("ui2d");
    let back: Ui2d = decode_blocks(&encode_blocks(&u).expect("encode"), "ui2d").expect("decode and check");
    assert_eq!(back, u);

    assert_eq!(u.images.len(), 14);
    let sizes: Vec<(u32, u32)> = u.images.iter().map(|t| (t.width, t.height)).collect();
    assert_eq!(&sizes[..3], &[(512, 256), (512, 256), (256, 234)]);
    assert!(sizes[3..13].iter().all(|s| *s == (80, 80)));
    assert_eq!(sizes[13], (256, 247));
    for t in &u.images {
        let Pixels::Palette { bits, palettes, .. } = &t.pixels else {
            panic!("{}: not a palette image", t.name)
        };
        assert_eq!(*bits, 4, "{}", t.name);
        // texel 0x0000 transparent, alpha 0; the STP bit half alpha
        assert!(palettes.iter().flatten().all(|c| [0, 128, 255].contains(&c[3])));
    }

    let scales: Vec<u32> = u.dials.iter().map(|d| d.full_scale_rpm).collect();
    assert_eq!(scales, [6, 7, 8, 9, 10, 11, 12, 14, 16, 18].map(|k| k * 1000));

    let names: Vec<&str> = u.fonts.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "race-small",
            "race-medium",
            "race-large",
            "arc-0",
            "arc-1",
            "arc-2",
            "arc-3",
            "gtmode-menu",
            "gtmode-numeral"
        ]
    );
    let cells: Vec<Option<u16>> = u.fonts.iter().map(|f| f.digit_cell).collect();
    assert_eq!(
        cells,
        [
            Some(8),
            Some(12),
            Some(24),
            Some(12),
            Some(7),
            Some(5),
            Some(4),
            None,
            None
        ]
    );
    // glyphs drawn (main images) per font
    let drawn: Vec<usize> = u.fonts[..7]
        .iter()
        .map(|f| f.glyphs.iter().filter(|g| !g.images.is_empty()).count())
        .collect();
    println!("drawn glyphs per sprite font: {drawn:?}");
    let menu = &u.fonts[7];
    assert_eq!(menu.glyphs.len(), 266, "0x10B entries, 0x20 twice");
    assert_eq!(menu.missing, Some(0));
    assert_eq!(u.fonts[8].glyphs.len(), 24);
    // the small race font: '1' then ':' in a clock is what the HUD's times are made of
    let small = &u.fonts[0];
    assert!(small.glyph(u32::from(b'0')).is_some_and(|g| !g.images.is_empty()));
    for f in &u.fonts[..7] {
        println!("{}: {} kerning pairs", f.name, f.kerning.len());
    }

    for p in [
        "speed-digit-0",
        "mph",
        "digit-r",
        "digit-slash",
        "place-1",
        "place-6",
        "boost-face",
        "tire-wear-left",
    ] {
        assert!(u.piece(p).is_some(), "{p}");
    }
    assert_eq!(u.pieces.len(), 46);

    let m = title_gt2::ui2d::minimap(&gt2, "laguna", "gt2-laguna")
        .expect("map")
        .expect("laguna has a map");
    assert_eq!((m.images[0].width, m.images[0].height), (96, 96));
    assert!(
        title_gt2::ui2d::minimap(&gt2, "dart_test2", "gt2-dart_test2")
            .expect("no error")
            .is_none()
    );
}
