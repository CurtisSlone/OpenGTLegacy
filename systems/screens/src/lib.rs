//! The content tools as game screens (`systems/screens`).
//!
//! | Module | What |
//! |---|---|
//! | [`showroom`] | the Showroom: every installed car, an engine-ui [`engine_ui::Tool`] |
//! | [`courserunner`] | CourseRunner: every installed course, an engine-ui Tool |
//! | [`shell`] | the tool shell both tools use: list, side panel and middle, the headless script runner, `--size` |
//! | [`list`] | the library list's widget (the list itself is `content-library`'s) |
//! | [`tree`] | a record's derived tree as the fields panel's own tree |
//! | [`host`] | [`host::Screens`]: the tools shown as screens inside a game's window (made once, kept), and the frame around one |
//!
//! The tools' own binaries (`apps/showroom`, `apps/courserunner`) are thin: they open a window or run headless over
//! these libraries. The game (`systems/game`) hosts them as its `Screen` state. Nothing here depends on the menu or the
//! game.

pub mod courserunner;
pub mod host;
pub mod list;
pub mod shell;
pub mod showroom;
pub mod tree;

pub use host::{ScreenKind, Screens};
