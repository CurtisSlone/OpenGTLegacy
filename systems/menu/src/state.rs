//! The menu's state and rules, apart from drawing: the page strip's slide (eased), the selection and how it moves,
//! what is under the pointer, the "Selected" panel, the cursor's visibility and the notes.

use input::{Dir, MenuAction, PointerButton, Source};

use crate::layout::Layout;
use crate::list::{self, inside};

/// A slide: the strip's scroll eased from `from` to `to` over `seconds` from `start`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slide {
    pub from: f32,
    pub to: f32,
    pub start: f64,
    pub seconds: f32,
}

impl Slide {
    /// At rest at `at`.
    pub fn rest(at: f32) -> Slide {
        Slide {
            from: at,
            to: at,
            start: 0.0,
            seconds: 0.0,
        }
    }

    /// The scroll at `now`: ease out (cubic), at `to` once done.
    pub fn at(&self, now: f64) -> f32 {
        if self.seconds <= 0.0 {
            return self.to;
        }
        let t = (((now - self.start) / f64::from(self.seconds)).clamp(0.0, 1.0)) as f32;
        let e = 1.0 - (1.0 - t).powi(3);
        self.from + (self.to - self.from) * e
    }

    /// A new slide to `to` from wherever the strip is at `now` (a slide can be redirected mid-way).
    pub fn retarget(&self, to: f32, now: f64, seconds: f32) -> Slide {
        Slide {
            from: self.at(now),
            to,
            start: now,
            seconds,
        }
    }
}

/// What the pointer is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// Tile `tile` of page `page`.
    Tile { page: usize, tile: usize },
    /// The left column's page list entry, or a page dot.
    PageJump(usize),
    /// A fixed hotspot.
    Hotspot(usize),
    /// The content of page `k`, a view page (Arcade Mode): a click enters it.
    View(usize),
}

/// What is under design point `p` with the strip at `scroll` and mode `mode` shown: the fixed things first (they
/// cover the strip), then a tile of any page of that mode whose visible part holds the point (or a view page's
/// content).
pub fn hit_test(l: &Layout, mode: &str, scroll: f32, p: (f32, f32)) -> Option<Hit> {
    for (i, h) in l.hotspots.iter().enumerate() {
        if inside(h.rect, p) {
            return Some(Hit::Hotspot(i));
        }
    }
    for (j, k) in l.main_pages().into_iter().enumerate() {
        if let Some(pl) = &l.page_list
            && inside([pl.x, pl.y + j as f32 * pl.step, pl.w, pl.h], p)
        {
            return Some(Hit::PageJump(k));
        }
        let d = &l.dots;
        let r = d.radius + 6.0;
        if inside([d.x + j as f32 * d.step - r, d.y - r, 2.0 * r, 2.0 * r], p) {
            return Some(Hit::PageJump(k));
        }
    }
    let v = l.strip.view;
    if !(p.0 >= v[0] && p.0 < v[2] && p.1 >= v[1] && p.1 < v[3]) {
        return None;
    }
    for (k, page) in l.pages.iter().enumerate() {
        if !l.in_mode(k, mode) {
            continue;
        }
        let x0 = l.page_x(k, scroll, 1.0);
        if page.view.is_some() && inside([x0, l.strip.y, l.strip.page_w, v[3] - l.strip.y], p) {
            return Some(Hit::View(k));
        }
        for (i, t) in page.tiles.iter().enumerate() {
            let r = [x0 + t.rect[0], l.strip.y + t.rect[1], t.rect[2], t.rect[3]];
            if inside(r, p) {
                return Some(Hit::Tile { page: k, tile: i });
            }
        }
    }
    None
}

/// The page a click at `p` jumps to: the page list's entry or the dot drawn there, with mode `mode` shown. (The hover
/// of [`hit_test`] also names the first mode's pages over the place of dots that are not drawn; nothing shows it, and
/// it stays so that recorded sessions with a mouse replay exactly.)
fn jump_at(l: &Layout, mode: &str, p: (f32, f32)) -> Option<usize> {
    if let Some(pl) = &l.page_list {
        let rows = l.main_pages().into_iter().enumerate();
        let mut at = rows.filter(|(j, _)| inside([pl.x, pl.y + *j as f32 * pl.step, pl.w, pl.h], p));
        if let Some((_, k)) = at.next() {
            return Some(k);
        }
    }
    let (d, mains) = (&l.dots, l.main_pages_of(mode));
    if mains.len() < 2 {
        return None;
    }
    let r = d.radius + 6.0;
    let dot = |j: usize| [d.x + j as f32 * d.step - r, d.y - r, 2.0 * r, 2.0 * r];
    mains.into_iter().enumerate().find(|(j, _)| inside(dot(*j), p)).map(|(_, k)| k)
}

fn center(r: [f32; 4]) -> (f32, f32) {
    (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5)
}

/// The tile a move from tile `from` goes to in its page, by geometry: of the tiles wholly that way (past the
/// tile's facing edge), the nearest (the gap along the move plus twice the centers' distance across it). None:
/// nothing that way, so Left from a left-most tile is past the page's edge even when a lower tile starts further
/// left (Race's GT League over Endurance).
pub fn neighbor(rects: &[[f32; 4]], from: usize, dir: Dir) -> Option<usize> {
    let f = *rects.get(from)?;
    let (cx, cy) = center(f);
    let mut best: Option<(f32, usize)> = None;
    for (i, r) in rects.iter().enumerate() {
        if i == from {
            continue;
        }
        let (x, y) = center(*r);
        let (gap, across) = match dir {
            Dir::Left => (f[0] - (r[0] + r[2]), (y - cy).abs()),
            Dir::Right => (r[0] - (f[0] + f[2]), (y - cy).abs()),
            Dir::Up => (f[1] - (r[1] + r[3]), (x - cx).abs()),
            Dir::Down => (r[1] - (f[1] + f[3]), (x - cx).abs()),
        };
        if gap < -1.0 {
            continue;
        }
        let score = gap.max(0.0) + 2.0 * across;
        if best.is_none_or(|(s, _)| score < s) {
            best = Some((score, i));
        }
    }
    best.map(|(_, i)| i)
}

/// The tile entered from the side when moving `dir` into a page: the tiles on that page's facing edge, the one
/// nearest `y` (a design y).
pub fn entry_tile(rects: &[[f32; 4]], dir: Dir, y: f32) -> usize {
    let edge = |r: &[f32; 4]| match dir {
        Dir::Right => r[0],
        _ => -(r[0] + r[2]),
    };
    let first = rects.iter().map(edge).fold(f32::INFINITY, f32::min);
    rects
        .iter()
        .enumerate()
        .filter(|(_, r)| edge(r) <= first + 1.0)
        .min_by(|a, b| {
            let da = (center(*a.1).1 - y).abs();
            let db = (center(*b.1).1 - y).abs();
            da.total_cmp(&db)
        })
        .map_or(0, |(i, _)| i)
}

/// A note on screen until `until`.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub text: String,
    pub until: f64,
}

/// The menu's state.
#[derive(Clone)]
pub struct Menu {
    pub page: usize,
    /// The selected tile of each page (kept when leaving a page).
    pub selected: Vec<usize>,
    pub slide: Slide,
    /// The "Selected" panel's name (None: closed).
    pub panel: Option<String>,
    /// The pointer in design units (None: outside the window).
    pub pointer: Option<(f32, f32)>,
    /// The last input came from the mouse: the game's cursor shows.
    pub pointer_active: bool,
    /// What the pointer is over.
    pub hover: Option<Hit>,
    pub notes: Vec<Note>,
    /// Tool screens a tile asked to open, not yet taken by the window ([`Menu::take_screens`]).
    pub screens: Vec<String>,
    /// Wheel lines not yet turned into page changes.
    wheel: f32,
    /// The focus is in the left column (the layout's `focus_column`): its row, else on the page's tiles.
    pub side: Option<usize>,
    /// The last page shown of each mode (a left column item shows it again when the focus comes back to it).
    last: std::collections::BTreeMap<String, usize>,
}

impl std::fmt::Debug for Menu {
    /// The fields in order, as derived; `side` only while the focus is in the left column, so a run that never
    /// goes there dumps no `side` field.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("Menu");
        d.field("page", &self.page)
            .field("selected", &self.selected)
            .field("slide", &self.slide)
            .field("panel", &self.panel)
            .field("pointer", &self.pointer)
            .field("pointer_active", &self.pointer_active)
            .field("hover", &self.hover)
            .field("notes", &self.notes)
            .field("screens", &self.screens)
            .field("wheel", &self.wheel);
        if let Some(s) = self.side {
            d.field("side", &s);
        }
        d.finish()
    }
}

impl Menu {
    pub fn new(l: &Layout) -> Menu {
        Menu {
            page: 0,
            selected: vec![0; l.pages.len()],
            slide: Slide::rest(0.0),
            panel: None,
            pointer: None,
            pointer_active: false,
            hover: None,
            notes: Vec::new(),
            screens: Vec::new(),
            wheel: 0.0,
            side: None,
            last: std::collections::BTreeMap::new(),
        }
    }

    pub fn scroll(&self, now: f64) -> f32 {
        self.slide.at(now)
    }

    /// The strip is moving at `now`.
    pub fn sliding(&self, now: f64) -> bool {
        self.slide.seconds > 0.0
            && now >= self.slide.start
            && now < self.slide.start + f64::from(self.slide.seconds)
            && self.slide.from != self.slide.to
    }

    /// Show `text` for `seconds`.
    pub fn note(&mut self, text: String, now: f64, seconds: f64) {
        self.notes.retain(|n| n.text != text);
        self.notes.push(Note {
            text,
            until: now + seconds,
        });
    }

    /// How many screens wait to be opened ([`Menu::take_screens`]).
    pub fn asked(&self) -> usize {
        self.screens.len()
    }

    /// The tool screens tiles asked to open since the last call.
    pub fn take_screens(&mut self) -> Vec<String> {
        std::mem::take(&mut self.screens)
    }

    /// The notes still up at `now`.
    pub fn notes_at(&self, now: f64) -> impl Iterator<Item = &Note> {
        self.notes.iter().filter(move |n| n.until > now)
    }

    fn rects(l: &Layout, page: usize) -> Vec<[f32; 4]> {
        l.pages[page].tiles.iter().map(|t| t.rect).collect()
    }

    /// Go to page `k` (its remembered tile selected): a slide within a mode, a swap (no slide) to another mode's
    /// page.
    pub fn go_page(&mut self, l: &Layout, k: usize, now: f64) {
        let k = k.min(l.pages.len() - 1);
        let other_mode = l.mode_of(k) != l.mode_of(self.page);
        if other_mode {
            self.page = k;
            self.slide = Slide::rest(l.rest(k));
        } else if k != self.page || self.slide.to != l.rest(k) {
            self.page = k;
            self.slide = self.slide.retarget(l.rest(k), now, l.strip.slide_seconds);
        }
        self.last.insert(l.mode_of(k).to_string(), k);
    }

    /// The page left column row `row` shows: the current page when the row is the current mode's, else the last
    /// page shown in the row's mode, else the row's own page ([`Layout::row_page`]).
    fn row_target(&self, l: &Layout, row: usize) -> Option<usize> {
        let id = &l.hotspots[*l.focus_rows().get(row)?].id;
        if id == l.mode_of(self.page) {
            return Some(self.page);
        }
        self.last.get(id).copied().or_else(|| l.row_page(row))
    }

    /// The focus into view page `k` (Arcade Mode): the game takes the input from here (its screen name).
    fn enter_view(&mut self, l: &Layout, k: usize) {
        if let Some(v) = l.view_of(k) {
            self.side = None;
            self.screens.push(v.to_string());
        }
    }

    /// The focus to the left column at the current mode's row (the game: leaving Arcade Mode's page).
    pub fn to_side(&mut self, l: &Layout) {
        self.side = self.side_entry(l, 0.0);
    }

    /// The main page `step` main pages from the current one's (None: past either end).
    fn main_step(&self, l: &Layout, step: i32) -> Option<usize> {
        let mains = l.main_pages_of(l.mode_of(self.page));
        let at = mains.iter().position(|&k| k == l.main_of(self.page))?;
        let to = at as i32 + step;
        (to >= 0).then(|| mains.get(to as usize).copied()).flatten()
    }

    /// Selects tile `tile` of page `page`: the page it opens, else the "not built" panel. A view page: enters it;
    /// an empty page: nothing.
    fn choose(&mut self, l: &Layout, page: usize, tile: usize, now: f64) {
        if l.view_of(page).is_some() {
            self.enter_view(l, page);
            return;
        }
        let Some(t) = l.pages[page].tiles.get(tile) else {
            return;
        };
        self.selected[page] = tile;
        if let Some(sc) = &t.screen {
            self.screens.push(sc.clone());
            return;
        }
        match t.opens.as_deref().and_then(|n| l.page_index(n)) {
            Some(k) => {
                self.selected[k] = 0;
                self.go_page(l, k, now);
            }
            None => self.panel = Some(t.name.clone()),
        }
    }

    fn open(&mut self, l: &Layout, hit: Hit, now: f64) {
        match hit {
            Hit::Tile { page, tile } => {
                if page != self.page {
                    self.go_page(l, page, now);
                }
                self.choose(l, page, tile, now);
            }
            Hit::PageJump(k) => self.go_page(l, k, now),
            Hit::View(k) => self.enter_view(l, k),
            Hit::Hotspot(i) => {
                let h = &l.hotspots[i];
                if let Some(sc) = &h.screen {
                    self.screens.push(sc.clone());
                    return;
                }
                // the item's page (the last one shown of its mode); a view page is entered as well
                let k = match l.focus_rows().iter().position(|&r| r == i) {
                    Some(row) => self.row_target(l, row),
                    None => l.hotspot_page(h),
                };
                match k {
                    Some(k) => {
                        self.go_page(l, k, now);
                        if l.view_of(k).is_some() {
                            self.enter_view(l, k);
                        }
                    }
                    None => self.panel = Some(h.name.clone()),
                }
            }
        }
    }

    /// The focus column's row to enter at: the current mode's row when the column has it, else the row nearest
    /// design y `y`.
    fn side_entry(&self, l: &Layout, y: f32) -> Option<usize> {
        let rows = l.focus_rows();
        let mode = l.mode_of(self.page);
        if let Some(k) = rows.iter().position(|&h| l.hotspots[h].id == mode) {
            return Some(k);
        }
        rows.iter()
            .enumerate()
            .min_by(|a, b| {
                let da = (center(l.hotspots[*a.1].rect).1 - y).abs();
                let db = (center(l.hotspots[*b.1].rect).1 - y).abs();
                da.total_cmp(&db)
            })
            .map(|(k, _)| k)
    }

    /// Leaves the focus column for the page's tiles: the tile of its left edge nearest the row's height (a page
    /// without tiles keeps the focus in the column).
    fn leave_side(&mut self, l: &Layout, row: usize) {
        let rects = Self::rects(l, self.page);
        if rects.is_empty() {
            return;
        }
        self.side = None;
        if let Some(&h) = l.focus_rows().get(row) {
            let y = center(l.hotspots[h].rect).1 - l.strip.y;
            self.selected[self.page] = entry_tile(&rects, Dir::Right, y);
        }
    }

    /// Focus row `row` moved to: the column's focus there and its page shown.
    fn side_to(&mut self, l: &Layout, row: usize, now: f64) {
        self.side = Some(row);
        if let Some(k) = self.row_target(l, row) {
            self.go_page(l, k, now);
        }
    }

    /// An action while the focus is in the left column: Up and Down move through its rows and show each row's
    /// page; Right, Select and Start enter the page shown (its tiles at the row's height, or a view page such as
    /// Arcade Mode; an empty page keeps the focus here; a row with a screen and no page opens the screen); Back
    /// returns to the tiles; LB / RB and the wheel move pages as usual. True: handled.
    fn apply_side(&mut self, l: &Layout, row: usize, action: MenuAction, now: f64) -> bool {
        let n = l.focus_rows().len();
        match action {
            MenuAction::Move(Dir::Up) => self.side_to(l, row.saturating_sub(1), now),
            MenuAction::Move(Dir::Down) => self.side_to(l, (row + 1).min(n.saturating_sub(1)), now),
            MenuAction::Move(Dir::Left) => {}
            MenuAction::Back => self.leave_side(l, row),
            MenuAction::Move(Dir::Right) | MenuAction::Select | MenuAction::Start => {
                let h = l.focus_rows().get(row).map(|&h| &l.hotspots[h]);
                match (h.and_then(|h| h.screen.clone()), self.row_target(l, row)) {
                    (Some(sc), None) => {
                        if action != MenuAction::Move(Dir::Right) {
                            self.screens.push(sc);
                        }
                    }
                    (_, Some(k)) => {
                        self.go_page(l, k, now);
                        if l.view_of(k).is_some() {
                            self.enter_view(l, k);
                        } else {
                            self.leave_side(l, row);
                        }
                    }
                    (None, None) => {}
                }
            }
            _ => return false,
        }
        true
    }

    /// One action from `source` at `now`. Pointer positions come already in design units.
    pub fn apply(&mut self, l: &Layout, action: MenuAction, source: Source, now: f64) {
        match action {
            MenuAction::PointerMove { x, y } => {
                self.pointer = Some((x, y));
                self.pointer_active = true;
                self.hover = hit_test(l, l.mode_of(self.page), self.scroll(now), (x, y));
                if self.panel.is_none()
                    && let Some(Hit::Tile { page, tile }) = self.hover
                    && page == self.page
                {
                    self.selected[page] = tile;
                    self.side = None;
                }
                return;
            }
            MenuAction::PointerLeft => {
                self.pointer = None;
                self.hover = None;
                return;
            }
            _ => {}
        }
        // the cursor shows after mouse input and hides after a key or the controller
        self.pointer_active = source.is_pointer();
        if self.panel.is_some() {
            match action {
                MenuAction::Back | MenuAction::Select | MenuAction::PointerPress(_) | MenuAction::Start => {
                    self.panel = None
                }
                _ => {}
            }
            return;
        }
        if action == MenuAction::PointerPress(PointerButton::Primary) {
            self.side = None;
        }
        if let Some(row) = self.side
            && self.apply_side(l, row, action, now)
        {
            return;
        }
        match action {
            MenuAction::Move(d) => {
                let rects = Self::rects(l, self.page);
                let cur = self.selected[self.page].min(rects.len().saturating_sub(1));
                let y = rects.get(cur).map_or(0.0, |r| center(*r).1);
                if let Some(n) = neighbor(&rects, cur, d) {
                    self.selected[self.page] = n;
                } else if d == Dir::Left {
                    // past any page's left edge: the left column (the current mode's row), when the layout has one
                    self.side = self.side_entry(l, y + l.strip.y);
                } else if d == Dir::Right && l.parent(self.page).is_none() && l.view_of(self.page).is_none() {
                    // past a main page's right edge: the mode's next main page
                    if let Some(k) = self.main_step(l, 1) {
                        self.selected[k] = entry_tile(&Self::rects(l, k), d, y);
                        self.go_page(l, k, now);
                    }
                } else if d == Dir::Right && l.view_of(self.page).is_some() {
                    self.enter_view(l, self.page);
                }
            }
            MenuAction::PagePrev => {
                if let Some(k) = self.main_step(l, -1) {
                    self.go_page(l, k, now);
                }
            }
            MenuAction::PageNext => {
                if let Some(k) = self.main_step(l, 1) {
                    self.go_page(l, k, now);
                }
            }
            MenuAction::Select => {
                let t = self.selected[self.page];
                self.choose(l, self.page, t, now);
            }
            MenuAction::Back | MenuAction::PointerPress(PointerButton::Secondary) => {
                // a sub-page: its parent; a main page: the left column at its mode's row (the right click as
                // before: a sub-page's parent only)
                if let Some(p) = l.parent(self.page) {
                    self.go_page(l, p, now);
                } else if action == MenuAction::Back {
                    self.to_side(l);
                }
            }
            MenuAction::PointerPress(PointerButton::Primary) => {
                if let Some(p) = self.pointer {
                    let mode = l.mode_of(self.page);
                    let hit = match hit_test(l, mode, self.scroll(now), p) {
                        Some(Hit::PageJump(_)) => jump_at(l, mode, p).map(Hit::PageJump),
                        h => h,
                    };
                    if let Some(h) = hit {
                        self.open(l, h, now);
                    }
                }
            }
            MenuAction::PointerWheel(lines) => {
                self.wheel += lines;
                while self.wheel <= -1.0 {
                    self.wheel += 1.0;
                    if let Some(k) = self.main_step(l, 1) {
                        self.go_page(l, k, now);
                    }
                }
                while self.wheel >= 1.0 {
                    self.wheel -= 1.0;
                    if let Some(k) = self.main_step(l, -1) {
                        self.go_page(l, k, now);
                    }
                }
            }
            MenuAction::Start
            | MenuAction::PointerMove { .. }
            | MenuAction::PointerLeft
            | MenuAction::PointerRelease
            | MenuAction::ButtonX
            | MenuAction::ButtonY => {}
        }
    }

    /// The cursor's state: None hidden, Some(true) over something clickable.
    pub fn cursor(&self) -> Option<((f32, f32), bool)> {
        list::cursor(self.pointer_active, self.pointer, self.panel.is_none() && self.hover.is_some())
    }
}

#[cfg(test)]
mod tests;
