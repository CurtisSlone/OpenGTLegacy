//! The Showroom's window: the car list on the left, the car in 3D in the middle (named views, orbit, shots, the
//! finish switches above it), its make, model and spec on the right.

use std::path::PathBuf;

use engine_ui::view3d::{NamedView, Orbit, View3d};
use content_library::{Library, Root};
use engine_ui::{FieldsPanel, Gfx, Res, Tool, log, shot};
use ovol::io::Ovol;

use crate::shell::{self, ListPanel, Listed, Scripted};
use crate::showroom::car::{Finish, LightChoice, LitChoice, MapChoice, ShownCar};
use crate::showroom::catalog::{Installed, name_of};

/// The spec panel's width (at most half of what the library leaves).
const SPEC_WIDTH: f32 = 460.0;

/// The car list's panel.
const LIST: ListPanel<'static> = ListPanel {
    heading: "Showroom",
    width: 330.0,
    min_width: 220.0,
    prev_hint: "Left, Page Up, P",
    next_hint: "Right, Page Down, N",
    prev_keys: &[egui::Key::ArrowLeft, egui::Key::PageUp, egui::Key::P],
    next_keys: &[egui::Key::ArrowRight, egui::Key::PageDown, egui::Key::N],
};

/// A request from the panels, acted on after the frame's panels are drawn.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// Show this car (an index into the cars).
    Show(usize),
    /// Load the shown car again (the finish changed).
    Reload,
    /// Save the 3D view as a PNG.
    Shot,
    /// Write the shown car's ID and settings to the flagged list.
    Flag,
}

/// The Showroom.
pub struct Showroom {
    pub roots: Vec<Root>,
    pub installed: Installed,
    pub library: Library,
    pub finish: Finish,
    pub fields: FieldsPanel,
    pub view: View3d,
    pub orbit: Orbit,
    /// The named view a newly shown car starts in.
    pub named: NamedView,
    pub shown: Option<ShownCar>,
    /// The car's index in `installed.cars`.
    pub shown_index: Option<usize>,
    /// The last load's error.
    pub error: Option<String>,
    /// Where shots and the flagged list go.
    pub shots: PathBuf,
    /// A line for the status bar (the last shot, the last flag).
    pub status: String,
    /// The list follows the selection (after next / previous).
    follow: bool,
    /// The finish changed and the car was not loaded again yet (a slider still held).
    dirty: bool,
    pending: Vec<Act>,
    /// The flagged-car note being typed.
    pub note: String,
    /// Courses offered in the course pickers (title, id, name).
    courses: Vec<(String, String, String)>,
    /// The renderer's resource generation the shown car was loaded in: when it moved (a host app lent the renderer
    /// to another tool that cleared it), the car is loaded again.
    loaded_generation: u64,
}

impl Showroom {
    pub fn new(roots: Vec<Root>, shots: PathBuf) -> Showroom {
        let installed = crate::showroom::catalog::read(&roots);
        let library = Library::new(crate::showroom::catalog::items(&installed))
            .with_group_name("maker")
            .with_marked_name(ovol::insert::NOT_IN_GAME);
        let courses = installed
            .courses
            .iter()
            .map(|c| (c.title.clone(), c.id.clone(), c.name.clone()))
            .collect();
        Showroom {
            roots,
            installed,
            library,
            finish: Finish::default(),
            fields: FieldsPanel::default(),
            view: View3d::new(),
            orbit: Orbit::fit(None, NamedView::ThreeQuarter),
            named: NamedView::ThreeQuarter,
            shown: None,
            shown_index: None,
            error: None,
            shots,
            status: String::new(),
            follow: false,
            dirty: false,
            pending: Vec::new(),
            note: String::new(),
            courses,
            loaded_generation: 0,
        }
    }

    /// The OVol holding course `id` (the root whose catalog lists it).
    fn course_ovol(&self, id: &str) -> Option<&Ovol> {
        self.installed
            .courses
            .iter()
            .find(|c| c.id == id)
            .and_then(|c| self.roots.get(c.root))
            .map(|r| &*r.ovol)
    }

    /// Asks for `a` at the end of the frame.
    pub fn request(&mut self, a: Act) {
        self.pending.push(a);
    }

    /// Loads car `k` (dropping the previous car's resources first). Errors are kept for the panel and logged.
    pub fn show(&mut self, gfx: &mut Gfx<'_>, k: usize) {
        let keep_view = self.shown_index == Some(k);
        gfx.clear_resources();
        self.shown = None;
        let Some(e) = self.installed.cars.get(k).cloned() else {
            return;
        };
        let Some(root) = self.roots.get(e.root) else { return };
        let t = std::time::Instant::now();
        let loaded = ShownCar::load(gfx.renderer(), &root.ovol, &e.id, &self.finish, |c| self.course_ovol(c));
        match loaded {
            Ok(s) => {
                log(&format!(
                    "{}: {} items, {} triangles, {} spec rows, decorators {:?}, {:.0} ms{}",
                    e.id,
                    s.car.base.items.len(),
                    s.car.base.triangles,
                    s.rows.len(),
                    s.decorator_names(),
                    t.elapsed().as_secs_f64() * 1000.0,
                    if s.problems.is_empty() {
                        String::new()
                    } else {
                        format!(", problems {:?}", s.problems)
                    }
                ));
                if !keep_view {
                    self.orbit = Orbit::fit(s.car.base.bounds, self.named);
                }
                self.shown = Some(s);
                self.error = None;
                self.loaded_generation = gfx.generation();
            }
            Err(err) => {
                log(&format!("{}: {err}", e.id));
                self.error = Some(err);
            }
        }
        self.shown_index = Some(k);
        self.library.select(Some(k));
    }

    /// Saves the 3D view's pixels; returns the file.
    pub fn save_view(&mut self, gfx: &mut Gfx<'_>, stem: &str) -> Res<PathBuf> {
        let t = self.view.target().ok_or("no 3D view yet")?;
        let (w, h) = self.view.size();
        let px = gfx.renderer().read_rgba(t).map_err(|e| e.to_string())?;
        let p = shot::next_path(&self.shots, stem);
        shot::save_png(&p, w, h, &px)?;
        Ok(p)
    }

    /// The shot name for the shown car: its ID, the view and the settings that differ from the defaults.
    fn shot_stem(&self) -> String {
        let id = self.shown.as_ref().map(|s| s.id.as_str()).unwrap_or("none");
        let mut s = format!("{id}-{}", self.named.name());
        for c in self.finish.changes() {
            s.push('-');
            s.push_str(&c);
        }
        s
    }

    /// Appends the shown car to `flagged.txt` in the shots folder: ID, title, view, settings, the note.
    fn flag(&mut self) -> Res<PathBuf> {
        use std::io::Write;
        let Some(k) = self.shown_index else {
            return Err("no car shown".into());
        };
        let e = &self.installed.cars[k];
        std::fs::create_dir_all(&self.shots).map_err(|e| format!("{}: {e}", self.shots.display()))?;
        let p = self.shots.join("flagged.txt");
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&p)
            .map_err(|e| format!("{}: {e}", p.display()))?;
        writeln!(
            f,
            "{}\t{}\t{}\t{}\t{}",
            e.id,
            e.title,
            self.named.name(),
            self.finish.changes().join(" "),
            self.note.trim()
        )
        .map_err(|e| format!("{}: {e}", p.display()))?;
        Ok(p)
    }

    /// Runs the requests of the frame.
    pub fn act(&mut self, gfx: &mut Gfx<'_>) {
        for a in std::mem::take(&mut self.pending) {
            match a {
                Act::Show(k) => self.show(gfx, k),
                Act::Reload => {
                    if let Some(k) = self.shown_index {
                        self.show(gfx, k);
                    }
                }
                Act::Shot => {
                    let stem = self.shot_stem();
                    self.status = match self.save_view(gfx, &stem) {
                        Ok(p) => format!("saved {}", p.display()),
                        Err(e) => format!("shot: {e}"),
                    };
                    log(&self.status);
                }
                Act::Flag => {
                    self.status = match self.flag() {
                        Ok(p) => {
                            self.note.clear();
                            format!("flagged in {}", p.display())
                        }
                        Err(e) => format!("flag: {e}"),
                    };
                    log(&self.status);
                }
            }
        }
    }

    /// Turns to a named view.
    pub fn set_view(&mut self, v: NamedView) {
        self.named = v;
        self.orbit = self.orbit.with_view(v);
    }

    fn keys(&mut self, ui: &egui::Ui) {
        if ui.ctx().egui_wants_keyboard_input() {
            return;
        }
        use egui::Key;
        shell::list_keys(self, ui, &LIST);
        let pressed = |k| ui.input(|i| i.key_pressed(k));
        for (k, v) in [
            (Key::Num1, NamedView::Front),
            (Key::Num2, NamedView::Side),
            (Key::Num3, NamedView::ThreeQuarter),
            (Key::Num4, NamedView::Rear),
            (Key::Num5, NamedView::Top),
        ] {
            if pressed(k) {
                self.set_view(v);
            }
        }
        if pressed(Key::R) {
            let b = self.shown.as_ref().and_then(|s| s.car.base.bounds);
            self.orbit = Orbit::fit(b, self.named);
        }
        if pressed(Key::S) {
            self.request(Act::Shot);
        }
        if pressed(Key::B) {
            self.finish.braking = !self.finish.braking;
            self.request(Act::Reload);
        }
    }

    fn course_picker(&self, ui: &mut egui::Ui, salt: &str, value: &mut String, title: Option<&str>) -> bool {
        let mut changed = false;
        let shown = self
            .courses
            .iter()
            .find(|c| &c.1 == value)
            .map(|c| format!("{} ({})", c.2, c.1))
            .unwrap_or_else(|| value.clone());
        egui::ComboBox::from_id_salt(salt)
            .selected_text(shown)
            .width(220.0)
            .height(400.0)
            .show_ui(ui, |ui| {
                for (t, id, name) in &self.courses {
                    if title.is_some_and(|x| x != t) {
                        continue;
                    }
                    changed |= ui
                        .selectable_value(value, id.clone(), format!("{} {name} ({id})", t.to_uppercase()))
                        .changed();
                }
            });
        changed
    }

    /// The finish switches. Every change reloads the car.
    fn finish_ui(&mut self, ui: &mut egui::Ui) {
        let before = self.finish.clone();
        let title = self
            .shown_index
            .and_then(|k| self.installed.cars.get(k))
            .map(|e| e.title.clone());
        let first_course = |t: &Option<String>| {
            self.courses
                .iter()
                .find(|c| t.as_ref().is_none_or(|x| &c.0 == x))
                .map(|c| c.1.clone())
                .unwrap_or_default()
        };
        let mut f = self.finish.clone();
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut f.reflections, "reflections");
            ui.add_enabled(
                f.reflections,
                egui::Slider::new(&mut f.fade, 0.0..=1.0).text("fade").fixed_decimals(3),
            );
            let mut own = matches!(f.map, MapChoice::Own);
            if ui.checkbox(&mut own, "own map").changed() {
                f.map = if own {
                    MapChoice::Own
                } else {
                    MapChoice::Course(first_course(&title))
                };
            }
            if let MapChoice::Course(c) = &mut f.map {
                let mut c2 = c.clone();
                if self.course_picker(ui, "map-course", &mut c2, title.as_deref()) {
                    *c = c2;
                }
            }
            ui.checkbox(&mut f.braking, "brake lamps");
            ui.checkbox(&mut f.night, "night set");
            ui.checkbox(&mut f.two_sided, "two-sided");
            let mut holes = f.background.is_some();
            if ui
                .checkbox(&mut holes, "magenta ground")
                .on_hover_text("draws the car on magenta: missing or culled faces show as holes")
                .changed()
            {
                f.background = holes.then_some([1.0, 0.0, 1.0]);
            }
        });
        ui.horizontal_wrapped(|ui| {
            let mut row = f.light_row.is_some();
            if ui.checkbox(&mut row, "light row (masks)").changed() {
                f.light_row = row.then(|| (first_course(&title), 0));
            }
            if let Some((c, k)) = &mut f.light_row {
                let mut c2 = c.clone();
                if self.course_picker(ui, "row-course", &mut c2, title.as_deref()) {
                    *c = c2;
                }
                let mut kk = *k as u32;
                if ui.add(egui::Slider::new(&mut kk, 0..=2).text("row")).changed() {
                    *k = kk as usize;
                }
            }
            ui.separator();
            ui.label("light");
            let mut which = match &f.light {
                LightChoice::Default => 0,
                LightChoice::Studio => 1,
                LightChoice::Course(_) => 2,
            };
            let old = which;
            ui.selectable_value(&mut which, 0, "default");
            ui.selectable_value(&mut which, 1, "studio");
            ui.selectable_value(&mut which, 2, "course");
            if which != old {
                f.light = match which {
                    0 => LightChoice::Default,
                    1 => LightChoice::Studio,
                    _ => LightChoice::Course(first_course(&None)),
                };
            }
            if let LightChoice::Course(c) = &mut f.light {
                let mut c2 = c.clone();
                if self.course_picker(ui, "light-course", &mut c2, None) {
                    *c = c2;
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("lighting");
            ui.selectable_value(&mut f.lit, LitChoice::Title, "title's rule");
            ui.selectable_value(&mut f.lit, LitChoice::Lit, "lit");
            ui.selectable_value(&mut f.lit, LitChoice::Unlit, "unlit");
            ui.separator();
            ui.checkbox(&mut f.paint_terms, "GT3 paint terms");
            ui.checkbox(&mut f.tread_black, "GT2 tread black (menus)");
            if let Some(s) = &self.shown {
                // its own row: a combo box does not wrap (clipped at the 540 point tool scale)
                ui.end_row();
                let paints = &s.car.paints;
                let label = if f.paint == 0 {
                    "base".to_string()
                } else {
                    paints
                        .iter()
                        .find(|p| p.variant == f.paint)
                        .map(|p| p.name.clone())
                        .unwrap_or_else(|| format!("variant {}", f.paint))
                };
                egui::ComboBox::from_id_salt("paint")
                    .selected_text(format!("paint: {label}"))
                    .height(400.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut f.paint, 0, "base");
                        for p in paints {
                            let t = if p.code.is_empty() {
                                p.name.clone()
                            } else {
                                format!("{} ({})", p.name, p.code)
                            };
                            ui.selectable_value(&mut f.paint, p.variant, t);
                        }
                    });
                let levels = s.car.levels.len();
                if levels > 1 {
                    // a slider does not wrap either: its own row
                    ui.end_row();
                    let mut l = f.lod.map(i32::from).unwrap_or(-1);
                    if ui
                        .add(egui::Slider::new(&mut l, -1..=levels as i32 - 1).text("LOD (-1 finest)"))
                        .changed()
                    {
                        f.lod = (l >= 0).then_some(l as u8);
                    }
                }
            }
            if ui.button("defaults").clicked() {
                f = Finish::default();
            }
        });
        // a slider reloads when let go, not every step
        self.dirty |= f != before;
        self.finish = f;
        if self.dirty && !ui.ctx().input(|i| i.pointer.any_down()) {
            self.dirty = false;
            self.request(Act::Reload);
        }
    }

    /// The right panel: make and model, notes from the adapter, the spec.
    fn spec_ui(&mut self, ui: &mut egui::Ui) {
        let Some(k) = self.shown_index else {
            ui.label("Pick a car on the left.");
            return;
        };
        let e = self.installed.cars[k].clone();
        let d = &e.description;
        let grid = |ui: &mut egui::Ui, rows: &[(&str, String)]| {
            egui::Grid::new("make-model").num_columns(2).show(ui, |ui| {
                for (a, b) in rows {
                    ui.label(egui::RichText::new(*a).weak());
                    ui.label(b);
                    ui.end_row();
                }
            });
        };
        ui.heading(Installed::car_label(&e));
        let maker = d
            .maker
            .as_deref()
            .map(|m| self.installed.maker_name(m))
            .unwrap_or_else(|| "-".into());
        let mut variant = Vec::new();
        if let Some(g) = d.grade.as_ref().and_then(name_of) {
            variant.push(g.to_string());
        }
        if let Some(l) = &d.label {
            variant.push(l.clone());
        }
        if let Some(s) = d.short_names.as_ref().and_then(name_of) {
            variant.push(format!("short name {s}"));
        }
        grid(
            ui,
            &[
                ("maker", maker),
                ("model", name_of(&d.names).unwrap_or("-").to_string()),
                (
                    "variant",
                    if variant.is_empty() {
                        "-".into()
                    } else {
                        variant.join(", ")
                    },
                ),
                ("year", d.year.map(|y| y.to_string()).unwrap_or_else(|| "-".into())),
                ("title", e.title.to_uppercase()),
                ("content ID", e.id.clone()),
            ],
        );
        // what the insertion files decided (the car's Origin)
        if let Some(f) = self.installed.data_from_label(&e) {
            ui.colored_label(
                egui::Color32::from_rgb(150, 190, 255),
                format!("data from {f} ({})", e.data_from.as_deref().unwrap_or("")),
            );
        }
        if e.not_in_game {
            ui.colored_label(
                egui::Color32::from_rgb(255, 180, 90),
                "not in game: a car file the game does not offer (only the insertion file's facts)",
            );
        }
        ui.separator();
        if let Some(err) = &self.error {
            ui.colored_label(egui::Color32::from_rgb(255, 120, 100), format!("Not shown: {err}"));
        }
        let Some(s) = &self.shown else { return };
        let notes: Vec<String> = s
            .car
            .base
            .report
            .notes
            .iter()
            .map(|(n, c)| format!("{c} x {n}"))
            .collect();
        egui::CollapsingHeader::new(format!(
            "Drawn: {} triangles, {} items, {} parts, look {}",
            s.car.base.triangles,
            s.car.base.items.len(),
            s.car.parts.len(),
            s.car
                .base
                .title
                .map(|t| format!("{t:?}"))
                .unwrap_or_else(|| "plain".into())
        ))
        .id_salt("drawn")
        .show(ui, |ui| {
            for p in &s.problems {
                ui.colored_label(egui::Color32::from_rgb(255, 180, 90), p);
            }
            ui.label(format!("decorators: {}", s.decorator_names().join(", ")));
            for n in &notes {
                ui.label(egui::RichText::new(n).small());
            }
        });
        ui.separator();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let rows = &s.rows;
            self.fields.ui(ui, rows);
        });
    }
}

impl Tool for Showroom {
    /// The script steps that change state: `select ID`, `next`, `prev`, `view front|side|three-quarter|rear|top`,
    /// `set NAME VALUE` (the finish settings, `Finish::set`), `search TEXT`, `maker NAME|every`, `title gtN on|off`,
    /// `not-in-game show|hide`, `fields real|source`. A load runs at the next frame.
    fn script(&mut self, step: &str) -> Res<()> {
        let (cmd, rest) = step.trim().split_once(' ').unwrap_or((step.trim(), ""));
        let rest = rest.trim();
        match cmd {
            "select" => {
                if !self.library.select_id(rest) && self.library.selected_item().is_none_or(|i| i.id != rest) {
                    return Err(format!("no car {rest}"));
                }
                let k = self.library.selected().ok_or_else(|| format!("no car {rest}"))?;
                self.request(Act::Show(k));
            }
            "next" => shell::step(self, 1),
            "prev" => shell::step(self, -1),
            "view" => self.set_view(NamedView::parse(rest).ok_or_else(|| format!("no view {rest}"))?),
            "set" => {
                let (k, v) = rest.split_once(' ').ok_or("set NAME VALUE")?;
                self.finish.set(k, v.trim())?;
                self.request(Act::Reload);
            }
            "search" => {
                self.library.search = rest.to_string();
                self.library.refilter();
            }
            "maker" => {
                if rest.is_empty() || rest == "every" {
                    self.library.group = None;
                } else if self.library.groups().iter().any(|g| g == rest) {
                    self.library.group = Some(rest.to_string());
                } else {
                    return Err(format!("no maker {rest}"));
                }
                self.library.refilter();
            }
            "not-in-game" => {
                self.library.show_marked = match rest {
                    "show" => true,
                    "hide" => false,
                    _ => return Err("not-in-game show|hide".into()),
                };
                self.library.refilter();
            }
            "title" => {
                let (t, v) = rest.split_once(' ').ok_or("title gtN on|off")?;
                self.library.titles.insert(t.to_string(), v.trim() == "on");
                self.library.refilter();
            }
            "fields" => {
                self.fields.view = match rest {
                    "real" => engine_ui::FieldsView::Real,
                    "source" => engine_ui::FieldsView::Source,
                    _ => return Err("fields real|source".into()),
                }
            }
            c => return Err(format!("no step {c}")),
        }
        Ok(())
    }

    fn frame(&mut self, ui: &mut egui::Ui, gfx: &mut Gfx<'_>) {
        // the car's resources went with someone else's clear (a host's other tool): load it again
        if self.shown.is_some() && gfx.generation() != self.loaded_generation && self.pending.is_empty() {
            self.request(Act::Reload);
        }
        // What the last frame asked for runs first: a load drops every renderer resource, so it must come before
        // this frame's 3D view makes its target and egui's meshes point at it.
        self.act(gfx);
        self.keys(ui);
        shell::panels(
            self,
            ui,
            &LIST,
            SPEC_WIDTH,
            |tool, ui| tool.spec_ui(ui),
            |tool, ui| tool.middle(ui, gfx),
        );
        if !self.pending.is_empty() {
            ui.ctx().request_repaint();
        }
    }
}

impl Listed for Showroom {
    fn library(&mut self) -> &mut Library {
        &mut self.library
    }

    fn follow(&mut self) -> &mut bool {
        &mut self.follow
    }

    fn pick(&mut self, k: usize) {
        self.request(Act::Show(k));
    }
}

impl Scripted for Showroom {
    /// The steps of [`Tool::script`], and `flag NOTE` (the shown car into the flagged list). A frame follows
    /// `select`, `next`, `prev`, `set` and `flag`.
    fn script_step(&mut self, line: &str) -> Res<bool> {
        let (cmd, rest) = line.split_once(' ').unwrap_or((line, ""));
        if cmd == "flag" {
            self.note = rest.trim().to_string();
            self.request(Act::Flag);
            return Ok(true);
        }
        self.script(line)?;
        Ok(matches!(cmd, "select" | "next" | "prev" | "set"))
    }

    fn view_target(&self) -> Option<(engine_render::TargetId, (u32, u32))> {
        self.view.target().map(|t| (t, self.view.size()))
    }

    fn step_note(&self) -> Option<String> {
        self.error.as_ref().map(|e| format!("the car shows an error: {e}"))
    }
}

impl Showroom {
    /// The top bar (views, shot, flag, finish) and the 3D view.
    fn middle(&mut self, ui: &mut egui::Ui, gfx: &mut Gfx<'_>) {
        egui::Panel::top("finish").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for v in NamedView::ALL {
                    if ui.selectable_label(self.named == v, v.name()).clicked() {
                        self.set_view(v);
                    }
                }
                ui.separator();
                if ui
                    .button("save shot")
                    .on_hover_text("S: the 3D view as a PNG")
                    .clicked()
                {
                    self.request(Act::Shot);
                }
                ui.add(
                    egui::TextEdit::singleline(&mut self.note)
                        .hint_text("note")
                        .desired_width(160.0),
                );
                if ui
                    .button("flag as broken")
                    .on_hover_text("adds the car, the view and the settings to flagged.txt beside the shots")
                    .clicked()
                {
                    self.request(Act::Flag);
                }
            });
            self.finish_ui(ui);
            if !self.status.is_empty() {
                ui.label(egui::RichText::new(&self.status).small());
            }
        });
        egui::CentralPanel::default().show(ui, |ui| {
            let shown = self.shown.as_ref();
            let res = self.view.show(ui, gfx, &mut self.orbit, |r, t, cam| match shown {
                Some(s) => s.render(r, t, cam),
                None => {
                    // nothing loaded: an empty frame
                    r.render(
                        t,
                        &engine_render::Frame {
                            camera: cam,
                            light: engine_render::Light::default(),
                            exposure: 1.0,
                            clear: draw::DEFAULT_CLEAR,
                            items: &[],
                            env: None,
                        },
                    )
                    .map_err(|e| e.to_string())
                }
            });
            if let Err(e) = res {
                self.error = Some(e);
            }
        });
    }
}
