//! How the pages' lists look: the palette colors, the "//" marker, the two-line row and the scroll bar.

use super::Rows;
use crate::draw::page::Page;
use crate::layout::{Align, Rgb};

type Res<T> = Result<T, String>;

/// A two-line row's baselines below its top.
pub(crate) const ROW_LINE_1: f32 = 40.0;
pub(crate) const ROW_LINE_2: f32 = 78.0;

/// The palette colors the pages draw with. A color the layout does not name takes the value written here.
pub(crate) struct Colors {
    pub amber: Rgb,
    pub deep: Rgb,
    pub red: Rgb,
    pub bar: Rgb,
    pub black: Rgb,
    pub gray: Rgb,
    pub ink: Rgb,
    pub white: Rgb,
}

impl Colors {
    pub fn of(p: &Page<'_>) -> Colors {
        Colors {
            amber: p.color("gt2-amber", [247, 148, 0]),
            deep: p.color("orange-deep", [225, 49, 30]),
            red: p.color("orange-red", [232, 64, 28]),
            bar: p.color("gt2-bar", [24, 24, 24]),
            black: p.color("gt2-black", [0, 0, 0]),
            gray: p.color("gt2-gray-dark", [66, 66, 66]),
            ink: p.color("gt2-gray", [165, 165, 165]),
            white: p.color("gt2-white", [222, 222, 222]),
        }
    }
}

/// The "//" marker: two leaning bars `h` tall and `w` wide from (x, y), 6 units apart, in color `c`.
pub(crate) fn slashes(p: &mut Page<'_>, x: f32, y: f32, h: f32, w: f32, c: Rgb) -> Res<()> {
    let lean = h * 0.28;
    for dx in [0.0, w + 6.0] {
        let x = x + dx;
        p.poly([[x + lean, y], [x + lean + w, y], [x + w, y + h], [x, y + h]], c)?;
    }
    Ok(())
}

/// The text of one two-line row: the name with a word at the first line's right end, then a line of facts with
/// figures at its right end. An empty right end takes no room.
pub(crate) struct RowText<'a> {
    pub name: &'a str,
    pub top_right: &'a str,
    pub sub: &'a str,
    pub bottom_right: &'a str,
}

/// One two-line row in `rect`. `on`: the highlighted row (a frame). `lit`: the focus is on it (filled amber).
/// `mark`: a bar at the left (the current or chosen item).
pub(crate) fn two_line_row(
    p: &mut Page<'_>,
    rect: [f32; 4],
    t: &RowText<'_>,
    on: bool,
    lit: bool,
    mark: bool,
) -> Res<()> {
    let c = Colors::of(p);
    let [x, y, w, h] = rect;
    if lit {
        p.rect(rect, c.amber, Some(c.deep), false, None)?;
    } else if on {
        p.rect(rect, c.bar, None, false, Some(0.95))?;
        p.frame(rect, c.amber, 2.0);
    } else {
        p.rect(rect, c.bar, None, false, Some(0.85))?;
    }
    let (name_st, sub_st, num_st) = if lit {
        ("sub-black", "badge", "badge")
    } else {
        ("sub-ink", "small-label", "accent-small")
    };
    if mark {
        p.rect([x, y, 8.0, h], if lit { c.black } else { c.amber }, None, false, None)?;
    }
    let (y1, y2) = (y + ROW_LINE_1, y + ROW_LINE_2);
    let right = |p: &mut Page<'_>, word: &str, base: f32, gap: f32| -> Res<f32> {
        if word.is_empty() {
            return Ok(0.0);
        }
        p.text(num_st, word, [x + w - 20.0, base], Align::Right)?;
        Ok(p.width(num_st, word)? + gap)
    };
    let rw = right(p, t.top_right, y1, 24.0)?;
    let name = p.fit_car(name_st, t.name, "", w - 48.0 - rw)?;
    p.text(name_st, &name, [x + 24.0, y1], Align::Left)?;
    let fw = right(p, t.bottom_right, y2, 32.0)?;
    let sub = p.fit_keep_tail(sub_st, t.sub, w - 44.0 - fw)?;
    p.text(sub_st, &sub, [x + 24.0, y2], Align::Left)?;
    Ok(())
}

/// A list's scroll bar at `x` from `y0`, `len` long: `vis` of `n` rows show from row `top`. Nothing is drawn
/// when all rows fit.
pub(crate) fn scrollbar(p: &mut Page<'_>, x: f32, y0: f32, len: f32, top: usize, vis: usize, n: usize) -> Res<()> {
    if n <= vis {
        return Ok(());
    }
    let c = Colors::of(p);
    p.rect([x, y0, 6.0, len], c.gray, None, false, None)?;
    let th = (len * vis as f32 / n as f32).max(24.0);
    let ty = y0 + (len - th) * top.min(n - vis) as f32 / (n - vis) as f32;
    p.rect([x, ty, 6.0, th], c.amber, None, false, None)
}

impl Rows {
    /// The scroll bar of these rows at `x`: it ends 20 units above the rows' bottom. `first`: the first row on
    /// screen of `n`.
    pub fn scrollbar(&self, p: &mut Page<'_>, x: f32, first: usize, n: usize) -> Res<()> {
        scrollbar(p, x, self.top, self.bottom - self.top - 20.0, first, self.vis(), n)
    }
}
