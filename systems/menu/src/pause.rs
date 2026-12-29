//! The race's pause menu as drawn : the paused picture dimmed, a box in the middle
//! with its title and rows in GT2's fonts, the row under the cursor on the title screen's sunset (amber to orange to
//! red) with the "//" marker in black, a value at a row's right ("Classic", "mph", "On"), the drive's line at the
//! bottom left and the keys at the bottom right. Pure drawing from a [`PauseShot`]; the menu's rules are the game's.

use crate::Res;
use crate::draw::page::Page;
use crate::layout::Align;
use crate::list::look::slashes;

/// A row of the pause box.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PauseRow {
    pub label: String,
    /// Shown at the row's right.
    pub value: Option<String>,
}

/// A setting that is shown only, and why it cannot change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fixed {
    pub label: String,
    pub value: String,
    pub why: String,
}

/// What the pause overlay shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PauseShot {
    /// "Paused", "Settings".
    pub title: String,
    pub rows: Vec<PauseRow>,
    pub cursor: usize,
    /// The drive's line at the bottom left ("LAP 2  FREE DRIVE").
    pub status: String,
    /// The keys at the bottom right: (key, what).
    pub hints: Vec<(String, String)>,
    /// A setting this race has and the menu cannot change, under the rows.
    pub fixed: Option<Fixed>,
    /// Why the race paused by itself, in two lines over the box.
    pub notice: Option<[String; 2]>,
}

/// Box and row sizes, design units (1920 x 1080).
mod at {
    pub const W: f32 = 600.0;
    pub const ROW: f32 = 64.0;
    pub const GAP: f32 = 8.0;
    pub const PAD: f32 = 28.0;
    pub const TITLE: f32 = 70.0;
    /// The setting that is shown only: its line and the reason's.
    pub const FIXED: f32 = 84.0;
}

/// The overlay over the paused race (design units; the caller's page is fitted to the window).
pub fn draw(p: &mut Page<'_>, s: &PauseShot) -> Res<()> {
    let d = p.layout().design;
    let black = p.color("gt2-black", [0, 0, 0]);
    let bar = p.color("gt2-bar", [24, 24, 24]);
    let gray = p.color("gt2-gray-dark", [66, 66, 66]);
    // the title screen's sunset: amber #F6A623, orange, red #E1311E
    let amber = p.color("sunset-amber", [246, 166, 35]);
    let orange = p.color("orange", [242, 112, 31]);
    let red = p.color("orange-deep", [225, 49, 30]);
    // the paused picture dimmed
    p.rect([0.0, 0.0, d[0], d[1]], black, None, false, Some(0.45))?;
    let n = s.rows.len() as f32;
    let h = at::TITLE + n * at::ROW + (n - 1.0).max(0.0) * at::GAP + 2.0 * at::PAD;
    let h = h + if s.fixed.is_some() { at::FIXED } else { 0.0 };
    let (x, y) = ((d[0] - at::W) * 0.5, (d[1] - h) * 0.5);
    p.rect([x, y, at::W, h], bar, None, false, Some(0.94))?;
    p.frame([x, y, at::W, h], gray, 2.0);
    if let Some(lines) = &s.notice {
        let w = p.width("sub", &lines[0])?.max(p.width("sub", &lines[1])?) + 2.0 * at::PAD;
        let r = [(d[0] - w) * 0.5, y - 132.0, w, 104.0];
        p.rect(r, bar, None, false, Some(0.94))?;
        p.frame(r, red, 2.0);
        p.text("sub", &lines[0], [d[0] * 0.5, r[1] + 42.0], Align::Center)?;
        p.text("sub", &lines[1], [d[0] * 0.5, r[1] + 82.0], Align::Center)?;
    }
    // the title, a sunset rule under it
    p.text("tile-title", &s.title, [x + at::PAD, y + at::PAD + 34.0], Align::Left)?;
    let rule_y = y + at::PAD + 50.0;
    let half = (at::W - 2.0 * at::PAD) * 0.5;
    p.rect([x + at::PAD, rule_y, half, 4.0], amber, Some(orange), false, None)?;
    p.rect([x + at::PAD + half, rule_y, half, 4.0], orange, Some(red), false, None)?;
    let mut ry = y + at::PAD + at::TITLE;
    for (i, row) in s.rows.iter().enumerate() {
        let r = [x + at::PAD, ry, at::W - 2.0 * at::PAD, at::ROW];
        let on = i == s.cursor;
        if on {
            let w2 = r[2] * 0.5;
            if p.through_tube() {
                // (one box in the menus' colors, which is drawn darker as theirs are)
                p.rect(r, p.color("gt2-amber", [247, 148, 0]), Some(red), false, None)?;
            } else {
                p.rect([r[0], r[1], w2, r[3]], amber, Some(orange), false, None)?;
                p.rect([r[0] + w2, r[1], r[2] - w2, r[3]], orange, Some(red), false, None)?;
            }
            slashes(p, r[0] + 16.0, r[1] + 14.0, r[3] - 28.0, 10.0, black)?;
        } else {
            p.rect(r, gray, None, false, Some(0.55))?;
        }
        let (label_st, value_st) = if on {
            ("mode-on", "badge-big")
        } else {
            ("mode-off", "accent")
        };
        p.text(label_st, &row.label, [r[0] + 64.0, r[1] + 44.0], Align::Left)?;
        if let Some(v) = &row.value {
            p.text(value_st, v, [r[0] + r[2] - 24.0, r[1] + 42.0], Align::Right)?;
        }
        ry += at::ROW + at::GAP;
    }
    if let Some(f) = &s.fixed {
        // (no box of its own: it is not a row to choose)
        let (left, right) = (x + at::PAD + 64.0, x + at::W - at::PAD - 24.0);
        p.text("mode-off", &f.label, [left, ry + 36.0], Align::Left)?;
        p.text("accent", &f.value, [right, ry + 34.0], Align::Right)?;
        p.text("sub", &f.why, [left, ry + 72.0], Align::Left)?;
    }
    // the drive's line and the keys
    if !s.status.is_empty() {
        p.text("accent-small", &s.status, [60.0, d[1] - 48.0], Align::Left)?;
    }
    let mut hx = d[0] - 60.0;
    for (key, what) in s.hints.iter().rev() {
        p.text("hint", what, [hx, d[1] - 48.0], Align::Right)?;
        hx -= p.width("hint", what)? + 12.0;
        p.text("hint-key", key, [hx, d[1] - 48.0], Align::Right)?;
        hx -= p.width("hint-key", key)? + 36.0;
    }
    Ok(())
}
