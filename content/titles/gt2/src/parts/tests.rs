use super::*;

#[test]
fn ids() {
    assert_eq!(
        part_id("SCUS-94488#6c284791", VOL_TABLES),
        "gt2-disc-scus944886c284791-vol-tables"
    );
    assert_eq!(
        part_id("SCUS-94488#6c284791", ".text"),
        "gt2-disc-scus944886c284791-text"
    );
}
