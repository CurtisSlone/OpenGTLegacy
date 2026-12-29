use super::*;

#[test]
fn four_bit_palette_texels_low_nibble_first() {
    let t = Texture {
        name: "t".into(),
        width: 2,
        height: 1,
        mips: false,
        pixels: Pixels::Palette {
            bits: 4,
            indices: vec![0x10],
            palettes: vec![vec![[1, 2, 3, 4], [5, 6, 7, 8]]],
        },
    };
    let img = decode(&t, 0, &mut Report::default()).unwrap();
    assert_eq!(img.rgba, vec![1, 2, 3, 4, 5, 6, 7, 8]);
}
