use super::*;

/// Slot 0's sets read; set 0's points inside the lap are the splits.
#[test]
fn checkpoint_set_0_is_the_splits() {
    let mut b = vec![0u8; 0xD0];
    b[..4].copy_from_slice(b"RNW4");
    b[0x14..0x18].copy_from_slice(&1000.0f32.to_le_bytes());
    b[0x38..0x3A].copy_from_slice(&2u16.to_le_bytes());
    b[0x58..0x5C].copy_from_slice(&0xA0u32.to_le_bytes());
    let put = |b: &mut Vec<u8>, o: usize, w: u32| b[o..o + 4].copy_from_slice(&w.to_le_bytes());
    put(&mut b, 0xA0, 3);
    put(&mut b, 0xA4, 0xB0);
    put(&mut b, 0xA8, 1);
    put(&mut b, 0xAC, 0xC0);
    for (k, v) in [600.0f32, 250.0, 1000.0].iter().enumerate() {
        put(&mut b, 0xB0 + 4 * k, v.to_bits());
    }
    put(&mut b, 0xC0, 500.0f32.to_bits());
    assert_eq!(checkpoint_sets(&b), Some(vec![vec![600.0, 250.0, 1000.0], vec![500.0]]));
    assert_eq!(splits(&b, 1000.0), vec![250.0, 600.0]);
    let s = sector_sets(&b).expect("sector sets");
    let got: Vec<(SectorKind, [u16; 2], Vec<f64>)> = s
        .iter()
        .map(|x| (x.kind, x.tag, x.lines.iter().map(|l| l.dist_m).collect()))
        .collect();
    assert_eq!(
        got,
        vec![
            (SectorKind::Splits, [0, 0], vec![600.0, 250.0, 1000.0]),
            (SectorKind::Logger, [1, 0], vec![500.0])
        ]
    );
    // one sub-course with one set of its own (slot 17 at 0x9C, count at 0x54)
    b.resize(0x110, 0);
    b[0x54..0x56].copy_from_slice(&1u16.to_le_bytes());
    put(&mut b, 0x9C, 0xD0);
    b[0xD8..0xDA].copy_from_slice(&1u16.to_le_bytes());
    put(&mut b, 0xE4, 0xF0);
    put(&mut b, 0xF0, 1);
    put(&mut b, 0xF4, 0x100);
    put(&mut b, 0x100, 42.5f32.to_bits());
    let s = sector_sets(&b).expect("sector sets");
    assert_eq!(s.len(), 3);
    assert_eq!(
        (s[2].kind, s[2].section, s[2].lines[0].dist_m),
        (SectorKind::Splits, Some(0), 42.5)
    );
    put(&mut b, 0xA4, 0x1000);
    assert!(sector_sets(&b).is_err());
    assert_eq!(checkpoint_sets(&b), None);
    assert!(splits(&b, 1000.0).is_empty());
}

/// Wall loops: a loop's first link is its count; the loop is closed.
#[test]
fn wall_loops_close() {
    let r = Rnw4 {
        line: vec![[0.0; 3], [1.0, 0.0, 0.0], [1.0, 0.0, 1.0], [5.0; 3]],
        links: vec![3, 0, -3, 0],
        ..Rnw4::default()
    };
    assert_eq!(
        r.wall_loops(),
        vec![vec![[0.0; 3], [1.0, 0.0, 0.0], [1.0, 0.0, 1.0], [0.0; 3]]]
    );
}
