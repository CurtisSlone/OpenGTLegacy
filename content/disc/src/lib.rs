//! What the title importers and the installer share when they read a disc and build its items for the content
//! store (`ovol`). Nothing here knows a title's own file formats.
//!
//! * [`image`]: a player's disc image read in place (`.cue`, `.bin`, `.iso`).
//! * [`disc`]: a disc's files by path ([`disc::DiscFiles`]), its boot file and its serial.
//! * [`edition`]: another disc's cars and courses beside an installed title's own: the tag, the label and what
//!   an item is compared by.
//! * [`addon`]: a set of finished cars and courses compared with what is installed and added under an edition's tag.
//! * [`career`]: a title's events, licenses and awards written as one content file.
//! * [`layers`]: the coplanar draw layer rule for a course's faces.
//!
//! Depends on `ovol` only: its records, its volume reader and its installer. `ovol` does not name this crate.

#![forbid(unsafe_code)]

pub mod addon;
pub mod career;
pub mod disc;
pub mod edition;
pub mod image;
pub mod layers;
