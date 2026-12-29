use super::*;
use crate::course::{CourseSection, CourseVertex, FaceGrid, RoadFace, Wall};

/// Two sections along +x (10 m each), a flat quad each at height 2 m, a wall along z = 0 of section 1.
fn two() -> Course {
    let m = 65536;
    let vu = |x: f64| (x * 64.0) as i16;
    let secs = (0..2usize)
        .map(|i| {
            let x0 = 10.0 * i as f64;
            let v = |x: f64, z: f64| CourseVertex {
                x: vu(x),
                z: vu(z),
                y: vu(2.0),
            };
            CourseSection {
                prev: ((i + 1) % 2) as u16,
                next: ((i + 1) % 2) as u16,
                distance: 10 * i as i32 * m,
                fa: 4096,
                fb: 4096,
                plane_point: [10 * i as i32 * m, 0, 0],
                plane_normal: [4096, 0, 0],
                centre: [0, 0, 0],
                vertices: vec![v(x0, 0.0), v(x0, 10.0), v(x0 + 10.0, 10.0), v(x0 + 10.0, 0.0)],
                faces: vec![RoadFace {
                    v: [0, 1, 2, 3],
                    quad: true,
                    surface: i as u8,
                    shade: 0,
                    zone: 2 * i as u8,
                }],
                grid: FaceGrid {
                    origin: [vu(x0), 0],
                    shift: [8, 8],
                    cells: vec![vec![0]; 16],
                },
                walls: if i == 1 {
                    vec![Wall {
                        a: 0,
                        b: 3,
                        normal: [0, 4096],
                    }]
                } else {
                    vec![]
                },
            }
        })
        .collect();
    Course {
        length: 20 * m,
        sections: secs,
        splits: vec![10 * m],
        grid_heading: 1024,
        grid_slots: vec![[5 * m, 2 * m, 5 * m]],
        ..Default::default()
    }
}

#[test]
fn both_tracks_answer_in_meters() {
    let g = Gt2Exact::new(Arc::new(two()));
    let mut c = two();
    c.lookup = Lookup::Whole;
    let w = WholeCourse {
        course: Arc::new(c),
        frame: DrawFrame::IDENTITY,
    };
    for t in [&g as &dyn Track, &w as &dyn Track] {
        // physics y = -course z: the road is at y -10 .. 0
        // (a two-section ring: from section 0 GT2's walk comes round to its first stop, so the hint is 1)
        let hit = t.probe(1, [15.0, -5.0, 2.5]).expect("road");
        assert_eq!((hit.height_m, hit.surface, hit.pit, hit.section), (2.0, 1, true, 1));
        assert!(t.probe(0, [15.0, 5.0, 2.5]).is_none());
        assert!((t.distance_m(0, [15.0, -5.0, 2.0]) - 15.0).abs() < 0.01);
        assert_eq!(t.length_m(), 20.0);
        assert_eq!(t.splits_m(), vec![10.0]);
        let gs = t.grid();
        assert_eq!(gs[0].position_m, [5.0, -5.0, 2.0]);
        assert!((gs[0].heading_rad - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        let walls = t.walls_near(0, [15.0, -1.0, 2.0], 2.0);
        assert_eq!(walls.len(), 1, "{:?}", t.lookup());
        assert_eq!(walls[0].a, [10.0, -0.0]);
        assert!(t.walls_near(0, [15.0, -8.0, 2.0], 2.0).is_empty());
    }
    // the whole course's band: a car 10 m over the wall's feet does not meet it
    assert!(w.walls_near(0, [15.0, -1.0, 12.0], 2.0).is_empty());
    assert_eq!(
        g.walls_near(0, [15.0, -1.0, 12.0], 2.0).len(),
        1,
        "GT2's walls have no height"
    );
}
