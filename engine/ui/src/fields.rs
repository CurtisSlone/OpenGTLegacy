//! A schema-driven fields panel: any record's typed tree as rows, so every title's values show the same way and a
//! field added to a record shows with no code here. The tree is this module's own ([`Node`], [`Field`]): the
//! caller fills it from whatever holds its records (the content tools turn a record's derived tree into it).
//!
//! Two views of the same rows:
//!
//! * **Source**: each field by its record name with its value as stored (numbers in full, `none` for an absent
//!   value, enums by variant).
//! * **Real**: the same fields in real units where the field's name gives the unit (the records' names end in the unit:
//!   `_w`, `_nm`, `_m`, `_kg`, `_rad`, `_rpm`, `_kmh`, ...; fractions by name), labels without the unit suffix,
//!   axle pairs as front and rear. A field whose unit the name does not give shows as stored; raw codes (`_raw`,
//!   `_step`, `_index`) are marked as such.
//!
//! More rows about an item (a user's tags and fields, keyed by content ID) come from a [`RowSource`]; the
//! record's rows stay as read.

use std::collections::HashSet;

use engine_core::units::hp;

/// One value of a record.
#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    /// A number, a bool or a text, as text (numbers in full precision).
    Scalar(String),
    /// An absent value (`Option::None`).
    Missing,
    /// A struct's fields, or a tuple struct's (named `0`, `1`, ...).
    Fields(Vec<Field>),
    /// An enum's variant and its fields (none for a unit variant).
    Variant(String, Vec<Field>),
    /// A list, an array or a tuple of values that are not plain numbers.
    List(Vec<Node>),
    /// A run of plain numbers: the element type, the count, and the first elements as text.
    Numbers {
        /// The element's type as written (`u8`, `[f32; 3]`).
        ty: String,
        /// Elements in all.
        len: usize,
        /// The first elements, as text (the panel shows eight).
        preview: Vec<String>,
    },
}

/// A named field.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    /// The field's name (its index for a tuple struct).
    pub name: String,
    /// Its type, as written in the record.
    pub ty: String,
    /// Its value.
    pub node: Node,
}

/// One row: a field (a leaf with a value) or a group (a struct, a list) whose rows follow one level deeper.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// Nesting level (0: the top).
    pub depth: usize,
    /// The dotted path (`spec.engine.rated.power_w`, `spec.tires.0.size.width_m`).
    pub path: String,
    /// The record's field name (an index for a list's item).
    pub name: String,
    /// The label in the real view (`power`, `front`).
    pub label: String,
    /// The Rust type as written in the record.
    pub ty: String,
    /// The value as stored (empty for a group).
    pub source: String,
    /// The value in real units (None: as stored).
    pub real: Option<String>,
    /// A group row (its children follow).
    pub group: bool,
    /// The value is absent (`Option::None`).
    pub missing: bool,
}

/// Which values the panel shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FieldsView {
    /// As stored.
    Source,
    /// In real units.
    #[default]
    Real,
}

/// More rows about an item from outside its record (a user's tags and fields). Nothing implements it yet.
pub trait RowSource {
    /// Its name (a heading in the panel).
    fn name(&self) -> &str;
    /// The rows for content ID `id` (none: nothing to add).
    fn rows(&self, id: &str) -> Vec<Row>;
}

/// The unit suffixes and their meaning, longest first where one ends another.
const UNIT_SUFFIXES: [&str; 17] = [
    "_kgm2", "_radps", "_npm", "_kmh", "_mps", "_rpm", "_rad", "_m2", "_nm", "_kg", "_cc", "_ps", "_w", "_m", "_n",
    "_s", "_pct",
];

/// Names that hold a fraction of 1 (shown as percent in the real view).
const FRACTIONS: [&str; 8] = [
    "front_weight",
    "center_split",
    "chassis_grip",
    "surface_grip",
    "turbo_low_rpm_power",
    "damper_speed_scale",
    "tcs_steer_relief",
    "power_multiplier",
];

/// The label of a field in the real view: its unit suffix dropped, underscores as spaces.
pub fn label(name: &str) -> String {
    let base = UNIT_SUFFIXES.iter().find_map(|s| name.strip_suffix(s)).unwrap_or(name);
    base.replace('_', " ")
}

fn fmt_num(x: f64, places: usize) -> String {
    let s = format!("{x:.places$}");
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

/// A stored value in real units by its field name (None: the name gives no unit, or the value is no number).
pub fn real(name: &str, stored: &str) -> Option<String> {
    let x: f64 = stored.parse().ok()?;
    if FRACTIONS.contains(&name) {
        return Some(format!("{} %", fmt_num(x * 100.0, 1)));
    }
    let n = |p| fmt_num(x, p);
    Some(if name.ends_with("_kgm2") {
        format!("{} kg.m^2", n(3))
    } else if name.ends_with("_radps") {
        format!("{} deg/s", fmt_num(x.to_degrees(), 1))
    } else if name.ends_with("_rad") {
        format!("{} deg", fmt_num(x.to_degrees(), 2))
    } else if name.ends_with("_npm") {
        format!("{} N/mm ({} kgf/mm)", fmt_num(x / 1000.0, 2), fmt_num(x / 9806.65, 2))
    } else if name.ends_with("_kmh") {
        format!("{} km/h ({} mph)", n(1), fmt_num(x / 1.609_344, 1))
    } else if name.ends_with("_mps") {
        format!("{} m/s", n(3))
    } else if name.ends_with("_rpm") {
        format!("{} rpm", n(0))
    } else if name.ends_with("_m2") {
        format!("{} m^2", n(3))
    } else if name.ends_with("_nm") {
        format!("{} N.m ({} kgf.m)", n(1), fmt_num(x / 9.80665, 1))
    } else if name.ends_with("_kg") {
        format!("{} kg ({} lb)", n(1), fmt_num(x / 0.453_592_37, 0))
    } else if name.ends_with("_cc") {
        format!("{} cc", n(0))
    } else if name.ends_with("_ps") {
        format!("{} /s", n(3))
    } else if name.ends_with("_w") {
        format!("{} kW ({} hp)", fmt_num(x / 1000.0, 1), fmt_num(hp(x), 0))
    } else if name.ends_with("_m") {
        if x.abs() < 10.0 {
            format!("{} mm", fmt_num(x * 1000.0, 1))
        } else {
            format!("{} m", n(2))
        }
    } else if name.ends_with("_n") {
        format!("{} N", n(1))
    } else if name.ends_with("_s") {
        format!("{} s", n(3))
    } else if name.ends_with("_raw") || name.ends_with("_step") || name.ends_with("_index") {
        format!("{stored} (raw)")
    } else {
        return None;
    })
}

/// The rows of `node` (a record, or any part of one) under `prefix` (`""` at the top).
pub fn rows(prefix: &str, node: &Node) -> Vec<Row> {
    let mut out = Vec::new();
    walk(&mut out, 0, prefix, "", "", "", node);
    out
}

/// The text of a scalar or a run of numbers.
fn value_text(node: &Node) -> Option<String> {
    match node {
        Node::Scalar(s) => Some(s.clone()),
        Node::Missing => Some("none".into()),
        Node::Variant(v, fs) if fs.is_empty() => Some(v.clone()),
        Node::Numbers { ty, len, preview } => {
            let shown: Vec<&str> = preview.iter().take(8).map(String::as_str).collect();
            let more = if *len > shown.len() { ", ..." } else { "" };
            Some(format!(
                "{len} x {}: [{}{more}]",
                ty.rsplit("::").next().unwrap_or(ty.as_str()),
                shown.join(", ")
            ))
        }
        _ => None,
    }
}

fn join(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.to_string()
    } else {
        format!("{prefix}.{name}")
    }
}

/// Adds `node` named `name` (type `ty`; `unit`: the field name its unit is read from, a list item takes its list's)
/// at `depth`.
fn walk(out: &mut Vec<Row>, depth: usize, path: &str, name: &str, ty: &str, unit: &str, node: &Node) {
    let lbl = if name.is_empty() { String::new() } else { label(name) };
    let leaf = |out: &mut Vec<Row>, text: String, missing: bool| {
        let real = if missing { None } else { real(unit, &text) };
        out.push(Row {
            depth,
            path: path.to_string(),
            name: name.to_string(),
            label: lbl.clone(),
            ty: ty.to_string(),
            source: text,
            real,
            group: false,
            missing,
        });
    };
    let group = |out: &mut Vec<Row>, note: String| {
        out.push(Row {
            depth,
            path: path.to_string(),
            name: name.to_string(),
            label: lbl.clone(),
            ty: ty.to_string(),
            source: note,
            real: None,
            group: true,
            missing: false,
        });
    };
    // the top node has no row of its own
    let (d, has_row) = if name.is_empty() {
        (depth, false)
    } else {
        (depth + 1, true)
    };
    if let Some(t) = value_text(node) {
        if has_row {
            leaf(out, t, matches!(node, Node::Missing));
        }
        return;
    }
    match node {
        Node::Fields(fs) => {
            if has_row {
                group(out, String::new());
            }
            for f in fs {
                walk(out, d, &join(path, &f.name), &f.name, &f.ty, &f.name, &f.node);
            }
        }
        Node::Variant(v, fs) => {
            if has_row {
                group(out, v.clone());
            }
            for f in fs {
                walk(out, d, &join(path, &f.name), &f.name, &f.ty, &f.name, &f.node);
            }
        }
        Node::List(items) => {
            if has_row {
                group(out, format!("{} items", items.len()));
            }
            // a pair (`[T; 2]`, the records' `Axles<T>`): front and rear; a tire's slip curves: drive and brake
            let pair = (ty.contains("; 2]") || ty.starts_with("Axles<")) && items.len() == 2;
            let names = if name == "slip" {
                ["drive", "brake"]
            } else {
                ["front", "rear"]
            };
            for (k, it) in items.iter().enumerate() {
                let n = if pair { names[k].to_string() } else { k.to_string() };
                walk(out, d, &join(path, &k.to_string()), &n, "", unit, it);
            }
        }
        _ => {}
    }
}

/// The panel's state: the view, a filter, the collapsed groups.
#[derive(Clone, Debug, Default)]
pub struct FieldsPanel {
    pub view: FieldsView,
    /// Rows whose path contains this text (and their groups) are shown.
    pub filter: String,
    /// Rows with no value (`none`) are hidden.
    pub hide_missing: bool,
    collapsed: HashSet<String>,
}

impl FieldsPanel {
    /// The row indices shown under the filter and the collapsed groups.
    pub fn visible(&self, rows: &[Row]) -> Vec<usize> {
        let f = self.filter.trim().to_lowercase();
        // a row matches by its path or label; a group shows when any row under it matches
        let matches: Vec<bool> = rows
            .iter()
            .map(|r| {
                (f.is_empty() || r.path.to_lowercase().contains(&f) || r.label.to_lowercase().contains(&f))
                    && !(self.hide_missing && r.missing)
            })
            .collect();
        let mut keep = matches.clone();
        for i in 0..rows.len() {
            if rows[i].group && !keep[i] {
                let d = rows[i].depth;
                keep[i] = rows[i + 1..]
                    .iter()
                    .zip(&matches[i + 1..])
                    .take_while(|(r, _)| r.depth > d)
                    .any(|(r, m)| *m && !r.group);
            }
        }
        let mut out = Vec::new();
        let mut hide_below: Option<usize> = None;
        for (i, r) in rows.iter().enumerate() {
            if let Some(d) = hide_below {
                if r.depth > d {
                    continue;
                }
                hide_below = None;
            }
            if !keep[i] {
                continue;
            }
            out.push(i);
            if r.group && self.collapsed.contains(&r.path) && f.is_empty() {
                hide_below = Some(r.depth);
            }
        }
        out
    }

    /// Collapses or opens a group.
    pub fn toggle(&mut self, path: &str) {
        if !self.collapsed.remove(path) {
            self.collapsed.insert(path.to_string());
        }
    }

    /// The panel: the view switch, the filter, then the rows (groups collapse on a click).
    pub fn ui(&mut self, ui: &mut egui::Ui, rows: &[Row]) {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.view, FieldsView::Real, "Real units");
            ui.selectable_value(&mut self.view, FieldsView::Source, "Source (as stored)");
            ui.checkbox(&mut self.hide_missing, "hide empty");
        });
        ui.horizontal(|ui| {
            ui.label("Filter");
            ui.add(egui::TextEdit::singleline(&mut self.filter).desired_width(f32::INFINITY));
        });
        let shown = self.visible(rows);
        let mut toggle = None;
        egui::Grid::new("fields-grid")
            .num_columns(2)
            .striped(true)
            .spacing([12.0, 2.0])
            .show(ui, |ui| {
                for &i in &shown {
                    let r = &rows[i];
                    let indent = "   ".repeat(r.depth);
                    let name = match self.view {
                        FieldsView::Source => &r.name,
                        FieldsView::Real => &r.label,
                    };
                    if r.group {
                        let mark = if self.collapsed.contains(&r.path) { "+" } else { "-" };
                        let resp = ui.add(
                            egui::Label::new(egui::RichText::new(format!("{indent}{mark} {name}")).strong())
                                .sense(egui::Sense::click()),
                        );
                        if resp.clicked() {
                            toggle = Some(r.path.clone());
                        }
                        resp.on_hover_text(format!("{}  ({})", r.path, r.ty));
                        ui.label(egui::RichText::new(&r.source).weak());
                    } else {
                        ui.label(format!("{indent}{name}"))
                            .on_hover_text(format!("{}  ({})", r.path, r.ty));
                        let v = match (self.view, &r.real) {
                            (FieldsView::Real, Some(x)) => x.as_str(),
                            _ => r.source.as_str(),
                        };
                        if r.missing {
                            ui.label(egui::RichText::new(v).weak());
                        } else {
                            ui.label(v);
                        }
                    }
                    ui.end_row();
                }
            });
        if let Some(p) = toggle {
            self.toggle(&p);
        }
    }
}

#[cfg(test)]
mod tests;
