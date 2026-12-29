//! The physics road as a 2D grid: what surface code lies under a point, and how high the road is near a point.

use ovol::models::records::course::Physics;

/// Grid cell size, meters.
const CELL: f64 = 4.0;

pub struct RoadGrid {
    pts: Vec<[f64; 3]>,
    tris: Vec<[u32; 3]>,
    surf: Vec<u8>,
    x0: f64,
    z0: f64,
    nx: usize,
    nz: usize,
    cells: Vec<Vec<u32>>,
    /// Per cell: the road heights of the triangles touching it (min, max), if any.
    span: Vec<Option<(f64, f64)>>,
}

impl RoadGrid {
    pub fn new(p: &Physics) -> RoadGrid {
        let u = p.unit_m;
        let pts: Vec<[f64; 3]> = p.road_points.iter().map(|q| q.map(|v| f64::from(v) * u)).collect();
        let (mut x0, mut z0, mut x1, mut z1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for q in &pts {
            x0 = x0.min(q[0]);
            z0 = z0.min(q[2]);
            x1 = x1.max(q[0]);
            z1 = z1.max(q[2]);
        }
        if pts.is_empty() {
            (x0, z0, x1, z1) = (0.0, 0.0, 0.0, 0.0);
        }
        let nx = (((x1 - x0) / CELL).ceil() as usize + 1).min(20_000);
        let nz = (((z1 - z0) / CELL).ceil() as usize + 1).min(20_000);
        let mut g = RoadGrid {
            pts,
            tris: p.road_tris.clone(),
            surf: p.road_surface.clone(),
            x0,
            z0,
            nx,
            nz,
            cells: vec![Vec::new(); nx * nz],
            span: vec![None; nx * nz],
        };
        for (i, t) in g.tris.iter().enumerate() {
            let Some(v) = t
                .iter()
                .map(|&k| g.pts.get(k as usize).copied())
                .collect::<Option<Vec<_>>>()
            else {
                continue;
            };
            let (lx, hx) = (
                v.iter().map(|q| q[0]).fold(f64::MAX, f64::min),
                v.iter().map(|q| q[0]).fold(f64::MIN, f64::max),
            );
            let (lz, hz) = (
                v.iter().map(|q| q[2]).fold(f64::MAX, f64::min),
                v.iter().map(|q| q[2]).fold(f64::MIN, f64::max),
            );
            let (ly, hy) = (
                v.iter().map(|q| q[1]).fold(f64::MAX, f64::min),
                v.iter().map(|q| q[1]).fold(f64::MIN, f64::max),
            );
            let (cx0, cx1) = (g.ix(lx), g.ix(hx));
            let (cz0, cz1) = (g.iz(lz), g.iz(hz));
            for cz in cz0..=cz1 {
                for cx in cx0..=cx1 {
                    let c = cz * g.nx + cx;
                    g.cells[c].push(i as u32);
                    g.span[c] = Some(match g.span[c] {
                        None => (ly, hy),
                        Some((a, b)) => (a.min(ly), b.max(hy)),
                    });
                }
            }
        }
        g
    }

    fn ix(&self, x: f64) -> usize {
        (((x - self.x0) / CELL).floor().max(0.0) as usize).min(self.nx - 1)
    }

    fn iz(&self, z: f64) -> usize {
        (((z - self.z0) / CELL).floor().max(0.0) as usize).min(self.nz - 1)
    }

    fn inside(&self, x: f64, z: f64) -> bool {
        x >= self.x0 - CELL
            && z >= self.z0 - CELL
            && x <= self.x0 + self.nx as f64 * CELL
            && z <= self.z0 + self.nz as f64 * CELL
    }

    /// The surface code of the road triangle under (x, z) whose height is within `tol` of y (the nearest such).
    pub fn surface_at(&self, x: f64, y: f64, z: f64, tol: f64) -> Option<u8> {
        if !self.inside(x, z) {
            return None;
        }
        let c = self.iz(z) * self.nx + self.ix(x);
        let mut best: Option<(f64, u8)> = None;
        for &ti in &self.cells[c] {
            let t = self.tris.get(ti as usize)?;
            let (a, b, cc) = (
                self.pts.get(t[0] as usize)?,
                self.pts.get(t[1] as usize)?,
                self.pts.get(t[2] as usize)?,
            );
            // barycentric in x, z
            let d = (b[2] - cc[2]) * (a[0] - cc[0]) + (cc[0] - b[0]) * (a[2] - cc[2]);
            if d.abs() < 1e-12 {
                continue;
            }
            let l1 = ((b[2] - cc[2]) * (x - cc[0]) + (cc[0] - b[0]) * (z - cc[2])) / d;
            let l2 = ((cc[2] - a[2]) * (x - cc[0]) + (a[0] - cc[0]) * (z - cc[2])) / d;
            let l3 = 1.0 - l1 - l2;
            let e = -1e-6;
            if l1 < e || l2 < e || l3 < e {
                continue;
            }
            let ry = l1 * a[1] + l2 * b[1] + l3 * cc[1];
            let dy = (ry - y).abs();
            if dy <= tol && best.is_none_or(|(bd, _)| dy < bd) {
                best = Some((dy, *self.surf.get(ti as usize)?));
            }
        }
        best.map(|b| b.1)
    }

    /// The road height near (x, z) (within 3 cells): the highest road height at or below `y + 1`, else the lowest
    /// road height there; None when no road is near.
    pub fn road_y_near(&self, x: f64, z: f64, y: f64) -> Option<f64> {
        if !self.inside(x, z) {
            return None;
        }
        let (cx, cz) = (self.ix(x) as i64, self.iz(z) as i64);
        let (mut below, mut low): (Option<f64>, Option<f64>) = (None, None);
        for dz in -3..=3 {
            for dx in -3..=3 {
                let (gx, gz) = (cx + dx, cz + dz);
                if gx < 0 || gz < 0 || gx >= self.nx as i64 || gz >= self.nz as i64 {
                    continue;
                }
                if let Some((a, b)) = self.span[gz as usize * self.nx + gx as usize] {
                    low = Some(low.map_or(a, |l: f64| l.min(a)));
                    let top = if b <= y + 1.0 {
                        Some(b)
                    } else if a <= y + 1.0 {
                        Some(a)
                    } else {
                        None
                    };
                    if let Some(t) = top {
                        below = Some(below.map_or(t, |v: f64| v.max(t)));
                    }
                }
            }
        }
        below.or(low)
    }
}
