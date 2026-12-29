//! GT3's course names from the disc's databases and Arcade menus (run with `--ignored`; needs the player's disc,
//! read only): `GT3_DISC` (the PAL image). Prints every course file's names; `GT3_NAMES` writes them to a
//! file.

use std::path::PathBuf;

use title_disc::image::Image;
use title_gt3::names::{self, CourseNames};
use title_gt3::vol::{Gt3Disc, Inflated};
use title_gt3::{data, parts};

fn disc_path() -> PathBuf {
    std::env::var_os("GT3_DISC")
        .map(PathBuf::from)
        .expect("set GT3_DISC to the disc image")
}

#[test]
#[ignore = "needs a GT3 disc image"]
fn course_names_from_the_disc() {
    let img = Image::open(&disc_path()).expect("disc image");
    let gt3 = Gt3Disc::open(&img).expect("GT3.VOL");
    let n = CourseNames::read(&Inflated(&gt3));
    println!("notes: {:?}", n.notes);
    let codes = parts::courses(&gt3);
    let (mut named, mut langs, mut reversed) = (0, 0, 0);
    let mut lines = Vec::new();
    let mut unnamed = Vec::new();
    for c in &codes {
        let x = n.names(c);
        let rev = names::reverse_of(c, &codes);
        named += usize::from(!x.is_empty());
        langs += x.len();
        reversed += usize::from(rev.is_some());
        if x.is_empty() {
            unnamed.push(c.clone());
        }
        lines.push(format!("{}\t{x:?}\t{rev:?}\t{:?}", data::course_id(c), n.sources(c)));
    }
    let text = lines.join("\n");
    if let Some(p) = std::env::var_os("GT3_NAMES") {
        std::fs::write(p, &text).expect("names file");
    }
    println!("{text}");
    println!(
        "{} course files: {named} named ({langs} names in all), {reversed} reverse of another; unnamed: {unnamed:?}",
        codes.len()
    );
    assert!(n.notes.is_empty(), "{:?}", n.notes);
    // the earlier port's count (its): 76 of 80, the 4 others hidden license rows
    assert!(named >= 76, "{named} named");
}
