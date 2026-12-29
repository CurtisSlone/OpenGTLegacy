//! The game's tile menu (menu v2) as a game system (`systems/menu`).
//!
//! | Module | What |
//! |---|---|
//! | [`layout`] | the layout file (`assets/menu/gt-menu-v2.json`): palette, pages, tiles, texts, places |
//! | [`state`] | [`Menu`]: the menu's state and rules (page, selection, slide, panel, pointer, notes), apart from drawing |
//! | [`dealers`] | the Dealerships screen (in the menu's own look) |
//! | [`options`] | the Options page (the settings' tabs and rows; the game names them) |
//! | [`garage`] | the Garage page (the player's cars, the current car) |
//! | [`events`] | The event halls: GT Mode's events, entered with the current car |
//! | [`gtauto`] | GT Auto: the current car's parts and settings |
//! | [`arcade`] | Arcade Mode's page: the race card, its course and car pickers and the starting grid (the game owns its flow) |
//! | `list` | the pages' list: row places, keep-in-view, the pointer's row and cursor, colors, the scroll bar |
//! | [`draw`], [`art`], [`pictures`], [`turntable`], [`cursor`], [`standin`] | the drawing: fonts, background, tiles, pictures, live car views |
//! | [`title`] | the title screen: its list and its picture |
//! | [`cue`] | which menu sound an action plays |
//! | [`paint`] | a car's paints and the number the garage keeps for one |
//! | [`files`] | where the layout, the fonts and the installs are (a cfg file next to the executable, flags) and loading them |
//!
//! Time is a value the caller hands in (`now`, seconds): the game hands its tick time to the rules and its draw time
//! to the drawing. Nothing here reads a clock or owns a window.

pub mod arcade;
pub mod art;
pub mod cue;
pub mod cursor;
pub mod dealers;
pub mod draw;
pub mod files;
pub mod garage;
pub mod options;
pub mod own;
pub mod events;
pub mod gtauto;
pub mod layout;
mod list;
pub mod lobby;
pub mod paint;
pub mod pause;
pub mod pictures;
pub mod prerace;
pub mod standin;
pub mod state;
pub mod title;
pub mod turntable;

pub use files::{Loaded, MenuFiles, load};
pub use own::OwnArt;
pub use layout::Layout;

/// The screen name of the Arcade tile: the game shows its car and course select (`game::arcade`).
pub const ARCADE_SCREEN: &str = "arcade";
pub use state::Menu;

/// Errors as text.
pub type Res<T> = Result<T, String>;

static SINK: std::sync::RwLock<Option<fn(&str)>> = std::sync::RwLock::new(None);

/// Where the menu's log lines go (the binary's log file); until set, stderr.
pub fn set_log(sink: fn(&str)) {
    if let Ok(mut g) = SINK.write() {
        *g = Some(sink);
    }
}

/// A log line.
pub fn log(msg: &str) {
    match SINK.read().ok().and_then(|g| *g) {
        Some(f) => f(msg),
        None => eprintln!("menu: {msg}"),
    }
}
