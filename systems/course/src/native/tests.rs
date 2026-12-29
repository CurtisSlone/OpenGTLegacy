use super::*;
use ovol::models::records::course::ps1_class_shade;

#[test]
fn shade_classes_round_trip() {
    for c in 0..3u8 {
        assert_eq!(shade_class(ps1_class_shade(c)), c);
    }
    assert_eq!(shade_class(ps1_class_shade(3)), 2);
    assert_eq!(shade_class([200, 40]), 2);
    assert_eq!(shade_class([90, 200]), 1);
}
