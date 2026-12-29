//! Physics' part of the race world: the cars any [`PhysicsModel`] publishes,
//! written into `race-state`'s physics columns ([`Motion`], [`Progress`], [`Look`]). This is the one place physics
//! meets the rest of the race: the camera, the HUD and the drawing read those columns and never see which model
//! wrote them.
//!
//! Under the modern model the drawn pose, the wheels, the look and the progress are the classic components the
//! modern model writes back after each step, as [`PhysicsModel::cars`] gives them for both models.

use race_state::world::PhysicsColumns;
use race_state::{Body, Look, Motion, Progress, Tire, Wheel};
use ovol::models::records::gt2_classic::CarModelBox;

use crate::model::{CarState, PhysicsModel};
use profile_classic::Classic;
use profile_classic::course::CoursePoint;
use profile_classic::world::World;

/// The course's height (meters, course space) under `place` (course space, meters) for car `car`, looked for from
/// 3 m above it, the car's course section the hint (as the modern physics' chase floor looked). `None` with no
/// course, no such car or nothing under the place.
pub fn ground_m(w: &World<Classic>, car: usize, place: [f64; 3]) -> Option<f64> {
    let course = w.race.course.as_deref()?;
    let hint = w.cars.ground.rows.get(car)?.section_hint;
    let unit = |m: f64| (m * 65536.0) as i32;
    let hit = course.probe(
        hint as u16,
        CoursePoint {
            x: unit(place[0]),
            y: unit(place[1] + 3.0),
            z: unit(place[2]),
        },
    );
    (hit.height != 0x7FFF_FFFF).then(|| f64::from(hit.height) / 65536.0)
}

/// Why the cars were not written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WriteError {
    /// The model has a different number of cars than the world has car rows.
    CarCount { model: usize, world: usize },
}

impl std::fmt::Display for WriteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WriteError::CarCount { model, world } => {
                write!(f, "the physics has {model} cars, the race world {world} car rows")
            }
        }
    }
}

impl std::error::Error for WriteError {}

/// A car's size for the race world from GT2's model box: half its width in meters (the larger side of the box's x
/// at its scale). The radius stays 0: only the course cameras zoom on it, and the race has none yet.
pub fn body_of(m: &CarModelBox) -> Body {
    let sh = i32::from(m.scale) - 16;
    let x = i32::from(m.x[1]).max(i32::from(m.x[0]).abs());
    Body {
        radius_m: 0.0,
        half_width_m: f64::from((if sh >= 0 { x << sh } else { x >> -sh }) << 4) / 65536.0,
    }
}

/// Write `model`'s cars into the race world's physics columns, row k from the model's car k.
pub fn write(model: &impl PhysicsModel, out: &mut PhysicsColumns) -> Result<(), WriteError> {
    write_cars(&model.cars(), out)
}

/// Write published cars into the race world's physics columns, row k from car k.
pub fn write_cars(cars: &[CarState], out: &mut PhysicsColumns) -> Result<(), WriteError> {
    let rows = out.motion.len();
    if cars.len() != rows || out.progress.len() != rows || out.look.len() != rows {
        return Err(WriteError::CarCount {
            model: cars.len(),
            world: rows,
        });
    }
    for (k, c) in cars.iter().enumerate() {
        out.motion.rows[k] = motion(c);
        out.progress.rows[k] = progress(c);
        out.look.rows[k] = look(c);
    }
    Ok(())
}

fn motion(c: &CarState) -> Motion {
    Motion {
        position: c.draw_position,
        rotation: c.draw_rotation,
        wheels: c.wheels.map(|w| Wheel {
            place: w.place,
            steer: w.steer,
            spin: w.spin,
            stroke: w.stroke,
            camber: w.camber,
        }),
    }
}

fn progress(c: &CarState) -> Progress {
    Progress {
        lap: i32::from(c.lap),
        distance_m: c.distance_m,
        section: c.section,
    }
}

fn look(c: &CarState) -> Look {
    let l = &c.look;
    Look {
        light_row: l.light_row,
        braking: l.braking,
        shine: l.shine,
        shadow_position: l.shadow_position,
        shadow_rotation: l.shadow_rotation,
        tires: l.tires.map(|t| Tire {
            radius_m: t.radius,
            width_m: t.width,
            sidewall_m: t.sidewall,
        }),
    }
}

#[cfg(test)]
mod tests;
