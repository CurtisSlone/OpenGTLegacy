use super::*;

/// One flat square section 4 x 4 vertex units (4096 course units) at height 2 (2048), a quad face, a grid whose
/// every cell lists it, a plane at x = 0 facing +x, linked to itself.
fn square() -> Course {
    let v = |x: i16, z: i16| CourseVertex { x, z, y: 2 };
    let s = CourseSection {
        prev: 0,
        next: 0,
        distance: 0,
        fa: 4096,
        fb: 4096,
        plane_point: [0, 0, 0],
        plane_normal: [4096, 0, 0],
        centre: [0, 0, 0],
        vertices: vec![v(0, 0), v(0, 4), v(4, 4), v(4, 0)],
        faces: vec![RoadFace {
            v: [0, 1, 2, 3],
            quad: true,
            surface: 1,
            shade: 2,
            zone: 2,
        }],
        grid: FaceGrid {
            origin: [0, 0],
            shift: [0, 0],
            cells: vec![vec![0]; 16],
        },
        walls: vec![],
    };
    Course {
        length: 1 << 20,
        sections: vec![s],
        ..Default::default()
    }
}

#[test]
fn the_section_at_a_distance() {
    let mut c = square();
    c.length = 10_000;
    let s = c.sections[0].clone();
    // (the ring's order is not the distances': the lap line is inside section 2)
    c.sections = [100, 200, 0].iter().map(|&d| CourseSection { distance: d, ..s.clone() }).collect();
    let at = |c: &Course, d| c.section_at(CourseDistanceQ(d));
    assert_eq!([0, 99, 100, 199, 200, 5000].map(|d| at(&c, d)), [2, 2, 0, 0, 1, 1]);
    c.sections[2].distance = 50;
    assert_eq!(at(&c, 10), 1, "before them all: still on the last one");
    c.length = 1000;
    c.sections[2].distance = -50;
    assert_eq!([949, 950, 999].map(|d| at(&c, d)), [1, 2, 2], "before an open course's start");
}

#[test]
fn plane_test_and_locate() {
    let c = square();
    assert!(c.sections[0].past_plane(CoursePoint { x: 10, y: 0, z: 0 }));
    assert!(!c.sections[0].past_plane(CoursePoint { x: -10, y: 0, z: 0 }));
    assert_eq!(c.locate(0, CoursePoint { x: 1024, y: 0, z: 1024 }), 0);
}

#[test]
fn probe_finds_the_quad_and_its_height() {
    let c = square();
    let h = c.probe(
        0,
        CoursePoint {
            x: 2 * 1024,
            y: 0,
            z: 2 * 1024,
        },
    );
    assert_eq!((h.surface, h.shade, h.zone, h.height), (1, 2, 2, 2 << 10));
    // outside the grid: no face
    let m = c.probe(
        0,
        CoursePoint {
            x: 9 * 1024,
            y: 0,
            z: 2 * 1024,
        },
    );
    assert_eq!((m.surface, m.height), (7, 0x7FFF_FFFF));
}

/// A GT2 course's `Debug` form is the derived one from before the lookup flag (the typed-state hash).
#[test]
fn debug_form_unchanged_for_gt2() {
    let c = square();
    let f = format!("{c:?}");
    assert!(f.starts_with("Course { length: 1048576, sections: ["));
    assert!(f.ends_with("dirt: false, point_to_point: false }"), "{f}");
    assert!(!f.contains("lookup") && !f.contains("index"));
    let w = Course {
        lookup: Lookup::Whole,
        ..c
    };
    assert!(format!("{w:?}").ends_with("point_to_point: false, lookup: Whole }"));
}

#[test]
fn physics_to_course_frame() {
    let p = CoursePoint::from_physics(Vec3 {
        x: PhysLen(1),
        y: PhysLen(2),
        z: PhysLen(3),
    });
    assert_eq!((p.x, p.y, p.z), (16, 48, -32));
}
