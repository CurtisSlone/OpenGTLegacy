//! A GT2 course from its classic block (OVol `Gt2Classic`): the course GT2's own races run on, integer for
//! integer (the block is that typed at install, G1).

use ovol::models::records::gt2_classic as rec;

use crate::course::{AiNodeDef, Course, CourseSection, CourseVertex, FaceGrid, RoadFace, Wall};

/// A course's classic block as the tick's course ([`crate::Lookup::Gt2`]).
pub fn from_block(c: &rec::ClassicCourse) -> Course {
    Course {
        length: c.length,
        sections: c
            .sections
            .iter()
            .map(|s| CourseSection {
                prev: s.prev,
                next: s.next,
                distance: s.distance,
                fa: s.fa,
                fb: s.fb,
                plane_point: s.plane_point,
                plane_normal: s.plane_normal,
                centre: s.center,
                vertices: s
                    .vertices
                    .iter()
                    .map(|v| CourseVertex { x: v.x, z: v.z, y: v.y })
                    .collect(),
                faces: s
                    .faces
                    .iter()
                    .map(|f| RoadFace {
                        v: f.v,
                        quad: f.quad,
                        surface: f.surface,
                        shade: f.shade,
                        zone: f.zone,
                    })
                    .collect(),
                grid: FaceGrid {
                    origin: s.grid.origin,
                    shift: s.grid.shift,
                    cells: s.grid.cells.clone(),
                },
                walls: s
                    .walls
                    .iter()
                    .map(|w| Wall {
                        a: w.a,
                        b: w.b,
                        normal: w.normal,
                    })
                    .collect(),
            })
            .collect(),
        splits: c.splits.clone(),
        grid_heading: c.grid_heading,
        grid_slots: c.grid_slots.clone(),
        ai_lines: c.ai_lines.clone().map(|l| {
            l.map(|n| {
                n.iter()
                    .map(|n| AiNodeDef {
                        kind: n.kind,
                        x: n.x,
                        z: n.z,
                        radius: n.radius,
                        heading: n.heading,
                    })
                    .collect()
            })
        }),
        dirt: c.dirt,
        point_to_point: c.point_to_point,
        ..Course::default()
    }
}

/// The content ID of a GT2 course's classic block (`gt2-<stem>`, the stem in lower case).
pub fn block_id(stem: &str) -> String {
    format!("gt2-{}", stem.to_ascii_lowercase())
}
