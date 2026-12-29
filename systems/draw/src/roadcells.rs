//! A course's road triangles by place: which triangles lie over a point (x, z) seen from above, and the road's
//! height there.
//!
//! The triangles are held as corners in meters and listed in square cells of the ground plane. Each caller gives
//! the cell size and its own inside test ([`Inside`]), and picks among the hits by its own rule (the highest, the
//! nearest to a height, the highest under a top).

use std::collections::HashMap;

/// A road triangle: three corners (x, y, z), meters.
pub(crate) type Tri = [[f32; 3]; 3];

/// How close to a triangle's edge a point still counts as inside it, as a bound on its three weights.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Edge {
    /// Every weight is at least this (0: the edge counts; below 0: a little past the edge counts too).
    AtLeast(f32),
    /// The smallest weight is over this (above 0: a strip along the edges does not count).
    Over(f32),
}

/// The inside test of a lookup.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Inside {
    /// A triangle whose doubled top-view area (square meters) is under this has no inside.
    pub flat: f32,
    pub edge: Edge,
}

/// A triangle over a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Hit {
    /// The triangle's index in the order given to [`RoadCells::new`].
    pub tri: usize,
    /// The point's weights at the triangle's corners (they sum to 1).
    pub weights: [f32; 3],
    /// The triangle's height at the point, meters.
    pub y: f32,
}

/// The weights of (x, z) at the corners of `t` seen from above. None: outside by `inside`, or flat.
pub(crate) fn weights(t: &Tri, x: f32, z: f32, inside: Inside) -> Option<[f32; 3]> {
    let [a, b, c] = *t;
    let det = (b[2] - c[2]) * (a[0] - c[0]) + (c[0] - b[0]) * (a[2] - c[2]);
    if det.abs() < inside.flat {
        return None;
    }
    let l1 = ((b[2] - c[2]) * (x - c[0]) + (c[0] - b[0]) * (z - c[2])) / det;
    let l2 = ((c[2] - a[2]) * (x - c[0]) + (a[0] - c[0]) * (z - c[2])) / det;
    let l3 = 1.0 - l1 - l2;
    let within = match inside.edge {
        Edge::AtLeast(e) => l1 >= e && l2 >= e && l3 >= e,
        Edge::Over(e) => l1.min(l2).min(l3) > e,
    };
    within.then_some([l1, l2, l3])
}

/// Road triangles listed by the cells their top-view boxes touch.
#[derive(Clone, Debug, Default)]
pub(crate) struct RoadCells {
    /// A cell's side, meters.
    cell_m: f32,
    tris: Vec<Tri>,
    /// Per cell: its triangles, in the order they were given.
    cells: HashMap<(i32, i32), Vec<u32>>,
}

impl RoadCells {
    /// `tris` in cells of `cell_m` a side. A triangle whose box is over `max_span` cells longer than one cell along
    /// x or z keeps its index but is listed in no cell (None: every triangle is listed).
    pub(crate) fn new(cell_m: f32, max_span: Option<i32>, tris: impl IntoIterator<Item = Tri>) -> RoadCells {
        let mut r = RoadCells { cell_m, tris: tris.into_iter().collect(), cells: HashMap::new() };
        for k in 0..r.tris.len() {
            let t = r.tris[k];
            let low = |i: usize| t.iter().map(|q| q[i]).fold(f32::MAX, f32::min);
            let high = |i: usize| t.iter().map(|q| q[i]).fold(f32::MIN, f32::max);
            let (lo, hi) = (r.cell(low(0), low(2)), r.cell(high(0), high(2)));
            if max_span.is_some_and(|m| hi.0 - lo.0 > m || hi.1 - lo.1 > m) {
                continue;
            }
            for cx in lo.0..=hi.0 {
                for cz in lo.1..=hi.1 {
                    r.cells.entry((cx, cz)).or_default().push(k as u32);
                }
            }
        }
        r
    }

    /// The cell of (x, z).
    fn cell(&self, x: f32, z: f32) -> (i32, i32) {
        ((x / self.cell_m).floor() as i32, (z / self.cell_m).floor() as i32)
    }

    /// The triangles of the cell of (x, z) that hold (x, z) by `inside`, in the order they were given.
    pub(crate) fn over(&self, x: f32, z: f32, inside: Inside) -> impl Iterator<Item = Hit> + '_ {
        let list = self.cells.get(&self.cell(x, z)).into_iter().flatten();
        list.filter_map(move |&k| {
            let t = &self.tris[k as usize];
            let w = weights(t, x, z, inside)?;
            Some(Hit { tri: k as usize, weights: w, y: w[0] * t[0][1] + w[1] * t[1][1] + w[2] * t[2][1] })
        })
    }

    /// The triangles listed in the cell of (x, z) and its eight neighbors: cells by x then z, each cell's triangles in
    /// the order they were given. A triangle in several of the cells comes once for each.
    pub(crate) fn around(&self, x: f32, z: f32) -> impl Iterator<Item = &Tri> + '_ {
        let (cx, cz) = self.cell(x, z);
        let cells = (-1..=1).flat_map(move |dx| (-1..=1).map(move |dz| (cx + dx, cz + dz)));
        cells.flat_map(move |c| self.cells.get(&c).into_iter().flatten().map(move |&k| &self.tris[k as usize]))
    }
}

#[cfg(test)]
mod tests;
