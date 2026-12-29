use super::*;
use crate::look::PlainLook;
use ovol::models::records::course::{
    AiNode, PitLines, RouteSection, SectorLine, SectorSet, StartPoint, TimingLine, Zone,
};

/// A flat square road 0..100 m in x and z at height 2 m (raw unit 1/16 m), four route sections along x = 50,
/// a racing line (GT2's kind 6) and a pit line by the record.
pub(crate) fn physics() -> Physics {
    let sec = |k: u16, z: f32, d: f64| RouteSection {
        prev: k.wrapping_sub(1),
        next: k + 1,
        start_m: d,
        dist_raw: (d * 16.0) as i64,
        plane_point: [50.0, 2.0, z],
        plane_normal: [0.0, 0.0, -1.0],
    };
    let node = |x: f32, z: f32| AiNode {
        arc: false,
        position_m: [x, z],
        radius_m: 0.0,
        raw: Vec::new(),
    };
    Physics {
        id: "t".into(),
        length_m: 400.0,
        length_raw: 6400,
        unit_m: 1.0 / 16.0,
        road_points: vec![[0, 32, 0], [1600, 32, 0], [1600, 32, 1600], [0, 32, 1600]],
        road_tris: vec![[0, 1, 2], [0, 2, 3]],
        road_surface: vec![0, 2],
        road_flags: vec![0, 2],
        road_section: vec![0, 1],
        walls: Vec::new(),
        sections: vec![sec(0, 100.0, 0.0), sec(1, 0.0, 100.0), sec(2, 50.0, 200.0)],
        timing: vec![TimingLine {
            kind: 0,
            dist_m: 0.0,
            raw: 0,
        }],
        grid: vec![[800, 32, 1600], [800, 32, 1700]],
        starts: Vec::new(),
        grid_unit_m: 1.0 / 16.0,
        grid_heading_raw: 1024,
        ai_lines: vec![
            AiLine {
                kind: 6,
                nodes: vec![node(10.0, 10.0), node(90.0, 10.0), node(500.0, 500.0)],
            },
            AiLine {
                kind: 3,
                nodes: vec![node(10.0, 90.0), node(20.0, 90.0)],
            },
        ],
        surfaces: None,
        route_marks: None,
        pit_lines: Some(PitLines {
            path: 3,
            stops: 4,
            first_box_from_end: 4,
        }),
        ai_file: None,
        sector_sets: vec![SectorSet {
            kind: SectorKind::Logger,
            tag: [2, 1],
            section: None,
            lines: vec![SectorLine { dist_m: 50.0, raw: 0 }],
        }],
        road_shade: Vec::new(),
        snow: false,
    }
}

#[test]
fn the_guide_puts_the_record_in_meters() {
    let p = physics();
    let g = CourseGuide::from_physics(&p, Title::Gt2.look());
    assert_eq!(g.road.points[2], [100.0, 2.0, 100.0]);
    assert_eq!(g.road.surface, vec![0, 2]);
    // the grid: GT2's raw slots, 1024 = a quarter turn (facing +x)
    assert_eq!(g.grid.len(), 2);
    assert_eq!(g.grid[0].position, [50.0, 2.0, 100.0]);
    let f = g.grid[0].forward();
    assert!((f[0] - 1.0).abs() < 1e-6 && f[2].abs() < 1e-6);
    // the lines on the road: heights from the triangles, the off-road node keeps the height before it
    assert_eq!(g.lines[0].points[0], [10.0, 2.0, 10.0]);
    assert_eq!(g.lines[0].points.last().unwrap()[1], 2.0);
    // roles: GT2's racing line, the record's pit line before the look's numbering
    assert_eq!(g.lines[0].role, Some(LineRole::Racing));
    assert_eq!(g.lines[1].role, Some(LineRole::PitLane));
    // GT2's zone bits from its look (the record has no surfaces)
    assert!(g.zones.iter().any(|z| z.bit == 2 && z.zone == Zone::Pit));
    // the timing line and the logger line placed on the route
    assert_eq!(g.gates.len(), 2);
    assert_eq!(g.gates[0].position, [50.0, 2.0, 100.0]);
    assert_eq!(g.gates[1].position, [50.0, 2.0, 50.0]);
    assert!(matches!(
        g.gates[1].kind,
        GateKind::Sector {
            set: 0,
            kind: SectorKind::Logger
        }
    ));
    assert_eq!(g.unplaced, 0);
    // the camera runs the racing line
    assert_eq!(g.run_path(), g.lines[0].points);
}

#[test]
fn the_route_wraps_past_the_last_section() {
    let g = CourseGuide::from_physics(&physics(), &PlainLook);
    // past the last start (200 m): toward the first, over the 200 m left to the length
    let (p, _) = g.route_at(300.0).unwrap();
    assert!((p[2] - 75.0).abs() < 1e-4, "{p:?}");
    let (p, _) = g.route_at(450.0).unwrap();
    assert!((p[2] - 50.0).abs() < 1e-4, "{p:?}");
    // no look: no roles, no zone bits
    assert_eq!(g.lines[0].role, None);
    assert!(g.zones.is_empty());
}

#[test]
fn start_points_win_over_the_grid_and_bad_triangles_are_dropped() {
    let mut p = physics();
    p.starts = vec![StartPoint {
        position_m: [1.0, 7.0, 3.0],
        heading_rad: 0.5,
    }];
    p.road_tris.push([0, 1, 99]);
    let g = CourseGuide::from_physics(&p, &PlainLook);
    assert_eq!(
        g.grid,
        vec![Pose {
            position: [1.0, 2.0, 3.0],
            heading_rad: 0.5,
            record_y: 7.0
        }]
    );
    assert_eq!(g.road.tris.len(), 2);
    // the per-triangle data no longer lines up: left out, not misread
    assert!(g.road.surface.is_empty() && g.road.section.is_empty());
    // no sections: nothing placed, counted
    p.sections.clear();
    let g = CourseGuide::from_physics(&p, &PlainLook);
    assert!(g.gates.is_empty());
    assert_eq!(g.unplaced, 2);
    assert_eq!(g.run_path(), g.lines[0].points);
}

#[test]
fn under_a_bridge_the_nearest_deck_is_taken() {
    let mut p = physics();
    // a deck 8 m over the first triangle's area (raw: 16 a meter)
    p.road_points.extend([[0, 160, 0], [1600, 160, 0], [1600, 160, 1600]]);
    p.road_tris.push([4, 5, 6]);
    p.road_surface.push(0);
    p.road_flags.push(0);
    p.road_section.push(0);
    p.grid = vec![[1200, 0, 400]];
    let g = CourseGuide::from_physics(&p, &PlainLook);
    assert_eq!(g.height_at(75.0, 25.0), Some(10.0));
    assert_eq!(g.height_near(75.0, 25.0, Some(3.0)), Some(2.0));
    // the slot stored at 0 m sits on the lower road; a line all on the two decks takes the top one
    assert_eq!(g.grid[0].position[1], 2.0);
    assert_eq!(g.grid[0].record_y, 0.0);
    assert!(g.lines[0].points[..41].iter().all(|p| p[1] == 10.0));
    // one that comes from where there is one road stays on it, whichever way it is listed
    for way in [[[20.0, 80.0], [60.0, 40.0], [75.0, 25.0]], [[75.0, 25.0], [60.0, 40.0], [20.0, 80.0]]] {
        assert!(g.on_road(&way).iter().all(|p| p[1] == 2.0), "{way:?}");
    }
}

#[test]
fn a_straight_goes_over_the_hill_and_past_a_gap() {
    let mut p = physics();
    // flat, 10 m up over 40 m, down again, then a gap of 20 m to a road at 6 m (raw: 16 a meter)
    let at = [(0, 0), (40, 0), (80, 10), (120, 0), (140, 6), (200, 6)];
    p.road_points = at.iter().flat_map(|&(x, y)| [[x * 16, y * 16, 0], [x * 16, y * 16, 320]]).collect();
    let quads = [0u32, 2, 4, 8].iter().flat_map(|&k| [[k, k + 1, k + 2], [k + 1, k + 3, k + 2]]);
    p.road_tris = quads.collect();
    let node = |x: f32| AiNode { arc: false, position_m: [x, 10.0], radius_m: 0.0, raw: Vec::new() };
    p.ai_lines = vec![AiLine { kind: 6, nodes: vec![node(0.0), node(200.0)] }];
    let g = CourseGuide::from_physics(&p, Title::Gt2.look());
    let points = &g.lines[0].points;
    assert_eq!(g.lines[0].nodes, 2);
    for q in points {
        let want = match q[0] {
            x if x <= 40.0 => 0.0,
            x if x <= 80.0 => (x - 40.0) / 4.0,
            x if x <= 120.0 => (120.0 - x) / 4.0,
            x if x < 140.0 => (x - 120.0) * 0.3,
            _ => 6.0,
        };
        assert!((q[1] - want).abs() < 0.01, "{q:?} {want}");
    }
    assert!(points.windows(2).all(|w| w[1][0] - w[0][0] <= 2.01));
}

#[test]
fn the_raced_lines_are_in_the_records_frame() {
    use ovol::models::records::race_lines::{RaceLine, RaceNode};
    let p = physics();
    let mut g = CourseGuide::from_physics(&p, &PlainLook);
    let node = |x: i32, z: i32| RaceNode { arc: false, x: x * 4096, z: z * 4096, radius: 0, heading: 0 };
    let r = RaceLines {
        scale: 1.25,
        origin_m: [50.0, 0.0, 25.0],
        lines: vec![RaceLine { kind: 6, nodes: vec![node(0, 0), node(50, -25)] }],
        ..RaceLines::default()
    };
    g.add_raced(&p, &r, &PlainLook);
    let l = &g.raced[0];
    // (x + 50) / 1.25 and (25 - z) / 1.25; the role is GT2's numbering whatever the title
    assert_eq!((l.points[0], *l.points.last().unwrap()), ([40.0, 2.0, 20.0], [80.0, 2.0, 40.0]));
    assert_eq!(l.role, Some(LineRole::Racing));
    assert_eq!(g.run_path(), l.points);
}
