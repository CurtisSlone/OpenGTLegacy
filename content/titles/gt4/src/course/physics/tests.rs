use super::*;

/// A straight road along +z whose second cross-section has a wide run-off to the right: its middle point lies 40 m
/// off, and the planes stay square to the road.
#[test]
fn planes_are_square_to_the_cross_section() {
    let across = |z: f32, right: f32| [[5.0, 0.0, z], [(5.0 - right) / 2.0, 0.0, z], [-right, 0.0, z]];
    let r = Rnw4 {
        sections: vec![(across(50.0, 85.0), 50.0), (across(0.0, 5.0), 0.0), ([[0.0, 0.0, 100.0]; 3], 100.0)],
        ..Default::default()
    };
    let s = sections(&r);
    assert_eq!(s.iter().map(|s| s.dist_m).collect::<Vec<_>>(), [0.0, 50.0, 100.0]);
    assert_eq!(s[1].point, [-40.0, 0.0, 50.0]);
    assert_eq!([s[0].dir, s[1].dir], [[0.0, 0.0, 1.0]; 2]);
    // no width: toward the next
    assert_eq!(s[2].dir, [0.0, 0.0, -1.0]);
}
