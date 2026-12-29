use super::*;

#[test]
fn letters_fold_and_fall_back() {
    let codes = *b"1bQ";
    assert_eq!(place_of(codes, b'b'), Some(1));
    assert_eq!(place_of(codes, b'q'), Some(2));
    assert_eq!(place_of(codes, b'B'), Some(1));
    assert_eq!(place_of(codes, b'z'), None);
    assert_eq!(
        (paint_of(codes, b'z'), paint_of(codes, b'Q'), paint_of([], b'1')),
        (0, 2, 0)
    );
}

#[test]
fn lists_from_the_files() {
    // .carinfoa: one car, 2 colors: swatches 1 and 2, codes "ab", length byte, "Ab\0"
    let mut ci = Vec::new();
    ci.extend(b"CAR\0");
    ci.extend(1u16.to_le_bytes());
    ci.extend(0u16.to_le_bytes());
    ci.extend(7u32.to_le_bytes());
    ci.extend((16u32 | 1 << 18).to_le_bytes());
    ci.extend([1, 0, 2, 0, b'a', b'b', 2, b'A', b'b', 0]);
    // .carcolor: head, one block offset (10), the block: name indices 1 and 0
    let mut cc = b"CCOL00\0\0".to_vec();
    cc.extend(10u16.to_le_bytes());
    cc.extend(1u16.to_le_bytes());
    cc.extend(0u16.to_le_bytes());
    // .cclatain: two offsets (4: "", 5: "Red")
    let mut cl = Vec::new();
    cl.extend(4u16.to_le_bytes());
    cl.extend(5u16.to_le_bytes());
    cl.extend(b"\0Red\0");
    let d = DealerColors::read(&ci, &cc, &cl).unwrap();
    let list = d.of(7);
    assert_eq!(list.len(), 2);
    assert_eq!((list[0].code, list[0].swatch, list[0].name.as_str()), (b'a', 1, "Red"));
    assert_eq!((list[1].code, list[1].swatch, list[1].name.as_str()), (b'b', 2, ""));
    assert_eq!((d.paint(7, b'B'), d.paint(7, b'x'), d.paint(9, b'a')), (1, 0, 0));
    assert!(d.of(9).is_empty());
}
