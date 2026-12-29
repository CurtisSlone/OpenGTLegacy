use super::*;
use ovol::models::records::texture::{Pixels, Texture};
use ovol::models::records::ui2d::{Glyph, GlyphImage, Rect};

/// A record with one font: 'H' a 6 x 8 white block with a black edge, at the pen, 8 texels tall; ' ' empty.
fn record() -> Ui2d {
    let (w, h) = (8usize, 10usize);
    let mut idx = vec![0u8; w * h];
    for y in 0..h {
        for x in 0..w {
            idx[y * w + x] = if (1..7).contains(&x) && (1..9).contains(&y) {
                2
            } else {
                1
            };
        }
    }
    Ui2d {
        id: "t".into(),
        images: vec![Texture {
            name: "sheet".into(),
            width: w as u32,
            height: h as u32,
            mips: false,
            pixels: Pixels::Palette {
                bits: 8,
                indices: idx,
                palettes: vec![vec![[0, 0, 0, 0], [0, 0, 0, 255], [255, 255, 255, 255]]],
            },
        }],
        fonts: vec![Font {
            name: "f".into(),
            digit_cell: None,
            glyphs: vec![
                Glyph {
                    code: 0x20,
                    images: Vec::new(),
                    advance: 4,
                    cell_offset: None,
                },
                Glyph {
                    code: 0x48,
                    images: vec![GlyphImage {
                        image: 0,
                        palette: 0,
                        rect: Rect {
                            x: 0,
                            y: 0,
                            w: 8,
                            h: 10,
                        },
                        x: -1,
                        y: -9,
                    }],
                    advance: 7,
                    cell_offset: None,
                },
            ],
            kerning: Vec::new(),
            missing: None,
        }],
        pieces: Vec::new(),
        dials: Vec::new(),
    }
}

#[test]
fn traces_the_white_ink_at_run_time_and_rasterizes_it_at_any_size() {
    let ui = record();
    let f = trace_font(&ui, &ui.fonts[0]).unwrap();
    assert!((f.cap - 8.0).abs() < 0.3, "{}", f.cap);
    assert!(f.glyphs.contains_key(&0x48) && !f.glyphs.contains_key(&0x20));
    for scale in [1.0, 2.5, 4.0] {
        let a = atlas(&f, scale, 1.0);
        let g = a.glyphs[&0x48];
        // the white block (6 x 8 texels, from pen x 0, 8 above the baseline) is the ink, not the black edge
        let ink: f32 = (0..g.rect[3])
            .flat_map(|y| (0..g.rect[2]).map(move |x| (x, y)))
            .map(|(x, y)| f32::from(a.image.rgba[(((g.rect[1] + y) * ATLAS_W + g.rect[0] + x) * 4 + 3) as usize]))
            .sum::<f32>()
            / 255.0;
        let want = (48.0 * scale * scale) as f32;
        assert!((ink - want).abs() < want * 0.12, "scale {scale}: {ink} vs {want}");
        // its box starts about at the pen and 8 x scale above the baseline
        assert!((f64::from(g.offset.0) - 0.0).abs() <= 2.0, "{:?}", g.offset);
        assert!((f64::from(g.offset.1) + 8.0 * scale).abs() <= 2.0, "{:?}", g.offset);
    }
    // opacity scales the alpha
    let a = atlas(&f, 2.0, 0.5);
    assert!(a.image.rgba.chunks_exact(4).all(|p| p[3] <= 128));
}
