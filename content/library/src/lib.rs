//! Installed content as the tools and the game's screens list it.
//!
//! | Module | What |
//! |---|---|
//! | [`roots`] | [`Root`]: an opened OVol root; [`open_roots`] opens every folder given and tells the caller's log |
//! | [`list`] | [`Library`]: items (cars, courses) by title and group, with search, filters and next / previous |
//!
//! Nothing here draws or names an engine crate: the caller hands in where log lines go, and the list's widget
//! lives with the screens that show it.

pub mod list;
pub mod roots;

pub use list::{Item, Library};
pub use roots::{Root, open_roots};
