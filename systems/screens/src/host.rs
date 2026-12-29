//! Tool screens: the Showroom, CourseRunner and the OVol Explorer shown inside a game's own window and process (the
//! game's `Screen` state). A Tools page tile with `screen` opens one; Esc
//! (always, even while a text field has the keyboard), B on a controller or the "Back to menu" button returns to the
//! menu as it was (the Tools page, the tile still selected).
//!
//! Each tool is made on first open from the OVol roots the host was given and kept for later opens. The tools draw
//! through the host's renderer, lent with a mark ([`engine_ui::Host::lent`]): their clears drop only what was made
//! after the menu loaded. The menu's own caches made later (glyph textures, text atlases, shapes) can go with a tool's
//! clear; [`Screens::caches_stale`] says when to make them again.
//!
//! The OVol Explorer is a tool outside the game (tools/ovol-explorer, a layer above systems): a binary that wants it
//! as a screen hands [`Screens::with_explorer`] a maker for it, so nothing here depends upward.

use input::prompt::say;
use std::path::PathBuf;

use engine_ui::{Gfx, Res, Tool};

/// Makes the OVol Explorer over the given OVol roots (handed in by the binary).
pub type ToolMaker = Box<dyn Fn(Vec<PathBuf>) -> Box<dyn Tool>>;
/// A tool screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScreenKind {
    Showroom,
    CourseRunner,
    OvolExplorer,
}

impl ScreenKind {
    pub const ALL: [ScreenKind; 3] = [ScreenKind::Showroom, ScreenKind::CourseRunner, ScreenKind::OvolExplorer];

    /// The name a tile's `screen` uses.
    pub fn name(self) -> &'static str {
        match self {
            ScreenKind::Showroom => "showroom",
            ScreenKind::CourseRunner => "courserunner",
            ScreenKind::OvolExplorer => "ovol-explorer",
        }
    }

    /// The name shown on the screen.
    pub fn title(self) -> &'static str {
        match self {
            ScreenKind::Showroom => "Showroom",
            ScreenKind::CourseRunner => "CourseRunner",
            ScreenKind::OvolExplorer => "OVol Explorer",
        }
    }

    pub fn parse(s: &str) -> Option<ScreenKind> {
        ScreenKind::ALL.into_iter().find(|k| k.name() == s)
    }
}

/// The tool screens: which one is up, and the tools made so far.
pub struct Screens {
    roots: Vec<PathBuf>,
    shots: PathBuf,
    open: Option<ScreenKind>,
    showroom: Option<Box<crate::showroom::Showroom>>,
    runner: Option<Box<crate::courserunner::Runner>>,
    explorer: Option<Box<dyn Tool>>,
    explorer_maker: Option<ToolMaker>,
    /// The name of the log file the tools' own lines go to, and its folder (None: next to the executable).
    log_name: String,
    log_dir: Option<PathBuf>,
    logger: fn(&str),
    /// The renderer's resource generation the menu's caches were last checked at.
    seen: u64,
    /// The tool log was started.
    logging: bool,
}

impl Screens {
    /// Tools over the OVol roots `roots`, shots (the Showroom's and CourseRunner's "save shot") into `shots`.
    pub fn new(roots: Vec<PathBuf>, shots: PathBuf) -> Screens {
        Screens {
            roots,
            shots,
            open: None,
            showroom: None,
            runner: None,
            explorer: None,
            explorer_maker: None,
            log_name: "game-tools".into(),
            log_dir: None,
            logger: |m| eprintln!("{m}"),
            seen: 0,
            logging: false,
        }
    }

    /// The OVol Explorer's maker (without one, its tile says it is not here).
    pub fn with_explorer(mut self, maker: ToolMaker) -> Screens {
        self.explorer_maker = Some(maker);
        self
    }

    /// Where the host's own lines go (screen made, open, closed; default stderr), apart from the tools' log.
    pub fn with_logger(mut self, logger: fn(&str)) -> Screens {
        self.logger = logger;
        self
    }

    /// The tools' own log file name (`NAME.log` next to the executable; default `game-tools`).
    pub fn with_log_name(mut self, name: &str) -> Screens {
        self.log_name = name.to_string();
        self
    }

    /// The folder of the tools' log file.
    pub fn with_log_dir(mut self, dir: PathBuf) -> Screens {
        self.log_dir = Some(dir);
        self
    }

    /// The screen that is up (None: the menu).
    pub fn open_kind(&self) -> Option<ScreenKind> {
        self.open
    }

    /// Whether `kind`'s tool was made.
    pub fn made(&self, kind: ScreenKind) -> bool {
        match kind {
            ScreenKind::Showroom => self.showroom.is_some(),
            ScreenKind::CourseRunner => self.runner.is_some(),
            ScreenKind::OvolExplorer => self.explorer.is_some(),
        }
    }

    /// Opens screen `name` (a tile's `screen`), making its tool on first use.
    pub fn open(&mut self, name: &str) -> Res<ScreenKind> {
        let kind = ScreenKind::parse(name).ok_or_else(|| format!("no screen {name:?}"))?;
        if !self.made(kind) {
            if !self.logging {
                // the tools' own lines (catalogs read, loads, shots) go to their own log
                let dir = self.log_dir.clone().unwrap_or_else(engine_ui::exe_dir);
                engine_ui::log_start_in(&dir, &self.log_name, &[]);
                self.logging = true;
            }
            let t0 = std::time::Instant::now();
            match kind {
                ScreenKind::Showroom => {
                    self.showroom = Some(Box::new(crate::showroom::Showroom::new(
                        content_library::open_roots(&self.roots, engine_ui::log),
                        self.shots.clone(),
                    )))
                }
                ScreenKind::CourseRunner => {
                    self.runner = Some(Box::new(crate::courserunner::Runner::new(
                        content_library::open_roots(&self.roots, engine_ui::log),
                        self.shots.clone(),
                    )))
                }
                ScreenKind::OvolExplorer => {
                    let make = self
                        .explorer_maker
                        .as_ref()
                        .ok_or("the OVol Explorer is not part of this build")?;
                    self.explorer = Some(make(self.roots.clone()))
                }
            }
            (self.logger)(&format!(
                "screen {}: made in {:.2} s over {} OVol roots (its log: {}.log)",
                kind.title(),
                t0.elapsed().as_secs_f64(),
                self.roots.len(),
                self.log_name
            ));
        }
        (self.logger)(&format!("screen {} open", kind.title()));
        self.open = Some(kind);
        Ok(kind)
    }

    /// Back to the menu (the tool is kept).
    pub fn back(&mut self) {
        if let Some(k) = self.open.take() {
            (self.logger)(&format!("screen {} closed: back to the menu", k.title()));
        }
    }

    /// The open screen's tool.
    pub fn tool(&mut self) -> Option<(ScreenKind, &mut dyn Tool)> {
        let k = self.open?;
        let t: &mut dyn Tool = match k {
            ScreenKind::Showroom => self.showroom.as_deref_mut()?,
            ScreenKind::CourseRunner => self.runner.as_deref_mut()?,
            ScreenKind::OvolExplorer => self.explorer.as_deref_mut()?,
        };
        Some((k, t))
    }

    /// The renderer's resource generation is `generation`: true once when it moved since the last call (a tool
    /// cleared its resources; the menu's caches made after the mark may be gone).
    pub fn caches_stale(&mut self, generation: u64) -> bool {
        let moved = generation != self.seen;
        self.seen = generation;
        moved
    }
}

/// The row under the menu's top bar, points.
pub const ROW_H: f32 = 34.0;

/// What a tool screen's egui frame did.
pub struct Framed {
    /// "Back to menu" was clicked.
    pub back: bool,
    /// The button's place, points.
    pub button: egui::Rect,
}

/// A tool screen's egui frame: room at the top for the menu's top bar (`bar_px` pixels, drawn by the menu over it),
/// a row with "Back to menu" and the screen's name, the tool below.
pub fn screen_ui(ui: &mut egui::Ui, gfx: &mut Gfx<'_>, kind: ScreenKind, tool: &mut dyn Tool, bar_px: f32) -> Framed {
    let ppp = ui.ctx().pixels_per_point();
    let all = ui.max_rect();
    let top = all.min.y + bar_px / ppp;
    let row = egui::Rect::from_min_max(egui::pos2(all.min.x, top), egui::pos2(all.max.x, top + ROW_H));
    let rest = egui::Rect::from_min_max(egui::pos2(all.min.x, row.max.y), all.max);
    let amber = egui::Color32::from_rgb(0xf0, 0xb0, 0x20);
    let mut out = Framed {
        back: false,
        button: egui::Rect::NOTHING,
    };
    ui.scope_builder(egui::UiBuilder::new().max_rect(row), |ui| {
        ui.set_clip_rect(row);
        ui.painter().rect_filled(row, 0.0, egui::Color32::from_rgb(16, 16, 18));
        ui.painter()
            .hline(row.x_range(), row.max.y - 0.5, egui::Stroke::new(1.0, amber));
        ui.horizontal_centered(|ui| {
            ui.add_space(8.0);
            let b = ui
                .button(egui::RichText::new("< Back to menu").color(amber).strong())
                .on_hover_text(say("Esc, or [circle] on a controller", false));
            out.button = b.rect;
            out.back = b.clicked();
            ui.add_space(12.0);
            ui.label(egui::RichText::new(kind.title()).heading().color(egui::Color32::WHITE));
            ui.add_space(12.0);
            ui.label(egui::RichText::new(say("Esc or [circle]: back to the menu", false)).weak());
        });
    });
    ui.scope_builder(egui::UiBuilder::new().max_rect(rest), |ui| {
        ui.set_clip_rect(rest);
        tool.frame(ui, gfx)
    });
    out
}
