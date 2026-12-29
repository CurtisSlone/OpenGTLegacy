//! Text on a Ui2d sprite font: measuring and placing glyphs, as GT2's font code does it:
//! proportional with pair kerning, tabular digits in the font's digit cell, and the clock layout (a fixed
//! cell per character, the separators and the character before one narrower). Title-neutral: a font without a digit
//! cell lays out tabular and clock text proportionally.

use ovol::models::records::ui2d::{Font, GlyphImage};
use serde::Deserialize;

/// How a string is laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextLayout {
    /// Kerned advances plus `spacing`.
    Proportional { spacing: i32 },
    /// Digits centered in the digit cell (drawn at `x + nudge - cell / 2` with the cell offset, advancing `cell +
    /// spacing + extra`), other characters proportional.
    Tabular { spacing: i32, nudge: i32, extra: i32 },
    /// A fixed `cell` per character, `narrow` for ':' and '.' and the character before one; '.' drawn at `+dot`;
    /// a space advances a cell and draws nothing.
    Clock { cell: i32, narrow: i32, dot: i32 },
}

/// Where the x of a string is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

/// A glyph image placed: its top left, in layout units.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placed {
    pub x: i32,
    pub y: i32,
    pub image: GlyphImage,
}

fn bytes(s: &str) -> Vec<u32> {
    s.chars().map(|c| c as u32).collect()
}

/// The string's width.
pub fn measure(f: &Font, s: &str, layout: TextLayout) -> i32 {
    let s = bytes(s);
    let next = |i: usize| s.get(i + 1).copied().unwrap_or(0);
    match layout {
        TextLayout::Proportional { spacing } => {
            let mut t = 0;
            for (i, &c) in s.iter().enumerate() {
                t += f.advance(c, next(i)) + spacing;
            }
            t - spacing
        }
        TextLayout::Tabular { spacing, extra, .. } => {
            let cell = f.digit_cell.map(i32::from);
            let mut t = 0;
            for (i, &c) in s.iter().enumerate() {
                match cell {
                    Some(d) if (0x30..=0x39).contains(&c) => t += spacing + d + extra,
                    _ => t += f.advance(c, next(i)) + spacing,
                }
            }
            t - spacing
        }
        TextLayout::Clock { cell, narrow, .. } => {
            let mut t = 0;
            let mut prev = false;
            for i in 0..s.len() {
                let n = next(i);
                let old = prev;
                prev = n == 0x3A || n == 0x2E;
                t += cell;
                if old || prev {
                    t = t - cell + narrow;
                }
            }
            t
        }
    }
}

/// The string's glyph images, the string's x aligned by `align`, `y` its baseline.
pub fn layout(f: &Font, s: &str, layout: TextLayout, align: Align, (x, y): (i32, i32)) -> Vec<Placed> {
    let x = match align {
        Align::Left => x,
        Align::Center => x - (measure(f, s, layout) >> 1),
        Align::Right => x - measure(f, s, layout),
    };
    let s = bytes(s);
    let next = |i: usize| s.get(i + 1).copied().unwrap_or(0);
    let mut out = Vec::new();
    let mut put = |c: u32, px: i32, cell: bool| {
        if let Some(g) = f.glyph(c) {
            let px = px + if cell { g.cell_offset.unwrap_or(0) } else { 0 };
            out.extend(g.images.iter().map(|im| Placed {
                x: px + im.x,
                y: y + im.y,
                image: *im,
            }));
        }
    };
    let digit = f.digit_cell.map(i32::from);
    match (layout, digit) {
        (TextLayout::Tabular { spacing, nudge, extra }, Some(d)) => {
            let mut px = x;
            for (i, &c) in s.iter().enumerate() {
                if (0x30..=0x39).contains(&c) {
                    put(c, px + nudge - (d >> 1), true);
                    px += spacing + d + extra;
                } else {
                    put(c, px, false);
                    px += f.advance(c, next(i)) + spacing;
                }
            }
        }
        (TextLayout::Clock { cell, narrow, dot }, _) => {
            let mut px = x - (digit.unwrap_or(0) >> 1);
            let mut sep = false;
            for (i, &c) in s.iter().enumerate() {
                if c == 0x20 {
                    px += cell;
                    continue;
                }
                put(c, if c == 0x2E { px + dot } else { px }, true);
                let was = sep;
                sep = next(i) == 0x3A || next(i) == 0x2E;
                px += cell;
                if was || sep {
                    px = px - cell + narrow;
                }
            }
        }
        (TextLayout::Proportional { spacing }, _) | (TextLayout::Tabular { spacing, .. }, None) => {
            let mut px = x;
            for (i, &c) in s.iter().enumerate() {
                put(c, px, false);
                px += f.advance(c, next(i)) + spacing;
            }
        }
    }
    out
}

/// Each character's pen x (font texels) laid out with the font's own advances and kerning and nothing added (no
/// tracking), and the pen after the last character. `space`: the word space's advance instead of the font's own
/// (None: the font's).
pub fn pens(f: &Font, s: &str, space: Option<i32>) -> (Vec<(u32, i32)>, i32) {
    let s = bytes(s);
    let mut px = 0;
    let mut out = Vec::with_capacity(s.len());
    for (i, &c) in s.iter().enumerate() {
        out.push((c, px));
        px += match space {
            Some(w) if c == 0x20 => w,
            _ => f.advance(c, s.get(i + 1).copied().unwrap_or(0)),
        };
    }
    (out, px)
}

/// A race time as GT2 prints it (`80068644`): `m:ss.xxx` under an hour (the minutes' tens only when not zero),
/// `h:mm:ss.t` under 100 hours, else `--:--:---`.
pub fn race_time(ms: Option<u32>) -> String {
    let Some(ms) = ms.filter(|&m| m < 360_000_000) else {
        return "--:--:---".into();
    };
    if ms < 3_600_000 {
        let (m, s, k) = (ms / 60_000, ms / 1000 % 60, ms % 1000);
        format!("{m}:{s:02}.{k:03}")
    } else {
        let (h, m, s, t) = (ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms / 100 % 10);
        format!("{h}:{m:02}:{s:02}.{t}")
    }
}

#[cfg(test)]
mod tests;
