use super::*;

#[test]
fn ids() {
    assert_eq!(
        part_id("SCUS-97328#0123abcd", "crs-(files)"),
        "gt4-disc-scus973280123abcd-crs--files"
    );
    assert_eq!(
        part_id("SCUS-97328#0123abcd", VOL_REST),
        "gt4-disc-scus973280123abcd-vol-rest"
    );
}

#[test]
fn split() {
    let f: BTreeMap<String, u64> = [("car".to_string(), SPLIT_BYTES + 1), ("wing".to_string(), 5)].into();
    assert_eq!(member_part("GT4.VOL/car/lod/ford0015", &f), "car-lod");
    assert_eq!(member_part("GT4.VOL/car/x", &f), "car-(files)");
    assert_eq!(member_part("GT4.VOL/wing/a/b", &f), "wing");
    assert_eq!(member_part("GT4L1.VOL/mpeg/main/course.ipic", &f), L1);
}

#[test]
fn rest_round_trip() {
    let r = Rest {
        len: 100,
        runs: vec![(0, 3), (50, 2)],
        bytes: vec![1, 2, 3, 4, 5],
    };
    assert_eq!(Rest::decode(&r.encode()).ok(), Some(r));
}
