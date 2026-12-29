use super::*;

fn face(corners: [V3; 3], order: u64, material: u32) -> Face {
    Face {
        corners,
        order,
        material,
        base: 0,
        uv: [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
        color: [[1.0; 4]; 3],
    }
}

const GROUND: [V3; 3] = [[0.0, 0.0, 0.0], [0.0, 0.0, 4.0], [4.0, 0.0, 0.0]];
const DECAL: [V3; 3] = [[0.5, 0.001, 0.5], [0.5, 0.001, 1.5], [1.5, 0.001, 0.5]];

#[test]
fn the_later_of_two_coplanar_faces_rises_a_layer() {
    let a = assign(&[face(GROUND, 0, 0), face(DECAL, 1, 1)]);
    assert_eq!(a.rise, vec![0, 1]);
    assert_eq!(a.pairs, 1);
    // drawn in the other order: the ground shows, it rises
    let a = assign(&[face(GROUND, 2, 0), face(DECAL, 1, 1)]);
    assert_eq!(a.rise, vec![1, 0]);
    // a stack of three: 0, 1, 2
    let top: [V3; 3] = [[0.6, 0.0, 0.6], [0.6, 0.0, 1.0], [1.0, 0.0, 0.6]];
    let a = assign(&[face(GROUND, 0, 0), face(DECAL, 1, 1), face(top, 2, 2)]);
    assert_eq!(a.rise, vec![0, 1, 2]);
}

#[test]
fn faces_apart_tilted_touching_or_facing_away_stay() {
    // 1 cm above: apart
    let up = DECAL.map(|p| [p[0], 0.01, p[2]]);
    assert_eq!(assign(&[face(GROUND, 0, 0), face(up, 1, 1)]).rise, vec![0, 0]);
    // tilted 10 degrees
    let t = 10f64.to_radians().tan();
    let tilt = DECAL.map(|p| [p[0], (p[0] - 0.5) * t, p[2]]);
    assert_eq!(assign(&[face(GROUND, 0, 0), face(tilt, 1, 1)]).rise, vec![0, 0]);
    // sharing an edge only
    let next: [V3; 3] = [[0.0, 0.0, 4.0], [4.0, 0.0, 4.0], [4.0, 0.0, 0.0]];
    assert_eq!(assign(&[face(GROUND, 0, 0), face(next, 1, 1)]).rise, vec![0, 0]);
    // the other side of the board
    let back = [DECAL[0], DECAL[2], DECAL[1]];
    assert_eq!(assign(&[face(GROUND, 0, 0), face(back, 1, 1)]).rise, vec![0, 0]);
    // the same material and picture
    let mut d = face(DECAL, 1, 0);
    d.uv = DECAL.map(|p| [(p[2] / 4.0) as f32, (p[0] / 4.0) as f32]);
    let mut g = face(GROUND, 0, 0);
    g.uv = GROUND.map(|p| [(p[2] / 4.0) as f32, (p[0] / 4.0) as f32]);
    let a = assign(&[g, d]);
    assert_eq!((a.rise, a.same_look), (vec![0, 0], 1));
    // broken corners and slivers take no part
    let nan = [[f64::NAN; 3], [0.0; 3], [1.0, 0.0, 0.0]];
    let flat = [[0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]];
    assert_eq!(
        assign(&[face(GROUND, 0, 0), face(nan, 1, 1), face(flat, 2, 2)]).rise,
        vec![0, 0, 0]
    );
}

#[test]
fn a_rise_is_capped_and_never_under_its_material() {
    let mut faces = Vec::new();
    for k in 0..20u64 {
        let s = 0.1 * k as f64;
        faces.push(face([[s, 0.0, s], [s, 0.0, 4.0], [4.0, 0.0, s]], k, k as u32));
    }
    let a = assign(&faces);
    assert_eq!(*a.rise.iter().max().unwrap(), MAX_RISE);
    assert!(a.capped > 0);
    // a material already a layer under: the later face rises from it to over the earlier one
    let mut d = face(DECAL, 1, 1);
    d.base = -1;
    assert_eq!(assign(&[face(GROUND, 0, 0), d]).rise, vec![0, 2]);
}

#[test]
fn split_groups_a_part_by_rise() {
    let mut idx: Vec<u32> = (0..12).collect();
    let parts = split(&[(0, 9), (9, 3)], &mut idx, &[1, 0, 1, 0]).unwrap();
    assert_eq!(
        parts,
        vec![
            SplitPart {
                first: 0,
                count: 3,
                from: 0,
                layer: 0
            },
            SplitPart {
                first: 3,
                count: 6,
                from: 0,
                layer: 1
            },
            SplitPart {
                first: 9,
                count: 3,
                from: 1,
                layer: 0
            },
        ]
    );
    assert_eq!(idx, vec![3, 4, 5, 0, 1, 2, 6, 7, 8, 9, 10, 11]);
    assert!(split(&[(0, 9)], &mut idx, &[0; 3]).is_err());
    assert!(split(&[(0, 13)], &mut idx, &[0; 4]).is_err());
    assert!(split(&[(1, 3)], &mut idx, &[0; 4]).is_err());
}

#[test]
fn cell_draw_facts_match_their_meshes_or_are_an_error() {
    use ovol::format::codec::{decode_blocks, encode_blocks};
    use ovol::models::records::course::{Cell, CellDrawFacts};
    let f = CellDrawFacts {
        meshes: vec![Vec::new(), vec![0, 2, 1]],
    };
    assert_eq!(f.layers(0, 4), Ok(None));
    assert_eq!(f.layers(1, 3), Ok(Some(&[0i8, 2, 1][..])));
    assert_eq!(f.layers(7, 3), Ok(None));
    assert!(f.layers(1, 2).is_err());
    // the field round-trips, and None stays None
    let cell = Cell {
        index: 3,
        meshes: Vec::new(),
        instances: Vec::new(),
        draw: Some(f),
    };
    let b = encode_blocks(&cell).unwrap();
    assert_eq!(decode_blocks::<Cell>(&b, "cell").unwrap(), cell);
    let old = Cell { draw: None, ..cell };
    assert_eq!(
        decode_blocks::<Cell>(&encode_blocks(&old).unwrap(), "cell")
            .unwrap()
            .draw,
        None
    );
}
