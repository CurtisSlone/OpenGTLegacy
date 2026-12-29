//! GT2's course names, layout and reverse from the disc's `.crsinfo` (run with `--ignored`; needs the player's disc,
//! read only): `GT2_DISC` (the US Simulation v1.0 image). Prints every course's
//! line; `GT2_NAMES` writes them to a file.

use std::path::PathBuf;

use title_disc::image::Image;
use ovol::models::records::catalog::CourseLayout;
use title_gt2::course::{self, names::CrsTable};
use title_gt2::vol::Gt2Disc;

fn disc_path() -> PathBuf {
    std::env::var_os("GT2_DISC")
        .map(PathBuf::from)
        .expect("set GT2_DISC to the disc image")
}

#[test]
#[ignore = "needs a GT2 disc image"]
fn every_course_is_named() {
    let img = Image::open(&disc_path()).expect("disc image");
    let gt2 = Gt2Disc::open(&img).expect("GT2.VOL");
    let t = CrsTable::read(&gt2).expect(".crsinfo");
    let stems = course::stems(&gt2);
    let (mut named, mut reversed, mut p2p) = (0, 0, 0);
    let mut lines = Vec::new();
    for s in &stems {
        let n = t.names(s);
        let layout = t.layout(s);
        let rev = t.reverse_of(s, &stems);
        named += usize::from(!n.is_empty());
        reversed += usize::from(rev.is_some());
        p2p += usize::from(layout == Some(CourseLayout::PointToPoint));
        let row = t.row(s).expect("a row");
        if row.flags & course::names::REVERSE != 0 && rev.is_none() {
            panic!("{s}: a reverse row with no forward course");
        }
        lines.push(format!(
            "{}\t{:#06x}\t{:?}\t{layout:?}\t{rev:?}",
            course::id(s),
            row.flags,
            n
        ));
    }
    let text = lines.join("\n");
    if let Some(p) = std::env::var_os("GT2_NAMES") {
        std::fs::write(p, &text).expect("names file");
    }
    println!("{text}");
    println!(
        "{} courses: {named} named, {reversed} reverse of another, {p2p} point to point",
        stems.len()
    );
    assert_eq!(named, stems.len(), "every course named");
    assert_eq!((reversed, p2p), (27, 4), "reverse rows and point-to-point rows");
}
