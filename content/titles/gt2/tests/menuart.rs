//! GT2's menu art built from a disc image (run with `--ignored`; needs the player's disc, read only,
//! `GT2_DISC` as in tests/disc.rs). With `MENUART_DUMP=<dir>` each piece is also written there as a PAM image
//! (`gt2-menu-<role>.pam`, RGBA) for a look.

use std::path::{Path, PathBuf};

use ovol::format::codec::{decode_blocks, encode_blocks};
use title_disc::image::Image;
use ovol::models::records::texture::Pixels;
use ovol::models::records::ui2d::{Ui2d, is_menu_role};
use title_gt2::vol::Gt2Disc;

fn disc_path() -> PathBuf {
    std::env::var_os("GT2_DISC")
        .map(PathBuf::from)
        .expect("set GT2_DISC to the disc image")
}

/// Each piece as a PAM (RGBA) under `dir`.
fn dump(u: &Ui2d, dir: &Path) {
    std::fs::create_dir_all(dir).expect("dump folder");
    for p in &u.pieces {
        let t = &u.images[p.image as usize];
        let v: Vec<u8> = match &t.pixels {
            Pixels::Rgba8(v) => v.clone(),
            // 4-bit, low nibble first, rows of ceil(width / 2) bytes
            Pixels::Palette {
                bits: 4,
                indices,
                palettes,
            } => {
                let row = (t.width as usize).div_ceil(2);
                let pal = &palettes[usize::from(p.palette)];
                (0..t.height as usize)
                    .flat_map(|y| (0..t.width as usize).map(move |x| (y, x)))
                    .flat_map(|(y, x)| {
                        let b = indices[y * row + x / 2];
                        pal[usize::from(if x % 2 == 0 { b & 15 } else { b >> 4 })]
                    })
                    .collect()
            }
            _ => panic!("{}: not RGBA or 4-bit", t.name),
        };
        let mut px = Vec::new();
        for y in p.rect.y..p.rect.y + p.rect.h {
            let o = 4 * (usize::from(y) * t.width as usize + usize::from(p.rect.x));
            px.extend_from_slice(&v[o..o + 4 * usize::from(p.rect.w)]);
        }
        let mut b = format!(
            "P7\nWIDTH {}\nHEIGHT {}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n",
            p.rect.w, p.rect.h
        )
        .into_bytes();
        b.extend_from_slice(&px);
        std::fs::write(dir.join(format!("{}-{}.pam", u.id, p.name)), b).expect("write");
    }
}

#[test]
#[ignore = "needs a GT2 disc image"]
fn menu_art_from_the_disc() {
    let img = Image::open(&disc_path()).expect("disc image");
    let gt2 = Gt2Disc::open(&img).expect("GT2.VOL");
    let decided = assets::repository_decided().expect("the game volume");
    let u = title_gt2::menuart::build(&gt2, &decided).expect("menu art");
    let back: Ui2d = decode_blocks(&encode_blocks(&u).expect("encode"), "ui2d").expect("decode and check");
    assert_eq!(back, u);
    assert_eq!(u.id, "gt2-menu");
    let names: Vec<&str> = u.pieces.iter().map(|p| p.name.as_str()).collect();
    assert!(names.iter().all(|n| is_menu_role(n)), "{names:?}");
    let fixed = names
        .iter()
        .filter(|n| !n.contains('.') || n.starts_with("license.") || n.starts_with("tile."));
    assert_eq!(fixed.count(), 13, "{names:?}");
    // the Arcade art: 18 panels, the makers with a logo and a maker id (35), 5 badges, a name logo for each of the
    // Arcade lists' 60 cars, a map for each of the 78 maps
    let family = |f: &str| names.iter().filter(|n| n.starts_with(f)).count();
    assert_eq!(
        (
            family("arcade.panel."),
            family("maker."),
            family("badge."),
            family("car."),
            family("course."),
            family("shop.")
        ),
        (18, 35, 5, 60, 78, 17),
        "{names:?}"
    );
    // six pages, each 512 x 504 RGBA, texels clear or opaque, then the catalog pieces' pictures, then the Arcade
    // sheets (panels, makers), 60 name logos and 78 maps (4-bit palette images)
    assert_eq!(
        u.images.len(),
        6 + title_gt2::menuart::CATALOG_PIECES.len() + 2 + 60 + 78 + 9
    );
    // a category icon is orange to its edge: its rectangle is the whole button and no more
    for (role, _) in title_gt2::menuart::SHOP_ICONS {
        let p = u.piece(role).expect(role);
        let Pixels::Rgba8(v) = &u.images[p.image as usize].pixels else {
            panic!("{role}: not RGBA")
        };
        let y = usize::from(p.rect.y + p.rect.h / 2);
        for x in [p.rect.x + 1, p.rect.x + p.rect.w - 2] {
            let o = 4 * (y * 512 + usize::from(x));
            assert!(v[o] > 200 && v[o + 2] < 60, "{role}: {:?} at {x}, {y}", &v[o..o + 4]);
        }
    }
    for t in &u.images[..6] {
        assert_eq!((t.width, t.height), (512, 504), "{}", t.name);
        let Pixels::Rgba8(v) = &t.pixels else {
            panic!("{}: not RGBA", t.name)
        };
        assert!(v.chunks(4).all(|c| c[3] == 0 || c[3] == 255), "{}", t.name);
        assert!(
            v.chunks(4).filter(|c| c[3] == 255).count() > 512 * 300,
            "{}: mostly drawn",
            t.name
        );
    }
    // a badge is drawn everywhere (no clear texel inside it)
    let b = u.piece("license.b").expect("license.b");
    let Pixels::Rgba8(v) = &u.images[b.image as usize].pixels else {
        panic!("license page not RGBA")
    };
    for y in b.rect.y..b.rect.y + b.rect.h {
        for x in b.rect.x..b.rect.x + b.rect.w {
            assert_eq!(v[4 * (usize::from(y) * 512 + usize::from(x)) + 3], 255);
        }
    }
    println!(
        "gt2-menu: {} images, {} pieces: {names:?}",
        u.images.len(),
        u.pieces.len()
    );
    if let Some(d) = std::env::var_os("MENUART_DUMP") {
        dump(&u, Path::new(&d));
    }

    // a piece named by a picture catalog id: the whole picture as an image of its own
    let w = title_gt2::menuart::build_with(&gt2, &[("tile.events", "commonpic#23")], &decided).expect("catalog piece");
    assert_eq!(w.images.len(), 7 + 2 + 60 + 78 + 9);
    let p = w.pieces.iter().rfind(|p| p.name == "tile.events").expect("piece");
    assert_eq!(p.image, 6);
    assert_eq!((p.rect.w, p.rect.h), (512, 504));
    assert!(title_gt2::menuart::build_with(&gt2, &[("tile.events", "commonpic#99999")], &decided).is_err());
}

/// The picture catalog: every source reads, ids are unique, and each id gives a picture of its listed size.
#[test]
#[ignore = "needs a GT2 disc image"]
fn picture_catalog() {
    use title_gt2::pictures::{Clut, Pictures};
    let img = Image::open(&disc_path()).expect("disc image");
    let gt2 = Gt2Disc::open(&img).expect("GT2.VOL");
    let pics = Pictures::new(&gt2);
    let cat = pics.catalog();
    assert!(cat.problems.is_empty(), "{:?}", cat.problems);
    let mut ids: Vec<&str> = cat.entries.iter().map(|e| e.id.as_str()).collect();
    ids.sort_unstable();
    let n = ids.len();
    ids.dedup();
    assert_eq!(ids.len(), n, "ids unique");
    let count = |g: &str| cat.entries.iter().filter(|e| e.group == g).count();
    assert_eq!(count("commonpic"), 455);
    assert_eq!(count("course_map"), 78);
    assert_eq!(count("carlogo"), 2708);
    // a sample of every group decodes at its listed size
    let mut seen = std::collections::BTreeSet::new();
    for e in &cat.entries {
        if !seen.insert((e.group.clone(), e.clut.as_str())) {
            continue;
        }
        let p = pics.picture(&e.id).unwrap_or_else(|er| panic!("{}: {}", e.id, er.0));
        assert_eq!((p.width, p.height), (e.width, e.height), "{}", e.id);
        assert_eq!(p.rgba.len(), (p.width * p.height * 4) as usize);
    }
    let open = cat.entries.iter().filter(|e| e.clut == Clut::Open).count();
    println!("{} pictures, {open} with an open CLUT", cat.entries.len());
}
