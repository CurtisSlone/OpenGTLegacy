//! Split screen's picture: where each player's view lies in the window, and what is
//! drawn over the views: each player's HUD and messages, the lines between the views, and with three players the
//! course map with the standings in the fourth quarter.

use engine_render::{Quad2d, Renderer};
use menu::draw::page::Page;
use menu::draw::{Assets, View};
use menu::layout::Align;

use crate::front::Res;
use crate::snapshot::{HudShot, RaceShot};

/// A rectangle of the window, pixels: x, y, width, height.
pub type Rect = [f32; 4];

/// The `n` players' views in a window of `w` x `h` pixels: one the whole of it, two its top and bottom halves (as
/// GT2's), three and four its quarters.
pub fn rects(n: usize, w: f32, h: f32) -> Vec<Rect> {
    let (hw, hh) = ((w * 0.5).floor().max(1.0), (h * 0.5).floor().max(1.0));
    match n {
        0 | 1 => vec![[0.0, 0.0, w, h]],
        2 => vec![[0.0, 0.0, w, hh], [0.0, hh, w, h - hh]],
        _ => (0..n.min(4)).map(|k| quarter(k, (w, h), (hw, hh))).collect(),
    }
}

fn quarter(k: usize, (w, h): (f32, f32), (hw, hh): (f32, f32)) -> Rect {
    let (x, y) = ((k % 2) as f32, (k / 2) as f32);
    [x * hw, y * hh, if k.is_multiple_of(2) { hw } else { w - hw }, if k / 2 == 0 { hh } else { h - hh }]
}

/// The quarter three players leave free.
pub fn spare(n: usize, w: f32, h: f32) -> Option<Rect> {
    (n == 3).then(|| quarter(3, (w, h), ((w * 0.5).floor(), (h * 0.5).floor())))
}

/// `rect` in the menu's design units.
fn design(view: &View, [x, y, w, h]: Rect) -> Rect {
    let (a, b) = (view.to_design(x, y), view.to_design(x + w, y + h));
    [a.0, a.1, b.0 - a.0, b.1 - a.1]
}

/// What is said to a player in his view: the race's message and what to press, at the same places of the view as the
/// single picture has them, and whose view it is, at the top.
pub fn words(
    r: &mut dyn Renderer,
    a: &mut Assets,
    l: &menu::Layout,
    view: &View,
    (p, hud, rect): (usize, &HudShot, Rect),
) -> Res<Vec<Quad2d>> {
    let d = design(view, rect);
    let c = d[0] + d[2] * 0.5;
    let mut page = Page::new(r, a, l, view);
    let black = page.color("gt2-black", [0, 0, 0]);
    let name = format!("Player {}", p + 1);
    let w = page.width("small-label", &name)? + 28.0;
    page.rect([c - w * 0.5, d[1] + 10.0, w, 30.0], black, None, false, Some(0.5))?;
    let y = page.mid_line("small-label", d[1] + 10.0, 30.0)?;
    page.text("small-label", &name, [c, y], Align::Center)?;
    let words = [(hud.message.filter(|_| hud.shown), 0.6), (hud.prompt, 0.78)];
    for (word, at) in words {
        let Some(word) = word.filter(|_| !hud.paused) else { continue };
        let (w, y) = (page.width("sub", word)? + 40.0, d[1] + d[3] * at);
        page.rect([c - w * 0.5, y, w, 48.0], black, None, false, Some(0.6))?;
        let line = page.mid_line("sub", y, 48.0)?;
        page.text("sub", word, [c, line], Align::Center)?;
    }
    Ok(page.finish_overlay())
}

/// The lines between the views.
pub fn lines(r: &mut dyn Renderer, a: &mut Assets, l: &menu::Layout, view: &View, n: usize) -> Res<Vec<Quad2d>> {
    let (w, h) = (view.size[0], view.size[1]);
    let d = design(view, [0.0, 0.0, w, h]);
    let mut page = Page::new(r, a, l, view);
    let black = page.color("gt2-black", [0, 0, 0]);
    let mid = design(view, [(w * 0.5).floor(), (h * 0.5).floor(), 0.0, 0.0]);
    page.rect([d[0], mid[1] - 2.0, d[2], 4.0], black, None, false, None)?;
    if n > 2 {
        page.rect([mid[0] - 2.0, d[1], 4.0, d[3]], black, None, false, None)?;
    }
    Ok(page.finish_overlay())
}

/// The map's layout on its own: the HUD's, as large as the quarter allows, every player's car in the viewer's color.
pub fn map_layout(hud: &hud::Layout) -> Option<hud::Layout> {
    let map = hud.map.as_ref()?;
    let side = map.center[0].max(map.center[1]).max(1) as u32 * 2;
    Some(hud::Layout {
        units: [side, side],
        lap_block: None,
        record: None,
        tacho: None,
        pedals: None,
        boost: None,
        tires: None,
        map: Some(hud::MapLayout { origin: [0, 0], ..map.clone() }),
        safe: 0.0,
        ..hud.clone()
    })
}

/// The fourth quarter with three players: the ground (under the map) and the standings' rows (right of it).
pub fn board(
    r: &mut dyn Renderer,
    a: &mut Assets,
    l: &menu::Layout,
    view: &View,
    race: &RaceShot,
    rect: Rect,
) -> Res<Vec<Quad2d>> {
    let d = design(view, rect);
    let mut page = Page::new(r, a, l, view);
    let dark = page.color("gt2-black", [0, 0, 0]);
    page.rect(d, dark, None, false, None)?;
    let (x, mut y) = (d[0] + d[2] * 0.56, d[1] + 56.0);
    page.text("small-label", "Standings", [x, y], Align::Left)?;
    let (step, style) = board_rows(d[3], race.standings.len());
    for row in &race.standings {
        y += step;
        let row = page.fit(style, row, d[0] + d[2] - 24.0 - x)?;
        page.text(style, &row, [x, y], Align::Left)?;
    }
    Ok(page.finish_overlay())
}

/// How far apart the standings' `n` rows are in a quarter `high` units high, and their letters: closer and smaller where they
/// would not fit.
fn board_rows(high: f32, n: usize) -> (f32, &'static str) {
    let step = ((high - 56.0 - 16.0) / n.max(1) as f32).min(48.0);
    (step, if step < 40.0 { "small-label" } else { "sub" })
}

/// The map's part of `rect` (its left half).
pub fn map_rect([x, y, w, h]: Rect) -> Rect {
    let side = (w * 0.52).min(h);
    [x + (w * 0.54 - side) * 0.5, y + (h - side) * 0.5, side, side]
}

#[cfg(test)]
mod tests;
