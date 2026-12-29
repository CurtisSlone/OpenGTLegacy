//! The window's panels and camera control, as an engine-ui [`Tool`]: the library on the left, camera, overlays and
//! facts on the right, the 3D view (an engine-ui [`View3d`] target shown as an egui image) and the status line in the
//! middle. The same frames run in a window (`engine_ui::run_window`) and headless (`engine_ui::Headless`, the
//! `--headless` scripts).

use std::path::PathBuf;

use draw::Scene;
use engine_render::Camera;
use engine_ui::view3d::View3d;
use content_library::{Library, Root};
use engine_ui::{Gfx, Res, Tool, log, shot};

use camera::orbit::{Fly, Orbit, TOP_PITCH};

use crate::courserunner::camera::{Mode, drawn};
use crate::courserunner::courses::{self, Entry};
use crate::courserunner::view::{CourseView, Toggles};
use crate::shell::{self, ListPanel, Listed, Scripted};

/// The right panel's width (at most half of what the library leaves).
const FACTS_WIDTH: f32 = 380.0;

/// The course list's panel.
const LIST: ListPanel<'static> = ListPanel {
    heading: "Courses",
    width: 300.0,
    min_width: 200.0,
    prev_hint: "Left, Page Up",
    next_hint: "Right, Page Down",
    prev_keys: &[egui::Key::ArrowLeft, egui::Key::PageUp],
    next_keys: &[egui::Key::ArrowRight, egui::Key::PageDown],
};

/// A request from the panels, acted on at the start of the next frame (a load drops every renderer resource, so it
/// must come before the frame's 3D view makes its texture current).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Load this course (an index into the library's items).
    Load(usize),
    /// Save the 3D view as a PNG.
    Shot,
}

/// Input for the 3D view this frame (what egui's widgets did not take).
#[derive(Clone, Debug, Default)]
pub struct Input {
    /// Pointer motion with the left / right (or middle) button held, points.
    pub drag_left: (f32, f32),
    pub drag_right: (f32, f32),
    /// Wheel steps (up positive).
    pub wheel: f32,
    /// Keys held: W A S D Q E, shift.
    pub held: Vec<&'static str>,
    /// Keys pressed this frame: space, F.
    pub pressed: Vec<&'static str>,
}

impl Input {
    fn holds(&self, k: &str) -> bool {
        self.held.contains(&k)
    }
}

pub struct Runner {
    roots: Vec<Root>,
    entries: Vec<Entry>,
    pub library: Library,
    pub view: Option<CourseView>,
    view3d: View3d,
    pub status: String,
    pub mode: Mode,
    orbit: Orbit,
    fly: Fly,
    run_s: f32,
    run_speed: f32,
    paused: bool,
    pub toggles: Toggles,
    /// The facts "as stored" (else "as raced").
    pub stored: bool,
    shots: PathBuf,
    pending: Vec<Act>,
    /// The list follows the selection (after next / previous).
    follow: bool,
    fps: f32,
    /// The loaded course (an index into the library's items) and the renderer's resource generation it was loaded
    /// in: when that moved (a host app lent the renderer to another tool that cleared it), it is loaded again.
    loaded: Option<(usize, u64)>,
}

impl Runner {
    pub fn new(roots: Vec<Root>, shots: PathBuf) -> Runner {
        let (entries, problems) = courses::courses(&roots);
        for p in &problems {
            log(&format!("library: {p}"));
        }
        let status = format!("{} courses installed in {} roots", entries.len(), roots.len());
        log(&status);
        let library = Library::new(entries.iter().map(courses::item).collect()).with_group_name("layout");
        Runner {
            roots,
            entries,
            library,
            view: None,
            view3d: View3d::new(),
            status,
            mode: Mode::Grid,
            orbit: Orbit::over(None, 1.2),
            fly: Fly {
                eye: [0.0, 50.0, 0.0],
                yaw: 0.0,
                pitch: -0.3,
            },
            run_s: 0.0,
            run_speed: 30.0,
            paused: false,
            toggles: Toggles::start(),
            stored: false,
            shots,
            pending: Vec::new(),
            follow: false,
            fps: 0.0,
            loaded: None,
        }
    }

    /// Asks for `a` at the start of the next frame.
    pub fn request(&mut self, a: Act) {
        self.pending.push(a);
    }

    /// Loads course `k` (dropping the previous course's resources first); `again`: the same course after its
    /// resources were lost (the cameras stay where they are).
    fn load(&mut self, k: usize, gfx: &mut Gfx<'_>, again: bool) {
        let Some(e) = self.entries.get(k) else { return };
        let Some(root) = self.roots.get(e.root) else { return };
        let id = e.line.id.clone();
        self.view = None;
        gfx.clear_resources();
        match CourseView::load(gfx.renderer(), &root.ovol, &id, Some(&e.line)) {
            Ok(v) => {
                self.status = format!(
                    "{id} ({} look): {} items, {} triangles, loaded in {:.2} s",
                    draw::look_of(v.title).name(),
                    v.drawable.base.items.len(),
                    v.drawable.base.triangles,
                    v.load_s
                );
                for p in &v.problems {
                    log(&format!("{id}: {p}"));
                }
                self.loaded = Some((k, gfx.generation()));
                if again {
                    self.view = Some(v);
                } else {
                    self.orbit = Orbit::over(v.frame_bounds(), 1.2);
                    self.run_s = 0.0;
                    self.view = Some(v);
                    self.set_mode(self.mode);
                }
            }
            Err(e) => self.status = format!("{id}: {e}"),
        }
        self.library.select(Some(k));
        log(&self.status);
    }

    /// Runs the requests of the last frame.
    fn act(&mut self, gfx: &mut Gfx<'_>) {
        for a in std::mem::take(&mut self.pending) {
            match a {
                Act::Load(k) => self.load(k, gfx, false),
                Act::Shot => {
                    self.status = match self.save_view(gfx) {
                        Ok(p) => format!("shot saved: {}", p.display()),
                        Err(e) => format!("shot: {e}"),
                    };
                    log(&self.status);
                }
            }
        }
    }

    /// Saves the 3D view's pixels (as last drawn) into the shots folder; returns the file.
    pub fn save_view(&mut self, gfx: &mut Gfx<'_>) -> Res<PathBuf> {
        let t = self.view3d.target().ok_or("no 3D view yet")?;
        let (w, h) = self.view3d.size();
        let px = gfx.renderer().read_rgba(t).map_err(|e| e.to_string())?;
        let id = self.view.as_ref().map_or("none", |v| v.id.as_str());
        let p = shot::next_path(&self.shots, &format!("{id}-{}", self.mode.name().replace(' ', "-")));
        shot::save_png(&p, w, h, &px)?;
        Ok(p)
    }

    pub fn set_mode(&mut self, m: Mode) {
        // free fly starts where the camera is
        if m == Mode::Fly && self.mode != Mode::Fly {
            let c = self.camera();
            self.fly = Fly::from_look(c.eye, c.target);
        }
        self.mode = m;
        if m == Mode::Overview
            && let Some(v) = &self.view
        {
            self.orbit = Orbit::over(v.frame_bounds(), TOP_PITCH);
        }
    }

    fn camera(&self) -> Camera {
        match (&self.view, self.mode) {
            (_, Mode::Overview) => drawn(self.orbit.look()),
            (_, Mode::Fly) => drawn(self.fly.look()),
            (Some(v), Mode::RunLine) => v
                .path
                .look(self.run_s, 2.5, 25.0)
                .map(drawn)
                .unwrap_or_else(|| drawn(self.orbit.look())),
            (Some(v), Mode::Grid) => v.home(Mode::Grid),
            (None, _) => drawn(self.orbit.look()),
        }
    }

    fn reset_camera(&mut self) {
        let m = self.mode;
        self.mode = Mode::Grid;
        self.set_mode(m);
        if let Some(v) = &self.view {
            self.orbit = Orbit::over(v.frame_bounds(), if m == Mode::Overview { TOP_PITCH } else { 1.2 });
            let c = v.home(Mode::Fly);
            self.fly = Fly::from_look(c.eye, c.target);
        }
    }

    /// Keys for the whole window (not taken by a text box): next / previous course.
    fn keys(&mut self, ui: &egui::Ui) {
        if ui.ctx().egui_wants_keyboard_input() {
            return;
        }
        shell::list_keys(self, ui, &LIST);
    }

    /// The 3D view's input this frame from its response and the keyboard.
    fn input(ui: &egui::Ui, resp: &egui::Response) -> Input {
        let mut input = Input::default();
        let d = resp.drag_delta();
        if resp.dragged_by(egui::PointerButton::Primary) {
            input.drag_left = (d.x, d.y);
        } else if resp.dragged_by(egui::PointerButton::Secondary) || resp.dragged_by(egui::PointerButton::Middle) {
            input.drag_right = (d.x, d.y);
        }
        if resp.hovered() {
            input.wheel = ui.input(|i| i.smooth_scroll_delta.y) / 50.0;
        }
        if !ui.ctx().egui_wants_keyboard_input() {
            use egui::Key;
            ui.input(|i| {
                for (k, n) in [
                    (Key::W, "w"),
                    (Key::A, "a"),
                    (Key::S, "s"),
                    (Key::D, "d"),
                    (Key::Q, "q"),
                    (Key::E, "e"),
                ] {
                    if i.key_down(k) {
                        input.held.push(n);
                    }
                }
                if i.modifiers.shift {
                    input.held.push("shift");
                }
                if i.key_pressed(Key::Space) {
                    input.pressed.push("space");
                }
                if i.key_pressed(Key::F) {
                    input.pressed.push("f");
                }
            });
        }
        input
    }

    /// Moves the camera by `dt` seconds of `input`.
    fn steer(&mut self, dt: f32, input: &Input) {
        if dt > 0.0 {
            self.fps = self.fps * 0.9 + 0.1 / dt;
        }
        let fast = if input.holds("shift") { 4.0 } else { 1.0 };
        match self.mode {
            Mode::Overview | Mode::Grid => {
                if self.mode == Mode::Grid && (input.drag_left != (0.0, 0.0) || input.wheel != 0.0) {
                    // taking the grid view in hand: orbit from it
                    let c = self.camera();
                    let d: [f32; 3] = std::array::from_fn(|k| c.target[k] - c.eye[k]);
                    let dist = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                    self.orbit = Orbit {
                        center: c.target,
                        yaw: (-d[0]).atan2(-d[2]),
                        pitch: (-d[1] / dist.max(1e-3)).asin(),
                        distance: dist,
                    };
                    self.mode = Mode::Overview;
                }
                let o = &mut self.orbit;
                o.yaw -= input.drag_left.0 * 0.006;
                o.pitch = (o.pitch + input.drag_left.1 * 0.006).clamp(-0.2, TOP_PITCH);
                if input.drag_right != (0.0, 0.0) {
                    let k = o.distance * 0.0015;
                    let (cy, sy) = (o.yaw.cos(), o.yaw.sin());
                    let (dx, dy) = input.drag_right;
                    o.center[0] -= dx * k * cy - dy * k * sy;
                    o.center[2] += dx * k * sy + dy * k * cy;
                }
                o.distance = (o.distance * 0.88f32.powf(input.wheel)).max(2.0);
            }
            Mode::Fly => {
                let f = &mut self.fly;
                f.yaw += input.drag_left.0 * 0.004;
                f.pitch = (f.pitch - input.drag_left.1 * 0.004).clamp(-1.5, 1.5);
                let v = 40.0 * fast * dt;
                let h = |k: &str| if input.holds(k) { 1.0 } else { 0.0 };
                f.step((h("w") - h("s")) * v, (h("d") - h("a")) * v, (h("e") - h("q")) * v);
            }
            Mode::RunLine => {
                if input.pressed.contains(&"space") {
                    self.paused = !self.paused;
                }
                self.run_speed = (self.run_speed * 1.1f32.powf(input.wheel)).clamp(1.0, 200.0);
                if !self.paused {
                    self.run_s += self.run_speed * dt;
                }
            }
        }
        if input.pressed.contains(&"f") {
            self.set_mode(Mode::Fly);
        }
    }

    /// The right panel: camera, overlays, facts.
    fn side_ui(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.heading("Camera");
            ui.horizontal_wrapped(|ui| {
                for m in Mode::ALL {
                    if ui.selectable_label(self.mode == m, m.name()).clicked() {
                        self.set_mode(m);
                    }
                }
            });
            if self.mode == Mode::RunLine {
                ui.add(egui::Slider::new(&mut self.run_speed, 2.0..=120.0).text("m/s"));
                ui.checkbox(&mut self.paused, "paused");
                if let Some(v) = &self.view {
                    ui.label(format!(
                        "{:.0} m of {:.0} m",
                        self.run_s.rem_euclid(v.path.length().max(1.0)),
                        v.path.length()
                    ));
                }
            }
            ui.horizontal(|ui| {
                if ui.button("Reset camera").clicked() {
                    self.reset_camera();
                }
                if ui.button("Save shot").clicked() {
                    self.request(Act::Shot);
                }
            });
            ui.separator();
            ui.heading("Overlays");
            if let Some(v) = &self.view {
                for ov in &v.overlays {
                    let mut on = self.toggles.has(ov.layer);
                    ui.add_enabled_ui(ov.draws(), |ui| {
                        let label = if ov.draws() {
                            ov.layer.name().to_string()
                        } else {
                            format!("{} (nothing in the records)", ov.layer.name())
                        };
                        if ui
                            .checkbox(&mut on, label)
                            .on_hover_text(format!("Physics: {}", ov.layer.reads()))
                            .changed()
                        {
                            self.toggles.set(ov.layer, on);
                        }
                    });
                    if on && ov.draws() {
                        for row in ov.legend.iter().take(24) {
                            ui.horizontal(|ui| {
                                ui.add_space(18.0);
                                color_box(ui, row.color);
                                ui.label(format!("{} ({})", row.label, row.count));
                            });
                        }
                    }
                }
                ui.add_enabled_ui(v.map.is_some(), |ui| {
                    let label = if v.map.is_some() {
                        "minimap"
                    } else {
                        "minimap (no map record or rule)"
                    };
                    ui.checkbox(&mut self.toggles.minimap, label)
                        .on_hover_text("The course's Ui2d map, laid over the world by the title's HUD rule");
                });
                ui.label("Replay cameras: no record holds them yet.");
                ui.label("Corner sectors: S4 (computed with the AI work).");
            } else {
                ui.label("Pick a course.");
            }
            ui.separator();
            ui.heading("Facts");
            ui.horizontal(|ui| {
                if ui.selectable_label(!self.stored, "As raced").clicked() {
                    self.stored = false;
                }
                if ui.selectable_label(self.stored, "As stored").clicked() {
                    self.stored = true;
                }
            });
            if let Some(v) = &self.view {
                let grid = |ui: &mut egui::Ui, id: &str, rows: &[(String, String)]| {
                    egui::Grid::new(id).num_columns(2).striped(true).show(ui, |ui| {
                        for (k, val) in rows {
                            ui.label(k);
                            ui.add(egui::Label::new(val).wrap());
                            ui.end_row();
                        }
                    });
                };
                if self.stored {
                    for (head, rows) in &v.facts.source {
                        ui.strong(head);
                        grid(ui, head, rows);
                    }
                } else {
                    grid(ui, "raced", &v.facts.raced);
                }
                if !v.problems.is_empty() || !v.drawable.base.report.notes.is_empty() {
                    egui::CollapsingHeader::new("Load notes").show(ui, |ui| {
                        for p in &v.problems {
                            ui.label(p);
                        }
                        for (n, c) in &v.drawable.base.report.notes {
                            ui.label(format!("{c} x {n}"));
                        }
                    });
                }
            }
        });
    }

    /// The middle: the status line at the bottom, the 3D view above it.
    fn middle(&mut self, ui: &mut egui::Ui, gfx: &mut Gfx<'_>) {
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(&self.status);
                ui.separator();
                ui.label(format!("{:.0} fps", self.fps));
                ui.separator();
                ui.label(
                    egui::RichText::new(
                        "Overview: drag turn, right drag move, wheel zoom.  Free fly: drag look, W A S D, Q / E, \
                         shift fast.  Run the line: space pause, wheel speed.  Left / Right: previous / next course.",
                    )
                    .small(),
                );
            });
        });
        egui::CentralPanel::default().frame(egui::Frame::new()).show(ui, |ui| {
            let resp = View3d::place(ui);
            let dt = ui.input(|i| i.stable_dt).clamp(0.0, 0.25);
            let input = Runner::input(ui, &resp);
            self.steer(dt, &input);
            let cam = self.camera();
            let scene = match &self.view {
                Some(v) => v.scene(cam, &self.toggles),
                None => Scene::of(&draw::Drawable::default(), cam),
            };
            let res = self.view3d.draw_in(ui, gfx, resp.rect, |r, t, _| {
                r.render(t, &scene.frame()).map_err(|e| e.to_string())
            });
            if let Err(e) = res {
                self.status = format!("draw: {e}");
            }
        });
    }
}

fn color_box(ui: &mut egui::Ui, c: [u8; 3]) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, 2.0, egui::Color32::from_rgb(c[0], c[1], c[2]));
}

impl Tool for Runner {
    /// The script steps that change state: `select ID`, `next`, `prev`, `camera grid|overview|run|fly`,
    /// `overlays LIST|all|none`, `facts raced|stored`, `search TEXT`, `title gtN on|off`. A load runs at the next
    /// frame.
    fn script(&mut self, step: &str) -> Res<()> {
        let (cmd, rest) = step.trim().split_once(' ').unwrap_or((step.trim(), ""));
        let rest = rest.trim();
        match cmd {
            "select" => {
                self.library.select_id(rest);
                let k = self
                    .library
                    .selected()
                    .filter(|&k| self.library.items()[k].id == rest)
                    .ok_or_else(|| format!("no course {rest}"))?;
                self.request(Act::Load(k));
            }
            "next" => shell::step(self, 1),
            "prev" => shell::step(self, -1),
            "camera" => self.set_mode(Mode::parse(rest).ok_or_else(|| format!("no camera {rest}"))?),
            "overlays" => self.toggles = Toggles::parse(rest)?,
            "facts" => {
                self.stored = match rest {
                    "stored" => true,
                    "raced" => false,
                    _ => return Err("facts raced|stored".into()),
                }
            }
            "search" => {
                self.library.search = rest.to_string();
                self.library.refilter();
            }
            "title" => {
                let (t, v) = rest.split_once(' ').ok_or("title gtN on|off")?;
                self.library.titles.insert(t.to_string(), v.trim() == "on");
                self.library.refilter();
            }
            c => return Err(format!("no step {c}")),
        }
        Ok(())
    }

    fn frame(&mut self, ui: &mut egui::Ui, gfx: &mut Gfx<'_>) {
        // the course's resources went with someone else's clear (a host's other tool): load it again
        if let Some((k, g)) = self.loaded
            && g != gfx.generation()
            && self.pending.is_empty()
            && self.view.is_some()
        {
            self.load(k, gfx, true);
        }
        self.act(gfx);
        self.keys(ui);
        shell::panels(
            self,
            ui,
            &LIST,
            FACTS_WIDTH,
            |tool, ui| tool.side_ui(ui),
            |tool, ui| tool.middle(ui, gfx),
        );
        if !self.pending.is_empty() {
            ui.ctx().request_repaint();
        }
    }

    fn animating(&self) -> bool {
        (self.mode == Mode::RunLine && !self.paused) || self.mode == Mode::Fly
    }
}

impl Listed for Runner {
    fn library(&mut self) -> &mut Library {
        &mut self.library
    }

    fn follow(&mut self) -> &mut bool {
        &mut self.follow
    }

    fn pick(&mut self, k: usize) {
        self.request(Act::Load(k));
    }
}

impl Scripted for Runner {
    /// The steps of [`Tool::script`]. A frame follows `select`, `next` and `prev`.
    fn script_step(&mut self, line: &str) -> Res<bool> {
        self.script(line)?;
        let cmd = line.split_once(' ').map_or(line, |(cmd, _)| cmd);
        Ok(matches!(cmd, "select" | "next" | "prev"))
    }

    fn view_target(&self) -> Option<(engine_render::TargetId, (u32, u32))> {
        self.view3d.target().map(|t| (t, self.view3d.size()))
    }

    fn end_note(&self) -> Option<String> {
        Some(format!("script done: {}", self.status))
    }
}
