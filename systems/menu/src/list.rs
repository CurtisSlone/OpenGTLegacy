//! The list the menu's pages share: where its rows are, which rows show, the row under the pointer and the
//! pointer's cursor. The drawing (colors, rows, the scroll bar) is in [`look`].
//!
//! A page keeps its own `top` (the first row on screen) and `sel` (the highlighted row) and passes them in.
//! Places are in design units (1920 x 1080).

pub(crate) mod look;

/// The places the pages share, design units.
pub(crate) mod at {
    /// The content's left edge.
    pub const X: f32 = 440.0;
    /// The page title's baseline.
    pub const TITLE_Y: f32 = 200.0;
    /// The lists' bottom.
    pub const BOTTOM: f32 = 980.0;
    /// The hint bar's right end.
    pub const HINTS_RIGHT: f32 = 1880.0;
    /// A two-line row: its width beside a car panel, its height and the step to the next row.
    pub const ROW_W: f32 = 680.0;
    pub const ROW_H: f32 = 96.0;
    pub const ROW_STEP: f32 = 104.0;
    /// The car panel's left edge, width and height (its render target has this size).
    pub const PANEL_X: f32 = 1150.0;
    pub const PANEL_W: f32 = 730.0;
    pub const PANEL_H: f32 = 440.0;

    /// The car panel with its top at `y`.
    pub const fn panel(y: f32) -> [f32; 4] {
        [PANEL_X, y, PANEL_W, PANEL_H]
    }
}

/// Design point `p` is in rectangle `r` (x, y, width, height). The right and bottom edges are outside.
pub(crate) fn inside(r: [f32; 4], p: (f32, f32)) -> bool {
    p.0 >= r[0] && p.0 < r[0] + r[2] && p.1 >= r[1] && p.1 < r[1] + r[3]
}

/// The first row on screen that shows row `sel`, starting from `top`, with `vis` rows on screen. The result is
/// not held to the list's end: see [`keep`].
pub(crate) fn follow(top: usize, sel: usize, vis: usize) -> usize {
    if sel < top {
        sel
    } else if sel >= top + vis {
        sel + 1 - vis
    } else {
        top
    }
}

/// [`follow`] over a list of `n` rows: the last screenful is the furthest the list scrolls.
pub(crate) fn keep(top: usize, sel: usize, n: usize, vis: usize) -> usize {
    follow(top, sel, vis).min(n.saturating_sub(vis))
}

/// The first row on screen after the wheel turned `up` rows (negative: down), from `top`, over `n` rows with
/// `vis` on screen.
pub(crate) fn wheel(top: usize, up: i32, n: usize, vis: usize) -> usize {
    let max = n.saturating_sub(vis) as i32;
    (top as i32 - up).clamp(0, max) as usize
}

/// The cursor a page hands to the frame: `pointer` (a design point) and whether it is over something that can
/// be clicked (`over`). None when the pointer is not `shown`.
pub(crate) fn cursor(shown: bool, pointer: Option<(f32, f32)>, over: bool) -> Option<((f32, f32), bool)> {
    if !shown {
        return None;
    }
    pointer.map(|p| (p, over))
}

/// "1 car", "2 cars".
pub(crate) fn cars_word(n: usize) -> String {
    if n == 1 { "1 car".into() } else { format!("{n} cars") }
}

/// Where a list's rows are: rows `h` tall and `w` wide from `x`, the first at `top`, one every `step`, none
/// past `bottom`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rows {
    pub x: f32,
    pub top: f32,
    pub bottom: f32,
    pub w: f32,
    pub h: f32,
    pub step: f32,
}

impl Rows {
    /// The rows on screen at once.
    pub fn vis(&self) -> usize {
        ((self.bottom - self.top) / self.step).floor() as usize
    }

    /// The rows on screen of a list of `n` rows scrolled to `first`: (row index, rectangle).
    pub fn rects(&self, first: usize, n: usize) -> Vec<(usize, [f32; 4])> {
        (first..n.min(first + self.vis()))
            .map(|i| (i, [self.x, self.top + (i - first) as f32 * self.step, self.w, self.h]))
            .collect()
    }
}

#[cfg(test)]
mod tests;
