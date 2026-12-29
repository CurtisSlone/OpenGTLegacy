//! The tool shell the Showroom and CourseRunner share: the frame's three parts (the library list on the left, a
//! side panel on the right, the middle between them), the headless script runner, the `--size` parser, the drawn
//! share of a picture and the start of the two binaries.
//!
//! A tool gives the shell two small contracts: [`Listed`] (its library list and what a pick does) and [`Scripted`]
//! (its own script steps and its 3D view's target). The shell owns the steps every tool has: `frames`, `shot` and
//! `view-shot`.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use content_library::Library;
use engine_render::{GpuOptions, Renderer, TargetId};
use engine_ui::cfg::flag;
use engine_ui::{Cfg, Headless, Res, Tool, exe_dir, log, shot};

/// The longest side of a tool window's headless frames, pixels.
pub const WINDOW_MAX: u32 = 8192;

/// The list panel's widest size, points.
const LIST_MAX_WIDTH: f32 = 520.0;

/// `WxH` in pixels, each side 1 to `max`.
pub fn parse_size(s: &str, max: u32) -> Res<(u32, u32)> {
    let (w, h) = s.split_once('x').ok_or_else(|| format!("size {s}: WxH"))?;
    let p = |v: &str| v.parse::<u32>().map_err(|e| format!("size {s}: {e}"));
    let (w, h) = (p(w)?, p(h)?);
    if w == 0 || h == 0 || w > max || h > max {
        return Err(format!("size {s}: 1 to {max} each way"));
    }
    Ok((w, h))
}

/// The `--size WxH` argument (each side 1 to `max`), or `def` without one.
pub fn size_arg(args: &[String], def: (u32, u32), max: u32) -> Res<(u32, u32)> {
    match flag(args, "--size") {
        None => Ok(def),
        Some(s) => parse_size(&s, max),
    }
}

/// How many pixels of `rgba` differ from the clear color (0..1 a channel) by more than 2 of 255 in red, green or
/// blue: something drew there.
pub fn drawn_pixels(rgba: &[u8], clear: [f32; 3]) -> usize {
    let c = clear.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as i32);
    rgba.chunks_exact(4)
        .filter(|p| (0..3).any(|k| (i32::from(p[k]) - c[k]).abs() > 2))
        .count()
}

/// The share of pixels that differ from the clear color, 0..1 (0 for an empty picture).
pub fn drawn_share(rgba: &[u8], clear: [f32; 3]) -> f64 {
    let n = rgba.len() / 4;
    if n == 0 {
        return 0.0;
    }
    drawn_pixels(rgba, clear) as f64 / n as f64
}

/// A tool with a library list.
pub trait Listed {
    /// The list.
    fn library(&mut self) -> &mut Library;
    /// The flag that makes the list scroll to its selection in the next frame.
    fn follow(&mut self) -> &mut bool;
    /// Asks for item `k` (an index into the library's items) to be loaded.
    fn pick(&mut self, k: usize);
}

/// Moves `n` items through the shown list and asks for the item reached.
pub fn step<T: Listed>(tool: &mut T, n: isize) {
    if tool.library().step(n)
        && let Some(k) = tool.library().selected()
    {
        *tool.follow() = true;
        tool.pick(k);
    }
}

/// A tool's list panel: its words, sizes (points) and keys.
pub struct ListPanel<'a> {
    pub heading: &'a str,
    /// The width the panel starts with.
    pub width: f32,
    pub min_width: f32,
    /// The hover texts of the previous and next buttons.
    pub prev_hint: &'a str,
    pub next_hint: &'a str,
    /// The keys that step to the previous and the next item.
    pub prev_keys: &'a [egui::Key],
    pub next_keys: &'a [egui::Key],
}

/// Steps through the list on the panel's keys. The caller first checks that no text box has the keyboard.
pub fn list_keys<T: Listed>(tool: &mut T, ui: &egui::Ui, panel: &ListPanel<'_>) {
    let pressed = |keys: &[egui::Key]| keys.iter().any(|&k| ui.input(|i| i.key_pressed(k)));
    if pressed(panel.next_keys) {
        step(tool, 1);
    }
    if pressed(panel.prev_keys) {
        step(tool, -1);
    }
}

/// The left panel: the heading with the previous and next buttons, and the library list. Returns its rectangle.
fn list_panel<T: Listed>(tool: &mut T, ui: &mut egui::Ui, panel: &ListPanel<'_>) -> egui::Rect {
    egui::Panel::left("library")
        .resizable(true)
        .default_size(panel.width)
        .min_size(panel.min_width)
        .max_size(LIST_MAX_WIDTH)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.heading(panel.heading);
                if ui.button("< prev").on_hover_text(panel.prev_hint).clicked() {
                    step(tool, -1);
                }
                if ui.button("next >").on_hover_text(panel.next_hint).clicked() {
                    step(tool, 1);
                }
            });
            let follow = std::mem::take(tool.follow());
            if crate::list::library_list(tool.library(), ui, follow)
                && let Some(k) = tool.library().selected()
            {
                tool.pick(k);
            }
        })
        .response
        .rect
}

/// A tool's frame: the list panel on the left, `side` in a panel on the right (`side_width` points, at most half
/// of what the list leaves) and `middle` between them.
///
/// The right panel and the middle are placed by explicit rectangles: in egui 0.35 a right panel shown after a left
/// one lands past the window's right edge.
pub fn panels<T: Listed>(
    tool: &mut T,
    ui: &mut egui::Ui,
    panel: &ListPanel<'_>,
    side_width: f32,
    side: impl FnOnce(&mut T, &mut egui::Ui),
    middle: impl FnOnce(&mut T, &mut egui::Ui),
) {
    let left = list_panel(tool, ui, panel);
    let all = ui.max_rect();
    let w = side_width.min((all.max.x - left.max.x) * 0.5).max(0.0);
    let right = egui::Rect::from_min_max(egui::pos2(all.max.x - w, all.min.y), all.max);
    ui.scope_builder(egui::UiBuilder::new().max_rect(right), |ui| {
        ui.set_clip_rect(right);
        let v = ui.visuals().clone();
        ui.painter().rect_filled(right, 0.0, v.panel_fill);
        ui.painter()
            .vline(right.min.x, right.y_range(), v.widgets.noninteractive.bg_stroke);
        egui::Frame::new().inner_margin(egui::Margin::same(8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            side(tool, ui)
        });
    });
    let mid = egui::Rect::from_min_max(egui::pos2(left.max.x, all.min.y), egui::pos2(right.min.x, all.max.y));
    ui.scope_builder(egui::UiBuilder::new().max_rect(mid), |ui| {
        ui.set_clip_rect(mid);
        middle(tool, ui)
    });
}

/// A tool the headless script runner can drive.
pub trait Scripted: Tool {
    /// Runs one step of the tool's own (the whole line). True when a frame must follow it (the step asked for a
    /// load).
    fn script_step(&mut self, line: &str) -> Res<bool>;
    /// The 3D view's target and its size in pixels (None before the first frame).
    fn view_target(&self) -> Option<(TargetId, (u32, u32))>;
    /// A line for the log after a step (the tool shows an error).
    fn step_note(&self) -> Option<String> {
        None
    }
    /// A line for the log when the script ends.
    fn end_note(&self) -> Option<String> {
        None
    }
}

/// Runs `script` (one step a line, `#` comments) on the tool's frames offscreen, `size` pixels, shots into `out`.
///
/// Steps: `frames N` (N frames), `shot NAME` (the window as `NAME.png`), `view-shot NAME` (the 3D view). Every
/// other step is the tool's ([`Scripted::script_step`]).
pub fn run_script<T: Scripted>(app: &mut T, gpu: &GpuOptions, size: (u32, u32), out: &Path, script: &str) -> Res<()> {
    let mut h = Headless::new(gpu, size.0, size.1)?;
    let info = h.renderer.info();
    log(&format!(
        "headless adapter {} ({}, software {})",
        info.name, info.backend, info.software
    ));
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    // a first frame so the panels have their sizes
    h.frame(app, Vec::new())?;
    for (n, line) in script.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (cmd, rest) = line.split_once(' ').unwrap_or((line, ""));
        let rest = rest.trim();
        let err = |e: String| format!("script line {}: {line}: {e}", n + 1);
        match cmd {
            "frames" => {
                let k: u32 = rest.parse().map_err(|e| err(format!("{e}")))?;
                for _ in 0..k {
                    h.frame(app, Vec::new())?;
                }
            }
            "shot" => {
                h.frame(app, Vec::new())?;
                let px = h.rgba()?;
                let p = out.join(format!("{}.png", shot::safe_name(rest)));
                shot::save_png(&p, size.0, size.1, &px)?;
                log(&format!("shot {}", p.display()));
            }
            "view-shot" => {
                h.frame(app, Vec::new())?;
                let (t, (w, vh)) = app.view_target().ok_or_else(|| err("no 3D view".into()))?;
                let px = h.renderer.read_rgba(t).map_err(|e| err(e.to_string()))?;
                let p = out.join(format!("{}.png", shot::safe_name(rest)));
                shot::save_png(&p, w, vh, &px)?;
                log(&format!("view shot {}", p.display()));
            }
            _ => {
                if app.script_step(line).map_err(err)? {
                    h.frame(app, Vec::new())?;
                }
            }
        }
        if let Some(note) = app.step_note() {
            log(&format!("script line {}: {line}: {note}", n + 1));
        }
    }
    if let Some(note) = app.end_note() {
        log(&note);
    }
    Ok(())
}

/// Where a tool's shots go: `--shots DIR`, else the cfg's `shots`, else `shots` next to the executable.
pub fn shots_dir(args: &[String], cfg: &Cfg) -> PathBuf {
    flag(args, "--shots")
        .map(PathBuf::from)
        .or_else(|| cfg.path("shots"))
        .unwrap_or_else(|| exe_dir().join("shots"))
}

/// `--headless OUT [--script FILE] [--size WxH]`: the scripted run (`default_script` without a file, 1600 x 900
/// without a size, each side up to `max`). None when `--headless` is not given.
pub fn headless<T: Scripted>(
    app: &mut T,
    args: &[String],
    gpu: &GpuOptions,
    max: u32,
    default_script: &str,
) -> Option<Res<()>> {
    let out = flag(args, "--headless")?;
    let run = |app: &mut T| {
        let size = size_arg(args, (1600, 900), max)?;
        let script = match flag(args, "--script") {
            Some(f) => std::fs::read_to_string(&f).map_err(|e| format!("{f}: {e}"))?,
            None => default_script.to_string(),
        };
        run_script(app, gpu, size, Path::new(&out), &script)
    };
    Some(run(app))
}

/// A binary's exit code from its run: an error is logged first.
pub fn exit(run: Res<()>) -> ExitCode {
    match run {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            log(&format!("error: {e}"));
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests;
