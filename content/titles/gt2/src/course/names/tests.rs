use super::*;

fn table(rows: &[(&str, u16, &str)]) -> Vec<u8> {
    let mut d = b"CRS\0".to_vec();
    d.extend_from_slice(&2u16.to_le_bytes());
    d.extend_from_slice(&(rows.len() as u16).to_le_bytes());
    let mut names = Vec::new();
    let base = 8 + 24 * rows.len();
    for (stem, flags, name) in rows {
        d.extend_from_slice(&((base + names.len()) as u32).to_le_bytes());
        d.extend_from_slice(&crs_hash(stem).to_le_bytes());
        d.extend_from_slice(&flags.to_le_bytes());
        d.extend_from_slice(&[0; 14]);
        names.extend_from_slice(name.as_bytes());
        names.push(0);
    }
    d.extend(names);
    d
}

#[test]
fn names_layout_and_reverse() {
    let t = CrsTable::parse(&table(&[
        ("laguna", 0x40, "Laguna Seca Raceway"),
        ("laguna2p", 0x48, "Laguna Seca Raceway"),
        ("lagunareverse", 0x50, "Laguna Seca Raceway"),
        ("pikes", 0x24, "Pikes Peak Hill Climb"),
        ("pikes_2p", 0x2C, "Pikes Peak Hill Climb"),
        ("pikes_rev", 0x34, "Pikes Peak Downhill"),
        ("pikes_2p_rev", 0x3C, "Pikes Peak Downhill"),
        ("s_speed", 0x00, "Super Speedway"),
        ("speed", 0x40, "Test Course"),
        ("speedreverse", 0x10, "Super Speedway"),
    ]))
    .unwrap();
    let stems: Vec<String> = [
        "laguna",
        "laguna2p",
        "lagunareverse",
        "pikes",
        "pikes_2p",
        "pikes_rev",
        "pikes_2p_rev",
        "s_speed",
        "speed",
        "speedreverse",
    ]
    .map(String::from)
    .to_vec();
    assert_eq!(
        t.names("laguna"),
        vec![(LANG.to_string(), "Laguna Seca Raceway".to_string())]
    );
    assert!(t.names("nowhere").is_empty());
    assert_eq!(t.layout("pikes"), Some(CourseLayout::PointToPoint));
    assert_eq!(t.layout("laguna"), Some(CourseLayout::Circuit));
    assert_eq!(t.reverse_of("lagunareverse", &stems).as_deref(), Some("laguna"));
    assert_eq!(t.reverse_of("pikes_rev", &stems).as_deref(), Some("pikes"));
    assert_eq!(t.reverse_of("pikes_2p_rev", &stems).as_deref(), Some("pikes_2p"));
    assert_eq!(t.reverse_of("speedreverse", &stems).as_deref(), Some("s_speed"));
    assert_eq!(t.reverse_of("laguna", &stems), None);
}

#[test]
fn refuses_other_files() {
    assert!(CrsTable::parse(b"XYZ\0\0\0\0\0").is_err());
    assert!(CrsTable::parse(b"CRS\0\x02\0\x01\0").is_err());
}
