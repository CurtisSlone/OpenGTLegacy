use super::*;

#[test]
fn an_id_gives_its_key() {
    assert_eq!(key_of(0x0001_0073).map(|k| k.to_string()).as_deref(), Some("bb001--s"));
    assert_eq!(key_of(0x3004_4073).map(|k| k.to_string()).as_deref(), Some("en004-5s"));
    assert_eq!(key_of(0x8008_4077).map(|k| k.to_string()).as_deref(), Some("yo008-5w"));
    assert_eq!(key_of(0), None);
    assert_eq!(key_of(0x9001_0073), None);
}

#[test]
fn the_word_holds_the_id_and_the_bodys_variant() {
    let r = DbWheel { id: 0x3004_4073, variant: 2, variant_rm: 3, ..DbWheel::default() };
    let mut t = Tune { wheel: word(&r, false), ..Tune::default() };
    assert_eq!((t.wheel, fitted(&t)), (0x3004_4273, Some(r.id)));
    t.wheel = word(&r, true);
    assert_eq!((t.wheel, fitted(&t)), (0x3004_4373, Some(r.id)));
    t.wheel = 3 << 8;
    assert_eq!(fitted(&t), None);
    assert!(refuses(CarId::from_code("gb0cn").unwrap().0) && !refuses(CarId::GENERIC.0));
}
