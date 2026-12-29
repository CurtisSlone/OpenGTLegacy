//! The whole-course lookup ([`crate::course::Lookup::Whole`], COURSE-LOOKUP): a
//! spatial index over every road face and every wall of a course, built once per course and kept with it.
//!
//! GT2's probe (`800283FC`) tests the located section and up to 8 sections each way, and its wall test (`800288F4`)
//! the same reach. Imported courses can join the lap at points far apart along it (GT4 Suzuka's East link roads),
//! where that reach misses the road. With the flag, the probe looks for the face under the point over the whole
//! course, and the wall test takes every wall near the car's sweep. GT2's own courses never take this path.
//!
//! **The probe's choice** among the faces under the point (stacked roads: a bridge and the road under it; overlaps
//! where two sections' pieces meet):
//! * the faces whose height is within [`LEVEL_BAND`] of the one nearest the probe point's height (the level the
//!   car is on), then among them the face in the section nearest the located one along the chain (the previous
//!   probe's section, walked by the start planes), then the nearer height;
//! * a probe from above (`8002888C`: the car placement at the start and the AI nodes, at [`FROM_ABOVE`]: no car
//!   height) takes the face in the section nearest the located one along the chain first, then the highest.
//!
//! **The walls' height band.** GT2's walls are 2D (no height): with only the 8 sections each way, walls of another
//! level are never near. Over the whole course they are (the bridge's walls over the road under it), so a wall
//! reaches from [`WALL_BELOW`] under its lower foot to [`WALL_ABOVE`] over its higher foot, and the car's height
//! must be in that band.

use crate::course::{Course, CoursePoint, CourseSection};

const ORIGIN_MASK: i32 = 0xFFC0_0000u32 as i32;

/// Course units per meter.
pub const METER: i32 = 65536;
/// The height `8002888C` probes from (100 m, course units): a probe from above with no car height.
pub const FROM_ABOVE: i32 = 0x64000 << 4;
/// Faces within this of the height nearest the probe point are one level (1 m).
pub const LEVEL_BAND: i64 = METER as i64;
/// A wall reaches this far under its lower foot (2 m) ...
pub const WALL_BELOW: i32 = 2 * METER;
/// ... and this far over its higher foot (3 m).
pub const WALL_ABOVE: i32 = 3 * METER;
/// The index's cell: 1 << 20 course units (16 m).
const CELL_SHIFT: u32 = 20;
/// Chain steps counted when two sections are compared (farther counts as this + 1).
const CHAIN_LIMIT: u32 = 64;

/// Cells holding lists (compressed rows: `start[c] .. start[c + 1]` in `items`).
#[derive(Clone, Debug, Default)]
struct Cells<T> {
    start: Vec<u32>,
    items: Vec<T>,
}

impl<T: Copy> Cells<T> {
    fn build(n: usize, mut v: Vec<(u32, T)>) -> Cells<T> {
        // stable: within a cell, the items keep the order they were pushed in (section, then face / wall)
        v.sort_by_key(|e| e.0);
        let mut start = vec![0u32; n + 1];
        for &(c, _) in &v {
            start[c as usize + 1] += 1;
        }
        for i in 0..n {
            start[i + 1] += start[i];
        }
        Cells {
            start,
            items: v.into_iter().map(|e| e.1).collect(),
        }
    }

    fn at(&self, c: usize) -> &[T] {
        &self.items[self.start[c] as usize..self.start[c + 1] as usize]
    }
}

/// The whole-course index of one course (course units, GT2's course frame: x, z horizontal). Its faces are the road
/// faces: those a section's collision grid lists, as for GT2's probe.
#[derive(Clone, Debug, Default)]
pub struct WholeIndex {
    x0: i64,
    z0: i64,
    nx: i64,
    nz: i64,
    /// (section, face) whose bounding box meets the cell.
    faces: Cells<(u16, u32)>,
    /// (section, wall) whose bounding box meets the cell.
    walls: Cells<(u16, u16)>,
    /// Per section, per wall: the lower and the higher foot (course units).
    bands: Vec<Vec<(i32, i32)>>,
}

fn origin(s: &CourseSection) -> [i64; 3] {
    [
        (s.centre[0] & ORIGIN_MASK) as i64,
        (s.centre[1] & ORIGIN_MASK) as i64,
        (s.centre[2] & ORIGIN_MASK) as i64,
    ]
}

/// A section vertex in the course frame (x, height, z).
fn world(s: &CourseSection, i: u16) -> [i64; 3] {
    let o = origin(s);
    let v = s
        .vertices
        .get(crate::course::vertex_index(i, s.vertices.len()))
        .copied()
        .unwrap_or_default();
    [
        o[0] + v.x as i64 * 1024,
        o[1] + v.y as i64 * 1024,
        o[2] + v.z as i64 * 1024,
    ]
}

impl WholeIndex {
    pub fn build(c: &Course) -> WholeIndex {
        let mut bb: Vec<(u16, u32, bool, [i64; 4])> = Vec::new();
        let mut bands = Vec::with_capacity(c.sections.len());
        for (si, s) in c.sections.iter().enumerate() {
            // the road faces: the ones the section's collision grid lists (the rest of the high mesh is drawn only)
            let mut road = vec![false; s.faces.len()];
            for &fi in s.grid.cells.iter().flatten() {
                if let Some(r) = road.get_mut(fi as usize) {
                    *r = true;
                }
            }
            for (fi, f) in s.faces.iter().enumerate() {
                if !road[fi] {
                    continue;
                }
                let n = if f.quad { 4 } else { 3 };
                let p: Vec<[i64; 3]> = f.v[..n].iter().map(|&k| world(s, k)).collect();
                let b = [
                    p.iter().map(|q| q[0]).min().unwrap(),
                    p.iter().map(|q| q[2]).min().unwrap(),
                    p.iter().map(|q| q[0]).max().unwrap(),
                    p.iter().map(|q| q[2]).max().unwrap(),
                ];
                bb.push((si as u16, fi as u32, false, b));
            }
            let mut band = Vec::with_capacity(s.walls.len());
            for (wi, w) in s.walls.iter().enumerate() {
                let (a, b) = (world(s, w.a), world(s, w.b));
                bb.push((
                    si as u16,
                    wi as u32,
                    true,
                    [a[0].min(b[0]), a[2].min(b[2]), a[0].max(b[0]), a[2].max(b[2])],
                ));
                band.push((a[1].min(b[1]) as i32, a[1].max(b[1]) as i32));
            }
            bands.push(band);
        }
        if bb.is_empty() {
            return WholeIndex {
                bands,
                ..Default::default()
            };
        }
        let x0 = bb.iter().map(|e| e.3[0]).min().unwrap() >> CELL_SHIFT << CELL_SHIFT;
        let z0 = bb.iter().map(|e| e.3[1]).min().unwrap() >> CELL_SHIFT << CELL_SHIFT;
        let nx = ((bb.iter().map(|e| e.3[2]).max().unwrap() - x0) >> CELL_SHIFT) + 1;
        let nz = ((bb.iter().map(|e| e.3[3]).max().unwrap() - z0) >> CELL_SHIFT) + 1;
        let (mut fv, mut wv) = (Vec::new(), Vec::new());
        for &(s, i, wall, b) in &bb {
            for cz in (b[1] - z0) >> CELL_SHIFT..=(b[3] - z0) >> CELL_SHIFT {
                for cx in (b[0] - x0) >> CELL_SHIFT..=(b[2] - x0) >> CELL_SHIFT {
                    let cell = (cz * nx + cx) as u32;
                    if wall {
                        wv.push((cell, (s, i as u16)));
                    } else {
                        fv.push((cell, (s, i)));
                    }
                }
            }
        }
        let n = (nx * nz) as usize;
        WholeIndex {
            x0,
            z0,
            nx,
            nz,
            faces: Cells::build(n, fv),
            walls: Cells::build(n, wv),
            bands,
        }
    }

    fn cell(&self, x: i64, z: i64) -> Option<usize> {
        let (cx, cz) = ((x - self.x0) >> CELL_SHIFT, (z - self.z0) >> CELL_SHIFT);
        (self.nx > 0 && (0..self.nx).contains(&cx) && (0..self.nz).contains(&cz)).then(|| (cz * self.nx + cx) as usize)
    }

    /// The (section, face) pairs whose bounding box meets the cell of the point, in section then face order.
    pub fn faces_at(&self, x: i32, z: i32) -> &[(u16, u32)] {
        match self.cell(x as i64, z as i64) {
            Some(c) => self.faces.at(c),
            None => &[],
        }
    }

    /// The (section, wall) pairs whose bounding box meets the cells of the box (course x, z), sorted, each once.
    pub fn walls_in(&self, lo: [i32; 2], hi: [i32; 2], out: &mut Vec<(u16, u16)>) {
        out.clear();
        if self.nx == 0 {
            return;
        }
        let cx0 = ((lo[0] as i64 - self.x0) >> CELL_SHIFT).max(0);
        let cz0 = ((lo[1] as i64 - self.z0) >> CELL_SHIFT).max(0);
        let cx1 = ((hi[0] as i64 - self.x0) >> CELL_SHIFT).min(self.nx - 1);
        let cz1 = ((hi[1] as i64 - self.z0) >> CELL_SHIFT).min(self.nz - 1);
        for cz in cz0..=cz1 {
            for cx in cx0..=cx1 {
                out.extend_from_slice(self.walls.at((cz * self.nx + cx) as usize));
            }
        }
        out.sort_unstable();
        out.dedup();
    }

    /// Whether the wall reaches a car at height `h` (course units): the band from [`WALL_BELOW`] under its lower
    /// foot to [`WALL_ABOVE`] over its higher foot.
    pub fn wall_holds(&self, section: u16, wall: u16, h: i32) -> bool {
        self.bands
            .get(section as usize)
            .and_then(|b| b.get(wall as usize))
            .is_some_and(|&(lo, hi)| h >= lo.saturating_sub(WALL_BELOW) && h <= hi.saturating_add(WALL_ABOVE))
    }
}

/// Whether a car at height `h` is in the band of a wall with feet `lo`, `hi` (course units): the same rule as
/// [`WholeIndex::wall_holds`], for tools that hold walls in their own form (the track compiler's closure check).
pub fn wall_band_holds(lo: i32, hi: i32, h: i32) -> bool {
    h >= lo.saturating_sub(WALL_BELOW) && h <= hi.saturating_add(WALL_ABOVE)
}

impl CourseSection {
    /// The GTE edge test of `80027974` for one face of this section at the point (the four NCLIPs, without the
    /// section's 4x4 grid).
    pub fn face_contains(&self, fi: u32, p: CoursePoint) -> bool {
        let Some(f) = self.faces.get(fi as usize) else {
            return false;
        };
        let x = p.x.wrapping_sub(self.centre[0] & ORIGIN_MASK) >> 10;
        let y = p.z.wrapping_sub(self.centre[2] & ORIGIN_MASK) >> 10;
        let pt = (x as i16 as i32, y as i16 as i32);
        let v = |i: u16| {
            let q = self
                .vertices
                .get(crate::course::vertex_index(i, self.vertices.len()))
                .copied()
                .unwrap_or_default();
            (q.x as i32, q.z as i32)
        };
        let (p0, p1, p2) = (v(f.v[0]), v(f.v[1]), v(f.v[2]));
        let p3 = if f.quad { v(f.v[3]) } else { p2 };
        let n0 = crate::course::nclip(pt, p0, p1);
        let n1 = crate::course::nclip(pt, p2, p1);
        let n2 = crate::course::nclip(pt, p2, p3);
        let n3 = crate::course::nclip(pt, p0, p3);
        ((n0.wrapping_neg() as u32) | (n1 as u32) | (n2.wrapping_neg() as u32) | (n3 as u32)) as i32 >= 0
    }
}

impl Course {
    /// The whole-course index (built on the first call, then kept with the course).
    pub fn whole_index(&self) -> &WholeIndex {
        self.index
            .0
            .get_or_init(|| std::sync::Arc::new(WholeIndex::build(self)))
    }

    /// Sections between `a` and `b` along the chain, either way ([`CHAIN_LIMIT`] + 1 when farther).
    pub fn chain_gap(&self, a: u16, b: u16) -> u32 {
        let (mut p, mut q) = (a, a);
        for k in 0..=CHAIN_LIMIT {
            if p == b || q == b {
                return k;
            }
            p = self.sections.get(p as usize).map_or(p, |s| s.prev);
            q = self.sections.get(q as usize).map_or(q, |s| s.next);
        }
        CHAIN_LIMIT + 1
    }

    /// Every face under the point over the whole course: (section, face, height).
    pub fn faces_under(&self, p: CoursePoint, m: &mut impl crate::course::CourseMeter) -> Vec<(u16, u32, i32)> {
        let mut out = Vec::new();
        for &(s, f) in self.whole_index().faces_at(p.x, p.z) {
            m.poll(1);
            let sec = &self.sections[s as usize];
            if sec.face_contains(f, p) {
                out.push((s, f, sec.face_height_m(f, p, m)));
            }
        }
        out
    }

    /// The probe over the whole course from the located section `sec` (the module's rule).
    pub(crate) fn probe_whole_m(
        &self,
        sec: u16,
        p: CoursePoint,
        m: &mut impl crate::course::CourseMeter,
    ) -> crate::course::ProbeHit {
        m.enter(1);
        let c = self.faces_under(p, m);
        let pick = if p.y == FROM_ABOVE {
            c.iter()
                .min_by_key(|&&(s, _, h)| (self.chain_gap(sec, s), -(h as i64)))
                .copied()
        } else {
            let d = |h: i32| (h as i64 - p.y as i64).abs();
            let near = c.iter().map(|&(_, _, h)| d(h)).min();
            near.and_then(|n| {
                c.iter()
                    .filter(|&&(_, _, h)| d(h) <= n + LEVEL_BAND)
                    .min_by_key(|&&(s, _, h)| (self.chain_gap(sec, s), d(h)))
                    .copied()
            })
        };
        match pick {
            Some((s, f, h)) => {
                let face = &self.sections[s as usize].faces[f as usize];
                crate::course::ProbeHit {
                    surface: face.surface,
                    shade: face.shade,
                    zone: face.zone,
                    section: sec,
                    height: h,
                }
            }
            None => crate::course::ProbeHit {
                surface: 7,
                shade: 4,
                zone: 0,
                section: sec,
                height: 0x7FFF_FFFF,
            },
        }
    }
}

#[cfg(test)]
mod tests;
