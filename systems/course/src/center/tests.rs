use super::*;
use crate::course::{AiNodeDef, CourseVertex, RoadFace};

/// A square lap of four sections, 200 m a side, their `next` links as given.
fn square(next: [u16; 4], at: [[i32; 2]; 4], along: [i32; 4]) -> Course {
    let m = UNIT as i32;
    let sections = (0..4)
        .map(|k| CourseSection {
            next: next[k],
            distance: along[k] * m,
            plane_point: [at[k][0] * m, 0, at[k][1] * m],
            ..Default::default()
        })
        .collect();
    Course { length: 800 * m, sections, ..Default::default() }
}

#[test]
fn sections_are_drawn_in_lap_order() {
    // stored 0, 2, 1, 3: straight through the list is a bow tie
    let c = square([2, 3, 1, 0], [[0, 0], [200, 200], [200, 0], [0, 200]], [0, 400, 200, 600]);
    let d = center(&c);
    assert_eq!(d.points, [[0.0, 0.0], [200.0, 0.0], [200.0, 200.0], [0.0, 200.0]]);
    assert!(d.closed);
}

#[test]
fn a_course_that_does_not_join_is_left_open() {
    let c = square([1, 2, 3, 0], [[0, 0], [200, 0], [400, 0], [1000, 0]], [0, 200, 400, 600]);
    let d = center(&c);
    assert!(!d.closed);
    assert_eq!((d.points[0], d.points[3]), ([1000.0, 0.0], [400.0, 0.0]));
}

#[test]
fn the_middle_of_the_road_is_found_from_a_line_at_its_edge() {
    // a 200 m square of road 12 m wide (its inner edge the square 0..200), the racing line 1 m inside that edge
    let mut c = square([1, 2, 3, 0], [[0, 0], [200, 0], [200, 200], [0, 200]], [0, 200, 400, 600]);
    let v = |x: i32, z: i32| CourseVertex { x: (x * 64) as i16, z: (z * 64) as i16, y: 0 };
    let s = &mut c.sections[0];
    s.vertices = vec![
        v(0, 0), v(200, 0), v(200, 200), v(0, 200), v(-12, -12), v(212, -12), v(212, 212), v(-12, 212),
    ];
    let f = |v: [u16; 4]| RoadFace { v, quad: true, surface: 0, shade: 0, zone: 0 };
    s.faces = vec![f([4, 5, 1, 0]), f([5, 6, 2, 1]), f([6, 7, 3, 2]), f([7, 4, 0, 3])];
    let node = |x: i32, z: i32| AiNodeDef { kind: 0, x: x * 4096, z: -z * 4096, radius: 0, heading: 0 };
    c.ai_lines[6] = Some(vec![node(-1, -1), node(201, -1), node(201, 201), node(-1, 201)]);
    let d = center(&c);
    assert!(d.closed && d.points.len() > 90);
    // clear of the corners, the line runs down the middle (6 m out from the inner edge)
    let top: Vec<_> = d.points.iter().filter(|p| p[1] < 0.0 && p[0] > 45.0 && p[0] < 155.0).collect();
    assert!(top.len() > 10 && top.iter().all(|p| (p[1] + 6.0).abs() < 0.2), "{top:?}");
    assert!(dist(d.points[0], [0.0, 0.0]) < 12.0, "{:?}", d.points[0]);
}
