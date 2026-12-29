//! Runs without a window: the default script of the scripted run (the run itself is [`crate::shell::run_script`])
//! and the sweep over every installed car (each car loads, draws a frame and shows its spec) with a contact sheet.

use std::io::Write;
use std::path::Path;
use std::time::Instant;

use engine_render::{GpuOptions, Renderer};
use engine_ui::view3d::{NamedView, Orbit};
use engine_ui::{Gfx, Headless, Res, Tool, log, shot};

use crate::shell::drawn_pixels;
use crate::showroom::app::Showroom;
use crate::showroom::car::{Finish, ShownCar};

/// The script used when none is given: the first car, a whole-window shot and a view shot.
pub const DEFAULT_SCRIPT: &str = "next\nframes 3\nshot showroom\nview-shot view\n";

/// One car's sweep result.
#[derive(Clone, Debug, Default)]
pub struct Swept {
    pub id: String,
    pub title: String,
    /// None: loaded, drawn and read; Some: what failed.
    pub error: Option<String>,
    pub triangles: u64,
    pub items: usize,
    /// Spec rows (every non-drawing field of the record).
    pub rows: usize,
    /// Of them, spec values present (`spec.*` leaves that are not `none`).
    pub spec_values: usize,
    /// The part of the picture not background, 0..1.
    pub coverage: f32,
    pub ms: f64,
    /// The catalog gives the car a name (else the list shows its ID).
    pub named: bool,
}

/// Per title, how many installed cars' catalog descriptions hold each field (every car of the catalogs, not only
/// the swept ones), and how many show another car's data or are marked not in game (their `Origin`).
pub fn description_counts(cars: &[crate::showroom::catalog::CarEntry]) -> String {
    let mut by: std::collections::BTreeMap<&str, [usize; 10]> = Default::default();
    for e in cars {
        let d = &e.description;
        let c = by.entry(e.title.as_str()).or_default();
        let has = [
            true,
            crate::showroom::catalog::name_of(&d.names).is_some(),
            d.maker.is_some(),
            d.year.is_some(),
            d.price.is_some(),
            d.short_names.is_some(),
            d.grade.is_some(),
            d.kind.is_some(),
            e.data_from.is_some(),
            e.not_in_game,
        ];
        for (k, h) in has.iter().enumerate() {
            c[k] += usize::from(*h);
        }
    }
    let mut out =
        String::from("\ntitle\tcars\tname\tmaker\tyear\tprice\tshort name\tgrade\tkind\tdata from\tnot in game\n");
    for (t, c) in &by {
        let cells: Vec<String> = c.iter().map(ToString::to_string).collect();
        out.push_str(&format!("{t}\t{}\n", cells.join("\t")));
    }
    out
}

/// What a sweep covers and how it draws.
#[derive(Clone, Debug)]
pub struct SweepOptions {
    /// Titles (`gt1`..`gt4`; empty: all).
    pub only: Vec<String>,
    /// Content IDs (empty: every car of the titles). With IDs, the sheet shows every one of them.
    pub ids: Vec<String>,
    /// Cars on the contact sheet, spread over each title's list.
    pub sample: usize,
    /// The finish (the default: the window's defaults; `background` for a loud ground that shows holes).
    pub finish: Finish,
    pub view: NamedView,
}

impl Default for SweepOptions {
    fn default() -> Self {
        SweepOptions {
            only: Vec::new(),
            ids: Vec::new(),
            sample: 40,
            finish: Finish::default(),
            view: NamedView::ThreeQuarter,
        }
    }
}

/// The background color, 0..1 a channel.
fn clear_rgb(finish: &Finish) -> [f32; 3] {
    let c = draw::DEFAULT_CLEAR;
    finish.background.unwrap_or([c[0], c[1], c[2]])
}

/// Loads, draws and reads one car into `target` (`w` x `h`) with `finish` from `view`; its pixels when it drew.
pub fn sweep_one(
    gfx: &mut Gfx<'_>,
    app: &Showroom,
    k: usize,
    target: engine_render::TargetId,
    (w, h): (u32, u32),
    (finish, view): (&Finish, NamedView),
) -> (Swept, Option<Vec<u8>>) {
    let e = &app.installed.cars[k];
    let mut s = Swept {
        id: e.id.clone(),
        title: e.title.clone(),
        named: crate::showroom::catalog::name_of(&e.description.names).is_some(),
        ..Swept::default()
    };
    let t = Instant::now();
    gfx.clear_resources();
    let Some(root) = app.roots.get(e.root) else {
        s.error = Some("no root".into());
        return (s, None);
    };
    let car = match ShownCar::load(gfx.renderer(), &root.ovol, &e.id, finish, |_| None) {
        Ok(c) => c,
        Err(err) => {
            s.error = Some(err);
            s.ms = t.elapsed().as_secs_f64() * 1000.0;
            return (s, None);
        }
    };
    s.triangles = car.car.base.triangles;
    s.items = car.car.base.items.len();
    s.rows = car.rows.len();
    s.spec_values = car
        .rows
        .iter()
        .filter(|r| r.path.starts_with("spec.") && !r.group && !r.missing)
        .count();
    let cam = Orbit::fit(car.car.base.bounds, view).camera();
    let px = car
        .render(gfx.renderer(), target, cam)
        .and_then(|_| gfx.renderer().read_rgba(target).map_err(|e| e.to_string()));
    s.ms = t.elapsed().as_secs_f64() * 1000.0;
    let px = match px {
        Ok(p) => p,
        Err(err) => {
            s.error = Some(format!("draw: {err}"));
            return (s, None);
        }
    };
    let drawn = drawn_pixels(&px, clear_rgb(finish));
    s.coverage = drawn as f32 / (w * h) as f32;
    if s.rows == 0 {
        s.error = Some("no spec rows".into());
    } else if drawn == 0 {
        s.error = Some("drew nothing".into());
    }
    (s, Some(px))
}

/// The contact sheet: thumbnails with their IDs and names, one egui frame.
struct Sheet {
    tiles: Vec<(egui::TextureHandle, String, String)>,
    cols: usize,
    tile: (f32, f32),
    heading: String,
}

impl Tool for Sheet {
    fn frame(&mut self, ui: &mut egui::Ui, _gfx: &mut Gfx<'_>) {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.label(egui::RichText::new(&self.heading).strong());
            egui::Grid::new("sheet").spacing([4.0, 4.0]).show(ui, |ui| {
                for (k, (tex, id, name)) in self.tiles.iter().enumerate() {
                    ui.vertical(|ui| {
                        ui.image((tex.id(), egui::vec2(self.tile.0, self.tile.1)));
                        ui.label(egui::RichText::new(id).small().strong());
                        ui.label(egui::RichText::new(name).small());
                    });
                    if (k + 1) % self.cols == 0 {
                        ui.end_row();
                    }
                }
            });
        });
    }
}

/// Sweeps every car (of `o.only`'s titles, all when empty; only `o.ids` when given): loads, draws and reads each;
/// writes `sweep.tsv` and `sweep-summary.txt` into `out`, and a contact sheet of `o.sample` cars spread over the
/// titles (every listed ID with `o.ids`). Errors are counted and listed, not fatal.
pub fn sweep(app: &Showroom, gpu: &GpuOptions, out: &Path, o: &SweepOptions) -> Res<Vec<Swept>> {
    let only = &o.only;
    let sample = if o.ids.is_empty() { o.sample } else { o.ids.len() };
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let thumb = (320u32, 200u32);
    let cols = 8usize;
    let rows_n = sample.div_ceil(cols).max(1);
    let sheet_size = (cols as u32 * (thumb.0 + 8) + 16, rows_n as u32 * (thumb.1 + 44) + 40);
    let mut h = Headless::new(gpu, sheet_size.0, sheet_size.1)?;
    let info = h.renderer.info();
    log(&format!(
        "sweep adapter {} ({}, software {})",
        info.name, info.backend, info.software
    ));
    let target = h.renderer.create_target(thumb.0, thumb.1).map_err(|e| e.to_string())?;
    let cars: Vec<usize> = if o.ids.is_empty() {
        (0..app.installed.cars.len())
            .filter(|&k| only.is_empty() || only.contains(&app.installed.cars[k].title))
            .collect()
    } else {
        let mut v = Vec::new();
        for id in &o.ids {
            match app.installed.cars.iter().position(|c| c.id == *id) {
                Some(k) => v.push(k),
                None => log(&format!("sweep: no car {id}")),
            }
        }
        v
    };
    // the sheet's sample: spread evenly over each title's cars, the titles sharing the count
    let mut titles: Vec<&str> = cars.iter().map(|&k| app.installed.cars[k].title.as_str()).collect();
    titles.dedup();
    let per = sample / titles.len().max(1);
    let mut picked = std::collections::HashSet::new();
    if !o.ids.is_empty() {
        picked.extend(cars.iter().copied());
    }
    for t in titles.iter().filter(|_| o.ids.is_empty()) {
        let of: Vec<usize> = cars
            .iter()
            .copied()
            .filter(|&k| app.installed.cars[k].title == *t)
            .collect();
        for j in 0..per.min(of.len()) {
            picked.insert(of[j * of.len() / per.min(of.len()).max(1)]);
        }
    }
    let tsv_path = out.join("sweep.tsv");
    let mut tsv = std::fs::File::create(&tsv_path).map_err(|e| format!("{}: {e}", tsv_path.display()))?;
    let _ = writeln!(
        tsv,
        "title\tid\tstatus\ttriangles\titems\trows\tspec_values\tcoverage\tms\terror"
    );
    let mut results = Vec::new();
    let mut thumbs = Vec::new();
    let start = Instant::now();
    for (n, &k) in cars.iter().enumerate() {
        let (s, px) = sweep_one(&mut h.gfx(), app, k, target, thumb, (&o.finish, o.view));
        let _ = writeln!(
            tsv,
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:.4}\t{:.0}\t{}",
            s.title,
            s.id,
            if s.error.is_none() { "ok" } else { "FAIL" },
            s.triangles,
            s.items,
            s.rows,
            s.spec_values,
            s.coverage,
            s.ms,
            s.error.as_deref().unwrap_or("")
        );
        if let Some(e) = &s.error {
            log(&format!("{}: {e}", s.id));
        }
        if picked.contains(&k)
            && let Some(px) = px
        {
            let label = crate::showroom::catalog::Installed::car_label(&app.installed.cars[k]);
            thumbs.push((s.id.clone(), label, px));
        }
        if (n + 1) % 100 == 0 {
            log(&format!(
                "swept {} of {} ({:.0} s)",
                n + 1,
                cars.len(),
                start.elapsed().as_secs_f64()
            ));
        }
        results.push(s);
    }
    // the summary per title
    let mut sum = String::new();
    let mut by: std::collections::BTreeMap<&str, (usize, usize, usize, u64, usize)> = Default::default();
    for s in &results {
        let e = by.entry(s.title.as_str()).or_default();
        e.0 += 1;
        if s.error.is_none() {
            e.1 += 1;
        }
        if s.spec_values > 0 {
            e.2 += 1;
        }
        e.3 += s.triangles;
        if s.named {
            e.4 += 1;
        }
    }
    sum.push_str("title\tcars\tok\tfailed\twith spec values\tnamed\ttriangles\n");
    for (t, (n, ok, spec, tris, named)) in &by {
        sum.push_str(&format!("{t}\t{n}\t{ok}\t{}\t{spec}\t{named}\t{tris}\n", n - ok));
    }
    sum.push_str(&description_counts(&app.installed.cars));
    sum.push_str(&format!(
        "\n{} cars in {:.0} s on {} ({})\n",
        results.len(),
        start.elapsed().as_secs_f64(),
        info.name,
        info.backend
    ));
    for s in results.iter().filter(|s| s.error.is_some()) {
        sum.push_str(&format!("FAIL {} {}\n", s.id, s.error.as_deref().unwrap_or("")));
    }
    std::fs::write(out.join("sweep-summary.txt"), &sum).map_err(|e| format!("{}: {e}", out.display()))?;
    log(&format!("sweep summary:\n{sum}"));
    // the contact sheet through the same panels code, in the sweep's order
    if !o.ids.is_empty() {
        thumbs.sort_by_key(|t| o.ids.iter().position(|i| *i == t.0));
    }
    if !thumbs.is_empty() {
        let ctx = h.ctx().clone();
        let tiles = thumbs
            .into_iter()
            .map(|(id, label, px)| {
                let img = egui::ColorImage::from_rgba_unmultiplied([thumb.0 as usize, thumb.1 as usize], &px);
                (ctx.load_texture(&id, img, egui::TextureOptions::LINEAR), id, label)
            })
            .collect();
        let mut sheet = Sheet {
            tiles,
            cols,
            tile: (thumb.0 as f32, thumb.1 as f32),
            heading: format!(
                "Showroom sweep: {} cars, {} view, {} ({})",
                picked.len(),
                o.view.name(),
                match o.finish.changes() {
                    c if c.is_empty() => "default finish".to_string(),
                    c => c.join(", "),
                },
                info.name
            ),
        };
        h.frame(&mut sheet, Vec::new())?;
        h.frame(&mut sheet, Vec::new())?;
        let px = h.rgba()?;
        let p = out.join("contact-sheet.png");
        shot::save_png(&p, sheet_size.0, sheet_size.1, &px)?;
        log(&format!("contact sheet {}", p.display()));
    }
    Ok(results)
}

#[cfg(test)]
mod tests;
