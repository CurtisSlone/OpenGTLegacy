//! Cameras for a course that stores none (or whose stored cameras are not by its road): tracking cameras made from
//! the route, the rule legacy's course presenter used for imported courses (its gt2-ovol `present_tro.rs`
//! `cameras`): one camera per stretch of about 150 m, at the stretch's middle, 14 m out from the route's middle on
//! alternating sides and 6 m up, turning to the car and zooming to keep its size; one set for the lap before the
//! line and one for every lap after it.

use crate::math::V3;
use crate::rows::{CameraRow, CourseCameras, Path, PathPoint, Shot};

/// A point of the route's middle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoutePoint {
    /// Its distance along the route, meters.
    pub distance_m: f64,
    pub position: V3,
    /// The unit vector across the road at it (x, z), to the right of the direction of travel.
    pub across: [f64; 2],
}

/// The generator's settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rule {
    /// The stretch a camera covers, meters (the route is cut into equal stretches nearest this; at least three).
    pub spacing_m: f64,
    /// How far out from the route's middle, meters.
    pub out_m: f64,
    /// How far above the route's middle, meters.
    pub up_m: f64,
    /// The zoom: at most, at least, and the car's size on screen ([`Shot::Tracking`]). Legacy's H 597 and 343 and
    /// scale 3,276.
    pub focal_max: f64,
    pub focal_min: f64,
    pub fill: f64,
}

impl Default for Rule {
    fn default() -> Rule {
        Rule {
            spacing_m: 150.0,
            out_m: 14.0,
            up_m: 6.0,
            focal_max: 597.0 / 160.0,
            focal_min: 343.0 / 160.0,
            fill: 1.35 * 3276.0 / 4096.0,
        }
    }
}

/// The farthest a camera may sit out from a route point on one side (+1 along `across`, -1 against), meters.
pub type Limit<'a> = &'a dyn Fn(&RoutePoint, f64) -> f64;

/// The cameras of a route. `route`: its middle in order of distance; `length_m`: the route's length;
/// `point_to_point`: an open course (its last camera stays live past the end). `limit`: how far out a camera may
/// sit at a route point on a side (+1 right, -1 left), for a course with walls close to the road (None: no limit).
/// An empty table when the route has no points or no length.
pub fn from_route(
    route: &[RoutePoint],
    length_m: f64,
    point_to_point: bool,
    rule: &Rule,
    limit: Option<Limit<'_>>,
) -> CourseCameras {
    let bad = |v: f64| v.is_nan() || v <= 0.0;
    if route.is_empty() || bad(length_m) || bad(rule.spacing_m) {
        return CourseCameras::default();
    }
    let k = ((length_m / rule.spacing_m).round() as usize).max(3);
    // the last route point at or before a distance
    let at = |m: f64| route.iter().rev().find(|p| p.distance_m <= m).unwrap_or(&route[0]);
    let mut rows = Vec::with_capacity(2 * k);
    for lap in 0..=1u16 {
        for i in 0..k {
            let (a, b) = (length_m * i as f64 / k as f64, length_m * (i + 1) as f64 / k as f64);
            let p = at((a + b) / 2.0);
            let side = if i % 2 == 0 { 1.0 } else { -1.0 };
            let out = limit.map_or(rule.out_m, |f| f(p, side).min(rule.out_m).max(0.0));
            let eye = [
                p.position[0] + p.across[0] * side * out,
                p.position[1] + rule.up_m,
                p.position[2] + p.across[1] * side * out,
            ];
            rows.push(CameraRow {
                lap_first: lap,
                lap_last: lap,
                from_m: a,
                to_m: if i + 1 == k && point_to_point { f64::MAX } else { b },
                shot: Shot::Tracking {
                    focal_max: rule.focal_max,
                    focal_min: rule.focal_min,
                    fill: rule.fill,
                    path: Path::Linear(vec![PathPoint { length: 0.0, point: eye }]),
                },
            });
        }
    }
    CourseCameras { lap_fold: 1, rows }
}

#[cfg(test)]
mod tests;
