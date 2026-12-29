use super::*;
use crate::course::{CourseSection, CourseVertex, FaceGrid, Lookup, RoadFace, Wall};

/// A straight road 12 m wide (x -6..6), 64 m long (z 0..64, node frame z = -course z), walls along both edges,
/// one section; GT2's lookup.
fn road() -> Course {
    let u = |m: f64| (m * 64.0).round() as i16;
    let vertices = vec![
        CourseVertex {
            x: u(-6.0),
            z: u(0.0),
            y: 0,
        },
        CourseVertex {
            x: u(6.0),
            z: u(0.0),
            y: 0,
        },
        CourseVertex {
            x: u(6.0),
            z: u(-64.0),
            y: 0,
        },
        CourseVertex {
            x: u(-6.0),
            z: u(-64.0),
            y: 0,
        },
    ];
    let faces = vec![RoadFace {
        v: [0, 1, 2, 3],
        quad: true,
        surface: 0,
        shade: 0,
        zone: 0,
    }];
    let s = CourseSection {
        prev: 0,
        next: 0,
        distance: 0,
        fa: 4095,
        fb: 4095,
        plane_point: [0, 0, 0],
        plane_normal: [0, 0, -4095],
        centre: [0, 0, 0],
        vertices,
        faces,
        // the cells over x -8..8 m, course z -64..0 m (1/64 m units: 256 and 1,024 a cell)
        grid: FaceGrid {
            origin: [-512, -4096],
            shift: [8, 10],
            cells: vec![vec![0]; 16],
        },
        walls: vec![
            Wall {
                a: 0,
                b: 3,
                normal: [0, 0],
            },
            Wall {
                a: 1,
                b: 2,
                normal: [0, 0],
            },
        ],
    };
    Course {
        length: 64 << 16,
        sections: vec![s],
        lookup: Lookup::Gt2,
        ..Default::default()
    }
}

fn node(x: f64, z: f64) -> AiNodeDef {
    AiNodeDef {
        kind: 0,
        x: (x * NODE) as i32,
        z: (z * NODE) as i32,
        radius: 0,
        heading: 0,
    }
}

#[test]
fn walls_measure_and_cross() {
    let c = road();
    let w = WallIndex::new(&c);
    let mut s = Vec::new();
    assert!((w.clearance([0.0, 10.0], 0.0, 10.0, &mut s) - 6.0).abs() < 0.05);
    assert!((w.clearance([5.0, 10.0], 0.0, 10.0, &mut s) - 1.0).abs() < 0.05);
    assert!(w.crosses([5.0, 10.0], [7.0, 10.0], 0.0, &mut s));
    assert!(!w.crosses([-5.0, 10.0], [5.0, 10.0], 0.0, &mut s));
    // a wall's band: a point 20 m over it is not near it
    assert!(w.clearance([5.0, 10.0], 20.0, 10.0, &mut s) >= 10.0);
}

#[test]
fn a_line_along_the_middle_passes_and_one_on_the_wall_is_repaired() {
    let c = road();
    let w = WallIndex::new(&c);
    let good = vec![node(0.0, 4.0), node(0.0, 30.0), node(0.0, 60.0)];
    let r = check(&c, &w, &good, false, true);
    assert_eq!(r.off_road, 0, "{}", r.summary());
    assert!(r.passes(), "{}", r.summary());
    // the middle node on the wall (x 5.5: 0.5 m clear)
    let mut bad = vec![node(0.0, 4.0), node(5.5, 30.0), node(0.0, 60.0)];
    let r = check(&c, &w, &bad, false, true);
    assert!(!r.passes() && r.near_wall > 0, "{}", r.summary());
    let rep = repair(&c, &w, &mut bad, false, true, &|_, _| {});
    assert!(rep.after.passes(), "{}", rep.after.summary());
    assert!(rep.moved >= 1);
    assert!(bad[1].x as f64 / NODE <= 6.0 - CLEAR_M);
}

/// A street at height 0 that comes round 10 m over itself: a line that starts on the upper part is taken there
/// from the grid, where the nearest section from above is the lower one.
#[test]
fn a_line_on_the_upper_road_starts_there() {
    let m = |x: f64| (x * UNIT) as i32;
    let at = [
        (0.0, [0.0, 10.0, 0.0], [0.0, 1.0]),
        (50.0, [0.0, 10.0, 50.0], [0.707, 0.707]),
        (100.0, [50.0, 5.0, 50.0], [0.0, -1.0]),
        (150.0, [50.0, 0.0, 2.0], [-1.0, 0.0]),
        (200.0, [1.0, 0.0, 2.0], [-1.0, 0.0]),
        (250.0, [-50.0, 5.0, 2.0], [0.0, -1.0]),
        (300.0, [-50.0, 10.0, -50.0], [1.0, 0.0]),
    ];
    let n = at.len() as u16;
    let sections = at.iter().enumerate().map(|(k, (d, p, t))| CourseSection {
        prev: (k as u16 + n - 1) % n,
        next: (k as u16 + 1) % n,
        distance: m(*d),
        plane_point: [m(p[0]), m(p[1]), m(-p[2])],
        plane_normal: [(t[0] * 4096.0) as i16, 0, (-t[1] * 4096.0) as i16],
        centre: [m(p[0]), m(p[1]), m(-p[2])],
        ..Default::default()
    });
    let c = Course {
        length: m(350.0),
        sections: sections.collect(),
        grid_slots: vec![[0, m(10.0), m(-1.0)]],
        ..Default::default()
    };
    let line: Vec<Sample> = [[1.0, 3.0], [1.0, 45.0]].map(|p| Sample { p, node: 0 }).to_vec();
    assert_eq!(start_hint(&c, line[0].p).0, 4);
    assert_eq!(grid_hint(&c, &line, false), Some((0, 10.0)));
    assert_eq!(grid_hint(&Course { grid_slots: Vec::new(), ..c }, &line, false), None);
}
