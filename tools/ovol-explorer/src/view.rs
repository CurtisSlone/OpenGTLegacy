//! The window: the Records and Coverage views.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use egui::{Color32, RichText, Ui};
use ovol::format::tree::{Node, PREVIEW, is_empty};
use ovol::models::container::kind::Kind;

use crate::coverage::Scan;
use crate::library::{Library, Shown, tag_text};

/// Items of a list shown before "show more".
const PAGE: usize = 200;

const EMPTY: Color32 = Color32::from_rgb(230, 140, 40);
const FULL: Color32 = Color32::from_rgb(90, 180, 90);
const NONE: Color32 = Color32::from_rgb(210, 80, 80);

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Records,
    Coverage,
}

pub struct App {
    lib: Arc<Library>,
    tab: Tab,
    vol_on: Vec<bool>,
    /// The kind filter (a tag; None: every kind).
    kind: Option<u32>,
    /// Kinds present, with entries by volume.
    kinds: Vec<(u32, Vec<usize>)>,
    filter: String,
    list: Vec<usize>,
    dirty: bool,
    selected: Option<usize>,
    shown: Option<(usize, Result<Shown, String>)>,
    back: Vec<usize>,
    only_empty: bool,
    expand_all: Option<bool>,
    pages: HashMap<String, usize>,
    scans: HashMap<u32, Scan>,
    cov_kind: Kind,
    cov_hide_full: bool,
}

impl App {
    pub fn new(lib: Arc<Library>) -> App {
        let nvol = lib.volumes.len();
        let mut counts: HashMap<u32, Vec<usize>> = HashMap::new();
        for e in &lib.entries {
            counts.entry(e.tag).or_insert_with(|| vec![0; nvol])[e.vol] += 1;
        }
        // Known kinds in tag order, then unknown tags.
        let mut kinds: Vec<(u32, Vec<usize>)> = Kind::ALL
            .iter()
            .map(|k| (k.tag(), counts.remove(&k.tag()).unwrap_or_else(|| vec![0; nvol])))
            .collect();
        let mut rest: Vec<_> = counts.into_iter().collect();
        rest.sort();
        kinds.extend(rest);
        App {
            lib,
            tab: Tab::Records,
            vol_on: vec![true; nvol],
            kind: Some(Kind::Car.tag()),
            kinds,
            filter: String::new(),
            list: Vec::new(),
            dirty: true,
            selected: None,
            shown: None,
            back: Vec::new(),
            only_empty: false,
            expand_all: None,
            pages: HashMap::new(),
            scans: HashMap::new(),
            cov_kind: Kind::Car,
            cov_hide_full: false,
        }
    }

    fn refilter(&mut self) {
        let f = self.filter.to_lowercase();
        self.list = (0..self.lib.entries.len())
            .filter(|&i| {
                let e = &self.lib.entries[i];
                self.vol_on[e.vol]
                    && self.kind.is_none_or(|k| k == e.tag)
                    && (f.is_empty() || e.id.to_lowercase().contains(&f))
            })
            .collect();
        self.dirty = false;
    }

    fn select(&mut self, i: usize, remember: bool) {
        if remember
            && let Some(s) = self.selected
            && s != i
        {
            self.back.push(s);
        }
        self.selected = Some(i);
        self.pages.clear();
    }

    fn label(&self, i: usize) -> String {
        let e = &self.lib.entries[i];
        let mut s = e.id.clone();
        if e.sub != 0 || matches!(e.kind, Some(Kind::Cell | Kind::Source)) {
            s.push_str(&format!("  #{}", e.sub));
        }
        if self.kind.is_none() {
            s.push_str(&format!("  ({})", e.kind_name()));
        }
        s
    }

    fn kind_label(tag: u32) -> String {
        Kind::from_tag(tag).map_or_else(|| tag_text(tag), |k| k.name().to_string())
    }

    fn side(&mut self, ui: &mut Ui) {
        ui.heading("Volumes");
        for (v, name) in self.lib.volumes.clone().iter().enumerate() {
            let n = self.lib.entries.iter().filter(|e| e.vol == v).count();
            if ui.checkbox(&mut self.vol_on[v], format!("{name}  ({n})")).changed() {
                self.dirty = true;
            }
        }
        ui.separator();
        ui.heading("Kinds");
        let total: usize = self
            .kinds
            .iter()
            .map(|(_, c)| {
                c.iter()
                    .enumerate()
                    .filter(|(v, _)| self.vol_on[*v])
                    .map(|(_, n)| n)
                    .sum::<usize>()
            })
            .sum();
        if ui
            .selectable_label(self.kind.is_none(), format!("every kind  ({total})"))
            .clicked()
        {
            self.kind = None;
            self.dirty = true;
        }
        for (tag, c) in self.kinds.clone() {
            let n: usize = c
                .iter()
                .enumerate()
                .filter(|(v, _)| self.vol_on[*v])
                .map(|(_, n)| n)
                .sum();
            let text = format!("{}  {}  ({n})", Self::kind_label(tag), tag_text(tag));
            let text = if n == 0 {
                RichText::new(text).weak()
            } else {
                RichText::new(text)
            };
            if ui.selectable_label(self.kind == Some(tag), text).clicked() {
                self.kind = Some(tag);
                self.dirty = true;
            }
        }
    }

    fn entries(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label("ID");
            if ui.text_edit_singleline(&mut self.filter).changed() {
                self.dirty = true;
            }
        });
        if self.dirty {
            self.refilter();
        }
        ui.label(RichText::new(format!("{} entries", self.list.len())).weak());
        let row_h = ui.text_style_height(&egui::TextStyle::Body) + 4.0;
        let mut pick = None;
        egui::ScrollArea::vertical()
            .id_salt("entries")
            .auto_shrink([false, false])
            .show_rows(ui, row_h, self.list.len(), |ui, range| {
                for &i in &self.list[range] {
                    if ui.selectable_label(self.selected == Some(i), self.label(i)).clicked() {
                        pick = Some(i);
                    }
                }
            });
        if let Some(i) = pick {
            self.select(i, true);
        }
    }

    fn record(&mut self, ui: &mut Ui) {
        let Some(i) = self.selected else {
            ui.label("Pick an entry.");
            return;
        };
        if self.shown.as_ref().is_none_or(|(s, _)| *s != i) {
            self.shown = Some((i, self.lib.show(i)));
        }
        let lib = self.lib.clone();
        let e = &lib.entries[i];
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!self.back.is_empty(), egui::Button::new("Back"))
                .clicked()
                && let Some(b) = self.back.pop()
            {
                self.selected = Some(b);
                self.pages.clear();
            }
            ui.heading(&e.id);
        });
        ui.label(format!(
            "{} {}  sub {}  in {}   {} bytes unpacked, {} stored   {}",
            e.kind_name(),
            tag_text(e.tag),
            e.sub,
            self.lib.volumes[e.vol],
            e.unpacked,
            e.stored,
            self.lib.place(i)
        ));
        let others: Vec<usize> = lib.by_id.get(&e.id).cloned().unwrap_or_default();
        if others.len() > 1 {
            ui.horizontal_wrapped(|ui| {
                ui.label("Same ID:");
                for o in others.into_iter().filter(|&o| o != i).take(40) {
                    let oe = &lib.entries[o];
                    let t = if oe.sub != 0 || oe.kind == Some(Kind::Source) {
                        format!("{} #{}", oe.kind_name(), oe.sub)
                    } else {
                        oe.kind_name()
                    };
                    if ui.link(t).clicked() {
                        self.select(o, true);
                    }
                }
            });
        }
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.only_empty, "Only fields that hold nothing");
            if ui.button("Expand all").clicked() {
                self.expand_all = Some(true);
            }
            if ui.button("Collapse all").clicked() {
                self.expand_all = Some(false);
            }
        });
        ui.separator();
        let Some((_, shown)) = self.shown.take() else { return };
        let mut goto = None;
        match &shown {
            Err(err) => {
                ui.colored_label(NONE, format!("Does not read: {err}"));
            }
            Ok(Shown::Bytes { bytes, whole }) => {
                if !whole {
                    ui.label(RichText::new(format!("First {} bytes of {}.", bytes.len(), e.unpacked)).weak());
                }
                hex(ui, bytes);
            }
            Ok(Shown::Record(node)) => {
                let mut ctx = Ctx {
                    lib: &self.lib,
                    only_empty: self.only_empty,
                    expand: self.expand_all,
                    pages: &mut self.pages,
                    goto: &mut goto,
                };
                egui::ScrollArea::both()
                    .id_salt("record")
                    .auto_shrink([false, false])
                    .show(ui, |ui| match node {
                        Node::Fields(fs) => {
                            for f in fs {
                                show(ui, &mut ctx, &f.name, &f.ty, &f.node, &f.name, 0);
                            }
                        }
                        n => show(ui, &mut ctx, "record", "", n, "record", 0),
                    });
            }
        }
        self.expand_all = None;
        self.shown = Some((i, shown));
        if let Some(g) = goto {
            self.select(g, true);
        }
    }

    fn coverage(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label("Kind");
            egui::ComboBox::from_id_salt("cov-kind")
                .selected_text(self.cov_kind.name())
                .show_ui(ui, |ui| {
                    for k in Kind::ALL.into_iter().filter(|&k| k != Kind::Source) {
                        ui.selectable_value(&mut self.cov_kind, k, k.name());
                    }
                });
            let tag = self.cov_kind.tag();
            let running = self.scans.get(&tag).is_some_and(|s| !s.finished());
            if running {
                if ui.button("Stop").clicked()
                    && let Some(s) = self.scans.get(&tag)
                {
                    s.stop.store(true, Ordering::Relaxed);
                }
            } else if ui
                .button(if self.scans.contains_key(&tag) {
                    "Scan again"
                } else {
                    "Scan"
                })
                .clicked()
            {
                self.scans.insert(tag, Scan::start(self.lib.clone(), self.cov_kind));
            }
            ui.checkbox(&mut self.cov_hide_full, "Hide fields every entry fills");
        });
        ui.label(
            RichText::new(
                "Each cell: entries of that volume whose field holds something / entries of the kind. A path with [] \
                 counts an entry when any item of the list holds it.",
            )
            .weak(),
        );
        let Some(scan) = self.scans.get(&self.cov_kind.tag()) else {
            ui.label("Not scanned yet. Scan reads and decodes every entry of the kind.");
            return;
        };
        let done = scan.done.load(Ordering::Relaxed);
        if !scan.finished() {
            ui.add(
                egui::ProgressBar::new(done as f32 / scan.total.max(1) as f32).text(format!("{done} / {}", scan.total)),
            );
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
        }
        let Ok(r) = scan.result.lock() else { return };
        let vols: Vec<usize> = (0..self.lib.volumes.len()).filter(|&v| r.entries[v] > 0).collect();
        if r.error_count > 0 {
            ui.collapsing(
                RichText::new(format!("{} entries do not decode", r.error_count)).color(NONE),
                |ui| {
                    for (id, e) in &r.errors {
                        ui.label(format!("{id}: {e}"));
                    }
                },
            );
        }
        if vols.is_empty() {
            ui.label("No entries of this kind.");
            return;
        }
        egui::ScrollArea::both()
            .id_salt("coverage")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Grid::new("cov-grid")
                    .striped(true)
                    .spacing([16.0, 2.0])
                    .show(ui, |ui| {
                        ui.strong("field");
                        ui.strong("type");
                        for &v in &vols {
                            ui.strong(self.lib.volumes[v]);
                        }
                        ui.end_row();
                        for l in &r.lines {
                            let full = vols.iter().all(|&v| l.filled[v] == r.entries[v]);
                            if self.cov_hide_full && full {
                                continue;
                            }
                            let leaf = l.path.rsplit('.').next().unwrap_or(&l.path);
                            ui.label(RichText::new(format!("{}{leaf}", "    ".repeat(l.depth))).monospace())
                                .on_hover_text(&l.path);
                            ui.label(RichText::new(&l.ty).weak());
                            for &v in &vols {
                                let (n, of) = (l.filled[v], r.entries[v]);
                                let c = if n == 0 {
                                    NONE
                                } else if n == of {
                                    FULL
                                } else {
                                    EMPTY
                                };
                                ui.label(RichText::new(format!("{n} / {of}")).color(c))
                                    .on_hover_text(format!("{n} fill it; {} have the field at all", l.present[v]));
                            }
                            ui.end_row();
                        }
                    });
            });
    }
}

impl App {
    /// The script steps (a host script's `screen STEP`, the headless check): `tab records|coverage`, `kind NAME`,
    /// `filter TEXT`, `open ID` (the first entry with that content ID).
    pub fn script(&mut self, cmd: &str, rest: &str) -> Result<(), String> {
        match cmd {
            "tab" => {
                self.tab = match rest {
                    "records" => Tab::Records,
                    "coverage" => Tab::Coverage,
                    _ => return Err("tab records|coverage".into()),
                }
            }
            "kind" => {
                let k = Kind::ALL
                    .iter()
                    .find(|k| k.name() == rest)
                    .ok_or_else(|| format!("no kind {rest}"))?;
                self.kind = Some(k.tag());
                self.cov_kind = *k;
                self.dirty = true;
            }
            "filter" => {
                self.filter = rest.to_string();
                self.dirty = true;
            }
            "open" => {
                let i = self
                    .lib
                    .by_id
                    .get(rest)
                    .and_then(|v| pick_target(&self.lib, v))
                    .ok_or_else(|| format!("no entry {rest}"))?;
                self.select(i, true);
            }
            c => return Err(format!("no step {c}")),
        }
        Ok(())
    }

    /// The whole window: the tabs, then the Records or Coverage view.
    pub fn ui(&mut self, ui: &mut Ui) {
        egui::Panel::top("tabs").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.tab, Tab::Records, "Records");
                ui.selectable_value(&mut self.tab, Tab::Coverage, "Coverage");
                ui.separator();
                ui.label(RichText::new(format!("{}   read only", self.lib.root.display())).weak());
            });
        });
        match self.tab {
            Tab::Records => {
                egui::Panel::left("side")
                    .resizable(true)
                    .default_size(220.0)
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("side")
                            .show(ui, |ui| self.side(ui));
                    });
                egui::Panel::left("entries")
                    .resizable(true)
                    .default_size(320.0)
                    .show(ui, |ui| self.entries(ui));
                egui::CentralPanel::default_margins().show(ui, |ui| self.record(ui));
            }
            Tab::Coverage => {
                egui::CentralPanel::default_margins().show(ui, |ui| self.coverage(ui));
            }
        }
    }
}

struct Ctx<'a> {
    lib: &'a Library,
    only_empty: bool,
    expand: Option<bool>,
    pages: &'a mut HashMap<String, usize>,
    goto: &'a mut Option<usize>,
}

/// Whether anything under `n` holds nothing.
fn has_empty(n: &Node) -> bool {
    is_empty(n)
        || match n {
            Node::Fields(fs) | Node::Variant(_, fs) => fs.iter().any(|f| has_empty(&f.node)),
            Node::List(v) => v.iter().any(has_empty),
            _ => false,
        }
}

fn summary(n: &Node) -> String {
    match n {
        Node::Fields(fs) => format!("{{{} fields}}", fs.len()),
        Node::Variant(v, fs) if fs.is_empty() => v.clone(),
        Node::Variant(v, _) => format!("{v}(..)"),
        Node::List(v) => format!("[{} items]", v.len()),
        Node::Numbers { ty, len, .. } => format!("[{len} x {ty}]"),
        Node::Scalar(s) => s.clone(),
        Node::Missing => "None".into(),
    }
}

fn show(ui: &mut Ui, ctx: &mut Ctx, name: &str, ty: &str, n: &Node, path: &str, depth: usize) {
    if ctx.only_empty && !has_empty(n) {
        return;
    }
    let empty = is_empty(n);
    match n {
        Node::Scalar(s) => {
            ui.horizontal(|ui| {
                ui.label(RichText::new(name).strong());
                ui.label(RichText::new(ty).weak().small());
                let inner = s.strip_prefix('"').and_then(|x| x.strip_suffix('"'));
                let target = inner
                    .and_then(|id| ctx.lib.by_id.get(id))
                    .and_then(|v| pick_target(ctx.lib, v));
                if let Some(t) = target {
                    if ui
                        .link(RichText::new(s).monospace())
                        .on_hover_text("open this entry")
                        .clicked()
                    {
                        *ctx.goto = Some(t);
                    }
                } else if empty {
                    ui.label(RichText::new("\"\" (empty)").color(EMPTY).monospace());
                } else {
                    ui.label(RichText::new(s).monospace());
                }
            });
        }
        Node::Missing => {
            ui.horizontal(|ui| {
                ui.label(RichText::new(name).strong());
                ui.label(RichText::new(ty).weak().small());
                ui.label(RichText::new("None").color(EMPTY).monospace());
            });
        }
        Node::Variant(v, fs) if fs.is_empty() => {
            ui.horizontal(|ui| {
                ui.label(RichText::new(name).strong());
                ui.label(RichText::new(ty).weak().small());
                ui.label(RichText::new(v).monospace());
            });
        }
        _ => {
            let head = format!("{name}   {ty}   {}", summary(n));
            let head = if empty {
                RichText::new(format!("{head}  (empty)")).color(EMPTY)
            } else {
                RichText::new(head)
            };
            let mut h = egui::CollapsingHeader::new(head).id_salt(path).default_open(depth < 1);
            if let Some(open) = ctx.expand {
                h = h.open(Some(open));
            }
            h.show(ui, |ui| match n {
                Node::Fields(fs) | Node::Variant(_, fs) => {
                    for f in fs {
                        show(
                            ui,
                            ctx,
                            &f.name,
                            &f.ty,
                            &f.node,
                            &format!("{path}.{}", f.name),
                            depth + 1,
                        );
                    }
                }
                Node::List(items) => {
                    let limit = *ctx.pages.get(path).unwrap_or(&PAGE);
                    let ity = ty.strip_prefix("Vec<").and_then(|t| t.strip_suffix('>')).unwrap_or("");
                    for (k, x) in items.iter().enumerate().take(limit) {
                        show(ui, ctx, &k.to_string(), ity, x, &format!("{path}.{k}"), depth + 1);
                    }
                    if items.len() > limit
                        && ui
                            .button(format!(
                                "Show {} more of {}",
                                PAGE.min(items.len() - limit),
                                items.len()
                            ))
                            .clicked()
                    {
                        ctx.pages.insert(path.to_string(), limit + PAGE);
                    }
                }
                Node::Numbers { len, preview, .. } => {
                    ui.add(egui::Label::new(RichText::new(preview.join(", ")).monospace()).wrap());
                    if *len > preview.len() {
                        ui.label(RichText::new(format!("first {PREVIEW} of {len} shown")).weak());
                    }
                }
                _ => {}
            });
        }
    }
}

/// The entry a content ID link opens: the record kinds before Origin and Source.
fn pick_target(lib: &Library, v: &[usize]) -> Option<usize> {
    let rank = |i: &usize| match lib.entries[*i].kind {
        Some(Kind::Origin) => 1,
        Some(Kind::Source) => 2,
        _ => 0,
    };
    v.iter().min_by_key(|i| (rank(i), lib.entries[**i].sub)).copied()
}

fn hex(ui: &mut Ui, b: &[u8]) {
    let row_h = ui.text_style_height(&egui::TextStyle::Monospace) + 2.0;
    egui::ScrollArea::both()
        .id_salt("hex")
        .auto_shrink([false, false])
        .show_rows(ui, row_h, b.len().div_ceil(16), |ui, range| {
            for r in range {
                let line = &b[r * 16..(r * 16 + 16).min(b.len())];
                let hx: Vec<String> = line.iter().map(|x| format!("{x:02x}")).collect();
                let asc: String = line
                    .iter()
                    .map(|&x| {
                        if x.is_ascii_graphic() || x == b' ' {
                            x as char
                        } else {
                            '.'
                        }
                    })
                    .collect();
                ui.label(RichText::new(format!("{:08x}  {:<48}  {asc}", r * 16, hx.join(" "))).monospace());
            }
        });
}
