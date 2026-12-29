use super::*;
use ovol::models::records::course::RouteSection;

#[test]
fn splits_cut_to_gt2s_three() {
    assert_eq!(pick_splits(&[100.0, 250.0], 400.0, 3), vec![100.0, 250.0]);
    assert_eq!(pick_splits(&[], 400.0, 3), Vec::<f64>::new());
    // GT4's Nurburgring (set 0, 11 points on a 20,750 m lap): sectors of at most 5,593 m
    let nurb = [
        1898.4, 3914.2, 5288.5, 7499.5, 9210.7, 10901.0, 13006.7, 14725.4, 15843.3, 17899.6, 19622.9,
    ];
    assert_eq!(pick_splits(&nurb, 20750.0, 3), vec![5288.5, 10901.0, 15843.3]);
    // Le Mans (6 points on 13,633.6 m)
    let sarthe = [1842.2, 4348.8, 6320.7, 7941.5, 10032.1, 11933.7];
    assert_eq!(pick_splits(&sarthe, 13633.6, 3), vec![4348.8, 6320.7, 10032.1]);
}

/// A ring of short sections but for the last, 100 m straight over the lap line to the first section's start, is a
/// circuit; with the first section at the lap line the same points are an open road, as before.
#[test]
fn a_long_last_section_closes_the_ring() {
    let mut p = far_road();
    (p.length_m, p.sections) = (180.0, vec![p.sections[0].clone(); 41]);
    for (k, s) in p.sections.iter_mut().enumerate() {
        let t = k as f32 / 40.0 * std::f32::consts::PI;
        s.plane_point = [50.0 * t.cos(), 0.0, 50.0 * t.sin()];
        (s.start_m, s.next) = (20.0 + 2.0 * k as f64, if k < 40 { k as u16 + 1 } else { 0 });
    }
    assert!(closes(&p, 1.0));
    for s in &mut p.sections {
        s.start_m -= 20.0;
    }
    assert!(!closes(&p, 1.0));
    p.sections.iter_mut().for_each(|s| s.start_m += 20.0);
    p.length_m = 280.0;
    assert!(!closes(&p, 1.0), "the starts are not as far apart as they say");
}

/// BIGCOURSE-AI: a closed 100 m square whose first section starts 30 m past the lap line (Le Mans' shape). The
/// last side (100 m) is cut into 4 parts: they run on to the first section's start a lap later, the part past the
/// lap line less a lap; `old` packs them into the 70 m up to the lap length.
#[test]
fn lap_wrap_runs_on_to_the_first_section() {
    let mut p = far_road();
    let pts = [
        [0.0f32, 0.0, 0.0],
        [100.0, 0.0, 0.0],
        [100.0, 0.0, 100.0],
        [0.0, 0.0, 100.0],
    ];
    let nm = [[1.0f32, 0.0, 0.0], [0.0, 0.0, 1.0], [-1.0, 0.0, 0.0], [0.0, 0.0, -1.0]];
    p.sections = (0..4)
        .map(|k| RouteSection {
            prev: 0,
            next: 0,
            start_m: 30.0 + 100.0 * k as f64,
            dist_raw: 0,
            plane_point: pts[k],
            plane_normal: nm[k],
        })
        .collect();
    p.length_m = 400.0;
    let d = |p: &Physics, fixed: bool| {
        subdivided_with(p, 1.0, true, fixed, true)
            .iter()
            .map(|s| s.start_m)
            .collect::<Vec<f64>>()
    };
    let near = |a: &[f64], b: &[f64]| a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-3);
    let fixed = d(&p, true);
    assert!(near(&fixed[12..], &[330.0, 355.0, 380.0, 5.0]), "{fixed:?}");
    let old = d(&p, false);
    assert!(near(&old[12..], &[330.0, 347.5, 365.0, 382.5]), "{old:?}");
    // the lap line inside the second section (the route is stored from the middle of the lap, as four of GT1's
    // courses are): its parts wrap, and the last section's run on to the first's start in the same lap
    let mut mid = p.clone();
    for (s, at) in mid.sections.iter_mut().zip([230.0, 330.0, 30.0, 130.0]) {
        s.start_m = at;
    }
    let wraps = d(&mid, true);
    assert!(near(&wraps[4..8], &[330.0, 355.0, 380.0, 5.0]), "{wraps:?}");
    assert!(near(&wraps[12..], &[130.0, 155.0, 180.0, 205.0]), "{wraps:?}");
    let before: Vec<f64> = subdivided_with(&mid, 1.0, true, true, false).iter().map(|s| s.start_m).collect();
    assert!(before[5] < 330.0, "backward through the lap: {before:?}");
    // a route starting at the lap line is cut as before
    p.sections.iter_mut().for_each(|s| s.start_m -= 30.0);
    assert_eq!(d(&p, true), d(&p, false));
}

/// A route up a street, through a hairpin 20 m wide and back down: sections of (distance, point, direction), node
/// frame, m; the grid 10 m past the lap line.
fn hairpin() -> Course {
    let at = [
        (0.0, [0.0, 0.0], [0.0, 1.0]),
        (50.0, [0.0, 50.0], [0.0, 1.0]),
        (100.0, [0.0, 100.0], [0.0, 1.0]),
        (110.0, [5.0, 108.0], [0.707, 0.707]),
        (115.0, [10.0, 110.0], [1.0, 0.0]),
        (120.0, [15.0, 108.0], [0.707, -0.707]),
        (130.0, [20.0, 100.0], [0.0, -1.0]),
        (180.0, [20.0, 50.0], [0.0, -1.0]),
        (230.0, [20.0, 0.0], [0.0, -1.0]),
        (245.0, [10.0, -10.0], [-1.0, 0.0]),
    ];
    let m = |x: f64| (x * 65536.0) as i32;
    let n = at.len() as u16;
    let section = |(k, (d, p, t)): (usize, (f64, [f64; 2], [f64; 2]))| crate::course::CourseSection {
        prev: (k as u16 + n - 1) % n,
        next: (k as u16 + 1) % n,
        distance: m(d),
        fa: 4096,
        fb: 4096,
        plane_point: [m(p[0]), 0, m(-p[1])],
        plane_normal: [(t[0] * 4096.0) as i16, 0, (-t[1] * 4096.0) as i16],
        centre: [m(p[0]), 0, m(-p[1])],
        ..Default::default()
    };
    Course {
        length: m(260.0),
        sections: at.into_iter().enumerate().map(section).collect(),
        grid_slots: vec![[0, 0, m(-10.0)]],
        ..Default::default()
    }
}

/// One flat section: road from x = -`left` to `right` m and 40 m either way along z.
fn strip(left: f64, right: f64, slots: Vec<[f64; 2]>, heading: i32) -> Course {
    use crate::course::{CourseVertex, FaceGrid, Lookup, RoadFace};
    let v = |x: f64, z: f64| CourseVertex { x: (x * 64.0) as i16, z: (z * 64.0) as i16, y: 0 };
    let s = crate::course::CourseSection {
        fa: 4096,
        fb: 4096,
        plane_normal: [0, 0, 4096],
        vertices: vec![v(-left, -40.0), v(-left, 40.0), v(right, 40.0), v(right, -40.0)],
        faces: vec![RoadFace { v: [0, 1, 2, 3], quad: true, surface: 0, shade: 0, zone: 0 }],
        grid: FaceGrid { origin: [i16::MIN; 2], shift: [15, 15], cells: vec![vec![0]; 16] },
        ..Default::default()
    };
    Course {
        length: 1 << 24,
        sections: vec![s],
        grid_slots: slots.into_iter().map(|[x, z]| [(x * UNITS) as i32, 1, (z * UNITS) as i32]).collect(),
        grid_heading: heading,
        lookup: Lookup::Whole,
        ..Default::default()
    }
}

/// A place with a wheel over the edge moves back onto the road by the least; one on the road, one beside which there is none and
/// one whose only road has a car on it stay.
#[test]
fn a_grid_place_has_road_under_all_four_wheels() {
    let x = |c: &Course, k: usize| f64::from(c.grid_slots[k][0]) / UNITS;
    // (heading 0: the car faces -z, its right is +x)
    let mut c = strip(5.0, 5.0, vec![[0.0, 0.0], [4.5, 8.0], [-4.5, 16.0]], 0);
    assert_eq!(seat_grid(&mut c), 2);
    assert_eq!([x(&c, 0), x(&c, 1), x(&c, 2)], [0.0, 4.0, -4.0]);
    assert_eq!(seat_grid(&mut c), 0, "and there it stays");
    let mut c = strip(5.0, 5.0, vec![[9.5, 0.0]], 0);
    assert_eq!((seat_grid(&mut c), x(&c, 0)), (0, 9.5), "no road within reach");
    let mut c = strip(2.0, 2.0, vec![[0.0, 0.0], [3.0, 0.0], [0.0, -3.0]], 0);
    assert_eq!((seat_grid(&mut c), x(&c, 1)), (0, 3.0), "the other places' cars are there");
    // turned a quarter: the car faces +x with its tail over the road's end at x = -5; it moves forward
    let mut c = strip(5.0, 5.0, vec![[-3.0, 0.0]], 1024);
    assert_eq!((seat_grid(&mut c), x(&c, 0), c.grid_slots[0][2]), (1, -1.0, 0));
}

/// Straights through the points (m) but for an arc of 300 m radius out of node `arc`.
fn line(points: &[[f64; 2]], arc: [f64; 2]) -> Vec<AiNodeDef> {
    let u = |x: f64| (x * AI_UNITS).round() as i32;
    let mut l: Vec<AiNodeDef> =
        points.iter().map(|p| AiNodeDef { x: u(p[0]), z: u(p[1]), ..Default::default() }).collect();
    let k = points.iter().position(|p| *p == arc).unwrap();
    // its center: west of the span's middle
    let (a, b) = (points[k], points[k + 1]);
    let d = [b[0] - a[0], b[1] - a[1]];
    let len = libm::hypot(d[0], d[1]);
    let off = (300.0f64 * 300.0 - len * len / 4.0).sqrt();
    let c = [(a[0] + b[0]) / 2.0 + d[1] / len * off, (a[1] + b[1]) / 2.0 - d[0] / len * off];
    (l[k].kind, l[k].radius) = (1, -u(300.0));
    l[k].heading = (libm::atan2(c[1] - a[1], c[0] - a[0]) / std::f64::consts::TAU * 4096.0).round() as i32 as _;
    l
}

/// The loader's one step of 80 m out of the hairpin falls behind the hairpin's first plane, and the walk goes back
/// to the street it came up; with nodes in between it does not. A line that starts before the lap line is turned.
/// One the loader walks rightly stays.
#[test]
fn a_line_the_loader_loses_gets_a_node_and_starts_at_the_lap_line() {
    let mut c = hairpin();
    let arc = [9.5, 109.5];
    let l = line(&[[0.0, 5.0], [0.0, 95.0], arc, [20.0, 30.0], [20.0, 5.0], [10.0, -10.0]], arc);
    let steps = loader_steps(&l[2], &l[3]);
    assert_eq!(steps.len(), 1, "{steps:?}");
    let section = |c: &Course, from: u16, n: &AiNodeDef| c.locate(from, CoursePoint { x: n.x * 16, y: 0, z: -n.z * 16 });
    assert_ne!(section(&c, 3, &l[3]), 7, "the loader's step loses the route");
    c.ai_lines[6] = Some(l.clone());
    assert_eq!(walkable(&mut c, true, &|_, _| {}), [(6, false, 4)], "halved until the first step is ahead");
    let got = c.ai_lines[6].clone().unwrap();
    assert_eq!((got.len(), got[2], got[7]), (10, l[2], l[3]));
    assert_eq!(got[2..=7].iter().fold(3, |h, n| section(&c, h, n)), 7);
    assert!(walkable(&mut c, true, &|_, _| {}).is_empty(), "nothing is left to do");

    let mut early = got.clone();
    early.rotate_right(2);
    c.ai_lines[6] = Some(early);
    assert_eq!(walkable(&mut c, true, &|_, _| {}), [(6, true, 0)]);
    assert_eq!(c.ai_lines[6].as_ref(), Some(&got));
}

/// GT4's old planes, from the points alone.
#[test]
fn planes_to_next_is_square_to_the_way_to_the_next_point() {
    let mut p = far_road();
    p.sections.truncate(2);
    p.sections[0].plane_normal = [1.0, 0.0, 0.0];
    p.sections[1].plane_normal = [1.0, 0.0, 0.0];
    let q = planes_to_next(&p);
    assert_eq!([q.sections[0].plane_normal, q.sections[1].plane_normal], [[0.0, 0.0, 1.0], [0.0, 0.0, -1.0]]);
    assert_eq!(q.sections[1].plane_point, p.sections[1].plane_point);
}

/// AUTUMNLAP: a 400 m square loop of four sections stored out of index order (as GT1's test course stores its
/// sections) is framed in chain order: the course distance rises along the route with one lap wrap, and the
/// route closes. Stored in index order, the same record is returned as it is.
#[test]
fn sections_out_of_index_order_are_framed_in_route_order() {
    let mut p = far_road();
    let pts = [
        [0.0f32, 0.0, 0.0],
        [100.0, 0.0, 0.0],
        [100.0, 0.0, 100.0],
        [0.0, 0.0, 100.0],
    ];
    let nm = [[1.0f32, 0.0, 0.0], [0.0, 0.0, 1.0], [-1.0, 0.0, 0.0], [0.0, 0.0, -1.0]];
    let sec = |k: usize, prev: u16, next: u16| RouteSection {
        prev,
        next,
        start_m: 100.0 * k as f64,
        dist_raw: 0,
        plane_point: pts[k],
        plane_normal: nm[k],
    };
    p.length_m = 400.0;
    // in index order: unchanged
    p.sections = vec![sec(0, 3, 1), sec(1, 0, 2), sec(2, 1, 3), sec(3, 2, 0)];
    assert!(matches!(in_route_order(&p), std::borrow::Cow::Borrowed(_)));
    // stored as route pieces 2, 0, 3, 1 (index 0 holds piece 2, and so on), linked by prev / next
    p.sections = vec![sec(2, 3, 2), sec(0, 2, 3), sec(3, 0, 1), sec(1, 1, 0)];
    p.road_section = vec![0, 1, 2, 3];
    let q = in_route_order(&p);
    let starts: Vec<f64> = q.sections.iter().map(|s| s.start_m).collect();
    assert_eq!(starts, [0.0, 100.0, 200.0, 300.0]);
    let links: Vec<(u16, u16)> = q.sections.iter().map(|s| (s.prev, s.next)).collect();
    assert_eq!(links, [(3, 1), (0, 2), (1, 3), (2, 0)]);
    // the road's section numbers follow their sections
    assert_eq!(q.road_section, [2, 0, 3, 1]);
    // the course distance along the route: rising, one wrap at the lap line; the route closes
    let o = PresentOptions::default();
    let (c, p2p) = frame(&q, 1.0, [0.0; 3], &o);
    assert!(!p2p, "the loop closes");
    let along = [[50.0, 0.0], [100.0, 50.0], [50.0, 100.0], [0.0, 50.0], [50.0, 0.0]];
    let d: Vec<f64> = along
        .iter()
        .map(|&[x, z]| {
            let pt = CoursePoint {
                x: (x * UNITS) as i32,
                y: 0,
                z: (z * UNITS) as i32,
            };
            c.track_distance(c.nearest_section(pt), pt).0 as f64 / UNITS
        })
        .collect();
    let near = |a: f64, b: f64| (a - b).abs() < 0.5;
    assert!(
        near(d[0], 50.0) && near(d[1], 150.0) && near(d[2], 250.0) && near(d[3], 350.0) && near(d[4], 50.0),
        "{d:?}"
    );
    // the same record read in index order (the build before) runs backward between pieces
    let (old, _) = frame(&p, 1.0, [0.0; 3], &PresentOptions { wrap_inside: false, ..o });
    let pt = CoursePoint {
        x: (100.0 * UNITS) as i32,
        y: 0,
        z: (50.0 * UNITS) as i32,
    };
    assert!(!near(
        old.track_distance(old.nearest_section(pt), pt).0 as f64 / UNITS,
        150.0
    ));
}

/// BIGCOURSE-AI: an arc wider than [`AI_ARC_MAX_M`] is presented as a straight; a narrower one stays an arc.
#[test]
fn wide_arcs_become_straights() {
    let r = |m: f64| (m * AI_UNITS) as i32;
    let mut l = vec![
        AiNodeDef {
            kind: 0,
            x: 0,
            z: 0,
            radius: 0,
            heading: 0,
        },
        AiNodeDef {
            kind: 1,
            x: 0,
            z: r(100.0),
            radius: r(40000.0),
            heading: 0,
        },
        AiNodeDef {
            kind: 1,
            x: r(1.0),
            z: r(200.0),
            radius: r(5000.0),
            heading: 0,
        },
        AiNodeDef {
            kind: 0,
            x: r(4.0),
            z: r(300.0),
            radius: 0,
            heading: 0,
        },
    ];
    headings(&mut l, false, true);
    assert_eq!((l[1].kind, l[1].radius), (0, 0));
    assert_eq!(l[2].kind, 1);
    assert_eq!(l[2].radius.abs(), r(5000.0));
}

/// A straight 10 m wide road 8 sections (80 m) long, 3 km from the record's origin.
fn far_road() -> Physics {
    let unit = 1.0 / 1024.0;
    let r = |x: f64| (x / unit) as i32;
    let x0 = 3000.0;
    Physics {
        id: "t".into(),
        length_m: 80.0,
        length_raw: 0,
        unit_m: unit,
        road_points: vec![
            [r(x0 - 5.0), 0, 0],
            [r(x0 + 5.0), 0, 0],
            [r(x0 + 5.0), 0, r(80.0)],
            [r(x0 - 5.0), 0, r(80.0)],
        ],
        road_tris: vec![[0, 1, 2], [0, 2, 3]],
        road_surface: vec![0, 0],
        road_flags: vec![0, 0],
        road_section: vec![0, 0],
        walls: Vec::new(),
        sections: (0..8)
            .map(|k| RouteSection {
                prev: 0,
                next: 0,
                start_m: 10.0 * k as f64,
                dist_raw: 0,
                plane_point: [x0 as f32, 0.0, 10.0 * k as f32],
                plane_normal: [0.0, 0.0, 1.0],
            })
            .collect(),
        timing: Vec::new(),
        grid: Vec::new(),
        grid_unit_m: 1.0 / 65536.0,
        grid_heading_raw: 0,
        ai_lines: Vec::new(),
        starts: Vec::new(),
        surfaces: None,
        route_marks: None,
        pit_lines: None,
        ai_file: None,
        sector_sets: Vec::new(),
        road_shade: Vec::new(),
        snow: false,
    }
}

/// GT3's and GT4's headings run the other way round from GT2's: theirs are turned over, by today's rules only and on their
/// courses only.
#[test]
fn cars_do_not_stand_across_the_road() {
    // (the road runs along +z: half a turn)
    let turned = |id: &str, deg: f64, grid_along: bool| {
        let mut p = far_road();
        p.id = id.into();
        p.grid = vec![[3000 << 16, 0, 5 << 16]];
        p.grid_heading_raw = (deg / 360.0 * 4096.0).round() as i32;
        let c = present_at(&p, 1.0, &PresentOptions { grid_along, ..Default::default() }).course;
        (f64::from(c.grid_heading) / 4096.0 * 360.0 - 180.0).round()
    };
    // (a car 3 degrees off a road that runs along +z, as each disc has it)
    assert_eq!(turned("gt2-laguna", 183.0, true), 3.0);
    assert_eq!(turned("gt4-midfield", 180.0 - 183.0, true), 3.0);
    assert_eq!(turned("gt3-midfield", 180.0 - 183.0, true), 3.0);
    // (before: what was read of it, if that was within 45 degrees of the road)
    assert_eq!(turned("gt4-midfield", 180.0 + 43.0, false), 43.0);
    assert_eq!(turned("gt4-midfield", 180.0 - 183.0, false), 0.0);
    assert_eq!(turned("gt1-autumn", 180.0 + 43.0, true), 43.0);
}

#[test]
fn rebased_into_gt2_range() {
    let p = far_road();
    let none = PresentOptions {
        rebase: Rebase::None,
        ..Default::default()
    };
    let a = present_at(&p, 1.0, &none);
    assert!(a.box_m.1[0] > GT2_RANGE_M);
    let b = present_at(&p, 1.0, &PresentOptions::default());
    assert_eq!(b.origin_m, [3008.0, 0.0, 64.0]);
    assert_eq!(b.origin_m[1], 0.0);
    assert!(b.box_m.0[0].abs() < 64.0 && b.box_m.1[0].abs() < 64.0 && b.box_m.1[2] < 64.0);
    assert_eq!(a.report.faces, b.report.faces);
    // an open route (first and last planes 70 m apart, spacing 10 m): point to point
    assert!(b.point_to_point);
    // the road is found where it is, after the move
    let h = b.course.probe(
        2,
        CoursePoint {
            x: (-7.0 * UNITS) as i32,
            y: 0,
            z: (-44.0 * UNITS) as i32,
        },
    );
    assert_ne!(h.height, 0x7FFF_FFFF);
}

/// The race's course: the scale fitted, the pit lines out, GT2's 16 grid slots, wide math past 2,048 m.
#[test]
fn the_race_course() {
    let p = far_road();
    let o = PresentOptions {
        scale: 1.0,
        ..Default::default()
    };
    let pr = present(&p, &o).unwrap();
    assert_eq!(pr.scale, 1.0);
    assert_eq!(pr.course.grid_slots.len(), GT2_GRID_SLOTS);
    assert!(pr.course.ai_lines[3].is_none() && pr.course.ai_lines[4].is_none());
    assert!(!pr.wide, "the rebase brings the road near the origin");
    let none = PresentOptions {
        scale: 1.0,
        rebase: Rebase::None,
        ..Default::default()
    };
    let w = present(&p, &none).unwrap();
    assert!(w.wide && w.far_m > WIDE_FROM_M);
    // a record with no road is refused
    let mut q = far_road();
    q.road_tris.clear();
    assert!(present(&q, &o).is_err());
}

/// The draw frame: a record point and the physics frame point it becomes, both ways; the matrix agrees; the
/// road's own points land on the presented road's quantized vertices (within 1/128 m).
#[test]
fn draw_frame_maps_the_record_onto_the_presented_road() {
    let p = far_road();
    let pr = present_at(&p, 1.2, &PresentOptions::default());
    let f = pr.draw_frame();
    assert_eq!(f.scale, 1.2);
    let r = [3001.5, 0.25, 40.0];
    let q = f.to_physics(r);
    let back = f.to_record(q);
    assert!((0..3).all(|a| (back[a] - r[a]).abs() < 1e-9));
    let m = f.record_to_physics();
    let mq: [f64; 3] = std::array::from_fn(|a| {
        f64::from(m[0][a]) * r[0] + f64::from(m[1][a]) * r[1] + f64::from(m[2][a]) * r[2] + f64::from(m[3][a])
    });
    assert!((0..3).all(|a| (mq[a] - q[a]).abs() < 1e-3), "{mq:?} {q:?}");
    // every road point of the record, mapped, is a vertex of the presented road within 1/128 m
    let verts: Vec<[f64; 3]> = pr
        .course
        .sections
        .iter()
        .flat_map(|s| {
            let o = s.centre.map(|x| f64::from(x & 0xFFC0_0000u32 as i32));
            s.vertices.iter().map(move |v| {
                [
                    (o[0] + f64::from(v.x) * 1024.0) / UNITS,
                    (o[1] + f64::from(v.y) * 1024.0) / UNITS,
                    (o[2] + f64::from(v.z) * 1024.0) / UNITS,
                ]
            })
        })
        .collect();
    for rp in &p.road_points {
        let m = f.to_physics(rp.map(|x| f64::from(x) * p.unit_m));
        let d = verts
            .iter()
            .map(|v| (0..3).map(|a| (v[a] - m[a]).powi(2)).sum::<f64>().sqrt())
            .fold(f64::MAX, f64::min);
        assert!(d <= 1.0 / 128.0 * 3f64.sqrt() + 1e-9, "{rp:?}: {d}");
    }
    assert_eq!(DrawFrame::IDENTITY.to_physics(r), r);
}
