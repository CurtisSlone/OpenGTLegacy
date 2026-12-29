use super::*;

fn h(owner: u32, stage: u8, price: u32) -> Head {
    Head { owner, stage, price }
}

#[test]
fn items_match_legacy_ids() {
    // legacy ShopItem::from_id: 3..5 clutch 1..3, 13..15 transmission, 21..25 LSD, 39..45 tires 1..7, 46..49 turbo
    assert_eq!(ITEMS[3], ("clutch", 1));
    assert_eq!(ITEMS[15], ("transmission", 3));
    assert_eq!(ITEMS[25], ("lsd", 5));
    assert_eq!(ITEMS[44], ("tires", 6));
    assert_eq!(ITEMS[45], ("tires", 7));
    assert_eq!(ITEMS[49], ("turbo", 4));
    for (i, &(k, s)) in ITEMS.iter().enumerate() {
        assert_eq!(item_of(k, s), u8::try_from(i).ok(), "{k} {s}");
        assert!(KINDS.iter().any(|(id, _)| *id == k), "{k}");
    }
    assert_eq!(part_kinds().kinds.len(), 21);
}

#[test]
fn stage_search_and_generic_fallback() {
    let t = vec![h(1, 1, 500), h(5, 1, 0x100), h(5, 2, 700), h(5, 1, 900), h(9, 1, 10)];
    // the first of stage 1 has a zero low byte: the next stage 1 record
    assert_eq!(find_stage(&t, 5, 1), Some(3));
    assert_eq!(find_stage(&t, 5, 2), Some(2));
    assert_eq!(find_stage(&t, 5, 3), None);
    assert_eq!(find_stage(&t, 4, 1), None);
    assert_eq!(find_stage(&t, 9, 1), Some(4));
    assert_eq!(find_stage(&t, 1, 1), Some(0));
    assert_eq!(find_stage(&[], 1, 1), None);
}
