//! A GT3 course's physics straight from its course file:
//!
//! * the road: every GTRW piece's triangles with the game's surface and flag words, points welded and stored as
//!   integers at the finest power-of-two unit that holds the course ([`unit_for`]);
//! * the route sections: GTRW's cross lines in distance order, their normal the opposite of the stored direction
//!   (it points against the travel), their height the nearest wall point's;
//! * the walls: GTRW's stored wall loops, each closed back to its first point;
//! * the lap length: GTRW's own (+0x18), else the cross lines';
//! * the timing: the start line and GT3's sector lines (the marks of kind 2 in group 0, at most 3: [`splits`]);
//! * the grid: GT3's start places, each at the road's height under it ([`grid_on_road`]);
//! * the AI lines (slot 0x7C): the game's line numbers, positions in the course's axes (x mirrored), GT3's arcs cut
//!   into parts of at most [`ARC_PART_DEG`] ([`ai_lines`]), each line turned to start past the lap line
//!   ([`from_lap_start`]);
//! * GT3's surface codes, its marks and start places, and its pit lines;
//! * each road triangle's shade (`Physics::road_shade`): the GTRW road vertices' A (+0x0C, the sun) and B (+0x0E,
//!   the open sky) words, the corners' mean ([`tri_shade`]);
//! * every marker list as a sector set ([`sector_sets`]: timing gates, the data logger's lines, the unread start and
//!   finish copies), as stored.

use std::collections::BTreeMap;

use ovol::format::Error;
use ovol::models::records::course::{
    AiLine, AiNode, Ground, Physics, PitLines, RouteMark, RouteMarks, RouteSection, SectorKind, SectorLine, SectorSet,
    StartPoint, SurfaceCode, Surfaces, TimingLine, Wall, Zone, ZoneBit,
};

use super::file::{AiNode3, CourseFile, Road};

/// GT2's distance units (1/65536 m), for distances and the grid.
pub const DIST_UNITS: f64 = 65536.0;
/// The most sector lines GT3 reads.
pub const MAX_SPLITS: usize = 3;
/// The largest part of a GT3 arc one canonical arc node carries (degrees).
pub const ARC_PART_DEG: f64 = 45.0;

/// A float road: points (meters), triangles, per triangle the surface and flags.
#[derive(Clone, Debug, Default)]
pub struct FloatRoad {
    pub points: Vec<[f32; 3]>,
    pub tris: Vec<[u32; 3]>,
    pub surface: Vec<u8>,
    pub flags: Vec<u8>,
    /// Per triangle (a, b) as `Physics::road_shade` holds them ([`tri_shade`]); empty: none.
    pub shade: Vec<[u8; 2]>,
}

/// A GTRW triangle's shade from its corners' (A, B) words (0xFFFF = 1): each the corners' mean on 0..255. On the
/// point-light courses (`point_lights`) A holds lamp numbers, so a = b (the sky's reach stands for both).
pub fn tri_shade(corners: [[u16; 2]; 3], point_lights: bool) -> [u8; 2] {
    let mean = |k: usize| {
        let s: u32 = corners.iter().map(|c| u32::from(c[k])).sum();
        // (s / 3) / 65535 x 255, rounded
        ((u64::from(s) * 255 + 3 * 65535 / 2) / (3 * 65535)) as u8
    };
    let b = mean(1);
    [if point_lights { b } else { mean(0) }, b]
}

/// A route section: a point of its start plane, its normal, its distance from the start.
#[derive(Clone, Debug)]
pub struct FloatSection {
    pub point: [f32; 3],
    pub dir: [f32; 3],
    pub dist_m: f64,
}

/// The finest power-of-two unit (meters) at which every coordinate up to `max_abs` meters fits an i32 with room
/// (2^-24 m at the finest, 2^-10 m at the coarsest).
pub fn unit_for(max_abs: f64) -> f64 {
    let mut k = 24;
    while k > 10 && max_abs * 2f64.powi(k) >= f64::from(1u32 << 30) {
        k -= 1;
    }
    2f64.powi(-k)
}

/// The section a point is in: the nearest whose start plane it is past, else the nearest.
fn nearest(sections: &[FloatSection], p: [f32; 3]) -> usize {
    let d2 = |s: &FloatSection| (s.point[0] - p[0]).powi(2) + (s.point[2] - p[2]).powi(2);
    let past = |s: &FloatSection| (p[0] - s.point[0]) * s.dir[0] + (p[2] - s.point[2]) * s.dir[2] >= 0.0;
    let best = |f: &dyn Fn(&FloatSection) -> bool| {
        (0..sections.len())
            .filter(|&i| f(&sections[i]))
            .min_by(|&a, &b| d2(&sections[a]).total_cmp(&d2(&sections[b])))
    };
    best(&past).or_else(|| best(&|_| true)).unwrap_or(0)
}

/// GT3's sector lines: the marks of kind 2 in group 0 in the file's order, the first [`MAX_SPLITS`], those strictly
/// inside the lap, ascending.
pub fn splits(marks: &[(u16, u16, f32)], length_m: f64) -> Vec<f64> {
    let mut v: Vec<f64> = marks
        .iter()
        .filter(|m| m.0 == 2 && m.1 == 0)
        .take(MAX_SPLITS)
        .map(|m| f64::from(m.2))
        .filter(|d| d.is_finite() && *d > 0.0 && *d < length_m)
        .collect();
    v.sort_by(f64::total_cmp);
    v.dedup();
    v
}

/// GT3's markers (GTRW +0x24 {u16 type, u16 key, f32 lap distance m}) as sector sets: one set per (type, key) in
/// the order the file first names it, its lines in the file's order, nothing dropped or sorted. Type 2 key 0 = the
/// timing gates (`getGatePosition`), type 2 key 1 = the data logger's sector lines (`getLoggerSectorCount` /
/// `Position`), type 0 / 1 = start / finish copies the game never reads.
pub fn sector_sets(marks: &[(u16, u16, f32)]) -> Vec<SectorSet> {
    let mut out: Vec<SectorSet> = Vec::new();
    for &(ty, key, d) in marks {
        let line = SectorLine {
            dist_m: f64::from(d),
            raw: d.to_bits(),
        };
        match out.iter_mut().find(|s| s.tag == [ty, key]) {
            Some(s) => s.lines.push(line),
            None => out.push(SectorSet {
                kind: match (ty, key) {
                    (2, 0) => SectorKind::Splits,
                    (2, 1) => SectorKind::Logger,
                    (0, _) => SectorKind::Start,
                    (1, _) => SectorKind::Finish,
                    _ => SectorKind::Unknown,
                },
                tag: [ty, key],
                section: None,
                lines: vec![line],
            }),
        }
    }
    out
}

/// The height of triangle a, b, c at x, z (None outside it or seen edge on).
fn height_at(a: [f32; 3], b: [f32; 3], c: [f32; 3], x: f32, z: f32) -> Option<f32> {
    let d = (b[2] - c[2]) * (a[0] - c[0]) + (c[0] - b[0]) * (a[2] - c[2]);
    if d.abs() < 1e-9 {
        return None;
    }
    let l1 = ((b[2] - c[2]) * (x - c[0]) + (c[0] - b[0]) * (z - c[2])) / d;
    let l2 = ((c[2] - a[2]) * (x - c[0]) + (a[0] - c[0]) * (z - c[2])) / d;
    let l3 = 1.0 - l1 - l2;
    let e = -1e-5;
    (l1 >= e && l2 >= e && l3 >= e).then(|| l1 * a[1] + l2 * b[1] + l3 * c[1])
}

/// GT3's start places with y the road's height under each (the road triangle under x, z nearest the stored y; a
/// place with no road under it keeps its y). GT3 reads a place's y only as where its ground query starts.
pub fn grid_on_road(starts: &[[f32; 4]], road: &FloatRoad) -> Vec<[f32; 4]> {
    starts
        .iter()
        .map(|g| {
            let mut best: Option<f32> = None;
            for t in &road.tris {
                let [a, b, c] = t.map(|k| road.points[k as usize]);
                let Some(h) = height_at(a, b, c, g[0], g[2]) else {
                    continue;
                };
                if best.is_none_or(|y| (h - g[1]).abs() < (y - g[1]).abs()) {
                    best = Some(h);
                }
            }
            [g[0], best.unwrap_or(g[1]), g[2], g[3]]
        })
        .collect()
}

/// A closed line turned to start at its first node past the lap line: a node's lap distance is its nearest route
/// section's, the line is turned at its one drop of over half a lap (none, or more than one: as it is).
pub fn from_lap_start(nodes: &mut [AiNode], sections: &[FloatSection], length_m: f64) {
    if nodes.len() < 3 || sections.is_empty() || length_m <= 0.0 {
        return;
    }
    let dist = |n: &AiNode| {
        let (x, z) = (n.position_m[0], n.position_m[1]);
        sections
            .iter()
            .min_by(|a, b| {
                ((a.point[0] - x).powi(2) + (a.point[2] - z).powi(2))
                    .total_cmp(&((b.point[0] - x).powi(2) + (b.point[2] - z).powi(2)))
            })
            .map_or(0.0, |s| s.dist_m)
    };
    let d: Vec<f64> = nodes.iter().map(dist).collect();
    let drops: Vec<usize> = (1..d.len()).filter(|&i| d[i - 1] - d[i] > length_m / 2.0).collect();
    if let [i] = drops[..] {
        nodes.rotate_left(i);
    }
}

/// A GT3 point's position in the course's axes (meters).
fn pos(n: &AiNode3) -> [f64; 2] {
    [-f64::from(n.x) / 4096.0, f64::from(n.z) / 4096.0]
}

/// The cut points of GT3's arc from `a` (heading word `angle`, signed radius `r` meters) to the next point `b`.
pub fn arc_cuts(a: [f64; 2], angle: i32, r: f64, b: [f64; 2]) -> Vec<[f64; 2]> {
    let h = f64::from(angle as u32 & 0xFFFF) / 4096.0 * std::f64::consts::TAU;
    // (`libm`: the lines made of these points are the same on every platform)
    let t = [libm::sin(h), libm::cos(h)];
    let c = [a[0] + r * t[1], a[1] - r * t[0]];
    let (a0, a1) = (libm::atan2(a[1] - c[1], a[0] - c[0]), libm::atan2(b[1] - c[1], b[0] - c[0]));
    let s = if -(a[1] - c[1]) * t[0] + (a[0] - c[0]) * t[1] >= 0.0 {
        1.0
    } else {
        -1.0
    };
    let mut d = (a1 - a0) * s;
    while d < 0.0 {
        d += std::f64::consts::TAU;
    }
    while d >= std::f64::consts::TAU {
        d -= std::f64::consts::TAU;
    }
    let k = (d.to_degrees() / ARC_PART_DEG - 1e-9).ceil().max(1.0) as usize;
    (1..k)
        .map(|j| a0 + s * d * j as f64 / k as f64)
        .map(|q| [c[0] + r.abs() * libm::cos(q), c[1] + r.abs() * libm::sin(q)])
        .collect()
}

fn line_nodes(kind: usize, nodes: &[AiNode3]) -> Vec<AiNode> {
    let raw = |n: &AiNode3| AiNode {
        arc: n.ty & 0xFF != 0,
        position_m: pos(n).map(|x| x as f32),
        radius_m: n.radius as f32 / 4096.0,
        raw: vec![n.ty, n.x, n.z, n.radius, n.angle],
    };
    if kind == 4 || kind == 5 {
        return nodes.iter().map(raw).collect();
    }
    let n = nodes.len();
    let mut out = Vec::with_capacity(n);
    for (i, a) in nodes.iter().enumerate() {
        let mut node = raw(a);
        let r = f64::from(a.radius) / 4096.0;
        if !node.arc || r == 0.0 {
            node.arc = false;
            node.radius_m = 0.0;
            out.push(node);
            continue;
        }
        out.push(node);
        let b = &nodes[(i + 1) % n];
        for p in arc_cuts(pos(a), a.angle, r, pos(b)) {
            out.push(AiNode {
                arc: true,
                position_m: p.map(|x| x as f32),
                radius_m: r as f32,
                raw: Vec::new(),
            });
        }
    }
    out
}

/// GT3's AI lines as canonical lines: the game's line numbers as kinds; the side map (5) and the pit stop line (4)
/// node for node, the other lines' arcs cut into parts.
pub fn ai_lines(lines: &[(usize, Vec<AiNode3>)]) -> Vec<AiLine> {
    lines
        .iter()
        .filter(|(_, n)| !n.is_empty())
        .map(|(k, n)| AiLine {
            kind: *k as u8,
            nodes: line_nodes(*k, n),
        })
        .collect()
}

/// GT3's surface codes and flag bits (material 7 is paved road, 4 Laguna's sand; the flag word's pit and wet bits).
pub fn surfaces() -> Surfaces {
    let code = |code: u8, ground: Ground| SurfaceCode {
        code,
        ground,
        proved: ground != Ground::Unknown,
    };
    Surfaces {
        codes: vec![
            code(0, Ground::Tarmac),
            code(1, Ground::Kerb),
            code(2, Ground::Grass),
            code(3, Ground::Gravel),
            code(4, Ground::Sand),
            code(5, Ground::Dirt),
            code(7, Ground::Tarmac),
            code(8, Ground::Unknown),
            code(9, Ground::Tarmac),
            code(10, Ground::Tarmac),
            code(11, Ground::Tarmac),
        ],
        zones: vec![
            ZoneBit {
                bit: 0x01,
                zone: Zone::Pit,
            },
            ZoneBit {
                bit: 0x02,
                zone: Zone::Wet,
            },
            ZoneBit {
                bit: 0x04,
                zone: Zone::Unknown,
            },
            ZoneBit {
                bit: 0x08,
                zone: Zone::Covered,
            },
            ZoneBit {
                bit: 0x10,
                zone: Zone::Unknown,
            },
        ],
    }
}

/// GT3's pit lines: line 3 the pit lane line, line 4 the pit stop line, car i's box n - 4 - i.
pub const PIT_LINES: PitLines = PitLines {
    path: 3,
    stops: 4,
    first_box_from_end: 4,
};

/// Whether the route closes on itself: its last start plane within four section spacings of its first.
fn closes(sections: &[RouteSection], length_m: f64) -> bool {
    let n = sections.len();
    if n < 3 {
        return false;
    }
    let (a, b) = (sections[0].plane_point, sections[n - 1].plane_point);
    let gap = f64::from(((a[0] - b[0]).powi(2) + (a[2] - b[2]).powi(2)).sqrt());
    let spacing = length_m / n as f64;
    gap <= 4.0 * spacing.max(1.0)
}

/// The route sections and the lap length of a road (GTRW's length `gtrw_m`).
pub fn sections(road: &Road, gtrw_m: Option<f32>) -> (Vec<FloatSection>, f64) {
    let mut segs: Vec<[f32; 8]> = road.segments.clone();
    segs.sort_by(|a, b| a[4].total_cmp(&b[4]));
    let y_at = |x: f32, z: f32| {
        road.points
            .iter()
            .min_by(|a, b| {
                ((a.0[0] - x).powi(2) + (a.0[2] - z).powi(2)).total_cmp(&((b.0[0] - x).powi(2) + (b.0[2] - z).powi(2)))
            })
            .map_or(0.0, |p| p.0[1])
    };
    let sections: Vec<FloatSection> = segs
        .iter()
        .map(|s| {
            let (x, z) = ((s[0] + s[2]) / 2.0, (s[1] + s[3]) / 2.0);
            FloatSection {
                point: [x, y_at(x, z), z],
                dir: [-s[5], 0.0, -s[6]],
                dist_m: f64::from(s[4]),
            }
        })
        .collect();
    let frame_m = match (sections.first(), sections.last()) {
        (Some(a), Some(b)) => {
            b.dist_m + f64::from((a.point[0] - b.point[0]).powi(2) + (a.point[2] - b.point[2]).powi(2)).sqrt()
        }
        _ => 0.0,
    };
    let length_m = gtrw_m.filter(|l| *l > 0.0).map_or(frame_m, f64::from);
    (sections, length_m)
}

/// `x`: legacy wrote the marks and start places to a JSON side file as f64
/// text, and serde_json (without `float_roundtrip`) reads some of those numbers one step off. Keeping that step
/// keeps the records identical to the converted ones.
fn as_read(x: f32) -> f64 {
    let v = f64::from(x);
    serde_json::to_string(&v)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(v)
}

/// Course `id`'s physics from its course file.
pub fn physics(id: &str, c: &CourseFile) -> Result<Physics, Error> {
    let road = c.road()?.ok_or_else(|| Error("no GTRW".into()))?;
    // the road mesh
    let mut fr = FloatRoad::default();
    for piece in &road.pieces {
        let base = fr.points.len() as u32;
        fr.points.extend(piece.verts.iter().copied());
        for &(v, surf, flags) in &piece.tris {
            if v.iter().any(|&k| usize::from(k) >= piece.verts.len()) {
                return Err(Error(format!(
                    "GTRW: triangle point {v:?} past its piece's {} points",
                    piece.verts.len()
                )));
            }
            fr.tris.push(v.map(|k| base + u32::from(k)));
            let corner = |k: u16| piece.shade.get(usize::from(k)).copied().unwrap_or([0xFFFF; 2]);
            fr.shade.push(tri_shade(v.map(corner), road.point_lights));
            fr.surface
                .push(u8::try_from(surf).map_err(|_| Error(format!("surface {surf} over 255")))?);
            fr.flags
                .push(u8::try_from(flags).map_err(|_| Error(format!("flags {flags:#x} over 255")))?);
        }
    }
    let (sections, length_m) = sections(&road, c.road_length_m());
    let loops = road.wall_loops()?;
    let walls: Option<Vec<([f32; 3], [f32; 3])>> = (!loops.is_empty()).then(|| {
        loops
            .iter()
            .flat_map(|l| (0..l.points.len()).map(move |k| (l.points[k], l.points[(k + 1) % l.points.len()])))
            .collect()
    });
    let mut ai = ai_lines(&c.ai_lines());
    for l in ai.iter_mut().filter(|l| l.kind != 4) {
        from_lap_start(&mut l.nodes, &sections, length_m);
    }
    let grid = grid_on_road(&road.starts, &fr);
    let mut p = build(id, length_m, &fr, walls.as_deref(), &sections, &grid, ai);
    p.seat_walls();
    // the timing: the start line, then GT3's sector lines (a route that does not close: the finish too)
    let sp = splits(&road.marks, length_m);
    if !sp.is_empty() {
        let mut v = sp;
        if !closes(&p.sections, p.length_m) {
            v.push(p.length_m);
        }
        p.timing.extend(v.into_iter().map(|d| TimingLine {
            kind: 1,
            dist_m: d,
            raw: (d * DIST_UNITS).round() as i64,
        }));
    }
    p.starts = road
        .starts
        .iter()
        .map(|s| StartPoint {
            position_m: [as_read(s[0]), as_read(s[1]), as_read(s[2])],
            heading_rad: as_read(s[3]),
        })
        .collect();
    p.route_marks = Some(RouteMarks {
        marks: road
            .marks
            .iter()
            .map(|m| RouteMark {
                kind: m.0,
                side: (m.1 != 0xFFFF).then_some(m.1),
                dist_m: as_read(m.2),
            })
            .collect(),
    });
    p.sector_sets = sector_sets(&road.marks);
    p.surfaces = Some(surfaces());
    p.pit_lines = Some(PIT_LINES);
    if let Some(c) = p.road_surface.iter().find(|c| {
        !p.surfaces
            .as_ref()
            .is_some_and(|t| t.codes.iter().any(|x| x.code == **c))
    }) {
        return Err(Error(format!("road surface code {c} has no meaning")));
    }
    Ok(p)
}

/// The record from the float course: points welded at their unit, triangles that weld to a point dropped, each
/// triangle's and wall's route section, the walls facing their side.
fn build(
    id: &str,
    length_m: f64,
    road: &FloatRoad,
    walls_in: Option<&[([f32; 3], [f32; 3])]>,
    sections_in: &[FloatSection],
    grid_in: &[[f32; 4]],
    ai: Vec<AiLine>,
) -> Physics {
    let max_abs = road
        .points
        .iter()
        .flatten()
        .chain(
            walls_in
                .iter()
                .flat_map(|w| w.iter())
                .flat_map(|(a, b)| a.iter().chain(b.iter())),
        )
        .fold(0f64, |m, &x| m.max(f64::from(x).abs()));
    let unit = unit_for(max_abs);
    let q = |p: &[f32; 3]| -> [i32; 3] { p.map(|x| (f64::from(x) / unit).round() as i32) };
    let mut index: BTreeMap<[i32; 3], u32> = BTreeMap::new();
    let mut points: Vec<[i32; 3]> = Vec::new();
    let remap: Vec<u32> = road
        .points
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
    for (i, t) in road.tris.iter().enumerate() {
        let w = t.map(|k| remap[k as usize]);
        if w[0] == w[1] || w[1] == w[2] || w[0] == w[2] {
            continue;
        }
        let c: [f32; 3] = std::array::from_fn(|a| (0..3).map(|k| road.points[t[k] as usize][a]).sum::<f32>() / 3.0);
        tris.push(w);
        surface.push(road.surface[i]);
        flags.push(road.flags[i]);
        if let Some(&x) = road.shade.get(i) {
            shade.push(x);
        }
        section.push(nearest(sections_in, c) as u16);
    }
    let mut walls = Vec::new();
    let pt = |i: u32| points[i as usize];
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
            section: nearest(sections_in, mid) as u16,
        });
    };
    match walls_in {
        Some(v) => v.iter().for_each(|(a, b)| wall(q(a), q(b), None)),
        None => {
            for (a, b, c) in open_edges(&tris) {
                wall(pt(a), pt(b), Some(pt(c)));
            }
        }
    }
    let n = sections_in.len();
    let sections = sections_in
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
    let grid = grid_in
        .iter()
        .map(|g| [g[0], g[1], g[2]].map(|x| (f64::from(x) * DIST_UNITS).round() as i32))
        .collect();
    // every triangle's shade, or none
    let road_shade = if shade.len() == tris.len() { shade } else { Vec::new() };
    let heading = grid_in
        .first()
        .map_or(0, |g| (f64::from(g[3]) / std::f64::consts::TAU * 4096.0).round() as i32);
    Physics {
        id: id.to_string(),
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
        timing: vec![TimingLine {
            kind: 0,
            dist_m: 0.0,
            raw: 0,
        }],
        grid,
        starts: Vec::new(),
        grid_unit_m: 1.0 / DIST_UNITS,
        grid_heading_raw: heading,
        ai_lines: ai,
        surfaces: None,
        route_marks: None,
        pit_lines: None,
        ai_file: None,
        sector_sets: Vec::new(),
        road_shade,
        snow: false,
    }
}

/// The open edges of a triangle mesh (edges of exactly one triangle): (a, b, the third point), sorted.
fn open_edges(tris: &[[u32; 3]]) -> Vec<(u32, u32, u32)> {
    type Edges = BTreeMap<(u32, u32), (u32, (u32, u32, u32))>;
    let mut count: Edges = BTreeMap::new();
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

#[cfg(test)]
mod tests;
