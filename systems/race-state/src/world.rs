//! [`RaceWorld`]: the race's tables, each column in the group of the system that writes it.

use engine_core::access::AccessError;
use engine_core::entity::Column;

use crate::components::{
    Body, Clock, Contact, Controls, Feel, Look, Motion, Progress, Shot, Sound, Standing, Track, WheelEffect,
};
use crate::plan::{Datum, RACE, System};

/// The entity kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Car,
    View,
}

/// Local players: one view each.
pub const MAX_VIEWS: usize = 4;

/// The game's: the clock.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GameRows {
    pub clock: Clock,
}

/// The course's.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CourseRows {
    pub track: Track,
}

/// Input's, one row per view.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InputColumns {
    pub controls: Column<Controls>,
}

/// Physics', one row per car.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PhysicsColumns {
    pub motion: Column<Motion>,
    pub progress: Column<Progress>,
    pub look: Column<Look>,
    /// The sound's inputs (None: the model has no such car).
    pub sound: Column<Option<Sound>>,
    pub contact: Column<Contact>,
    /// Front left, front right, rear left, rear right.
    pub wheel_effects: Column<[WheelEffect; 4]>,
    /// None: nobody feels the car (see [`Feel`]).
    pub feel: Column<Option<Feel>>,
}

/// The race's, one row per car.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RaceColumns {
    pub standing: Column<Standing>,
}

/// The vehicle's, one row per car.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VehicleColumns {
    pub body: Column<Body>,
}

/// The camera's, one row per view. `None` before the camera's first step, and for a view with no mirror.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CameraColumns {
    pub shot: Column<Option<Shot>>,
    pub mirror: Column<Option<Shot>>,
}

/// Why a world was not built.
#[derive(Clone, Debug, PartialEq)]
pub enum WorldError {
    /// More views than local players.
    TooManyViews(usize),
    /// The race's plan breaks its rules.
    Plan(Vec<AccessError<Datum, System>>),
}

impl std::fmt::Display for WorldError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WorldError::TooManyViews(n) => write!(f, "{n} views: at most {MAX_VIEWS}"),
            WorldError::Plan(e) => write!(f, "the race's plan does not hold: {e:?}"),
        }
    }
}

impl std::error::Error for WorldError {}

/// The race's shared state. Car columns have one row per car, view columns one per view, all from
/// [`RaceWorld::new`] on; a row's index is its entity's index.
#[derive(Clone, Debug, PartialEq)]
pub struct RaceWorld {
    pub game: GameRows,
    pub course: CourseRows,
    pub input: InputColumns,
    pub physics: PhysicsColumns,
    pub race: RaceColumns,
    pub vehicle: VehicleColumns,
    pub camera: CameraColumns,
    cars: u32,
    views: u32,
}

impl RaceWorld {
    /// A world for `cars` cars and `views` views, every component at its default, once the race's plan holds.
    pub fn new(cars: usize, views: usize) -> Result<RaceWorld, WorldError> {
        if views > MAX_VIEWS {
            return Err(WorldError::TooManyViews(views));
        }
        RACE.check().map_err(WorldError::Plan)?;
        // (car counts are small: a field of cars, never past u32)
        let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        Ok(RaceWorld {
            game: GameRows::default(),
            course: CourseRows::default(),
            input: InputColumns { controls: col(views) },
            physics: PhysicsColumns {
                motion: col(cars),
                progress: col(cars),
                look: col(cars),
                sound: col(cars),
                contact: col(cars),
                wheel_effects: col(cars),
                feel: col(cars),
            },
            race: RaceColumns { standing: col(cars) },
            vehicle: VehicleColumns { body: col(cars) },
            camera: CameraColumns {
                shot: col(views),
                mirror: col(views),
            },
            cars: count(cars),
            views: count(views),
        })
    }

    pub fn car_count(&self) -> usize {
        self.cars as usize
    }

    pub fn view_count(&self) -> usize {
        self.views as usize
    }

    /// Every car, in row order.
    pub fn cars(&self) -> impl Iterator<Item = crate::Entity> + use<> {
        (0..self.cars).map(|i| crate::Entity::new(Kind::Car, i, 0))
    }

    /// Every view, in row order.
    pub fn views(&self) -> impl Iterator<Item = crate::Entity> + use<> {
        (0..self.views).map(|i| crate::Entity::new(Kind::View, i, 0))
    }

    /// The row of `e` in its kind's columns, if `e` names a row of this world.
    pub fn row(&self, e: crate::Entity) -> Option<usize> {
        let n = match e.kind {
            Kind::Car => self.cars,
            Kind::View => self.views,
        };
        (e.generation == 0 && e.index < n).then_some(e.index as usize)
    }
}

/// `n` rows at their default.
fn col<T: Clone + Default>(n: usize) -> Column<T> {
    Column {
        rows: vec![T::default(); n],
    }
}

#[cfg(test)]
mod tests;
