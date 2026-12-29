//! A course's physics record from its runway and its AI file:
//!
//! * the road: every RNW4 triangle with its surface code (low byte) and flag byte (high byte); points welded and
//!   stored as integers at the finest power-of-two unit that holds the course ([`unit_for`]), first-use order;
//!   triangles that weld flat are dropped; each triangle's route section is the one its center is in;
//! * walls: GT4's own (RNW4 table 11's loops, as segments); the welded road's open edges when a course has none;
//! * sections: RNW4's in distance order, each the middle point of its cross-section and the direction square to it;
//! * timing: the start line, then GT4's split points (checkpoint set 0; a route that does not close gets its finish
//!   at the lap length as the last split);
//! * the grid from RNW4's start slots (1/65536 m), the heading of the first;
//! * AI lines from the `.ad` (x mirrored into the course frame); an `.ad` without the line block gives none and is
//!   named by reference ([`Physics::ai_file`]);
//! * the surface codes the road uses with their grounds (8 and 9 not proved).

use std::collections::{BTreeMap, BTreeSet};

use ovol::models::records::course::{
    AiLine, AiNode, Ground, InputRef, Physics, RouteSection, SurfaceCode, Surfaces, TimingLine, Wall,
};

use super::ad;
use super::rnw4::Rnw4;

/// Distance units of the route, timing and grid: GT2's 1/65536 m, so every title's raw distance reads alike.
pub const DIST_UNITS: f64 = 65536.0;

/// A route section: a point on the route, the direction it runs, its distance from the start.
#[derive(Clone, Debug)]
pub struct Section {
    pub point: [f32; 3],
    pub dir: [f32; 3],
    pub dist_m: f64,
}

/// The finest power-of-two unit (meters) at which every coordinate up to `max_abs` meters fits an i32 with room to
/// spare (2^-24 m at most fine, 2^-10 m at most coarse).
pub fn unit_for(max_abs: f64) -> f64 {
    let mut k = 24;
    while k > 10 && max_abs * 2f64.powi(k) >= f64::from(1u32 << 30) {
        k -= 1;
    }
    2f64.powi(-k)
}

/// The open edges of a triangle mesh (edges of exactly one triangle): (a, b, the triangle's third point) in the
/// triangle's winding, sorted by edge.
fn open_edges(tris: &[[u32; 3]]) -> Vec<(u32, u32, u32)> {
    type Edge = (u32, u32, u32);
    let mut count: BTreeMap<(u32, u32), (u32, Edge)> = BTreeMap::new();
    for t in tris {
        for k in 0..3 {
            let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
            if a == b {
                continue;
            }
            count.entry((a.min(b), a.max(b))).or_insert((0, (a, b, c))).0 += 1;
        }
    }
    count.into_values().filter(|(n, _)| *n == 1).map(|(_, e)| e).collect()
}

/// The section a point is in: the nearest whose start plane it is past, else the nearest.
fn nearest(sections: &[Section], p: [f32; 3]) -> usize {
    let d2 = |s: &Section| (s.point[0] - p[0]).powi(2) + (s.point[2] - p[2]).powi(2);
    let past = |s: &Section| (p[0] - s.point[0]) * s.dir[0] + (p[2] - s.point[2]) * s.dir[2] >= 0.0;
    let best = |f: &dyn Fn(&Section) -> bool| {
        (0..sections.len())
            .filter(|&i| f(&sections[i]))
            .min_by(|&a, &b| d2(&sections[a]).total_cmp(&d2(&sections[b])))
    };
    best(&past).or_else(|| best(&|_| true)).unwrap_or(0)
}

/// RNW4's sections in distance order: the middle point, the direction across which the section's three points lie.
/// GT4 takes a place's distance from the quads between one cross-section's points and the next's (003E6610), so
/// the start plane is the line through the outer two; they lie left and right of the travel direction on every course.
/// Until data version 19 the direction was the one to the next section's middle point. That point is the middle of
/// the ground, run-off and all: at a wide gravel trap it lies far off the road, and the planes there stood up to 80
/// degrees askew (Motegi 67, Seoul 65, the Sarthe 51).
pub fn sections(r: &Rnw4) -> Vec<Section> {
    let mut rs = r.sections.clone();
    rs.sort_by(|a, b| a.1.total_cmp(&b.1));
    let n = rs.len();
    (0..n)
        .map(|i| {
            let [a, p, c] = rs[i].0;
            let (mut dx, mut dz) = (c[2] - a[2], a[0] - c[0]);
            if dx == 0.0 && dz == 0.0 {
                // (no width: toward the next)
                let q = rs[(i + 1) % n].0[1];
                (dx, dz) = (q[0] - p[0], q[2] - p[2]);
            }
            let l = (dx * dx + dz * dz).sqrt().max(1e-6);
            Section {
                point: p,
                dir: [dx / l, 0.0, dz / l],
                dist_m: f64::from(rs[i].1),
            }
        })
        .collect()
}

/// What a surface code is (the record keeps GT4's own numbers): 0, 7, 9 tarmac; 1, 10, 11,
/// 12 kerb; 2 grass; 3 gravel; 4 sand; 8 off road; 5, 13, 14 dirt; the wet forms 20 tarmac, 21 kerb, 22 tarmac.
fn ground(code: u8) -> Ground {
    match code {
        0 | 7 | 9 | 20 | 22 => Ground::Tarmac,
        1 | 10 | 11 | 12 | 21 => Ground::Kerb,
        2 => Ground::Grass,
        3 => Ground::Gravel,
        4 => Ground::Sand,
        8 => Ground::Offroad,
        5 | 13 | 14 => Ground::Dirt,
        _ => Ground::Unknown,
    }
}

/// The codes whose meaning is a lead only.
const UNPROVED: [u8; 2] = [8, 9];

/// Whether a route closes on itself: its first and last sections within four mean section spacings (at least 1 m),
/// or one long last section that runs on to the first.
fn closes(p: &Physics) -> bool {
    let n = p.sections.len();
    if n < 3 {
        return false;
    }
    let (a, b) = (p.sections[0].plane_point, p.sections[n - 1].plane_point);
    let gap = f64::from(((a[0] - b[0]).powi(2) + (a[2] - b[2]).powi(2)).sqrt());
    let spacing = p.length_m / n as f64;
    gap <= 4.0 * spacing.max(1.0) || p.last_section_closes()
}

/// A runway triangle's shade as `Physics::road_shade` holds it: (a, b) on 0..255, a the corners' mean shade byte
/// (+0x0E, / 255), b the corners' mean sky (+0x0F low 7 bits, / 127). None: a corner has no vertex bytes.
pub fn tri_shade(r: &Rnw4, t: &super::rnw4::Tri) -> Option<[u8; 2]> {
    let c = t.v.map(|k| r.vshade.get(usize::from(k)).copied());
    let c = [c[0]?, c[1]?, c[2]?];
    let a: u32 = c.iter().map(|x| u32::from(x[0])).sum();
    let b: u32 = c.iter().map(|x| u32::from(x[1] & 0x7F)).sum();
    Some([((a + 1) / 3) as u8, ((b * 255 + 3 * 127 / 2) / (3 * 127)) as u8])
}

fn timing(dist_m: f64, kind: u8) -> TimingLine {
    TimingLine {
        kind,
        dist_m,
        raw: (dist_m * DIST_UNITS).round() as i64,
    }
}

/// The course's AI file when its lines do not read: the input it is (`ad_input`: its number in the origin and its
/// SHA-256).
pub type AiFile = Option<InputRef>;

/// The physics record of course `id`: its runway `r`, the runway's bytes `rnw4` (for the checkpoint sets), its AI
/// file `ad` and that file's input reference (used when the lines do not read).
pub fn physics(id: &str, r: &Rnw4, rnw4: &[u8], ad: Option<&[u8]>, ad_input: AiFile) -> Physics {
    let secs = sections(r);
    let walls_f: Vec<([f32; 3], [f32; 3])> = r
        .wall_loops()
        .iter()
        .flat_map(|l| l.windows(2).map(|w| (w[0], w[1])).collect::<Vec<_>>())
        .collect();
    let max_abs = r
        .verts
        .iter()
        .flatten()
        .chain(walls_f.iter().flat_map(|(a, b)| a.iter().chain(b.iter())))
        .fold(0f64, |m, &x| m.max(f64::from(x).abs()));
    let unit = unit_for(max_abs);
    let q = |p: &[f32; 3]| -> [i32; 3] { p.map(|x| (f64::from(x) / unit).round() as i32) };
    let mut index: BTreeMap<[i32; 3], u32> = BTreeMap::new();
    let mut points: Vec<[i32; 3]> = Vec::new();
    let remap: Vec<u32> = r
        .verts
        .iter()
        .map(|p| {
            *index.entry(q(p)).or_insert_with(|| {
                points.push(q(p));
                points.len() as u32 - 1
            })
        })
        .collect();
    let (mut tris, mut surface, mut flags, mut section) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut shade = Vec::new();
    for t in &r.tris {
        let w = t.v.map(|k| remap[usize::from(k)]);
        if w[0] == w[1] || w[1] == w[2] || w[0] == w[2] {
            continue;
        }
        let pts = r.tri_points(t);
        let c: [f32; 3] = std::array::from_fn(|a| (0..3).map(|k| pts[k][a]).sum::<f32>() / 3.0);
        tris.push(w);
        surface.push(t.kind());
        flags.push((t.surface >> 8) as u8);
        section.push(nearest(&secs, c) as u16);
        if let Some(x) = tri_shade(r, t) {
            shade.push(x);
        }
    }
    let mut walls = Vec::new();
    let mut wall = |a: [i32; 3], b: [i32; 3], toward: Option<[i32; 3]>| {
        let (dx, dz) = (f64::from(b[0] - a[0]), f64::from(b[2] - a[2]));
        let len = (dx * dx + dz * dz).sqrt();
        if len == 0.0 {
            return;
        }
        let mut n = [-dz / len, dx / len];
        if let Some(c) = toward {
            let (mx, mz) = (f64::from(a[0] + b[0]) / 2.0, f64::from(a[2] + b[2]) / 2.0);
            if n[0] * (f64::from(c[0]) - mx) + n[1] * (f64::from(c[2]) - mz) < 0.0 {
                n = [-n[0], -n[1]];
            }
        }
        let mid = [
            ((f64::from(a[0]) + f64::from(b[0])) / 2.0 * unit) as f32,
            0.0,
            ((f64::from(a[2]) + f64::from(b[2])) / 2.0 * unit) as f32,
        ];
        walls.push(Wall {
            a,
            b,
            normal: [(n[0] * 4096.0).round() as i32, (n[1] * 4096.0).round() as i32],
            section: nearest(&secs, mid) as u16,
        });
    };
    if walls_f.is_empty() {
        let pt = |i: u32| points[i as usize];
        for (a, b, c) in open_edges(&tris) {
            wall(pt(a), pt(b), Some(pt(c)));
        }
    } else {
        for (a, b) in &walls_f {
            wall(q(a), q(b), None);
        }
    }
    let n = secs.len();
    let sections = secs
        .iter()
        .enumerate()
        .map(|(i, s)| RouteSection {
            prev: if i == 0 { (n - 1) as u16 } else { (i - 1) as u16 },
            next: if i + 1 == n { 0 } else { (i + 1) as u16 },
            start_m: s.dist_m,
            dist_raw: (s.dist_m * DIST_UNITS).round() as i64,
            plane_point: s.point,
            plane_normal: s.dir,
        })
        .collect();
    // the AI lines; an `.ad` without its line block gives none, the file named instead
    let (ai_lines, ai_file) = match ad.map(ad::lines) {
        Some(Ok(l)) => (
            l.into_iter()
                .map(|(kind, nodes)| AiLine {
                    kind,
                    nodes: nodes
                        .iter()
                        .map(|n| AiNode {
                            arc: n.radius != 0.0,
                            position_m: [-n.x, n.z],
                            radius_m: n.radius,
                            raw: [n.x, n.z, n.radius, n.heading]
                                .iter()
                                .map(|f| f.to_bits() as i32)
                                .collect(),
                        })
                        .collect(),
                })
                .collect(),
            None,
        ),
        Some(Err(_)) => (Vec::new(), ad_input),
        None => (Vec::new(), None),
    };
    let used: BTreeSet<u8> = surface.iter().copied().collect();
    let codes = used
        .iter()
        .map(|&code| {
            let g = ground(code);
            SurfaceCode {
                code,
                ground: g,
                proved: g != Ground::Unknown && !UNPROVED.contains(&code),
            }
        })
        .collect();
    let length_m = f64::from(r.length);
    // every triangle's shade, or none
    let road_shade = if shade.len() == tris.len() { shade } else { Vec::new() };
    let mut p = Physics {
        id: id.into(),
        length_m,
        length_raw: (length_m * DIST_UNITS).round() as i64,
        unit_m: unit,
        road_points: points,
        road_tris: tris,
        road_surface: surface,
        road_flags: flags,
        road_section: section,
        walls,
        sections,
        timing: vec![timing(0.0, 0)],
        grid: r
            .grid
            .iter()
            .map(|g| [g[0], g[1], g[2]].map(|x| (f64::from(x) * DIST_UNITS).round() as i32))
            .collect(),
        starts: Vec::new(),
        grid_unit_m: 1.0 / DIST_UNITS,
        grid_heading_raw: r
            .grid
            .first()
            .map_or(0, |g| (f64::from(g[3]) / std::f64::consts::TAU * 4096.0).round() as i32),
        ai_lines,
        surfaces: Some(Surfaces {
            codes,
            zones: Vec::new(),
        }),
        route_marks: None,
        pit_lines: None,
        ai_file,
        sector_sets: Vec::new(),
        road_shade,
        snow: false,
    };
    p.seat_walls();
    let mut splits = super::rnw4::splits(rnw4, r.length);
    if !splits.is_empty() {
        if !closes(&p) {
            splits.push(p.length_m);
        }
        p.timing.extend(splits.into_iter().map(|d| timing(d, 1)));
    }
    p
}

#[cfg(test)]
mod tests;
