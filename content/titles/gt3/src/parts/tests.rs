use super::*;

#[test]
fn ids() {
    assert_eq!(
        part_id("SCES-50294#0123abcd", "car-files"),
        "gt3-disc-sces502940123abcd-car-files"
    );
    assert_eq!(
        part_id("SCES-50294#0123abcd", VOL_TABLES),
        "gt3-disc-sces502940123abcd-vol-tables"
    );
}

#[test]
fn menu_course_names() {
    assert_eq!(cdt_names("r_rome"), ["r_rome", "rome"]);
    assert_eq!(
        cdt_names("L_circle100_dry1"),
        ["L_circle100_dry1", "circle100_dry", "circle100"]
    );
    assert_eq!(cdt_names("L_deepforest1a"), ["L_deepforest1a", "deepforest"]);
}
