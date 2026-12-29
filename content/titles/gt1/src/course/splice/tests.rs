use ovol::models::records::mesh::DrawRange;
use ovol::models::records::model::{Instance, Placement};

use super::*;

/// The recipe's numbers agree with each other, and each sign stands in a section the course keeps.
#[test]
fn the_citys_recipe_holds_together() {
    let ([c, s], raw) = CITY.turn;
    assert!((c * c + s * s - 1.0).abs() < 1e-12);
    let turn = s.atan2(c) / std::f64::consts::TAU * 4096.0;
    assert!((turn - f64::from(raw)).abs() < 0.5, "{turn} against {raw}");
    assert_eq!(CITY.pieces.each_ref().map(|p| p.source), [0, 1]);
    for (source, section, [low, high]) in CITY.signs {
        // (the first piece runs over its course's lap line: from 123 to the last, and on from 0 to 113)
        let [first, last] = CITY.pieces[*source].sections;
        assert!(first > last && (*section >= first || *section <= last), "section {section}");
        assert!((0..3).all(|k| low[k] < high[k]));
    }
}

/// Only the faces wholly named go; the ranges close up and an emptied one disappears.
#[test]
fn a_signs_faces_are_left_out() {
    let at = |x: f32| [[x, 0.0, 0.0], [x, 1.0, 0.0], [x, 0.0, 1.0]];
    let mut m = Mesh {
        name: "m".into(),
        positions: Positions::F32([at(0.0), at(5.0), at(9.0)].concat()),
        normals: None,
        uvs: None,
        colors: None,
        extra: Vec::new(),
        indices: Indices::U16((0..9).collect()),
        ranges: vec![
            DrawRange { first: 0, count: 3, material: 4, band: 0 },
            DrawRange { first: 3, count: 3, material: 5, band: 0 },
            DrawRange { first: 6, count: 3, material: 6, band: 0 },
        ],
    };
    let i = Instance {
        name: String::new(),
        mesh: 0,
        origin: [100.0, 0.0, 0.0],
        linear: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        variant: 0,
        tint: [1.0; 4],
        flags: 0,
        layer: 0,
        placement: Placement::World,
        lod: None,
        extras: String::new(),
    };
    let sign = |t: [[f64; 3]; 3]| t.iter().all(|q| (104.0..106.0).contains(&q[0]));
    assert_eq!(clear(&mut m, &i, sign), 1);
    assert_eq!(list(&m), [0, 1, 2, 6, 7, 8]);
    assert_eq!(m.ranges.iter().map(|r| (r.first, r.count, r.material)).collect::<Vec<_>>(), [(0, 3, 4), (3, 3, 6)]);
    assert_eq!(clear(&mut m, &i, sign), 0);
}
