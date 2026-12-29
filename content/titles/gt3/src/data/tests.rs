use super::*;

#[test]
fn ids() {
    assert_eq!(course_id("L_akasaka1"), "gt3-l-akasaka1");
    assert_eq!(course_id("route5_dry"), "gt3-route5-dry");
    assert_eq!(car_id("AM0006"), "gt3-am0006");
    // a short name is its bytes packed 7 bits each under the byte sum
    let packed = b"ab".iter().fold(0u64, |v, c| v << 7 | u64::from(*c)) | (0x61 + 0x62) << 14;
    assert_eq!(label_id("ab"), packed);
}

#[test]
fn maker_ids() {
    assert_eq!(maker_id("Alfa Romeo").as_deref(), Some("alfa-romeo"));
    assert_eq!(maker_id("Citro\u{eb}n").as_deref(), Some("citroen"));
    assert_eq!(maker_id("Mine's").as_deref(), Some("mines"));
    assert_eq!(maker_id("Tommy kaira").as_deref(), Some("tommykaira"));
    assert_eq!(maker_id("Mercedes-Benz").as_deref(), Some("mercedes-benz"));
    assert_eq!(maker_id("HONDA").as_deref(), Some("honda"));
    assert_eq!(maker_id("-"), None);
}

#[test]
fn text_decoding() {
    assert_eq!(rows::text(b"Citro\x81\xebn").as_deref(), Some("Citro\u{eb}n"));
    assert_eq!(rows::text(b"V\xa1\xa6spec").as_deref(), Some("V\u{30fb}spec"));
    assert_eq!(rows::text(b"\xa5\xbe"), None);
}
