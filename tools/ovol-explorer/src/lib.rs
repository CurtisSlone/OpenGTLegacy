//! The OVol explorer as a library: [`Explorer`] is an engine-ui `Tool` over one or more OVol roots (a picker when
//! there are several; each root opened on first use). The `ovol-explorer` binary runs it in its own window (engine-ui's
//! window loop); the game shows it as one of its screens over the roots it opened.
//! Read only.

pub mod coverage;
pub mod library;
pub mod view;

use std::path::PathBuf;
use std::sync::Arc;

use engine_ui::{Gfx, Res, Tool};

use library::Library;

/// The explorer over `roots`: the Records and Coverage views of the picked root.
pub struct Explorer {
    roots: Vec<PathBuf>,
    current: usize,
    /// Each root's view, opened on first use (or why it did not open).
    opened: Vec<Option<Result<view::App, String>>>,
}

impl Explorer {
    /// Over `roots` (none opened yet).
    pub fn new(roots: Vec<PathBuf>) -> Explorer {
        let opened = roots.iter().map(|_| None).collect();
        Explorer {
            roots,
            current: 0,
            opened,
        }
    }

    /// Over one root already opened.
    pub fn with_library(lib: Arc<Library>) -> Explorer {
        Explorer {
            roots: vec![lib.root.clone()],
            current: 0,
            opened: vec![Some(Ok(view::App::new(lib)))],
        }
    }

    pub fn roots(&self) -> &[PathBuf] {
        &self.roots
    }

    /// The picked root's index.
    pub fn current(&self) -> usize {
        self.current
    }

    /// Picks root `k` (opened now when it was not yet).
    pub fn pick(&mut self, k: usize) {
        if k >= self.roots.len() {
            return;
        }
        self.current = k;
        if self.opened[k].is_none() {
            let r = Library::open(&self.roots[k]).map(|l| view::App::new(Arc::new(l)));
            if let Err(e) = &r {
                engine_ui::log(&format!("ovol-explorer: {}: {e}", self.roots[k].display()));
            }
            self.opened[k] = Some(r);
        }
    }

    fn app(&mut self) -> Res<&mut view::App> {
        self.pick(self.current);
        match self.opened.get_mut(self.current) {
            Some(Some(Ok(a))) => Ok(a),
            Some(Some(Err(e))) => Err(e.clone()),
            _ => Err("no OVol root".into()),
        }
    }
}

impl Tool for Explorer {
    fn frame(&mut self, ui: &mut egui::Ui, _gfx: &mut Gfx<'_>) {
        if self.roots.len() > 1 {
            let mut pick = self.current;
            egui::Panel::top("roots").show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label("OVol root");
                    egui::ComboBox::from_id_salt("root")
                        .width(ui.available_width().min(900.0))
                        .selected_text(self.roots[self.current].display().to_string())
                        .show_ui(ui, |ui| {
                            for (k, r) in self.roots.iter().enumerate() {
                                ui.selectable_value(&mut pick, k, r.display().to_string());
                            }
                        });
                });
            });
            if pick != self.current {
                self.pick(pick);
            }
        }
        match self.app() {
            Ok(a) => a.ui(ui),
            Err(e) => {
                egui::CentralPanel::default_margins().show(ui, |ui| {
                    ui.label(egui::RichText::new(e).color(egui::Color32::from_rgb(210, 80, 80)));
                });
            }
        }
    }

    /// `root N` (the Nth root, from 1), and the view's steps ([`view::App::script`]).
    fn script(&mut self, step: &str) -> Res<()> {
        let (cmd, rest) = step.trim().split_once(' ').unwrap_or((step.trim(), ""));
        let rest = rest.trim();
        if cmd == "root" {
            let k: usize = rest
                .parse()
                .map_err(|_| format!("root N (1 to {})", self.roots.len()))?;
            if k == 0 || k > self.roots.len() {
                return Err(format!("root N (1 to {})", self.roots.len()));
            }
            self.pick(k - 1);
            return Ok(());
        }
        self.app()?.script(cmd, rest)
    }
}
