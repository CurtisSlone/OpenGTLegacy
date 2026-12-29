//! `RNW4`, a GT4 course's runway: the road surface, its sections, the start grid, the wall loops and the checkpoint
//! sets.
//!
//! * 0x14 f32 the lap length (m); 0x38 16 u16 counts (1 grid slots, 2 sections, 7 vertices, 8 triangles, 11 wall
//!   points); 0x58 18 u32 offsets from the tag (0 the checkpoint sets, 1 the grid, 2 the sections, 7 the vertices,
//!   8 the triangles, 11 the walls).
//! * Vertex: f32 x, y, z, u16 a table-5 index, u8 the sun's reach, u8 the open sky's (low 7 bits) (16 bytes). Triangle: u16 v0, v1, v2, u16 surface word (low byte the surface,
//!   high byte the flags), u32 the wall list (12 bytes). Grid slot: f32 x, y, z, heading. Section: three f32 points
//!   across the road, f32 the distance along it, u32 (40 bytes).
//! * Walls (table 11): points {f32 x, y, z, s16 link, u16 flags}; closed loops, a loop's first point's link is its
//!   point count.

use ovol::format::Error;
use ovol::models::records::course::{SectorKind, SectorLine, SectorSet};

use crate::draw::mdls::{f32at, u16at, u32at};

/// A road triangle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tri {
    pub v: [u16; 3],
    /// Low byte the surface, high byte the flags.
    pub surface: u16,
}

impl Tri {
    /// The surface code.
    pub fn kind(&self) -> u8 {
        (self.surface & 0xFF) as u8
    }
}

/// A parsed runway.
#[derive(Clone, Debug, Default)]
pub struct Rnw4 {
    pub length: f32,
    pub verts: Vec<[f32; 3]>,
    /// Per vertex its bytes +0x0E (the shade: the sun reaching it, / 255) and +0x0F (the open sky reaching it, low 7
    /// bits / 127; bit 7 not read): GT4Course RunwayData checkHit interpolates both at the hit.
    pub vshade: Vec<[u8; 2]>,
    pub tris: Vec<Tri>,
    /// Table 11's points.
    pub line: Vec<[f32; 3]>,
    /// Table 11's links (a loop's first point: its point count).
    pub links: Vec<i16>,
    /// Grid slots: x, y, z, heading.
    pub grid: Vec<[f32; 4]>,
    /// Sections: three points across, the distance along.
    pub sections: Vec<([[f32; 3]; 3], f32)>,
}

fn err(e: Error) -> Error {
    Error(format!("RNW4: {}", e.0))
}

/// Reads a runway section (`d` starts at its tag).
pub fn parse(d: &[u8]) -> Result<Rnw4, Error> {
    if d.get(..4) != Some(b"RNW4".as_slice()) {
        return Err(Error("not RNW4".into()));
    }
    let f = |o: usize| f32at(d, o).map_err(err);
    let count = |k: usize| u16at(d, 0x38 + 2 * k).map(usize::from).map_err(err);
    let offset = |k: usize| u32at(d, 0x58 + 4 * k).map(|x| x as usize).map_err(err);
    let mut r = Rnw4 {
        length: f(0x14)?,
        ..Rnw4::default()
    };
    let (nv, nt, nl, ng, ns) = (count(7)?, count(8)?, count(11)?, count(1)?, count(2)?);
    let vo = offset(7)?;
    for i in 0..nv {
        let o = vo + 16 * i;
        r.verts.push([f(o)?, f(o + 4)?, f(o + 8)?]);
        let b = |k: usize| {
            d.get(o + k)
                .copied()
                .ok_or_else(|| Error(format!("RNW4 vertex {i}: past the section")))
        };
        r.vshade.push([b(0x0E)?, b(0x0F)?]);
    }
    let to = offset(8)?;
    for i in 0..nt {
        let o = to + 12 * i;
        let u = |k: usize| u16at(d, o + k).map_err(err);
        let t = Tri {
            v: [u(0)?, u(2)?, u(4)?],
            surface: u(6)?,
        };
        if t.v.iter().any(|&x| usize::from(x) >= nv) {
            return Err(Error(format!("RNW4 triangle {i}: vertex index past {nv}")));
        }
        r.tris.push(t);
    }
    let lo = offset(11)?;
    for i in 0..nl {
        let o = lo + 16 * i;
        r.line.push([f(o)?, f(o + 4)?, f(o + 8)?]);
        r.links.push(u16at(d, o + 12).map_err(err)? as i16);
    }
    let go = offset(1)?;
    for i in 0..ng {
        let o = go + 16 * i;
        r.grid.push([f(o)?, f(o + 4)?, f(o + 8)?, f(o + 12)?]);
    }
    let so = offset(2)?;
    for i in 0..ns {
        let o = so + 40 * i;
        let p = |k: usize| -> Result<[f32; 3], Error> { Ok([f(o + 12 * k)?, f(o + 12 * k + 4)?, f(o + 12 * k + 8)?]) };
        r.sections.push(([p(0)?, p(1)?, p(2)?], f(o + 36)?));
    }
    Ok(r)
}

impl Rnw4 {
    /// A triangle's three points.
    pub fn tri_points(&self, t: &Tri) -> [[f32; 3]; 3] {
        t.v.map(|k| self.verts[usize::from(k)])
    }

    /// GT4's walls (table 11) as closed loops, the first point repeated at the end. A loop starts at a point whose
    /// link is its point count (more than 1, within the table); other points are stepped over.
    pub fn wall_loops(&self) -> Vec<Vec<[f32; 3]>> {
        let mut out = Vec::new();
        let mut i = 0;
        while i < self.line.len() {
            let n = self.links.get(i).copied().unwrap_or(0);
            if n <= 1 || i + n as usize > self.line.len() {
                i += 1;
                continue;
            }
            let mut l = self.line[i..i + n as usize].to_vec();
            l.push(l[0]);
            out.push(l);
            i += n as usize;
        }
        out
    }
}

/// The checkpoint sets (slot 0): u16 count at 0x38 of {u32 n, u32 offset from the tag} at slot 0's offset, each n
/// f32 distances along the lap. None when the table does not read (an offset or a count past the section).
pub fn checkpoint_sets(d: &[u8]) -> Option<Vec<Vec<f32>>> {
    if d.get(..4) != Some(b"RNW4".as_slice()) {
        return None;
    }
    let count = usize::from(u16at(d, 0x38).ok()?);
    sets_at(d, count, u32at(d, 0x58).ok()? as usize).ok()
}

/// The sub-course table (slot 17, `Rnw4SubCourse`, 32 bytes each): its count (u16 at 0x54).
const SUB_COURSE_COUNT: usize = 0x54;
/// The sub-course table's offset from the tag (slot 17).
const SUB_COURSE_TABLE: usize = 0x58 + 4 * 17;
/// A sub-course record's size.
const SUB_COURSE_SIZE: usize = 32;

/// `count` checkpoint sets {u32 n, u32 offset from the tag} at `base`, each n f32 distances.
fn sets_at(d: &[u8], count: usize, base: usize) -> Result<Vec<Vec<f32>>, Error> {
    let u = |o: usize| u32at(d, o).map_err(err);
    let mut sets = Vec::with_capacity(count);
    for k in 0..count {
        let n = u(base + 8 * k)? as usize;
        let at = u(base + 8 * k + 4)? as usize;
        if n > 4096 {
            return Err(Error(format!("RNW4: checkpoint set {k} of {n} points")));
        }
        sets.push(
            (0..n)
                .map(|i| u(at + 4 * i).map(f32::from_bits))
                .collect::<Result<Vec<f32>, Error>>()?,
        );
    }
    Ok(sets)
}

/// Every checkpoint set the runway stores, as sector sets: the runway's own (slot 0, count at 0x38), then each
/// sub-course's (slot 17, count at 0x54; `Rnw4SubCourse` +0x08 u16 set count, +0x14 u32 the sets' offset from the
/// tag), each set's points in the stored order. Set 0 is the timing splits (`GetNumberOfSplits`), set 1 the data
/// logger's lines (`getLoggerCheckPointCount`); gt4-decomp reads no other set number (read for facts). The game reads
/// a sub-course's sets when the event picks that sub-course (`RaceCourse::getCheckPoint`). An offset or a count past
/// the section is an error.
pub fn sector_sets(d: &[u8]) -> Result<Vec<SectorSet>, Error> {
    if d.get(..4) != Some(b"RNW4".as_slice()) {
        return Err(Error("not RNW4".into()));
    }
    let u16_ = |o: usize| u16at(d, o).map(usize::from).map_err(err);
    let u32_ = |o: usize| u32at(d, o).map(|x| x as usize).map_err(err);
    let mut tables = vec![(None, sets_at(d, u16_(0x38)?, u32_(0x58)?)?)];
    let subs = u16_(SUB_COURSE_COUNT)?;
    if subs > 0 {
        let base = u32_(SUB_COURSE_TABLE)?;
        for k in 0..subs {
            let rec = base + SUB_COURSE_SIZE * k;
            let section = u16::try_from(k).map_err(|_| Error("RNW4: sub-course past u16".into()))?;
            tables.push((Some(section), sets_at(d, u16_(rec + 8)?, u32_(rec + 0x14)?)?));
        }
    }
    let mut out = Vec::new();
    for (section, sets) in tables {
        for (n, set) in sets.into_iter().enumerate() {
            let number = u16::try_from(n).map_err(|_| Error("RNW4: set number past u16".into()))?;
            out.push(SectorSet {
                kind: match n {
                    0 => SectorKind::Splits,
                    1 => SectorKind::Logger,
                    _ => SectorKind::Unknown,
                },
                tag: [number, 0],
                section,
                lines: set
                    .into_iter()
                    .map(|v| SectorLine {
                        dist_m: f64::from(v),
                        raw: v.to_bits(),
                    })
                    .collect(),
            });
        }
    }
    Ok(out)
}

/// GT4's timing splits: checkpoint set 0's points strictly inside the lap (0 < V < length), ascending, without
/// repeats (gt4-decomp `RaceCourse::getCheckPoint(i, 0)`, read for facts). None read: no splits.
pub fn splits(d: &[u8], length_m: f32) -> Vec<f64> {
    let Some(sets) = checkpoint_sets(d) else {
        return Vec::new();
    };
    let mut v: Vec<f64> = sets
        .first()
        .map(|s| {
            s.iter()
                .filter(|x| x.is_finite() && **x > 0.0 && **x < length_m)
                .map(|&x| f64::from(x))
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(f64::total_cmp);
    v.dedup();
    v
}

/// Area and unit normal of a triangle (a flat one: 0 and +y).
pub fn area_normal(p: &[[f32; 3]; 3]) -> (f32, [f32; 3]) {
    let u = [p[1][0] - p[0][0], p[1][1] - p[0][1], p[1][2] - p[0][2]];
    let v = [p[2][0] - p[0][0], p[2][1] - p[0][1], p[2][2] - p[0][2]];
    let n = [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ];
    let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if l == 0.0 {
        return (0.0, [0.0, 1.0, 0.0]);
    }
    (l / 2.0, [n[0] / l, n[1] / l, n[2] / l])
}

/// A top-view (x, z) bucket grid over triangles.
pub struct Grid {
    lo: [f32; 2],
    cell: f32,
    w: usize,
    h: usize,
    cells: Vec<Vec<u32>>,
}

impl Grid {
    /// Buckets `tris` in cells of `cell` meters.
    pub fn new(tris: &[[[f32; 3]; 3]], cell: f32) -> Grid {
        let mut lo = [f32::MAX; 2];
        let mut hi = [f32::MIN; 2];
        for t in tris {
            for p in t {
                lo[0] = lo[0].min(p[0]);
                lo[1] = lo[1].min(p[2]);
                hi[0] = hi[0].max(p[0]);
                hi[1] = hi[1].max(p[2]);
            }
        }
        if tris.is_empty() {
            lo = [0.0; 2];
            hi = [1.0; 2];
        }
        let w = (((hi[0] - lo[0]) / cell) as usize + 1).max(1);
        let h = (((hi[1] - lo[1]) / cell) as usize + 1).max(1);
        let mut cells = vec![Vec::new(); w * h];
        for (i, t) in tris.iter().enumerate() {
            let (mut a, mut b) = ([f32::MAX; 2], [f32::MIN; 2]);
            for p in t {
                a[0] = a[0].min(p[0]);
                a[1] = a[1].min(p[2]);
                b[0] = b[0].max(p[0]);
                b[1] = b[1].max(p[2]);
            }
            let (x0, x1) = (
                ((a[0] - lo[0]) / cell) as usize,
                (((b[0] - lo[0]) / cell) as usize).min(w - 1),
            );
            let (z0, z1) = (
                ((a[1] - lo[1]) / cell) as usize,
                (((b[1] - lo[1]) / cell) as usize).min(h - 1),
            );
            for z in z0..=z1 {
                for x in x0..=x1 {
                    cells[z * w + x].push(i as u32);
                }
            }
        }
        Grid { lo, cell, w, h, cells }
    }

    /// The triangles bucketed at (x, z).
    pub fn near(&self, x: f32, z: f32) -> &[u32] {
        let cx = (x - self.lo[0]) / self.cell;
        let cz = (z - self.lo[1]) / self.cell;
        if cx < 0.0 || cz < 0.0 || cx as usize >= self.w || cz as usize >= self.h {
            return &[];
        }
        &self.cells[cz as usize * self.w + cx as usize]
    }
}

/// The height of triangle `t` at (x, z), when (x, z) lies inside its top view.
pub fn height_at(t: &[[f32; 3]; 3], x: f32, z: f32) -> Option<f32> {
    let (ax, az, bx, bz, cx, cz) = (t[0][0], t[0][2], t[1][0], t[1][2], t[2][0], t[2][2]);
    let den = (bz - cz) * (ax - cx) + (cx - bx) * (az - cz);
    if den.abs() < 1e-9 {
        return None;
    }
    let l1 = ((bz - cz) * (x - cx) + (cx - bx) * (z - cz)) / den;
    let l2 = ((cz - az) * (x - cx) + (ax - cx) * (z - cz)) / den;
    let l3 = 1.0 - l1 - l2;
    let e = -1e-4;
    if l1 < e || l2 < e || l3 < e {
        return None;
    }
    Some(l1 * t[0][1] + l2 * t[1][1] + l3 * t[2][1])
}

#[cfg(test)]
mod tests;
