use super::*;

#[test]
fn an_entry_is_in_its_archive() {
    assert_eq!((file_of("CAR.DAT#12"), file_of("SYSTEM.DAT")), ("CAR.DAT", "SYSTEM.DAT"));
}
