use super::*;
use crate::physics::classic::collisions::{WallSegment, wall_test_at_m};

use ::course::fixtures::chain;

const M: i32 = 65536;

fn whole(mut c: Course) -> Course {
    c.lookup = Lookup::Whole;
    c
}

/// The whole-course walls' height band: a bridge's
/// wall stops a car on the bridge, not one on the road under it; GT2's rule never tests it.
#[test]
fn whole_course_wall_band() {
    // walls: a wall along the bridge's edge (z = 0) does not stop a car on the road under it, and stops one on
    // the bridge
    // (a fresh course: the index is built from the course as it is at its first query)
    let mut cw = whole(chain(&[(20, 20.0, 0.0, 8.0)]));
    cw.sections[20].walls.push(Wall {
        a: 0,
        b: 3,
        normal: [0, 4096],
    });
    let sweep = |h: f64| {
        let mut best = 4096;
        for (z0, z1) in [(1.0, -1.0), (-1.0, 1.0)] {
            let mut seg = [WallSegment::default(); 4];
            for f in seg.iter_mut() {
                // course units, the physics frame's z (the course z negated)
                f.from = [25 * M, (-z0 * M as f64) as i32];
                f.to = [25 * M, (-z1 * M as f64) as i32];
            }
            wall_test_at_m(&cw, 2, &mut seg, Some((h * M as f64) as i32), &mut ());
            best = best.min(seg.iter().map(|f| f.fraction).min().unwrap());
        }
        best
    };
    assert_eq!(sweep(0.5), 4096, "the road under the bridge has no wall");
    assert!(sweep(8.5) < 4096, "the bridge's wall stops a car on the bridge");
    // GT2's rule from section 2 never tests section 20's walls
    let mut g2 = cw.clone();
    g2.lookup = Lookup::Gt2;
    let mut seg = [WallSegment::default(); 4];
    for f in seg.iter_mut() {
        f.from = [25 * M, -M];
        f.to = [25 * M, M];
    }
    wall_test_at_m(&g2, 2, &mut seg, Some(8 * M), &mut ());
    assert!(seg.iter().all(|f| f.fraction == 4096));
}
