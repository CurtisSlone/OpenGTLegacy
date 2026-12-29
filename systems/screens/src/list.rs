//! The library list's widget: a [`Library`]'s search box, title switches, group box and items, as the Showroom and
//! CourseRunner show them. The list and its filters are `content-library`'s; this only draws them.

use content_library::Library;

/// The list widget: the search box, title switches, the group box, a counter and the items (the selection
/// scrolled into view when `follow`). Returns true when the player picked another item.
pub fn library_list(lib: &mut Library, ui: &mut egui::Ui, follow: bool) -> bool {
    let mut changed_filter = false;
    ui.horizontal(|ui| {
        ui.label("Search");
        changed_filter |= ui
            .add(egui::TextEdit::singleline(&mut lib.search).desired_width(f32::INFINITY))
            .changed();
    });
    ui.horizontal_wrapped(|ui| {
        for (t, on) in lib.titles.iter_mut() {
            changed_filter |= ui.checkbox(on, t.to_uppercase()).changed();
        }
        let marked = lib.items().iter().filter(|i| i.marked).count();
        if marked > 0 {
            let name = if lib.marked_name.is_empty() {
                "marked"
            } else {
                &lib.marked_name
            };
            changed_filter |= ui
                .checkbox(&mut lib.show_marked, format!("{name} ({marked})"))
                .changed();
        }
    });
    let every = format!("every {}", lib.group_word());
    let group_text = lib.group.clone().unwrap_or_else(|| every.clone());
    egui::ComboBox::from_id_salt("library-group")
        .selected_text(group_text)
        .width(ui.available_width() - 8.0)
        .height(400.0)
        .show_ui(ui, |ui| {
            changed_filter |= ui.selectable_value(&mut lib.group, None, every.as_str()).changed();
            for g in lib.groups().to_vec() {
                changed_filter |= ui.selectable_value(&mut lib.group, Some(g.clone()), g).changed();
            }
        });
    if changed_filter {
        lib.refilter();
    }
    ui.label(format!("{} of {} shown", lib.shown().len(), lib.items().len()));
    ui.separator();
    let mut picked = None;
    let row_h = ui.text_style_height(&egui::TextStyle::Body) + 6.0;
    let sel_row = lib.selected().and_then(|s| lib.shown().iter().position(|&k| k == s));
    let mut scroll = egui::ScrollArea::vertical().auto_shrink([false, false]);
    if follow && let Some(r) = sel_row {
        // keep the selection in view: a third down the list
        let h = ui.available_height();
        scroll = scroll.vertical_scroll_offset((r as f32 * row_h - h / 3.0).max(0.0));
    }
    scroll.show_rows(ui, row_h, lib.shown().len(), |ui, range| {
        for r in range {
            let k = lib.shown()[r];
            let it = &lib.items()[k];
            let text = if it.detail.is_empty() {
                format!("{}  {}", it.title.to_uppercase(), it.label)
            } else {
                format!("{}  {}  ({})", it.title.to_uppercase(), it.label, it.detail)
            };
            let resp = ui.add_sized(
                [ui.available_width(), row_h - 2.0],
                egui::Button::selectable(lib.selected() == Some(k), text).truncate(),
            );
            if resp.clicked() {
                picked = Some(k);
            }
            resp.on_hover_text(&it.id);
        }
    });
    match picked {
        Some(k) => lib.select(Some(k)),
        None => false,
    }
}
