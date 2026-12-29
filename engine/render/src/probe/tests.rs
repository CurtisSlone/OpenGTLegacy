use super::*;

#[test]
fn faces_and_directions_agree() {
    for f in 0..6 {
        for (u, v) in [(0.5, 0.5), (0.1, 0.2), (0.9, 0.7), (0.02, 0.98)] {
            let d = dir_of(f, u, v);
            let (g, a, b) = face_of(d);
            assert_eq!(g, f, "{d:?}");
            assert!((a - u).abs() < 1e-5 && (b - v).abs() < 1e-5, "{f} {u} {v}: {a} {b}");
        }
    }
    // the face camera's right is the face's +u, its up -v
    let c = face_camera(4, [0.0; 3]);
    let v = crate::math::look_at(c.eye, c.target, c.up);
    let right = [v[0][0], v[1][0], v[2][0]];
    let d = dir_of(4, 1.0, 0.5);
    assert!(dot(right, d) > 0.9, "{right:?}");
}

#[test]
fn the_coat_is_thin_head_on_and_whole_at_grazing() {
    assert!((coat_weight(1.0) - 0.15).abs() < 1e-6 && (coat_weight(0.0) - 1.2).abs() < 1e-6);
    // a gray sky only: head-on 0.75 x 0.15 x proc(0.5)
    let p = cube_processed([0.5; 3])[0];
    assert!((p - 0.28).abs() < 1e-5, "{p}");
    let a = coat_add([0.5; 3], [0.0; 3], 0.0, 1.0, COAT_STRENGTH)[0];
    assert!((a - 0.75 * 0.15 * p).abs() < 1e-5, "{a}");
    // a white sky lays no film over a panel seen head-on
    assert!(coat_add([1.0; 3], [1.0; 3], 1.0, 1.0, COAT_STRENGTH)[0] < 0.12);
    // a dark colored sky adds nothing to dark paint (under the floor)
    assert_eq!(coat_add([0.1, 0.2, 0.3], [0.0; 3], 0.0, 1.0, 1.0), [0.0; 3]);
    // the live cube read fully replaces the sky in the cube's share
    let b = coat_add([0.5; 3], [1.0, 0.8, 0.2], 1.0, 1.0, 1.0);
    assert!(b[0] > b[2] + 0.01, "{b:?}");
    assert!(cube_read(10.0) == 1.0 && cube_read(50.0) == 0.0);
}

#[test]
fn a_face_sees_what_is_in_its_frustum() {
    // +Z face (4): ahead yes, behind no, 50 degrees off its axis no unless the sphere reaches in
    assert!(face_sees(4, [0.0, 0.0, 10.0], 0.5));
    assert!(!face_sees(4, [0.0, 0.0, -10.0], 0.5));
    assert!(face_sees(4, [9.0, 0.0, 10.0], 0.5));
    assert!(!face_sees(4, [12.0, 0.0, 10.0], 0.5));
    assert!(face_sees(4, [12.0, 0.0, 10.0], 2.0));
    // every direction is seen by at least one face
    for d in [[1.0, 2.0, 3.0], [-3.0, 0.1, 0.2], [0.0, -5.0, 0.0], [0.7, 0.7, -0.7]] {
        assert!((0..6).any(|f| face_sees(f, d, 0.0)), "{d:?}");
    }
}
