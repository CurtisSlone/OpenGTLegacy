//! A library list: items (cars, courses) with a search text, a filter per title, a group filter (a maker, a
//! layout), and next / previous through what is shown. The filtering is plain code ([`Library::refilter`]); a
//! widget only shows it and is the caller's (the screens have one).

use std::collections::BTreeMap;

/// One item.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    /// The content ID.
    pub id: String,
    /// The title it comes from (`gt1` .. `gt4`, `gtl`), as the volume names it.
    pub title: String,
    /// Its group (a maker's name; empty: none).
    pub group: String,
    /// The name shown.
    pub label: String,
    /// More text searched and shown small (a year, a layout).
    pub detail: String,
    /// Marked (the Showroom: a car file the game does not offer): hidden while the library hides marked items.
    pub marked: bool,
}

/// The list, its filters and the selection.
#[derive(Clone, Debug, Default)]
pub struct Library {
    items: Vec<Item>,
    /// Text every shown item contains (in its ID, label, group or detail; any case).
    pub search: String,
    /// Titles shown (every title of the items, on at the start).
    pub titles: BTreeMap<String, bool>,
    /// The group shown (None: all).
    pub group: Option<String>,
    /// What a group is, for the group box (`maker`, `layout`; empty: `group`).
    pub group_name: String,
    /// Marked items shown (on at the start).
    pub show_marked: bool,
    /// What a marked item is, for its switch (`not in game`; empty: `marked`).
    pub marked_name: String,
    /// The selected item (an index into the items).
    selected: Option<usize>,
    shown: Vec<usize>,
    groups: Vec<String>,
}

impl Library {
    /// The items in the order given (sorted by the caller).
    pub fn new(items: Vec<Item>) -> Library {
        let titles = items.iter().map(|i| (i.title.clone(), true)).collect();
        let mut groups: Vec<String> = items
            .iter()
            .filter(|i| !i.group.is_empty())
            .map(|i| i.group.clone())
            .collect();
        groups.sort_by_key(|g| g.to_lowercase());
        groups.dedup();
        let mut l = Library {
            items,
            titles,
            groups,
            show_marked: true,
            ..Library::default()
        };
        l.refilter();
        l
    }

    /// Names what a group is (`maker`, `layout`) in the group box.
    pub fn with_group_name(mut self, name: &str) -> Library {
        self.group_name = name.to_string();
        self
    }

    /// Names what a marked item is (`not in game`) on its switch.
    pub fn with_marked_name(mut self, name: &str) -> Library {
        self.marked_name = name.to_string();
        self
    }

    /// The group box's word for a group.
    pub fn group_word(&self) -> &str {
        if self.group_name.is_empty() {
            "group"
        } else {
            &self.group_name
        }
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }

    /// Every group of the items, sorted.
    pub fn groups(&self) -> &[String] {
        &self.groups
    }

    /// The items the filters let through, as indices, in order.
    pub fn shown(&self) -> &[usize] {
        &self.shown
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    pub fn selected_item(&self) -> Option<&Item> {
        self.selected.and_then(|k| self.items.get(k))
    }

    /// Selects item `k` (None: nothing). Returns whether the selection changed.
    pub fn select(&mut self, k: Option<usize>) -> bool {
        let k = k.filter(|&k| k < self.items.len());
        let changed = k != self.selected;
        self.selected = k;
        changed
    }

    /// Selects the item with `id`.
    pub fn select_id(&mut self, id: &str) -> bool {
        let k = self.items.iter().position(|i| i.id == id);
        self.select(k)
    }

    /// Whether item `k` passes the filters.
    pub fn passes(&self, it: &Item) -> bool {
        if !self.titles.get(&it.title).copied().unwrap_or(true) || (it.marked && !self.show_marked) {
            return false;
        }
        if let Some(g) = &self.group
            && &it.group != g
        {
            return false;
        }
        let s = self.search.trim().to_lowercase();
        s.is_empty()
            || s.split_whitespace().all(|w| {
                it.id.to_lowercase().contains(w)
                    || it.label.to_lowercase().contains(w)
                    || it.group.to_lowercase().contains(w)
                    || it.detail.to_lowercase().contains(w)
            })
    }

    /// Recomputes the shown items after a filter changed.
    pub fn refilter(&mut self) {
        self.shown = (0..self.items.len()).filter(|&k| self.passes(&self.items[k])).collect();
    }

    /// Moves the selection `step` places through the shown items (wrapping); from no selection or a hidden one,
    /// to the first (step > 0) or the last shown. Returns whether it changed.
    pub fn step(&mut self, step: isize) -> bool {
        if self.shown.is_empty() {
            return false;
        }
        let n = self.shown.len() as isize;
        let at = self.selected.and_then(|s| self.shown.iter().position(|&k| k == s));
        let next = match at {
            Some(p) => (p as isize + step).rem_euclid(n),
            None if step >= 0 => 0,
            None => n - 1,
        };
        self.select(Some(self.shown[next as usize]))
    }
}

#[cfg(test)]
mod tests;
