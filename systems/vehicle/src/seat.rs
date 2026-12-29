//! Where an imported car's drawn body and wheels sit over the wheels GT2's physics drives (CARFIX, the car look;
//! `car_rig.rs` `body_lift_m`, `gt1_wheels_at_own_places`, read
//! for the facts).
//!
//! GT2's car frame has the ground at y = minus the ride height: at rest each wheel center is at y = R - q (R the tire
//! radius, q the ride height; the presented axles, [`crate::fit::axles`]). The GT3 and GT4 installers lay their
//! records with the ground at y = 0 (the tires touch it, the body lifted by q), and GT1's records are in GT2's frame
//! but not centered on GT2's wheelbase. So the drawn body moves by the mean over the wheels of (GT2's rest center -
//! the record's center), along y for every imported title (plus GT4's -8 mm, the drop legacy's user checked) and
//! along z for GT1 too. The wheels are drawn at the physics wheel centers; a GT1 wheel keeps its own place against
//! the seated body (x and z: GT1's track and wheelbase differ from the spec's on some cars). The shadow stays on the
//! road.

use crate::fit::AxleFit;

/// GT4's body drop on top of the seat, meters (GT4 bodies sit a little high without it).
pub const GT4_BODY_DROP_M: f64 = -0.008;

/// A record's wheel as the seat reads it: its place (0 front left, 1 front right, 2 rear left, 3 rear right) and
/// its center in the record's frame, meters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RecordWheel {
    pub place: u8,
    pub centre: [f32; 3],
}

/// How a car's drawing sits on GT2's wheels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Seat {
    /// Added to every body part's place (the car frame, meters): (0, dy, dz).
    pub body: [f64; 3],
    /// Per wheel place: added to the physics wheel center where that wheel's parts are drawn (GT1's own places,
    /// x and z; zero for the other titles).
    pub wheel: [[f64; 3]; 4],
    /// GT2's rest wheel centers per place (the presented axles), meters.
    pub rest: [[f64; 3]; 4],
}

/// GT2's rest center of wheel `place` on `axles` (x: the half track GT2's car view uses, `menu_x`; the left wheels
/// at minus it).
pub fn rest_centre(axles: &[AxleFit; 2], place: u8) -> [f64; 3] {
    let a = &axles[usize::from(place / 2).min(1)];
    let x = f64::from(a.menu_x);
    [
        if place.is_multiple_of(2) { -x } else { x },
        f64::from(a.y),
        f64::from(a.z),
    ]
}

/// The seat of a car of `title` ("gt1", "gt3", "gt4"; any other: none) with these record wheels on these axles.
/// None: no wheels on places 0..3, or a title whose records are drawn as they lie (GT2).
pub fn seat(title: &str, wheels: &[RecordWheel], axles: &[AxleFit; 2]) -> Option<Seat> {
    if !matches!(title, "gt1" | "gt3" | "gt4") {
        return None;
    }
    let ws: Vec<&RecordWheel> = wheels.iter().filter(|w| w.place < 4).collect();
    if ws.is_empty() {
        return None;
    }
    let mean = |a: usize| {
        ws.iter()
            .map(|w| rest_centre(axles, w.place)[a] - f64::from(w.centre[a]))
            .sum::<f64>()
            / ws.len() as f64
    };
    let lift = if title == "gt4" { GT4_BODY_DROP_M } else { 0.0 };
    let dz = if title == "gt1" { mean(2) } else { 0.0 };
    let body = [0.0, mean(1) + lift, dz];
    let rest = core::array::from_fn(|k| rest_centre(axles, k as u8));
    let mut wheel = [[0.0; 3]; 4];
    if title == "gt1" {
        for w in &ws {
            let r = rest[usize::from(w.place)];
            let k = usize::from(w.place);
            wheel[k] = [
                f64::from(w.centre[0]) + body[0] - r[0],
                0.0,
                f64::from(w.centre[2]) + body[2] - r[2],
            ];
        }
    }
    Some(Seat { body, wheel, rest })
}

#[cfg(test)]
mod tests;
