//! The content catalog (moved below `menu` and `screens` in G5, as G0b planned): every installed
//! car and course of every opened OVol root, read from the volumes' `Catalog` records. The Dealerships screen,
//! the Showroom, CourseRunner and the Arcade car and course select all read these lists.
//!
//! A root is a folder and its opened volume ([`Root`]); the callers keep their own root type and lend the pair.

pub mod cars;
pub mod courses;
pub mod price;
pub mod sale;
pub mod used;

use std::path::Path;

use ovol::io::Ovol;

/// An opened OVol root: its folder and its volume.
#[derive(Clone, Copy)]
pub struct Root<'a> {
    pub path: &'a Path,
    pub ovol: &'a Ovol,
}

/// A line for the log (stderr, as the rest of the game's).
pub(crate) fn log(s: &str) {
    eprintln!("{s}");
}
