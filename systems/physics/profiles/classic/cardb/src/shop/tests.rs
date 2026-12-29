use super::*;

#[test]
fn the_kinds_cover_the_items_with_no_gap() {
    let mut next = 0;
    for k in &KINDS {
        assert_eq!(k.first, next, "{}", k.id);
        next += k.stages;
    }
    assert_eq!(next, ITEM_COUNT);
    for i in Item::all() {
        assert_eq!(Item::of(i.kind().id, i.stage()), Some(i));
    }
    assert_eq!(Item::new(50), None);
    assert_eq!(Item::of("turbo", 5), None);
    assert_eq!(Item::of("turbo", 0), None);
    // legacy's ids: 15 the full custom box, 25 the yaw control, 44 simulation, 45 dirt
    assert_eq!(Item::of("transmission", 3).map(Item::id), Some(15));
    assert_eq!(Item::of("lsd", 5).map(Item::id), Some(25));
    assert_eq!(Item::of("tires", 7).map(Item::id), Some(45));
    let permanent: Vec<u8> = Item::all().filter(|i| i.kind().permanent).map(Item::id).collect();
    assert_eq!(permanent, [7, 8, 9, 18, 19, 20, 32, 34]);
}

#[test]
fn the_row_search_takes_the_first_priced_row_of_the_stage() {
    let t = [(1, 1, 500), (5, 1, 0x100), (5, 2, 700), (5, 1, 900), (9, 1, 10)];
    let head = |r: &(u32, u8, u32)| Head {
        owner: r.0,
        stage: r.1,
        price: r.2,
    };
    // the first of stage 1 has a zero low price byte: the next one
    assert_eq!(find(&t, head, 5, 1), Some(3));
    assert_eq!(find(&t, head, 5, 2), Some(2));
    assert_eq!(find(&t, head, 5, 3), None);
    assert_eq!(find(&t, head, 4, 1), None);
    assert_eq!(find(&t, head, 9, 1), Some(4));
}
