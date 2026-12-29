//! GT3's insert facts (`assets/insert/gt3.yaml`, in the `game` volume): only GT3's fields, a layout for all 80
//! course files (43 circuit, 37 point-to-point license sections); its car makers are makers. Reads no disc.

use ovol::insert::Field;
use title_gt3::install::INSERT_FIELDS;

#[test]
fn the_facts_give_every_course_a_layout() {
    let decided = assets::repository_decided().expect("the game volume");
    let ins = decided.inserts("gt3").expect("GT3's facts");
    ins.only(&INSERT_FIELDS).expect("GT3 fields only");
    let mut circuit = 0;
    let mut p2p = 0;
    for e in ins.entries.iter().filter(|e| e.field == Field::Layout) {
        assert!(e.id.starts_with("gt3-"), "{}", ins.mark(e));
        match e.value.as_str() {
            "circuit" => circuit += 1,
            "point-to-point" => {
                p2p += 1;
                assert!(e.id.starts_with("gt3-l-"), "{}: only license sections run point to point", ins.mark(e));
            }
            v => panic!("{}: {v}", ins.mark(e)),
        }
    }
    assert_eq!((circuit, p2p), (43, 37));
}

#[test]
fn the_facts_name_known_makers_on_cars() {
    let decided = assets::repository_decided().expect("the game volume");
    let ins = decided.inserts("gt3").expect("GT3's facts");
    for e in ins.entries.iter().filter(|e| e.field == Field::Maker) {
        assert!(!e.id.starts_with("gt3-l-"), "{}: a maker on a course", ins.mark(e));
        assert!(decided.makers.makers.iter().any(|x| x.id == e.value), "{}: no maker {}", ins.mark(e), e.value);
    }
}
