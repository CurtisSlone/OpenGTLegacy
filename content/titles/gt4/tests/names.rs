//! GT4's course names from the disc's GT Mode text (run with `--ignored`; needs the player's disc, read only):
//! `GT4_DISC` (the NTSC-U image). Prints every course file's names; `GT4_NAMES` writes them to a file.

use std::path::PathBuf;

use title_disc::image::Image;
use title_gt4::course;
use title_gt4::names::{self, CourseNames};
use title_gt4::vol::Gt4Disc;

fn disc_path() -> PathBuf {
    std::env::var_os("GT4_DISC")
        .map(PathBuf::from)
        .expect("set GT4_DISC to the disc image")
}

#[test]
#[ignore = "needs a GT4 disc image"]
fn course_names_from_the_disc() {
    let img = Image::open(&disc_path()).expect("disc image");
    let gt4 = Gt4Disc::open(&img).expect("GT4.VOL");
    let n = CourseNames::read(&gt4);
    println!("notes: {:?}", n.notes);
    for (lang, p, m) in &n.regions {
        println!("{lang} {p}: {} names", m.len());
    }
    let codes = course::names(&gt4);
    let (mut named, mut reversed) = (0, 0);
    let mut lines = Vec::new();
    let mut unnamed = Vec::new();
    for c in &codes {
        let x = n.names(c);
        let rev = names::reverse_of(c, &codes);
        named += usize::from(!x.is_empty());
        reversed += usize::from(rev.is_some());
        if x.is_empty() {
            unnamed.push(c.clone());
        }
        lines.push(format!("{}\t{x:?}\t{rev:?}", course::course_id(c)));
    }
    let text = lines.join("\n");
    if let Some(p) = std::env::var_os("GT4_NAMES") {
        std::fs::write(p, &text).expect("names file");
    }
    println!("{text}");
    println!(
        "{} course files: {named} named, {reversed} reverse of another; unnamed: {unnamed:?}",
        codes.len()
    );
    // the earlier port's count (its): all 110 named
    assert_eq!(named, codes.len(), "every course named");
}
