//! The wheel faces without the mark (`draw::view::unmarked_faces`), over every car file of the disc: which cars, and
//! that the cars whose face is right by its mark or by its program's own picture are left alone.
//!
//! `cargo test -p title-gt4 --release --test wheelface -- --ignored --nocapture`. `GT4_DISC`: the disc image (the
//! NTSC-U image).

use std::path::PathBuf;

use title_disc::image::Image;
use title_gt4::data;
use title_gt4::draw::view::unmarked_faces;
use title_gt4::vol::Gt4Disc;

#[test]
#[ignore = "needs the player's GT4 disc image"]
fn faces_without_the_mark() {
    let p = std::env::var_os("GT4_DISC")
        .map(PathBuf::from)
        .expect("set GT4_DISC to the disc image");
    let img = Image::open(&p).expect("the disc image");
    let gt4 = Gt4Disc::open(&img).expect("GT4.VOL");
    let (mut shaped, mut plain, mut found) = (0, 0, Vec::new());
    for c in data::car_codes(&gt4) {
        let d = gt4.contents(&format!("{}{c}", data::CAR_LOD)).expect("the car file");
        let (s, p) = unmarked_faces(&d).expect(&c);
        shaped += usize::from(s);
        plain += usize::from(p);
        if s || p {
            found.push(c);
        }
    }
    println!("{shaped} by shape, {plain} with no set, {} cars: {found:?}", found.len());
    assert_eq!((shaped, plain, found.len()), (65, 13, 77));
    let has = |c: &str| found.iter().any(|f| f == c);
    // the barrel marked; no batch marked
    assert!(["acra0001", "hond0020", "fiat0003", "alfa0008", "egle0001"].iter().all(|c| has(c)));
    assert!(["alfa0001", "niss0010", "pscl0001", "pscl0002"].iter().all(|c| has(c)));
    // no set
    assert!(["ream0001", "chev0004", "vw__0002"].iter().all(|c| has(c)));
    // the program's own face picture; the face marked
    assert!(!["mazd0020", "chap0001", "niss0061", "subr0004", "ford0015", "bmw_0011"].iter().any(|c| has(c)));
}
