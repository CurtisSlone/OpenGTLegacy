//! GT4's menu art built from a disc image (run with `--ignored`; needs the player's disc, read only,
//! `GT4_DISC` as in tests/disc.rs). With `MENUART_DUMP=<dir>` each piece is also written there as a PAM image
//! (`gt4-menu-<role>.pam`, RGBA) for a look.

use std::path::{Path, PathBuf};

use ovol::format::codec::{decode_blocks, encode_blocks};
use title_disc::image::Image;
use ovol::models::records::texture::{Pixels, Texture};
use ovol::models::records::ui2d::{Ui2d, is_menu_role};
use title_gt4::vol::Gt4Disc;

fn disc_path() -> PathBuf {
    std::env::var_os("GT4_DISC")
        .map(PathBuf::from)
        .expect("set GT4_DISC to the disc image")
}

/// Texel (x, y) of a palette or RGBA image, as RGBA.
fn texel(t: &Texture, x: usize, y: usize) -> [u8; 4] {
    match &t.pixels {
        Pixels::Palette {
            bits,
            indices,
            palettes,
        } => {
            let stride = (t.width as usize * usize::from(*bits)).div_ceil(8);
            let i = match bits {
                4 => (indices[y * stride + x / 2] >> ((x & 1) * 4)) & 15,
                _ => indices[y * stride + x],
            };
            palettes[0][usize::from(i)]
        }
        Pixels::Rgba8(v) => {
            let o = 4 * (y * t.width as usize + x);
            [v[o], v[o + 1], v[o + 2], v[o + 3]]
        }
        Pixels::Bc { .. } => panic!("{}: block-compressed", t.name),
    }
}

/// Each piece as a PAM (RGBA) under `dir`.
fn dump(u: &Ui2d, dir: &Path) {
    std::fs::create_dir_all(dir).expect("dump folder");
    for p in &u.pieces {
        let t = &u.images[p.image as usize];
        let mut b = format!(
            "P7\nWIDTH {}\nHEIGHT {}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n",
            p.rect.w, p.rect.h
        )
        .into_bytes();
        for y in p.rect.y..p.rect.y + p.rect.h {
            for x in p.rect.x..p.rect.x + p.rect.w {
                b.extend_from_slice(&texel(t, usize::from(x), usize::from(y)));
            }
        }
        std::fs::write(dir.join(format!("{}-{}.pam", u.id, p.name)), b).expect("write");
    }
}

#[test]
#[ignore = "needs a GT4 disc image"]
fn menu_art_from_the_disc() {
    let img = Image::open(&disc_path()).expect("disc image");
    let gt4 = Gt4Disc::open(&img).expect("GT4.VOL");
    let u = title_gt4::menuart::build(&gt4).expect("menu art");
    let back: Ui2d = decode_blocks(&encode_blocks(&u).expect("encode"), "ui2d").expect("decode and check");
    assert_eq!(back, u);
    assert_eq!(u.id, "gt4-menu");
    let names: Vec<&str> = u.pieces.iter().map(|p| p.name.as_str()).collect();
    assert!(names.iter().all(|n| is_menu_role(n)), "{names:?}");
    assert_eq!(names.len(), 18, "{names:?}");
    assert_eq!(u.images.len(), 17, "tile.machine_test and tile.mt_max share a picture");
    let size = |r: &str| {
        let p = u.piece(r).expect(r);
        (p.rect.w, p.rect.h)
    };
    for b in ["b", "a", "ib", "ia"] {
        assert_eq!(size(&format!("license.{b}")), (54, 43), "{b}");
    }
    assert_eq!(size("license.s"), (54, 80));
    for m in ["tile.mt_400", "tile.mt_1000", "tile.mt_max"] {
        assert_eq!(size(m), (120, 78), "{m}");
    }

    // the GT mark: blue and red texels inside its rectangle, nothing drawn outside it
    let m = u.piece("logo.gt").expect("logo.gt");
    let t = &u.images[m.image as usize];
    let (mut blue, mut red, mut _outside) = (0, 0, 0);
    for y in 0..t.height as usize {
        for x in 0..t.width as usize {
            let c = texel(t, x, y);
            let inside = (usize::from(m.rect.x)..usize::from(m.rect.x + m.rect.w)).contains(&x)
                && (usize::from(m.rect.y)..usize::from(m.rect.y + m.rect.h)).contains(&y);
            if c[3] == 0 {
                continue;
            }
            if !inside {
                _outside += 1;
            } else if c[2] > c[0].saturating_add(60) {
                blue += 1;
            } else if c[0] > c[2].saturating_add(60) {
                red += 1;
            }
        }
    }
    println!("logo.gt: {:?}, {blue} blue, {red} red texels", m.rect);
    assert!(blue > 1000 && red > 1000, "{blue} blue, {red} red");
    assert_eq!((t.width, t.height), (400, 240));
    // every picture has drawn texels
    for p in &u.pieces {
        let t = &u.images[p.image as usize];
        let drawn = (0..t.height as usize)
            .flat_map(|y| (0..t.width as usize).map(move |x| (x, y)))
            .filter(|&(x, y)| texel(t, x, y)[3] > 0)
            .count();
        assert!(drawn > 0, "{}: nothing drawn", p.name);
    }
    println!(
        "gt4-menu: {} images, {} pieces: {names:?}",
        u.images.len(),
        u.pieces.len()
    );
    if let Some(d) = std::env::var_os("MENUART_DUMP") {
        dump(&u, Path::new(&d));
    }
}
