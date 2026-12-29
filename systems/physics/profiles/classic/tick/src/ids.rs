//! Ids and small fixed-shape containers. A car's row, a player, a place, a view and a
//! wheel are the race crate's (`race::ids`).

/// The entity kinds (one table each).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum EntityKind {
    Car,
    View,
    SmokePuff,
}

pub type Entity = engine_core::entity::Entity<EntityKind>;

/// A grid position from the course's grid slot list (set-up entry +0x8D).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GridSlot(pub u8);

/// A car in the car database: the 5-character code (the type is
/// `gt2-cardb`'s).
pub use cardb::CarId;

/// An event in the event database (the save's best-place index maps to these).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EventId(pub u32);

/// A course, by its key in the course list (set-up +0x40). Resolved to files by the course reader.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CourseKey(pub String);

/// Four values in GT2's wheel order. Wheels are not entities: every wheel loop is per car in this fixed order and the
/// drivetrain couples the four (kept).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PerWheel<T>(pub [T; 4]);

/// Two values, front then rear.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PerAxle<T>(pub [T; 2]);

/// [`engine_storage::keep::Keep`] for the lists by wheel and by axle.
macro_rules! keep_list {
    ($($t:ident),*) => {$(
        impl<T: engine_storage::keep::Keep> engine_storage::keep::Keep for $t<T> {
            fn put(&self, o: &mut engine_storage::keep::Out) {
                self.0.put(o);
            }
            fn get(&mut self, i: &mut engine_storage::keep::In<'_>) -> Result<(), engine_storage::keep::Why> {
                self.0.get(i)
            }
            fn shape(s: &mut engine_storage::keep::Shape) -> String {
                format!("{}<{}>", stringify!($t), T::shape(s))
            }
        }
    )*};
}
keep_list!(PerWheel, PerAxle);
