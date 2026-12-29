//! GT1's menu art built from a disc image (run with `--ignored`; needs the player's disc, read only,
//! `GT1_IMAGE` as in disc.rs). With `MENUART_DUMP=<dir>` each piece is also written there as a PAM image
//! (`gt1-menu-<role>.pam`, RGBA) for a look.

use std::path::{Path, PathBuf};

use ovol::format::codec::{decode_blocks, encode_blocks};
use title_disc::image::Image;
use ovol::models::records::texture::Pixels;
use ovol::models::records::ui2d::{Ui2d, is_menu_role};
use title_gt1::disc::Gt1Disc;

fn disc_path() -> PathBuf {
    std::env::var_os("GT1_IMAGE")
        .map(PathBuf::from)
        .expect("set GT1_IMAGE to the disc image")
}

/// Each piece as a PAM (RGBA) under `dir`.
fn dump(u: &Ui2d, dir: &Path) {
    std::fs::create_dir_all(dir).expect("dump folder");
    for p in &u.pieces {
        let t = &u.images[p.image as usize];
        let Pixels::Palette {
            bits,
            indices,
            palettes,
        } = &t.pixels
        else {
            panic!("{}: not a palette image", t.name)
        };
        let stride = (t.width as usize * usize::from(*bits)).div_ceil(8);
        let pal = &palettes[usize::from(p.palette)];
        let mut px = Vec::new();
        for y in p.rect.y..p.rect.y + p.rect.h {
            for x in p.rect.x..p.rect.x + p.rect.w {
                let (x, y) = (usize::from(x), usize::from(y));
                let i = match bits {
                    4 => (indices[y * stride + x / 2] >> ((x & 1) * 4)) & 15,
                    _ => indices[y * stride + x],
                };
                px.extend_from_slice(&pal[usize::from(i)]);
            }
        }
        let head = format!(
            "P7\nWIDTH {}\nHEIGHT {}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n",
            p.rect.w, p.rect.h
        );
        let mut b = head.into_bytes();
        b.extend_from_slice(&px);
        std::fs::write(dir.join(format!("{}-{}.pam", u.id, p.name)), b).expect("write");
    }
}

#[test]
#[ignore = "needs a GT1 disc image"]
fn menu_art_from_the_disc() {
    let img = Image::open(&disc_path()).expect("disc image");
    let gt1 = Gt1Disc::open(&img).expect("GT1");
    let u = title_gt1::menuart::build(&gt1).expect("menu art");
    let back: Ui2d = decode_blocks(&encode_blocks(&u).expect("encode"), "ui2d").expect("decode and check");
    assert_eq!(back, u);
    assert_eq!(u.id, "gt1-menu");
    let names: Vec<&str> = u.pieces.iter().map(|p| p.name.as_str()).collect();
    assert!(names.iter().all(|n| is_menu_role(n)), "{names:?}");
    assert_eq!(names.len(), 13, "{names:?}");
    for b in ["license.b", "license.a", "license.ia"] {
        let p = u.piece(b).expect(b);
        assert_eq!((p.rect.w, p.rect.h), (48, 32), "{b}");
    }
    // the slides: 4-bit 640 x 480, one opaque palette
    let slides: Vec<_> = u.images.iter().filter(|t| t.width == 640).collect();
    assert_eq!(slides.len(), 8);
    assert_eq!(u.images.len(), 11);
    for t in slides {
        assert_eq!(t.height, 480);
        let Pixels::Palette { bits, palettes, .. } = &t.pixels else {
            panic!("{}: not a palette image", t.name)
        };
        assert_eq!((*bits, palettes.len()), (4, 1));
        assert!(palettes[0].iter().all(|c| c[3] == 255));
    }
    println!(
        "gt1-menu: {} images, {} pieces: {names:?}",
        u.images.len(),
        u.pieces.len()
    );
    if let Some(d) = std::env::var_os("MENUART_DUMP") {
        dump(&u, Path::new(&d));
    }
}
