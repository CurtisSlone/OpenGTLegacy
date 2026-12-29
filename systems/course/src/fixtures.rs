//! Small made courses for tests and measurements: a flat plane and a chain of sections.

use crate::course::{Course, CourseSection, CourseVertex, FaceGrid, RoadFace};

/// One meter in course units (16.16).
const M: i32 = 65536;

/// A flat plane of surface class `surface` at height 0, 512 m each way: one section, linked to itself, no walls.
/// Surface 5 marks the course as dirt.
pub fn flat(surface: u8) -> Course {
    let edges = [-32768i32, -16384, 0, 16384, 32767];
    let (mut vertices, mut faces, mut cells) = (Vec::new(), Vec::new(), vec![Vec::new(); 16]);
    for gz in 0..4 {
        for gx in 0..4 {
            let (x0, x1, z0, z1) = (edges[gx], edges[gx + 1], edges[gz], edges[gz + 1]);
            let b = vertices.len() as u16;
            let v = |x: i32, z: i32| CourseVertex { x: x as i16, z: z as i16, y: 0 };
            vertices.extend([v(x0, z0), v(x0, z1), v(x1, z1), v(x1, z0)]);
            cells[gz * 4 + gx].push(faces.len() as u32);
            faces.push(RoadFace { v: [b, b + 1, b + 2, b + 3], quad: true, surface, shade: 0, zone: 0 });
        }
    }
    let grid = FaceGrid { origin: [-32768, -32768], shift: [14, 14], cells };
    let s = CourseSection { fa: 4096, fb: 4096, vertices, faces, grid, ..Default::default() };
    Course { length: 1 << 30, sections: vec![s], dirt: surface == 5, ..Default::default() }
}

/// Meters to vertex units (64 a meter).
fn vu(m: f64) -> i16 {
    (m * 64.0) as i16
}

/// A chain of 40 sections along +x, 10 m each (start plane at x = 10 i m, facing +x), each with a flat quad
/// over x 10 i .. 10 i + 10, z 0 .. 10 at height 0, linked in a loop. Each entry of `moved` is `(section, at, z0, h)`:
/// that section's quad lies over x `at` .. `at` + 10, z `z0` .. `z0` + 10, at height `h` m. Surface class is the
/// section number modulo 4.
pub fn chain(moved: &[(usize, f64, f64, f64)]) -> Course {
    let mut secs = Vec::new();
    for i in 0..40usize {
        let (mut x0, mut z0, mut h) = (10.0 * i as f64, 0.0, 0.0);
        if let Some(&(_, at, zz, hh)) = moved.iter().find(|m| m.0 == i) {
            (x0, z0, h) = (at, zz, hh);
        }
        let v = |x: f64, z: f64| CourseVertex {
            x: vu(x),
            z: vu(z),
            y: vu(h),
        };
        let verts = vec![v(x0, z0), v(x0, z0 + 10.0), v(x0 + 10.0, z0 + 10.0), v(x0 + 10.0, z0)];
        secs.push(CourseSection {
            prev: ((i + 39) % 40) as u16,
            next: ((i + 1) % 40) as u16,
            distance: (10 * i as i32) * M,
            fa: 4096,
            fb: 4096,
            plane_point: [(10 * i as i32) * M, 0, 0],
            plane_normal: [4096, 0, 0],
            centre: [0, 0, 0],
            vertices: verts,
            faces: vec![RoadFace {
                v: [0, 1, 2, 3],
                quad: true,
                surface: (i % 4) as u8,
                shade: 0,
                zone: 0,
            }],
            // the 4x4 grid: cells of 256 vertex units (4 m) from the quad's corner
            grid: FaceGrid {
                origin: [vu(x0), vu(z0)],
                shift: [8, 8],
                cells: vec![vec![0]; 16],
            },
            walls: vec![],
        });
    }
    Course {
        length: 400 * M,
        sections: secs,
        ..Default::default()
    }
}
