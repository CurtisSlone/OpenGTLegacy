use super::*;
use ovol::models::records::course::Wall;

/// A flat road `w` x `l` meters (two triangles) closed by four walls, the record's route a ring off the road.
fn pen(w: f64, l: f64) -> Physics {
    let unit = 1.0 / 1024.0;
    let r = |x: f64| (x / unit) as i32;
    let pts = vec![
        [r(-w / 2.0), 0, 0],
        [r(w / 2.0), 0, 0],
        [r(w / 2.0), 0, r(l)],
        [r(-w / 2.0), 0, r(l)],
    ];
    let wall = |a: usize, b: usize| Wall {
        a: pts[a],
        b: pts[b],
        normal: [0, 0],
        section: 0,
    };
    // a road around the pen too (the walls close it)
    let mut road_points = pts.clone();
    road_points.extend([
        [r(-w), 0, r(-20.0)],
        [r(w), 0, r(-20.0)],
        [r(w), 0, r(l + 20.0)],
        [r(-w), 0, r(l + 20.0)],
    ]);
    Physics {
        id: "pen".into(),
        length_m: 600.0,
        length_raw: 0,
        unit_m: unit,
        road_points,
        road_tris: vec![[4, 5, 6], [4, 6, 7]],
        road_surface: vec![0, 0],
        road_flags: vec![0, 0],
        road_section: vec![0, 0],
        walls: vec![wall(0, 1), wall(1, 2), wall(2, 3), wall(3, 0)],
        sections: (0..10)
            .map(|k| {
                let a = k as f64 / 10.0 * std::f64::consts::TAU;
                RouteSection {
                    prev: 0,
                    next: 0,
                    start_m: 60.0 * k as f64,
                    dist_raw: 0,
                    plane_point: [(300.0 + 90.0 * libm::cos(a)) as f32, 0.0, (90.0 * libm::sin(a)) as f32],
                    plane_normal: [0.0, 0.0, 1.0],
                }
            })
            .collect(),
        timing: Vec::new(),
        grid: vec![[0, 0, (l / 2.0 * 65536.0) as i32]],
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

#[test]
fn a_wide_pen_gets_a_loop_inside_its_walls() {
    let p = pen(24.0, 120.0);
    assert!(needs_route(&p));
    let (q, note) = derive(&p, 1.0, StageRouteMode::On).expect("a loop");
    assert_eq!(note.source, LineSource::StageLoop);
    // every line node inside the pen by the depth (less the raster's cell)
    for n in &q.ai_lines[0].nodes {
        let [x, z] = n.position_m.map(|v| v as f64);
        let clear = (12.0 - x.abs()).min(z).min(120.0 - z);
        assert!(clear >= note.depth_m - 1.0, "{x} {z} {}", note.depth_m);
    }
    assert!(note.length_m > 200.0 && note.length_m < 290.0, "{}", note.length_m);
    assert_eq!(q.grid.len(), crate::present::GT2_GRID_SLOTS);
    assert!((q.length_m - note.length_m).abs() < 1e-6);
    // the presented course closes and its line passes the AI line check
    let pr = crate::present::present_at(&q, 1.0, &crate::present::PresentOptions::default());
    assert!(!pr.point_to_point);
}

#[test]
fn a_narrow_pen_gets_none() {
    // 9 m wide: no loop fits (a strip would need GT2's open-course return path)
    assert!(derive(&pen(9.0, 100.0), 1.0, StageRouteMode::On).is_none());
}

#[test]
fn a_route_on_its_road_is_kept() {
    let mut p = pen(24.0, 120.0);
    p.walls.clear();
    p.sections = (0..10)
        .map(|k| RouteSection {
            prev: 0,
            next: 0,
            start_m: 10.0 * k as f64,
            dist_raw: 0,
            plane_point: [0.0, 0.0, 10.0 * k as f32],
            plane_normal: [0.0, 0.0, 1.0],
        })
        .collect();
    assert!(route_follows_road(&p));
    assert!(!needs_route(&p));
}
