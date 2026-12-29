use super::*;

/// A triangle's shade is its corners' mean on 0..255; on the point-light courses a follows b.
#[test]
fn triangle_shade_is_the_corners_mean() {
    assert_eq!(tri_shade([[0xFFFF, 0xFFFF]; 3], false), [255, 255]);
    assert_eq!(tri_shade([[0, 0xFFFF]; 3], false), [0, 255]);
    assert_eq!(tri_shade([[0xFFFF, 0], [0, 0], [0, 0xFFFF]], false), [85, 85]);
    assert_eq!(tri_shade([[7, 0], [7, 0], [7, 0]], true), [0, 0]);
}

/// One set per (type, key) in first-named order, lines as stored (not sorted, not filtered).
#[test]
fn markers_become_sector_sets() {
    let marks = [
        (0, 0xFFFF, 0.0),
        (2, 1, 300.0),
        (2, 0, 900.0),
        (2, 1, 100.0),
        (1, 0xFFFF, 1000.0),
        (2, 0, 50.0),
    ];
    let s = sector_sets(&marks);
    let got: Vec<(SectorKind, [u16; 2], Vec<f64>)> = s
        .iter()
        .map(|x| (x.kind, x.tag, x.lines.iter().map(|l| l.dist_m).collect()))
        .collect();
    assert_eq!(
        got,
        vec![
            (SectorKind::Start, [0, 0xFFFF], vec![0.0]),
            (SectorKind::Logger, [2, 1], vec![300.0, 100.0]),
            (SectorKind::Splits, [2, 0], vec![900.0, 50.0]),
            (SectorKind::Finish, [1, 0xFFFF], vec![1000.0]),
        ]
    );
    assert_eq!(s[1].lines[0].raw, 300.0f32.to_bits());
    assert!(s.iter().all(|x| x.section.is_none()));
}
