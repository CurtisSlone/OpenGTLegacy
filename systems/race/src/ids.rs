//! The ids the race flow and its events name: a car's row, a player, a place, a view, a wheel. Moved from the
//! Classic profile's ids at step 4a, as they were.

/// A car's row in the cars table for this drive: 0..n, any n (CHARTER section 3). In classic it equals GT2's car
/// slot (the order that "per car" stages and the pair step walk), so car 0 is the set-up's first entry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CarIndex(pub u16);

/// A human player (pad 1, pad 2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PlayerId(pub u8);

/// A view's row: 0 the main view, 1 the second split-screen view; the mirror is a pass of view 0 (GRAPHICS F3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ViewId(pub u8);

/// A place in the running order, 1-based (1..=n).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Place(pub core::num::NonZeroU8);

/// GT2's wheel order: 0 FL, 1 FR, 2 RL, 3 RR (traced).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum WheelPos {
    FrontLeft = 0,
    FrontRight = 1,
    RearLeft = 2,
    RearRight = 3,
}

impl WheelPos {
    pub const ALL: [WheelPos; 4] = [
        WheelPos::FrontLeft,
        WheelPos::FrontRight,
        WheelPos::RearLeft,
        WheelPos::RearRight,
    ];
    pub const fn axle(self) -> Axle {
        match self {
            WheelPos::FrontLeft | WheelPos::FrontRight => Axle::Front,
            WheelPos::RearLeft | WheelPos::RearRight => Axle::Rear,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Axle {
    Front = 0,
    Rear = 1,
}

impl Default for Place {
    /// The first.
    fn default() -> Self {
        Place(core::num::NonZeroU8::MIN)
    }
}

engine_storage::keep_inside!(CarIndex, Place);
