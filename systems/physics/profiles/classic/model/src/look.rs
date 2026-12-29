//! What GT2's car draw is given besides the poses: the light row, the brake lamps, the shine and the shadow.

use classic_core::units::{Classic, Quantity};
use physics::model::{CarLook, TireSize};
use profile_classic::world::World;

/// The light row by the shade classes under the wheels (ovl0 `800140A4`): the most common of 0, 1, 2; a tie goes
/// to the lower row.
pub fn light_row_of(classes: [u8; 4]) -> u8 {
    let n = |c: u8| classes.iter().filter(|&&x| x == c).count();
    let (n0, n1, n2) = (n(0), n(1), n(2));
    if n0 < n1 {
        if n1 < n2 { 2 } else { 1 }
    } else if n0 < n2 {
        2
    } else {
        0
    }
}

/// GT2's reflection strength from the dirt (ovl0 `800140A4`): `f = min((dirt << 12) / 600000, 4096)`,
/// `((4096 - f) x 3) >> 7`: 96 clean, 0 at 600,000.
pub fn shine_of(dirt: i32) -> u8 {
    let f = ((i64::from(dirt) << 12) / 600_000).min(4096) as i32;
    (((4096 - f) * 3) >> 7) as u8
}

/// Car `k`'s look from Classic's components.
pub(crate) fn car_look(w: &World<Classic>, k: usize) -> CarLook {
    let c = &w.cars;
    let g = &c.render.rows[k].ground_transform;
    let dt = &c.spec.rows[k].drivetrain;
    CarLook {
        light_row: light_row_of(c.wheel_ground.rows[k].surface_attr.0),
        braking: c.control.rows[k].brake.0 != 0,
        shine: f64::from(shine_of(c.dirt.rows[k].0)) / 96.0,
        shadow_position: [
            g.translation.x.to_si(),
            g.translation.y.to_si(),
            g.translation.z.to_si(),
        ],
        shadow_rotation: g.rotation.map(|row| row.map(|v| v.to_si())),
        tires: core::array::from_fn(|a| TireSize {
            radius: dt.wheel_radius.0[a].to_si(),
            width: dt.tire_width.0[a].to_si(),
            sidewall: dt.tire_sidewall.0[a].to_si(),
        }),
    }
}

#[cfg(test)]
mod tests;
