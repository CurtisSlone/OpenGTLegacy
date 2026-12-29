//! GT2's insert facts (`assets/insert/gt2.yaml`, in the `game` volume): only GT2's fields, every maker they name
//! is one of the makers, and the makers' `gt2` bytes name the makers GT2's car database rows show. Reads no disc.

use ovol::insert::Field;
use title_gt2::install::INSERT_FIELDS;
use title_gt2::names::MakerNames;

#[test]
fn the_facts_name_known_makers() {
    let decided = assets::repository_decided().expect("the game volume");
    let ins = decided.inserts("gt2").expect("GT2's facts");
    ins.only(&INSERT_FIELDS).expect("GT2 fields only");
    let mut n = 0;
    for e in ins.entries.iter().filter(|e| e.field == Field::Maker) {
        assert!(e.id.starts_with("gt2-"), "{}", ins.mark(e));
        assert!(decided.makers.makers.iter().any(|x| x.id == e.value), "{}: no maker {}", ins.mark(e), e.value);
        n += 1;
    }
    assert_eq!(n, 8);
}

/// The maker bytes as the car database's rows show them (bytes 12, 15 and 20: no row uses them).
#[test]
fn the_maker_bytes() {
    let m = MakerNames::of(&assets::repository_decided().expect("the game volume"));
    let named: Vec<u8> = m.by_byte.keys().copied().collect();
    let want: Vec<u8> = (0..39).filter(|b| ![12, 15, 20].contains(b)).collect();
    assert_eq!(named, want);
    assert_eq!((m.of_byte(21), m.of_byte(33)), (Some("mg-rover"), Some("toyota")));
}
