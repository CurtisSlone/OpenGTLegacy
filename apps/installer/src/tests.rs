use super::*;

#[test]
fn the_gt2_folder_is_not_the_title() {
    let of = |a: &[&str]| gt2_folder(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>()).map(str::to_string);
    assert_eq!(of(&["as", "gt2", "threads", "4", "gt2", "c/gt2", "to", "x"]).as_deref(), Some("c/gt2"));
    assert_eq!((of(&["gt2", "d"]).as_deref(), of(&["as", "gt2", "report"])), (Some("d"), None));
}

#[test]
fn a_missing_file_is_said_plainly() {
    assert_eq!(
        plain("gt3", "GT3.VOL: not in this image"),
        "Gran Turismo 3's files are not in this image (GT3.VOL is missing)"
    );
    assert_eq!(
        plain("gt2", "base: crstim.arc: not in this image"),
        "Gran Turismo 2's files are not in this image (crstim.arc is missing)"
    );
    assert_eq!(plain("gt1", "cut short"), "The extraction did not work: cut short");
    let e = catch_unwind(|| panic!("index {}", 4)).unwrap_err();
    assert!(panicked(&*e).ends_with("(index 4)"));
}
