//! The grid as the race flow has it: how many cars a race can have, each entry's grid slot, the
//! first lap and sector line of a car placed on the course, and the pit stalls a grid of more than GT2's six
//! shares. Built from the race's entries and the course's timing lines alone, without a profile, so a page can list
//! the grid before the race is loaded. Putting the cars on the road is the profile's (the Classic profile's start,
//! and the places behind GT2's six that the physics crate's grid finds on the road). [`GridRoad`] is what that
//! placing reads of a road; the crate that works a road out implements it.

use crate::components::CarRaceState;
use crate::resources::CourseTiming;
use classic_core::units::Classic;

/// The cars a race can have.
pub const MOST: usize = 16;
/// The cars GT2's races have.
pub const GT2: usize = 6;

/// One place of a road's line, as a grid stands along it. Meters, the profile's ground frame (x, y).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RoadPoint {
    /// Along the line from its first place.
    pub s: f64,
    pub p: [f64; 2],
    /// The way of the line here, length 1.
    pub way: [f64; 2],
    /// From the line to the road's end and to the first wall: to the left, to the right.
    pub edge: [f64; 2],
    pub wall: [f64; 2],
    /// The course distance.
    pub distance: f64,
}

/// The line a grid of more than [`GT2`] cars is lined up along: what placing the cars reads of a road. Meters.
pub trait GridRoad {
    /// The line comes round to its start.
    fn closed(&self) -> bool;
    /// Along the line, once round (an open course: from end to end).
    fn length(&self) -> f64;
    /// The line's place at `s` along it, or the nearest one before.
    fn point_at(&self, s: f64) -> RoadPoint;
    /// Where the point `p` is, its course distance being `distance`: along the line and to its left.
    fn place_of(&self, p: [f64; 2], distance: f64) -> (f64, f64);
}

/// An entry's grid slot: the one its build gives, else its place in the list (a free drive puts its one car on slot
/// 0).
pub const fn slot(grid: Option<u8>, index: usize) -> u8 {
    match grid {
        Some(g) => g,
        None => index as u8,
    }
}

/// The entries in grid order, the front first: their indices, by slot (entries on one slot in list order). `grid`:
/// each entry's slot as its build gives it ([`slot`]).
pub fn front_first(grid: impl IntoIterator<Item = Option<u8>>) -> Vec<usize> {
    let mut by: Vec<(u8, usize)> = grid.into_iter().enumerate().map(|(k, g)| (slot(g, k), k)).collect();
    by.sort_by_key(|&(s, _)| s);
    by.into_iter().map(|(_, k)| k).collect()
}

/// `80033330`'s lap set-up: the next sector line is the first one beyond the car's course distance; a car before
/// every line (behind the start line, at the end of the lap) is on lap 0 heading for line 0, any other on lap 1.
pub fn start_lap(timing: &CourseTiming<Classic>, distance: i32) -> (i16, u8) {
    let lines = &timing.sector_lines;
    match lines.iter().position(|l| l.0 > distance) {
        Some(k) => (1, k as u8),
        None => (0, 0),
    }
}

/// A grid of more than [`GT2`] cars shares GT2's pit stalls: the cars six apart have one.
pub fn share_pit_stalls(race_state: &mut [CarRaceState]) {
    for i in GT2..race_state.len() {
        race_state[i].pit_box_node = race_state[i % GT2].pit_box_node;
    }
}

#[cfg(test)]
mod tests;
