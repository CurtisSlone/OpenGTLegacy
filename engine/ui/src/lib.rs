//! What the content tools (the Showroom, CourseRunner, the OVol explorer) share.
//!
//! The tools draw everything through the common renderer (`engine-render`): their 3D views through
//! the draw system, their panels as egui meshes through [`engine_render::UiMesh`]. Nothing here holds a GPU object
//! or draws by itself.
//!
//! | Module | What |
//! |---|---|
//! | [`cfg`] | `key = value` settings next to the executable, an app's cache folder by the names it gives, the log file |
//! | [`shell`] | the [`Tool`] trait (one egui frame), [`Host`] (a tool's egui frames on a renderer, owned or lent), the window loop ([`run_window`], feature `window`), [`Headless`] (the same frames offscreen, scripted) and [`WindowHost`] (a tool as a screen in another app's window, feature `window`) |
//! | [`painter`] | egui's output to [`engine_render::UiMesh`]es; egui's textures kept so they survive `clear_resources` |
//! | [`view3d`] | a 3D view inside the panels: its own target, an [`Orbit`] camera with [`NamedView`]s, mouse orbit / pan / zoom (or the tool's own camera: [`View3d::place`], [`View3d::draw_in`]) |
//! | [`fields`] | a schema-driven fields panel: a record's typed tree (its own [`fields::Node`]) as rows, stored values and real units |
//! | [`shot`] | PNG files (written and read), numbered names, contact sheets |
//!
//! A tool's whole frame is one call: [`Tool::frame`] gets an [`egui::Ui`] covering the window and a [`Gfx`] (the
//! renderer, and a way to drop every renderer resource that keeps egui's textures). A 3D view renders into its
//! target during that call and shows the target's texture as an egui image.
//!
//! A user's tags and fields go into [`fields`] as extra rows from a [`fields::RowSource`]; the record rows stay as
//! read.

pub mod cfg;
pub mod fields;
pub mod painter;
pub mod shell;
pub mod shot;
pub mod view3d;

pub use cfg::{CacheNames, Cfg, cache_dir, exe_dir, log, log_start, log_start_in};
pub use fields::{Field, FieldsPanel, FieldsView, Node, Row, RowSource, rows};
pub use painter::Painter;
pub use shell::{
    CLEAR, Gfx, Headless, Host, Painted, TUBE_POINTS_PER_LINE, Tool, WindowOptions, paint_target, tube_pixels_per_point,
};
#[cfg(feature = "window")]
pub use shell::{EventUse, WindowHost, run_window};
pub use view3d::{NamedView, Orbit, View3d};

/// Errors as text (shown in the panels and the log).
pub type Res<T> = Result<T, String>;
