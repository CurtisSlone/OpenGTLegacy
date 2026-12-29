//! The course as the physics and the AI read it. GT2's typed course and its queries are the `course` crate's,
//! named here again with what needs the classic world: the car's course distance
//! for the race tick ([`TypedCourseLocator`]) and each wheel's for a license test's stop box
//! ([`TypedWheelDistances`]), which the race flow's stages ask the profile for.

pub use course::course::*;

use classic_core::units::CourseDistanceQ;
use race::ids::CarIndex;

/// Where a car is along the course, from its position (GT2 `course_track_distance`, the course system's code): the
/// Classic profile's integer locator, which the race flow's T12 stage asks. The course types of task VS-12
/// implement it ([`TypedCourseLocator`]); a slice's fixture hands in the captured value.
pub trait CourseLocator {
    fn course_distance(&mut self, world: &crate::World<crate::Classic>, car: CarIndex) -> CourseDistanceQ;
}

/// Each wheel's course distance for a license test's stop box (`8003D444`: the wheel points `(position + offset)
/// << 4` projected from the car's section hint).
pub trait WheelDistances {
    fn wheel_distances(&mut self, world: &crate::World<crate::Classic>, car: CarIndex) -> [CourseDistanceQ; 4];
}

/// [`WheelDistances`] on the typed course: the body position plus each wheel's suspension offset, projected as
/// the car's own distance is ([`TypedCourseLocator`]). No capture holds the wheel distances:
/// branch-marked, not fixture-proven.
#[derive(Clone, Copy, Debug, Default)]
pub struct TypedWheelDistances;

impl WheelDistances for TypedWheelDistances {
    fn wheel_distances(&mut self, world: &crate::World<crate::Classic>, car: CarIndex) -> [CourseDistanceQ; 4] {
        use classic_core::units::{PhysLen, Vec3};
        let i = car.0 as usize;
        let course = world.race.course.as_deref().expect("the course is loaded");
        let pos = world.cars.body.rows[i].position;
        let hint = world.cars.ground.rows[i].section_hint as u16;
        let off = world.cars.suspension.rows[i].offset;
        core::array::from_fn(|w| {
            let o = off.0[w];
            let p = Vec3 {
                x: PhysLen(pos.x.0.wrapping_add(o.x.0)),
                y: PhysLen(pos.y.0.wrapping_add(o.y.0)),
                z: PhysLen(pos.z.0.wrapping_add(o.z.0)),
            };
            course.track_distance(hint, CoursePoint::from_physics(p))
        })
    }
}

/// The course distance of a car from the typed course (GT2 `8003CDE8`'s `80028BF8` call: the car position in the
/// course frame, located from the section hint): [`CourseLocator`] on the world's course
/// (replaces the captured distance).
#[derive(Clone, Copy, Debug, Default)]
pub struct TypedCourseLocator;

impl TypedCourseLocator {
    pub fn distance(world: &crate::World<crate::Classic>, car: CarIndex) -> CourseDistanceQ {
        let i = car.0 as usize;
        let course = world.race.course.as_deref().expect("the course is loaded");
        let p = CoursePoint::from_physics(world.cars.body.rows[i].position);
        course.track_distance(world.cars.ground.rows[i].section_hint as u16, p)
    }
}

impl CourseLocator for TypedCourseLocator {
    fn course_distance(&mut self, world: &crate::World<crate::Classic>, car: CarIndex) -> CourseDistanceQ {
        Self::distance(world, car)
    }
}

#[cfg(test)]
mod tests;
