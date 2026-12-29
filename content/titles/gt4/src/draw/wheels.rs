//! Where a GT4 car's wheels sit and how its body sits over them,
//! as GT4 places them:
//!
//! * **x**: the tire's own middle on the hub's half track, the half tread less the per-side inset (RACINGMODIFY +2 /
//!   +4 and +19 / +20: `(track - 2 inset) / 2`). GT4's wheel and tire models have their origin on the wheel's outer
//!   face with the tire running inward, so rim and tire move out by the tire's middle (GT4-WHEEL: the middle of the
//!   tire's own vertices, not half its width, for the tires whose sidewall bulges past the face).
//! * **y**: the wheel center at `R - q` over the body's model origin (R the tread radius, TIRESIZE; q the stock ride
//!   height, SUSPENSION +4 front, +10 rear). The record's frame has the ground at y = 0: the tires touch it (centers
//!   at y = R) and the body is lifted by the ride height, the mean of the axles when they differ
//!   (GT4 Revisited's body lift: the body is not pitched). The shadow stays on the ground.
//!
//! [`Rule::Legacy13`] is what legacy's car adapter 13 laid in the OVol (the converted reference): the wheel face on
//! the half tread, centers 0.165 m over the origin; the port moved them at load.

use super::view::Axle;
use super::walk::Batch;

/// Where GT4's wheel centers sat over the car's origin in legacy's adapter 13 (meters).
pub const LEGACY_WHEEL_CENTER_Y: f32 = 0.165;
/// The lift of a car with no axles (meters).
pub const DEFAULT_LIFT: f32 = 0.185;

/// Which placement rule the drawing follows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rule {
    /// The game's: the tire's middle on the hub's half track, the body at the ride height.
    #[default]
    Game,
    /// Legacy adapter 13's record (the converted reference): the wheel's face on the half tread, the wheel centers
    /// [`LEGACY_WHEEL_CENTER_Y`] over the origin.
    Legacy13,
}

/// The body's lift (meters added to every body y so the ground is y = 0) from the axles and the stock ride heights
/// (front, rear). No axles: [`DEFAULT_LIFT`]; no ride heights (or [`Rule::Legacy13`]): the tires' mean radius less
/// [`LEGACY_WHEEL_CENTER_Y`].
pub fn lift(axles: Option<(Axle, Axle)>, ride: Option<[f32; 2]>, rule: Rule) -> f32 {
    match (axles, ride, rule) {
        (None, _, _) => DEFAULT_LIFT,
        (Some(_), Some([f, r]), Rule::Game) => (f + r) / 2.0,
        (Some((f, r)), _, _) => (f.radius + r.radius) / 2.0 - LEGACY_WHEEL_CENTER_Y,
    }
}

/// The wheel centers' height over the body's model origin (meters, the mean of the axles): what
/// `Placement::wheel_center_y_m` records.
pub fn centre_over_origin(axles: Option<(Axle, Axle)>, lift: f32, rule: Rule) -> f32 {
    match (axles, rule) {
        (Some((f, r)), Rule::Game) => (f.radius + r.radius) / 2.0 - lift,
        _ => LEGACY_WHEEL_CENTER_Y,
    }
}

/// The hub's half track of axle `a` (the wheel node's |x|): the half tread less the inset ([`Rule::Game`]), the half
/// tread ([`Rule::Legacy13`]).
pub fn hub_x(a: &Axle, rule: Rule) -> f32 {
    match rule {
        Rule::Game => a.x - a.inset,
        Rule::Legacy13 => a.x,
    }
}

/// How far rim and tire move along x in the right wheel's frame (+x outward) so the tire's middle is on the hub:
/// minus the middle of the tire's vertices under `xf` (its x placement: the unit tire scaled to the width, mirrored
/// to face +x). Zero for [`Rule::Legacy13`] or a tire with no vertices.
pub fn outward<'a>(tire: impl IntoIterator<Item = &'a Batch>, xf: impl Fn(f32) -> f32, rule: Rule) -> f32 {
    if rule == Rule::Legacy13 {
        return 0.0;
    }
    let (lo, hi) = tire
        .into_iter()
        .flat_map(|b| b.verts.iter().map(|v| xf(v.p[0])))
        .fold((f32::MAX, f32::MIN), |(lo, hi), x| (lo.min(x), hi.max(x)));
    if lo > hi { 0.0 } else { -(lo + hi) / 2.0 }
}

#[cfg(test)]
mod tests;
