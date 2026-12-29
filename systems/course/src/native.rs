//! The native course store (COURSE-STRATEGY):
//! GT2's typed course ([`crate::Course`]) with the road and walls of an OVol `Physics` record laid over a frame (the
//! section chain with its start planes, distances and centers, the splits, the grid, the AI line definitions, the
//! flags: [`crate::present::frame`]).
//!
//! * **the road**: every triangle of the record (no decimation, no per-section vertex or face budget: a section
//!   holds as many as it needs, past GT2's 9-bit index; [`crate::course::vertex_index`]), each with its surface
//!   (the record's code as GT2's, [`crate::surface`]), the lighting row of the frame's face under it (in a
//!   presented frame the record's own road shade as a class, [`shade_class`]) and the pit zone (the record's pit
//!   bits as GT2's zone bit 1);
//! * **the walls**: the record's, each turned to face the road: GT2's wall test is one-sided (a segment crossing the
//!   wall line from its front only), so a wall's ends are ordered with the road in front and its normal points at
//!   the road;
//! * **the lookup**: the whole course ([`Lookup::Whole`]: a spatial index over every face and wall).
//!
//! Positions are the record's meters times the scale, in GT2's course units (65,536 to the meter), quantized to
//! GT2's vertex step (1,024 units, 1/64 m) from each section's origin.
//!
//! Dropped from legacy: `build`, `build_at` and `build_aligned` (a record laid over a library track's own `.tro`
//! frame, risen to its heights: legacy's track-compiler courses; GT_Legacy presents every imported course from its
//! record alone), and the code map's side file (the record's `surfaces`, [`crate::surface`]).

use std::collections::HashMap;

use ovol::models::records::course::Physics;

use crate::course::{Course, CoursePoint, CourseSection, CourseVertex, FaceGrid, Lookup, RoadFace, Wall};

/// Course units per meter.
const UNITS: f64 = 65536.0;
/// A section's vertices are stored from `centre & ORIGIN_MASK`, in steps of 1,024 units.
const ORIGIN_MASK: i32 = 0xFFC0_0000u32 as i32;
const STEP: f64 = 1024.0;
/// The pit surface flag of a record whose code map names no flags (GT3 / GT4: 0x01; a map's `flags` say otherwise,
/// GT1 / GT2 records: zone bit 1, 0x02).
pub const PIT_FLAG: u8 = 0x01;

/// What [`build`] did (the proof sheet's numbers).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    /// Road triangles of the record, and the ones kept (the rest are degenerate at GT2's vertex step).
    pub triangles: usize,
    pub faces: usize,
    /// Triangles no section near them could hold (a vertex past an s16 step of 1/64 m from every candidate
    /// section's origin): lost to GT2's vertex form.
    pub unplaced: usize,
    /// The record's triangles that were not placed (their indices).
    pub unplaced_ids: Vec<u32>,
    /// Faces whose winding was turned for GT2's edge test.
    pub turned: usize,
    /// Faces on the pit surface (zone bit 1).
    pub pit_faces: usize,
    /// Walls of the record, kept, and turned to face the road; walls with road on neither side (kept as stored).
    pub walls: usize,
    pub walls_kept: usize,
    pub walls_turned: usize,
    pub walls_no_road: usize,
    /// Walls whose ends do not fit an s16 step from their section's origin (dropped).
    pub walls_unplaced: usize,
    /// The most vertices in one section (GT2's `.tro`: at most 512).
    pub max_section_vertices: usize,
    /// The largest distance from a point to its quantized place (meters, at the item's scale).
    pub max_error_m: f64,
    /// Legacy's `build_aligned` (not carried): the rise to a frame's heights, its probe points and residuals; 0 here.
    pub rise_m: f64,
    pub align_points: usize,
    pub residual_median_m: f64,
    pub residual_max_m: f64,
}

/// A point of the record (raw units) in meters at the item's scale, moved by `off` meters.
fn meters(p: &Physics, q: [i32; 3], scale: f64, off: [f64; 3]) -> [f64; 3] {
    let m = q.map(|x| x as f64 * p.unit_m * scale);
    [m[0] + off[0], m[1] + off[1], m[2] + off[2]]
}

fn units(m: [f64; 3]) -> [i64; 3] {
    m.map(|x| (x * UNITS).round() as i64)
}

/// The section nearest a point by its center (3D, so a bridge's faces go to the bridge's sections).
fn nearest(frame: &Course, u: [i64; 3]) -> usize {
    let mut best = (i128::MAX, 0usize);
    for (k, s) in frame.sections.iter().enumerate() {
        let d: i128 = (0..3).map(|a| ((s.centre[a] as i64 - u[a]) as i128).pow(2)).sum();
        if d < best.0 {
            best = (d, k);
        }
    }
    best.1
}

struct Sec {
    vertices: Vec<CourseVertex>,
    at: HashMap<[i16; 3], u16>,
    faces: Vec<RoadFace>,
    walls: Vec<Wall>,
}

impl Sec {
    /// The vertex of course point `u` in section `s` (None: too far from its origin for an s16 step).
    fn vertex(&mut self, s: &CourseSection, u: [i64; 3], err: &mut f64) -> Option<u16> {
        let o = [
            (s.centre[0] & ORIGIN_MASK) as i64,
            (s.centre[1] & ORIGIN_MASK) as i64,
            (s.centre[2] & ORIGIN_MASK) as i64,
        ];
        let v: [i64; 3] = std::array::from_fn(|a| ((u[a] - o[a]) as f64 / STEP).round() as i64);
        if v.iter().any(|&x| !(i16::MIN as i64 + 1..=i16::MAX as i64).contains(&x)) {
            return None;
        }
        for a in 0..3 {
            *err = err.max(((o[a] + v[a] * STEP as i64 - u[a]) as f64 / UNITS).abs());
        }
        let key = [v[0] as i16, v[2] as i16, v[1] as i16];
        if let Some(&i) = self.at.get(&key) {
            return Some(i);
        }
        if self.vertices.len() >= u16::MAX as usize {
            return None;
        }
        self.vertices.push(CourseVertex {
            x: key[0],
            z: key[1],
            y: key[2],
        });
        let i = (self.vertices.len() - 1) as u16;
        self.at.insert(key, i);
        Some(i)
    }
}

/// A road triangle's shade pair (`Physics::road_shade`) as GT2's shade class (the car's light row; the inverse of
/// [`ovol::models::records::course::ps1_class_shade`]): 2 under half the open sky, else 1 under half the sun,
/// else 0. Physics never reads it (only the car's light row does: render only).
pub fn shade_class(s: [u8; 2]) -> u8 {
    if s[1] < 128 {
        2
    } else if s[0] < 128 {
        1
    } else {
        0
    }
}

/// GT2's edge test of `80027974` for a triangle (x, z of its corners and the point): the four NCLIPs as the probe
/// makes them (the fourth corner = the third).
fn inside(p: (i64, i64), a: (i64, i64), b: (i64, i64), c: (i64, i64)) -> bool {
    let nclip = |p: (i64, i64), a: (i64, i64), b: (i64, i64)| {
        p.0 * a.1 + a.0 * b.1 + b.0 * p.1 - p.0 * b.1 - a.0 * p.1 - b.0 * a.1
    };
    let (n0, n1, n2, n3) = (nclip(p, a, b), nclip(p, c, b), nclip(p, c, c), nclip(p, a, c));
    n0 <= 0 && n1 >= 0 && n2 <= 0 && n3 >= 0
}

/// A flat grid over the road triangles (x, z in meters) for the walls' road-side test.
struct RoadGrid {
    cell: f64,
    tris: HashMap<(i64, i64), Vec<usize>>,
}

impl RoadGrid {
    fn new(pts: &[[f64; 3]], tris: &[[usize; 3]]) -> RoadGrid {
        let cell = 8.0;
        let mut g: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for (i, t) in tris.iter().enumerate() {
            let xs = t.map(|k| pts[k][0]);
            let zs = t.map(|k| pts[k][2]);
            let (x0, x1) = (
                (xs.iter().cloned().fold(f64::MAX, f64::min) / cell).floor() as i64,
                (xs.iter().cloned().fold(f64::MIN, f64::max) / cell).floor() as i64,
            );
            let (z0, z1) = (
                (zs.iter().cloned().fold(f64::MAX, f64::min) / cell).floor() as i64,
                (zs.iter().cloned().fold(f64::MIN, f64::max) / cell).floor() as i64,
            );
            for cx in x0..=x1 {
                for cz in z0..=z1 {
                    g.entry((cx, cz)).or_default().push(i);
                }
            }
        }
        RoadGrid { cell, tris: g }
    }

    /// Whether a road triangle lies under (x, z) within 3 m of height `y`.
    fn road_at(&self, pts: &[[f64; 3]], tris: &[[usize; 3]], x: f64, y: f64, z: f64) -> bool {
        let Some(list) = self
            .tris
            .get(&((x / self.cell).floor() as i64, (z / self.cell).floor() as i64))
        else {
            return false;
        };
        list.iter().any(|&i| {
            let [a, b, c] = tris[i].map(|k| pts[k]);
            let s = |p: [f64; 3], q: [f64; 3]| (q[0] - p[0]) * (z - p[2]) - (q[2] - p[2]) * (x - p[0]);
            let (d0, d1, d2) = (s(a, b), s(b, c), s(c, a));
            let hit = (d0 >= 0.0 && d1 >= 0.0 && d2 >= 0.0) || (d0 <= 0.0 && d1 <= 0.0 && d2 <= 0.0);
            hit && (a[1] - y).abs().min((b[1] - y).abs()).min((c[1] - y).abs()) < 3.0
        })
    }
}

/// The record's road and walls on `frame`, moved by `off` meters (after the scale): the rebase of a course presented
/// from its record ([`crate::present`]). `test_aid`: legacy's gate T form (`present::test_aid_files`, set with
/// `PSX_PRESENT_SHIFT_M`): the geometry worked unmoved and the move added to the units.
pub fn build_offset(frame: &Course, p: &Physics, scale: f64, off: [f64; 3], test_aid: bool) -> (Course, Report) {
    let mut rep = Report {
        triangles: p.road_tris.len(),
        walls: p.walls.len(),
        ..Default::default()
    };
    // gate T (`present::test_aid_files`): the geometry is worked unmoved and the move added to the units (whole
    // 64 m steps: exact), so two moved presentations differ by the move alone
    let (moff, uoff) = if test_aid {
        ([0.0; 3], off.map(|x| (x * UNITS).round() as i64))
    } else {
        (off, [0i64; 3])
    };
    let un = |m: [f64; 3]| -> [i64; 3] {
        let u = units(m);
        [u[0] + uoff[0], u[1] + uoff[1], u[2] + uoff[2]]
    };
    let pts: Vec<[f64; 3]> = p.road_points.iter().map(|&q| meters(p, q, scale, moff)).collect();
    let mut secs: Vec<Sec> = frame
        .sections
        .iter()
        .map(|_| Sec {
            vertices: Vec::new(),
            at: HashMap::new(),
            faces: Vec::new(),
            walls: Vec::new(),
        })
        .collect();
    let mut err = 0f64;
    let tris: Vec<[usize; 3]> = p.road_tris.iter().map(|t| t.map(|k| k as usize)).collect();
    // a frame with no road of its own (a course presented from its record alone): no lighting rows to take
    let frame_road = frame.sections.iter().any(|s| !s.faces.is_empty());
    let map = crate::surface::CodeMap::of(p);
    let kinds = map.gt2;
    let pit_mask = u32::from(map.pit_mask);
    for (i, t) in tris.iter().enumerate() {
        let u = t.map(|k| un(pts[k]));
        let c: [i64; 3] = std::array::from_fn(|a| (u[0][a] + u[1][a] + u[2][a]) / 3);
        // the section: the nearest by center whose origin holds the triangle, else the next nearest that does
        let mut order: Vec<usize> = (0..frame.sections.len()).collect();
        let first = nearest(frame, c);
        order.swap(0, first);
        let mut placed = false;
        for &s in order.iter().take(8) {
            let sec = &frame.sections[s];
            let mut e = err;
            let mut v = [0u16; 3];
            let mut ok = true;
            // (try without touching the section: the vertices are added only when all three fit)
            for k in 0..3 {
                let o = [
                    (sec.centre[0] & ORIGIN_MASK) as i64,
                    (sec.centre[2] & ORIGIN_MASK) as i64,
                    (sec.centre[1] & ORIGIN_MASK) as i64,
                ];
                let q = [u[k][0] - o[0], u[k][2] - o[1], u[k][1] - o[2]];
                if q.iter()
                    .any(|&d| (d as f64 / STEP).round().abs() > i16::MAX as f64 - 1.0)
                {
                    ok = false;
                }
            }
            if !ok {
                continue;
            }
            for k in 0..3 {
                v[k] = secs[s].vertex(sec, u[k], &mut e).expect("checked");
            }
            err = e;
            // GT2's winding: the centroid passes the edge test
            let vx = |k: u16| {
                let q = secs[s].vertices[k as usize];
                (q.x as i64, q.z as i64)
            };
            let (a, b, cc) = (vx(v[0]), vx(v[1]), vx(v[2]));
            let area = (b.0 - a.0) * (cc.1 - a.1) - (b.1 - a.1) * (cc.0 - a.0);
            if area == 0 {
                placed = true;
                break;
            }
            let o = [
                (sec.centre[0] & ORIGIN_MASK) as i64,
                (sec.centre[2] & ORIGIN_MASK) as i64,
            ];
            let pc = ((c[0] - o[0]) >> 10, (c[2] - o[1]) >> 10);
            if !inside(pc, a, b, cc) {
                v.swap(1, 2);
                rep.turned += 1;
            }
            // the lighting row of the frame's face under the centroid (the import's light), else the record's own
            // shade as a class (S6: every title's road shade reaches the race; render only)
            let shade = if frame_road {
                let hit = frame.probe(
                    s as u16,
                    CoursePoint {
                        x: c[0] as i32,
                        y: c[1] as i32,
                        z: c[2] as i32,
                    },
                );
                if hit.height == 0x7FFF_FFFF { 0 } else { hit.shade }
            } else {
                p.road_shade.get(i).map_or(0, |&s| shade_class(s))
            };
            let pit = p.road_flags.get(i).is_some_and(|&f| f as u32 & pit_mask != 0);
            rep.pit_faces += pit as usize;
            secs[s].faces.push(RoadFace {
                v: [v[0], v[1], v[2], v[2]],
                quad: false,
                surface: kinds[p.road_surface.get(i).copied().unwrap_or(0) as usize],
                shade,
                zone: if pit { 2 } else { 0 },
            });
            rep.faces += 1;
            placed = true;
            break;
        }
        if !placed {
            rep.unplaced += 1;
            rep.unplaced_ids.push(i as u32);
        }
    }
    // the walls, each facing the road
    let grid = RoadGrid::new(&pts, &tris);
    for w in &p.walls {
        let (a, b) = (meters(p, w.a, scale, moff), meters(p, w.b, scale, moff));
        let (dx, dz) = (b[0] - a[0], b[2] - a[2]);
        let len = (dx * dx + dz * dz).sqrt();
        if len < 1e-6 {
            continue;
        }
        // the front of GT2's wall test: (bz - az, ax - bx); the road side by a look 0.75 m either side of the
        // middle (at the feet's height)
        let front = [dz / len, -dx / len];
        let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0, (a[2] + b[2]) / 2.0];
        let side = |s: f64| {
            grid.road_at(
                &pts,
                &tris,
                mid[0] + front[0] * 0.75 * s,
                mid[1],
                mid[2] + front[1] * 0.75 * s,
            )
        };
        let (f, bk) = (side(1.0), side(-1.0));
        let (a, b) = match (f, bk) {
            (true, false) | (true, true) => (a, b),
            (false, true) => {
                rep.walls_turned += 1;
                (b, a)
            }
            (false, false) => {
                rep.walls_no_road += 1;
                (a, b)
            }
        };
        let (ua, ub) = (un(a), un(b));
        let c: [i64; 3] = std::array::from_fn(|k| (ua[k] + ub[k]) / 2);
        let s = nearest(frame, c);
        let sec = &frame.sections[s];
        let mut e = err;
        let (Some(ia), Some(ib)) = (secs[s].vertex(sec, ua, &mut e), secs[s].vertex(sec, ub, &mut e)) else {
            rep.walls_unplaced += 1;
            continue;
        };
        err = e;
        // GT2's stored normal: the unit vector against the front (x, z), 4.12 (every GT2 disc wall: Laguna Seca 647
        // of 648, the other one square; Tahiti Road 1,121 of 1,121; High Speed Ring 866 of 866; examples/
        // native_course_check.rs in ovol-games)
        let (dx, dz) = (b[0] - a[0], b[2] - a[2]);
        let l = (dx * dx + dz * dz).sqrt();
        let n = [(-dz / l * 4096.0).round() as i16, (dx / l * 4096.0).round() as i16];
        secs[s].walls.push(Wall {
            a: ia,
            b: ib,
            normal: n,
        });
        rep.walls_kept += 1;
    }
    rep.max_error_m = err;
    let sections = frame
        .sections
        .iter()
        .zip(secs)
        .map(|(f, s)| {
            rep.max_section_vertices = rep.max_section_vertices.max(s.vertices.len());
            // every face in the grid's first cell: the whole-course index takes the faces the grid lists
            let all: Vec<u32> = (0..s.faces.len() as u32).collect();
            let mut cells = vec![Vec::new(); 16];
            cells[0] = all;
            CourseSection {
                vertices: s.vertices,
                faces: s.faces,
                grid: FaceGrid {
                    origin: [i16::MIN, i16::MIN],
                    shift: [15, 15],
                    cells,
                },
                walls: s.walls,
                ..f.clone()
            }
        })
        .collect();
    let c = Course {
        sections,
        lookup: Lookup::Whole,
        index: Default::default(),
        ..frame.clone()
    };
    (c, rep)
}

#[cfg(test)]
mod tests;
