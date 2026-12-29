//! A GT1 course's physics record straight from its course file, in GT1's own units and OVol's world frame (z
//! negated, [`super::to_ovol`]):
//!
//! * road: each section's collision-grid faces of the high mesh (each face once), quads folded along the 0-2
//!   diagonal (the file's corner order kept: counterclockwise seen from above once z is negated, as GT2's, GT3's and
//!   GT4's roads); points in world 1/256 m steps ([`Section::world`], z negated), `unit_m` 1/256;
//! * each road triangle's shade from its face's shade class (w1 bits 23..24, as GT2's:
//!   [`ovol::models::records::course::ps1_class_shade`]);
//! * walls: the ends z negated; the normal (x, z) as the other titles keep it in OVol's frame: (-dz, dx) of b - a,
//!   which is GT1's own (nx, nz) taken to (-nx, nz) (GT1 stores rot90(b - a) facing the road in its mirrored frame);
//! * route sections (plane points and normals z negated), timing lines (start at 0, then the header's splits), the
//!   grid (z negated) and its heading (raw as stored: 4096 a turn, 0 along -z, 1024 along +x in OVol's frame, as
//!   GT2's), in course units (1/65536 m);
//! * AI lines: every line the file holds (GT1's kinds 0..6), node positions in meters from course units / 16 with z
//!   negated; `raw` and the radius's sign as stored (GT2's convention).

use std::collections::{BTreeMap, BTreeSet};

use ovol::models::records::course::{AiLine, AiNode, Physics, RouteSection, TimingLine, Wall, ps1_class_shade};

use super::gtps::{CourseFile, Section};
use super::to_ovol;

/// Course units per meter.
pub const UNITS: f64 = 65536.0;
/// Track vertex steps per meter.
pub const STEPS: f64 = 256.0;

/// Course `id`'s physics record.
pub fn physics(id: &str, c: &CourseFile) -> Physics {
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
    for (si, s) in c.sections.iter().enumerate() {
        let mut seen = BTreeSet::new();
        for cell in &s.grid {
            for &[li, fi] in cell {
                if !seen.insert((li, fi)) {
                    continue;
                }
                let Some(f) = s.hi.lists.get(usize::from(li)).and_then(|l| l.get(usize::from(fi))) else {
                    continue;
                };
                let v: Vec<u32> =
                    f.v.iter()
                        .filter_map(|&k| s.hi.vertices.get(usize::from(k)))
                        .map(|p| point(to_ovol(s.world(p))))
                        .collect();
                if v.len() != f.v.len() {
                    continue;
                }
                let ts: &[[usize; 3]] = if v.len() == 4 {
                    &[[0, 1, 2], [0, 2, 3]]
                } else {
                    &[[0, 1, 2]]
                };
                for t in ts {
                    tris.push(t.map(|k| v[k]));
                    surf.push(f.surf);
                    flags.push(f.zone);
                    secs.push(si as u16);
                    shade.push(ps1_class_shade(f.shade));
                }
            }
        }
        for w in &s.walls {
            let p = |k: i32| world_of(s, k);
            walls.push(Wall {
                a: p(w[0]),
                b: p(w[1]),
                normal: [-w[2], w[3]],
                section: si as u16,
            });
        }
    }
    let sections = c
        .sections
        .iter()
        .map(|s| RouteSection {
            prev: s.prev,
            next: s.next,
            start_m: f64::from(s.dist) / UNITS,
            dist_raw: i64::from(s.dist),
            plane_point: to_ovol(s.plane_point).map(|x| (f64::from(x) / UNITS) as f32),
            plane_normal: to_ovol(s.plane_normal.map(i32::from)).map(|x| x as f32 / 4096.0),
        })
        .collect();
    let mut timing = vec![TimingLine {
        kind: 0,
        dist_m: 0.0,
        raw: 0,
    }];
    for &d in c.splits.iter().take(c.split_count.clamp(0, 8) as usize) {
        timing.push(TimingLine {
            kind: 1,
            dist_m: f64::from(d) / UNITS,
            raw: i64::from(d),
        });
    }
    let ai_lines = c
        .ai_lines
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
                        (-f64::from(n.z) * 16.0 / UNITS) as f32,
                    ],
                    radius_m: (f64::from(n.radius) * 16.0 / UNITS) as f32,
                    raw: vec![n.ty, n.x, n.z, n.radius, n.angle],
                })
                .collect(),
        })
        .collect();
    Physics {
        id: id.to_string(),
        length_m: f64::from(c.track_length) / UNITS,
        length_raw: i64::from(c.track_length),
        unit_m: 1.0 / STEPS,
        road_points: pts,
        road_tris: tris,
        road_surface: surf,
        road_flags: flags,
        road_section: secs,
        walls,
        sections,
        timing,
        grid: c
            .grid
            .iter()
            .filter(|g| **g != [0, 0, 0])
            .map(|g| to_ovol(*g))
            .collect(),
        starts: Vec::new(),
        grid_unit_m: 1.0 / UNITS,
        grid_heading_raw: c.grid_heading,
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

/// A high-mesh vertex of `s` by its index, in world steps, OVol's frame (the origin for an index past the vertices,
/// as GT2's builder treats one).
fn world_of(s: &Section, k: i32) -> [i32; 3] {
    let v = usize::try_from(k)
        .ok()
        .and_then(|k| s.hi.vertices.get(k))
        .copied()
        .unwrap_or([0; 3]);
    to_ovol(s.world(&v))
}
