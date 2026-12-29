//! A course's physics record from its `.tro`: GT2's own road polygons (each section's collision-grid faces of the
//! high mesh, quads folded along the 0-2 diagonal as GT2 folds them), walls, route sections, timing lines, grid
//! and AI lines, all exact; each road triangle's shade from its face's shade class
//! ([`ovol::models::records::course::ps1_class_shade`]).

use std::collections::{BTreeMap, BTreeSet};

use ovol::models::records::course::{AiLine, AiNode, Physics, RouteSection, TimingLine, Wall, ps1_class_shade};

use super::tro::{Tro, world};

/// Course units per meter.
pub const UNITS: f64 = 65536.0;

/// The physics record of course `id` from its parsed `.tro`.
pub fn physics(id: &str, t: &Tro) -> Physics {
    let mut pts: Vec<[i32; 3]> = Vec::new();
    let mut idx: BTreeMap<[i32; 3], u32> = BTreeMap::new();
    let mut point = |k: [i32; 3]| -> u32 {
        *idx.entry(k).or_insert_with(|| {
            pts.push(k);
            pts.len() as u32 - 1
        })
    };
    let (mut tris, mut surf, mut flags, mut secs, mut shade) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut walls = Vec::new();
    for (si, s) in t.sections.iter().enumerate() {
        let mut seen = BTreeSet::new();
        for cell in &s.grid.cells {
            for &[li, fi] in cell {
                if !seen.insert((li, fi)) {
                    continue;
                }
                let Some(f) = s.hi.list(li as usize).get(fi as usize) else {
                    continue;
                };
                let v: Vec<u32> =
                    f.v.iter()
                        .filter_map(|&k| s.hi.vertices.get(k as usize))
                        .map(|p| point(world(s, p)))
                        .collect();
                if v.len() != f.v.len() {
                    continue;
                }
                let ts: &[[usize; 3]] = if v.len() == 4 {
                    &[[0, 1, 2], [0, 2, 3]]
                } else {
                    &[[0, 1, 2]]
                };
                for tri in ts {
                    tris.push(tri.map(|k| v[k]));
                    surf.push(f.surf);
                    flags.push(f.zone);
                    secs.push(si as u16);
                    shade.push(ps1_class_shade(f.shade));
                }
            }
        }
        for w in &s.walls {
            let p = |k: i32| world(s, s.hi.vertices.get(k as usize).unwrap_or(&[0; 3]));
            walls.push(Wall {
                a: p(w[0]),
                b: p(w[1]),
                normal: [w[2], w[3]],
                section: si as u16,
            });
        }
    }
    let sections = t
        .sections
        .iter()
        .map(|s| RouteSection {
            prev: s.prev,
            next: s.next,
            start_m: f64::from(s.dist) / UNITS,
            dist_raw: i64::from(s.dist),
            plane_point: s.plane_point.map(|x| (f64::from(x) / UNITS) as f32),
            plane_normal: s.plane_normal.map(|x| f32::from(x) / 4096.0),
        })
        .collect();
    let mut timing = vec![TimingLine {
        kind: 0,
        dist_m: 0.0,
        raw: 0,
    }];
    for &d in t.head.splits.iter().take(t.head.split_count.clamp(0, 8) as usize) {
        timing.push(TimingLine {
            kind: 1,
            dist_m: f64::from(d) / UNITS,
            raw: i64::from(d),
        });
    }
    let ai_lines = t
        .head
        .ai
        .lines
        .iter()
        .enumerate()
        .filter_map(|(kind, l)| l.as_ref().map(|nodes| (kind, nodes)))
        .map(|(kind, nodes)| AiLine {
            kind: kind as u8,
            nodes: nodes
                .iter()
                .map(|n| AiNode {
                    arc: n.ty == 1,
                    position_m: [
                        (f64::from(n.x) * 16.0 / UNITS) as f32,
                        (f64::from(n.z.wrapping_neg()) * 16.0 / UNITS) as f32,
                    ],
                    radius_m: (f64::from(n.radius) * 16.0 / UNITS) as f32,
                    raw: vec![n.ty, n.x, n.z, n.radius, n.angle],
                })
                .collect(),
        })
        .collect();
    Physics {
        id: id.to_string(),
        length_m: f64::from(t.head.track_length) / UNITS,
        length_raw: i64::from(t.head.track_length),
        unit_m: 1024.0 / UNITS,
        road_points: pts,
        road_tris: tris,
        road_surface: surf,
        road_flags: flags,
        road_section: secs,
        walls,
        sections,
        timing,
        grid: t.head.grid.iter().filter(|g| **g != [0, 0, 0]).copied().collect(),
        starts: Vec::new(),
        grid_unit_m: 1.0 / UNITS,
        grid_heading_raw: t.head.grid_heading,
        ai_lines,
        surfaces: None,
        route_marks: None,
        pit_lines: None,
        ai_file: None,
        sector_sets: Vec::new(),
        road_shade: shade,
        snow: false,
    }
}
