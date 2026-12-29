use super::*;

#[test]
fn makers_in_names() {
    let m = MakerNames::of(&assets::repository_decided().unwrap());
    assert_eq!(m.in_name("Mazda RX-7 GT-Turbo '83"), Some("mazda"));
    assert_eq!(m.in_name("Mazdaspeed Demio A-spec"), None);
    assert_eq!(m.in_name("ACURA INTEGRA GS"), Some("acura"));
    assert_eq!(m.in_name("Rover Mini 1275S Mark I"), Some("mg-rover"));
    assert_eq!(m.in_name("Alfa Romeo 156 2.5 V6"), Some("alfa-romeo"));
    assert_eq!(m.in_name("Skyline GT-R(R34) '99"), None);
    assert_eq!(m.in_name("Mgx"), None);
    assert_eq!((m.of_byte(0), m.of_byte(1)), (Some("acura"), Some("alfa-romeo")));
    assert_eq!((m.of_byte(12), m.of_byte(38)), (None, Some("volkswagen")));
    assert_eq!((m.by_byte.len(), m.of_byte(39)), (36, None));
}

#[test]
fn wsdb_strings() {
    let mut d = Vec::new();
    d.extend(0u32.to_le_bytes());
    d.extend(b"WSDB");
    d.extend(2u16.to_le_bytes());
    for s in ["Ab", ""] {
        d.extend((s.len() as i16).to_le_bytes());
        for c in s.encode_utf16() {
            d.extend(c.to_le_bytes());
        }
        d.extend(0u16.to_le_bytes());
    }
    assert_eq!(wsdb(&d).unwrap(), ["Ab", ""]);
    assert!(wsdb(&d[..12]).is_err());
}

#[test]
fn carinfo_entries() {
    // one car, 2 colors: 2 swatches, 2 codes, length byte, "\x7fAb\0"
    let mut d = Vec::new();
    d.extend(b"CAR\0");
    d.extend(1u16.to_le_bytes());
    d.extend(0u16.to_le_bytes());
    d.extend(7u32.to_le_bytes());
    d.extend((16u32 | 1 << 18 | 2 << 23).to_le_bytes());
    d.extend([1, 0, 2, 0, b'a', b'b', 3, 0x7f, b'A', b'b', 0]);
    let m = carinfo(&d).unwrap();
    let i = &m[&7];
    assert_eq!((i.shown().as_deref(), i.race_mark(), i.region), (Some("Ab"), true, 2));
    assert_eq!((i.index, i.codes.as_str()), (0, "ab"));
    assert_eq!(i.swatches, [1, 2]);
    assert!(carinfo(&d[..20]).is_err());
}
