//! A course's TV cameras as typed rows in real units: the shape proposed for the OVol record
//! and what the director reads. Positions are meters in the course's frame (right-handed, +y up; the frame the
//! cars' poses are in), distances are meters along the route, angles radians.
//!
//! **Zoom** is a focal length in half picture widths of a 4:3 picture: `tan(half the horizontal field of view) = 1
//! / focal`. GT2's projection distance H belongs to a 320 pixel wide picture, so `focal = H / 160`.
//!
//! The rules are GT2's (ovl0 `800117C4`, `800109FC`, `80011890`) in
//! reals: the first row whose lap range and distance range hold the watched car is live; the camera's place on its
//! path and its zoom follow the car's progress through the row's distance range.

use crate::math::V3;

/// A course's camera table.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CourseCameras {
    /// Laps past this fold back into 1..=`lap_fold` for the rows' lap ranges (0: no folding).
    pub lap_fold: u16,
    /// The rows in the title's order: the first match is used.
    pub rows: Vec<CameraRow>,
}

/// One camera: live while the watched car's (folded) lap is in `lap_first..=lap_last` and its distance in
/// `from_m..to_m` (the range wraps at the course length when `to_m < from_m`).
#[derive(Clone, Debug, PartialEq)]
pub struct CameraRow {
    pub lap_first: u16,
    pub lap_last: u16,
    pub from_m: f64,
    pub to_m: f64,
    pub shot: Shot,
}

/// What a camera does.
#[derive(Clone, Debug, PartialEq)]
pub enum Shot {
    /// The eye runs along `path` with the car's progress, aimed at the car; the zoom goes from `focal[0]` to
    /// `focal[1]`.
    Follow { focal: [f64; 2], path: Path },
    /// A fixed eye and direction (it does not turn to the car): [`crate::math::euler`] of the three angles.
    Fixed { eye: V3, yaw: f64, pitch: f64, roll: f64, focal: f64 },
    /// A view from the watched car: a mount of the race's mount table.
    OnBoard { mount: u8, focal: f64 },
    /// The eye on `path`, aimed at the car, zoomed so the car's bounding radius is `fill` half picture widths on
    /// the screen: `focal = fill x distance / radius`, held to at most `focal_max` and then at least `focal_min`
    /// (in that order, as GT2 does: a row whose bounds are swapped shows one of the two values).
    Tracking { focal_max: f64, focal_min: f64, fill: f64, path: Path },
    /// A camera the title stores and no code here plays: the camera stays where it was.
    Hold,
}

/// A camera path, walked by progress 0..1 over the lengths of its parts.
#[derive(Clone, Debug, PartialEq)]
pub enum Path {
    /// Points joined by straight lines; `length` is the length of the part that ends at the point (the first
    /// point's is not walked but counts in the total, as in GT2).
    Linear(Vec<PathPoint>),
    /// Cubic parts: `point + c[0] w^3 + c[1] w^2 + c[2] w` per axis, w from 0 to 1 over the part.
    Cubic(Vec<PathCubic>),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PathPoint {
    pub length: f64,
    pub point: V3,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PathCubic {
    pub length: f64,
    pub point: V3,
    /// Per axis (x, y, z) the coefficients of w^3, w^2 and w, meters.
    pub coef: [[f64; 3]; 3],
}

impl CourseCameras {
    /// The live row for a car on lap `lap` at `distance_m` along the route (GT2's `800117C4`): the first whose lap
    /// range holds the folded lap and whose distance range holds the distance, taken one course length further on
    /// when the car is past the row's first lap.
    pub fn select(&self, lap: i32, distance_m: f64, length_m: f64) -> Option<usize> {
        let fold = i32::from(self.lap_fold);
        let lap = if fold != 0 && fold < lap { (lap - 1) % fold + 1 } else { lap };
        self.rows.iter().position(|r| {
            if lap < i32::from(r.lap_first) || i32::from(r.lap_last) < lap {
                return false;
            }
            let end = if r.to_m < r.from_m { r.to_m + length_m } else { r.to_m };
            let d = if i32::from(r.lap_first) < lap { distance_m + length_m } else { distance_m };
            r.from_m <= d && d < end
        })
    }
}

impl CameraRow {
    /// The car's progress through the row, 0 at its start to 1 at its end (GT2's `800109FC`; 0 for an empty row).
    pub fn progress(&self, distance_m: f64, length_m: f64) -> f64 {
        let end = if self.to_m < self.from_m { self.to_m + length_m } else { self.to_m };
        let d = if distance_m < self.from_m { distance_m + length_m } else { distance_m };
        let span = end - self.from_m;
        if span == 0.0 { 0.0 } else { (d - self.from_m) / span }
    }
}

impl Path {
    /// The point at progress `u` (GT2's `80011890`: `800118F8` linear, `80011A58` cubic). A path of one part, or
    /// of no length, is its first point; an empty path is the origin.
    pub fn point(&self, u: f64) -> V3 {
        match self {
            Path::Linear(p) => linear(p, u),
            Path::Cubic(s) => cubic(s, u),
        }
    }

    /// The path's first point (None: an empty path).
    pub fn first(&self) -> Option<V3> {
        match self {
            Path::Linear(p) => p.first().map(|q| q.point),
            Path::Cubic(s) => s.first().map(|q| q.point),
        }
    }
}

fn linear(pts: &[PathPoint], u: f64) -> V3 {
    let n = pts.len();
    if n == 0 {
        return [0.0; 3];
    }
    let total: f64 = pts.iter().map(|p| p.length).sum();
    if total == 0.0 || n < 2 {
        return pts[0].point;
    }
    let mut d = total * u;
    let mut k = 0;
    let mut ln = pts[0].length;
    while k < n - 1 {
        ln = pts[k + 1].length;
        if d < ln {
            break;
        }
        d -= ln;
        k += 1;
    }
    let w = if ln != 0.0 { (d / ln).clamp(0.0, 1.0) } else { 0.0 };
    let a = pts[k].point;
    let b = pts[(k + 1).min(n - 1)].point;
    core::array::from_fn(|i| a[i] + (b[i] - a[i]) * w)
}

fn cubic(segs: &[PathCubic], u: f64) -> V3 {
    let n = segs.len();
    if n == 0 {
        return [0.0; 3];
    }
    let total: f64 = segs.iter().map(|s| s.length).sum();
    if total == 0.0 || n < 2 {
        return segs[0].point;
    }
    let mut d = total * u;
    let mut i = 0;
    let mut ln = 0.0;
    while i < n {
        ln = segs[i].length;
        if d < ln {
            break;
        }
        d -= ln;
        i += 1;
    }
    let w = if ln != 0.0 { (d / ln).clamp(0.0, 1.0) } else { 0.0 };
    let s = &segs[i.min(n - 1)];
    core::array::from_fn(|k| s.point[k] + ((s.coef[k][0] * w + s.coef[k][1]) * w + s.coef[k][2]) * w)
}

#[cfg(test)]
mod tests;
