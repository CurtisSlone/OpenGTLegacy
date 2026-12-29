use super::*;

#[test]
fn a_gt2_part_is_named_by_its_disc() {
    assert_eq!(gt2_part_id("SCUS-94488#6c284791", "cd"), "gt2-disc-scus944886c284791-cd");
}

#[test]
fn an_empty_install_has_no_file_and_that_is_no_error() {
    let o = Ovol { root: Default::default(), volumes: Vec::new(), incomplete: Vec::new() };
    assert_eq!(gt2_place(&o, "cd", "cd/SYSTEM.CNF"), Ok(None));
    assert!(matches!(stored(&o, Part::Gt2("sound"), "sound/se01.ins"), Ok(None)));
    assert!(matches!(stored(&o, Part::Ending("-sound"), "sound/se01.ins"), Ok(None)));
}
