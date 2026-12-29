use super::*;

#[test]
fn maker_bytes_meet_the_alphabetical_logo_table() {
    // the legacy port's check: Alfa 0, Chevrolet 4, Lotus 14, Rover 25, Nissan 20, VW 36
    for (id, logo) in [
        (1, Some(0)),
        (5, Some(4)),
        (17, Some(14)),
        (21, Some(25)),
        (23, Some(20)),
        (38, Some(36)),
        (0, None),
        (12, None),
        (15, None),
    ] {
        assert_eq!(logo_of_maker(id), logo, "maker {id}");
    }
}

#[test]
fn sprite_places_in_the_sheets() {
    // panel 6 (Class S): page 8 (x 512), u 0, v 0, CLUT (480, 255)
    let s = Sprite {
        u: 0,
        v: 0,
        clut: 0x3FDE,
        w: 256,
        h: 63,
        tpage: 8,
    };
    let r = sheet_rect(&s, 384, "t").unwrap();
    assert_eq!((r.x, r.y, r.w, r.h), (512, 0, 256, 63));
}
