//! The title screen: black, the logo at the top, a list of red rows with "//" marks
//! between an up and a down arrow. [`TitleList`] is the list's state and rules; [`frame`] draws it. The game says which
//! rows can be chosen and does what they ask for.
//!
//! The places are the mock-up's, in design units (1920 x 1080), moved sideways so that the logo and the arrows are on
//! the screen's middle. The words are in a font of their own (Ubuntu Light, which the tools' panels already carry), so
//! the screen is the same with nothing installed. The logo is the game's own picture, `title-logo.png` in the art
//! folder; with no such file its name is written instead.

use engine_render::{Quad2d, Renderer};
use glyph_trace::raster::{self, Poly};
use input::{Dir, MenuAction, PointerButton};

use crate::draw::page::Page;
use crate::draw::{Assets, View};
use crate::layout::{Layout, Rgb};
use crate::{Res, log};

/// The logo's file in the art folder.
pub const LOGO: &str = "title-logo.png";

/// What the title screen offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    /// The career played last.
    Start,
    New,
    Load,
    Library,
    Options,
    Exit,
}

impl Row {
    pub const ALL: [Row; 6] = [Row::Start, Row::New, Row::Load, Row::Library, Row::Options, Row::Exit];

    pub fn name(self) -> &'static str {
        match self {
            Row::Start => "Start Game",
            Row::New => "New Game",
            Row::Load => "Load Game",
            Row::Library => "Library",
            Row::Options => "Options",
            Row::Exit => "Exit",
        }
    }
}

const N: usize = Row::ALL.len();
/// The rows between the arrows.
const SHOWN: usize = 4;

/// The list: which rows can be chosen, the one highlighted, and the first one shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TitleList {
    open: [bool; N],
    at: usize,
    top: usize,
}

/// What is under the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hit {
    Row(usize),
    Up,
    Down,
}

impl TitleList {
    /// The list with the rows `open` says can be chosen, the first of them highlighted.
    pub fn new(open: impl Fn(Row) -> bool) -> TitleList {
        let open = Row::ALL.map(open);
        let at = open.iter().position(|o| *o).unwrap_or(0);
        let mut l = TitleList { open, at, top: 0 };
        l.follow();
        l
    }

    /// The list with the open rows `now` has (None: as it is), the highlight where it was when that row can still be
    /// chosen.
    pub fn reopened(self, now: Option<TitleList>) -> TitleList {
        match now {
            Some(n) if n.open[self.at] => TitleList { open: n.open, ..self },
            Some(n) => n,
            None => self,
        }
    }

    pub fn row(&self) -> Row {
        Row::ALL[self.at.min(N - 1)]
    }

    /// The highlighted row kept between the arrows.
    fn follow(&mut self) {
        self.top = crate::list::keep(self.top, self.at, N, SHOWN);
    }

    /// The highlight to the next row that can be chosen; with none further on, the list still scrolls to its end.
    fn step(&mut self, down: bool) {
        let to = if down {
            (self.at + 1..N).find(|&i| self.open[i])
        } else {
            (0..self.at).rev().find(|&i| self.open[i])
        };
        match to {
            Some(i) => {
                self.at = i;
                self.follow();
                // (a row that cannot be chosen is shown too when nothing past it can)
                if !self.open[..i].contains(&true) {
                    self.top = self.top.min((i + 1).saturating_sub(SHOWN));
                }
            }
            None if !down => self.top = self.top.min((self.at + 1).saturating_sub(SHOWN)),
            None => {}
        }
    }

    fn hit(&self, (x, y): (f32, f32)) -> Option<Hit> {
        if (MARK_X - 12.0..MARK_X + 380.0).contains(&x) && y >= ROW_Y - 15.0 {
            let k = ((y - ROW_Y + 15.0) / PITCH) as usize;
            if k < SHOWN {
                return Some(Hit::Row(self.top + k));
            }
        }
        let near = (x - MIDDLE).abs() < ARROW[0];
        if near && self.top > 0 && (UP_Y - 12.0..UP_Y + ARROW[1]).contains(&y) {
            return Some(Hit::Up);
        }
        let below = near && self.top + SHOWN < N && (DOWN_Y..DOWN_Y + ARROW[1] + 12.0).contains(&y);
        below.then_some(Hit::Down)
    }

    /// Whether the pointer at `p` is over something a click does.
    fn over(&self, p: (f32, f32)) -> bool {
        match self.hit(p) {
            Some(Hit::Row(i)) => self.open[i],
            h => h.is_some(),
        }
    }

    /// One action, the pointer at `pointer`: the row chosen, if it chose one.
    pub fn apply(&mut self, a: MenuAction, pointer: Option<(f32, f32)>) -> Option<Row> {
        match a {
            MenuAction::Move(Dir::Up) => self.step(false),
            MenuAction::Move(Dir::Down) => self.step(true),
            MenuAction::PointerWheel(by) if by != 0.0 => self.step(by < 0.0),
            MenuAction::Select | MenuAction::Start => return self.open[self.at].then(|| self.row()),
            MenuAction::PointerMove { x, y } => {
                if let Some(Hit::Row(i)) = self.hit((x, y))
                    && self.open[i]
                {
                    self.at = i;
                }
            }
            MenuAction::PointerPress(PointerButton::Primary) => match pointer.and_then(|p| self.hit(p)) {
                Some(Hit::Row(i)) if self.open[i] => {
                    self.at = i;
                    return Some(self.row());
                }
                Some(Hit::Up) => self.step(false),
                Some(Hit::Down) => self.step(true),
                _ => {}
            },
            _ => {}
        }
        None
    }
}

/// The screen's middle: the logo's and the arrows'.
const MIDDLE: f32 = 960.0;
/// The logo's box: the mock-up's width, the picture's own proportions, its drawing centered where the mock-up's is.
const LOGO_W: f32 = 1362.0;
const LOGO_MID: f32 = 324.0;
/// How far in from its box's edges the logo fades into the black, of the picture's pixels (its drawing starts at 80).
const FADE: f32 = 64.0;
/// The first row's top, from one row to the next, a mark's height.
const ROW_Y: f32 = 612.0;
const PITCH: f32 = 90.0;
const MARK_H: f32 = 60.5;
const MARK_X: f32 = 742.0;
const TEXT_X: f32 = 840.0;
/// The words' size and their baseline from the row's top.
const TEXT: f32 = 48.0;
const BASELINE: f32 = 47.0;
/// An arrow's width and height, the up arrow's point, the down arrow's flat side (as far below the fourth row as the up
/// arrow is above the first).
const ARROW: [f32; 2] = [55.5, 48.0];
const UP_Y: f32 = 537.5;
const DOWN_Y: f32 = ROW_Y + 3.0 * PITCH + MARK_H + 26.5;

const RED: Rgb = [242, 54, 17];
const EDGE: Rgb = [255, 226, 218];
/// How bright the highlighted row, the others, and those that cannot be chosen are.
const BRIGHT: f32 = 1.0;
const DIM: f32 = 0.6;
const CLOSED: f32 = 0.28;

fn dimmed(c: Rgb, by: f32) -> Rgb {
    c.map(|v| (f32::from(v) * by).round() as u8)
}

/// The title screen's picture, as quads in target pixels.
/// The size of the line at the screen's foot.
const SAID: f32 = 30.0;

pub fn frame(
    r: &mut dyn Renderer,
    a: &mut Assets,
    l: &Layout,
    list: &TitleList,
    pointer: Option<(f32, f32)>,
    said: Option<&str>,
    view: &View,
) -> Res<Vec<Quad2d>> {
    let logo = a.title_logo();
    let mut p = Page::new(r, a, l, view);
    p.rect([0.0, 0.0, l.design[0], l.design[1]], [0, 0, 0], None, false, None)?;
    match &logo {
        Some(img) => {
            let h = LOGO_W * img.height as f32 / img.width.max(1) as f32;
            p.sharp("title logo", [MIDDLE - LOGO_W * 0.5, LOGO_MID - h * 0.5, LOGO_W, h], |w, h| faded(img, w, h))?;
        }
        None => {
            let name = "GRAND TOUR LEGACY";
            let w = words_width(name, 112.0)?;
            words(&mut p, name, 112.0, [MIDDLE - w * 0.5, LOGO_MID + 40.0], EDGE)?;
        }
    }
    let half = ARROW[0] * 0.5;
    if list.top > 0 {
        let pts = [[MIDDLE, UP_Y], [MIDDLE + half, UP_Y + ARROW[1]], [MIDDLE - half, UP_Y + ARROW[1]]];
        shape(&mut p, &pts, BRIGHT)?;
    }
    if list.top + SHOWN < N {
        let pts = [[MIDDLE - half, DOWN_Y], [MIDDLE + half, DOWN_Y], [MIDDLE, DOWN_Y + ARROW[1]]];
        shape(&mut p, &pts, BRIGHT)?;
    }
    for (k, i) in (list.top..N).take(SHOWN).enumerate() {
        let y = ROW_Y + PITCH * k as f32;
        let light = match (list.open[i], i == list.at) {
            (false, _) => CLOSED,
            (true, true) => BRIGHT,
            (true, false) => DIM,
        };
        for x in [MARK_X, MARK_X + 25.0] {
            shape(&mut p, &[[x + 21.5, y], [x + 39.0, y], [x + 17.5, y + MARK_H], [x, y + MARK_H]], light)?;
        }
        words(&mut p, Row::ALL[i].name(), TEXT, [TEXT_X, y + BASELINE], dimmed(RED, light))?;
    }
    if let Some(s) = said {
        let w = words_width(s, SAID)?;
        words(&mut p, s, SAID, [MIDDLE - w * 0.5, l.design[1] - 28.0], EDGE)?;
    }
    Ok(p.finish(pointer.map(|at| (at, list.over(at)))))
}

/// A red shape with the mock-up's thin light edge, at `light`.
fn shape(p: &mut Page, pts: &[[f32; 2]], light: f32) -> Res<()> {
    let ([mut x0, mut y0], [mut x1, mut y1]) = ([f32::MAX; 2], [f32::MIN; 2]);
    for q in pts {
        (x0, y0, x1, y1) = (x0.min(q[0]), y0.min(q[1]), x1.max(q[0]), y1.max(q[1]));
    }
    let b = [x0 - 2.0, y0 - 2.0, x1 - x0 + 4.0, y1 - y0 + 4.0];
    let rel: Vec<[f32; 2]> = pts.iter().map(|q| [q[0] - b[0], q[1] - b[1]]).collect();
    let (ink, edge) = (dimmed(RED, light), dimmed(EDGE, light));
    p.sharp(&format!("title shape {rel:?} {ink:?}"), b, |w, h| {
        let (sx, sy) = (f64::from(w) / f64::from(b[2]), f64::from(h) / f64::from(b[3]));
        let whole: Poly = rel.iter().map(|q| (f64::from(q[0]) * sx, f64::from(q[1]) * sy)).collect();
        let inner = inset(&whole, sx.max(1.0));
        let (all, red) = (
            raster::coverage(&[whole], w as usize, h as usize),
            raster::coverage(&[inner], w as usize, h as usize),
        );
        let mut px = Vec::with_capacity(all.len() * 4);
        for (a, r) in all.iter().zip(&red) {
            let t = if *a > 0.0 { (r / a).min(1.0) } else { 0.0 };
            for k in 0..3 {
                px.push((f32::from(ink[k]) * t + f32::from(edge[k]) * (1.0 - t)).round() as u8);
            }
            px.push((a * 255.0).round() as u8);
        }
        px
    })
}

/// The convex polygon `p` (clockwise on the screen) with every side moved in by `by`.
fn inset(p: &Poly, by: f64) -> Poly {
    let n = p.len();
    // each side as a point and its direction
    let side = |i: usize| {
        let (a, b) = (p[i % n], p[(i + 1) % n]);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = dx.hypot(dy).max(1e-9);
        let (dx, dy) = (dx / len, dy / len);
        ((a.0 - dy * by, a.1 + dx * by), (dx, dy))
    };
    (0..n)
        .map(|i| {
            let ((a, d), (b, e)) = (side(i + n - 1), side(i));
            let cross = d.0 * e.1 - d.1 * e.0;
            if cross.abs() < 1e-9 {
                return b;
            }
            let t = ((b.0 - a.0) * e.1 - (b.1 - a.1) * e.0) / cross;
            (a.0 + d.0 * t, a.1 + d.1 * t)
        })
        .collect()
}

/// `img` made `w` x `h` (each pixel the mean of what it covers), see-through toward its edges.
fn faded(img: &engine_render::Image, w: u32, h: u32) -> Vec<u8> {
    let (iw, ih) = (img.width as usize, img.height as usize);
    // what each new pixel covers of the old ones: first, last, and how much of each
    let spans = |n: u32, of: usize| -> Vec<Vec<(usize, f32)>> {
        let s = of as f32 / n as f32;
        (0..n)
            .map(|i| {
                let (mut a, mut b) = (i as f32 * s, (i + 1) as f32 * s);
                if s < 1.0 {
                    // made larger: the two nearest, mixed
                    let c = (a + b) * 0.5;
                    (a, b) = (c - 0.5, c + 0.5);
                }
                let mut v: Vec<(usize, f32)> = (a.floor() as i64..b.ceil() as i64)
                    .map(|k| {
                        let part = (b.min(k as f32 + 1.0) - a.max(k as f32)).max(0.0);
                        (k.clamp(0, of as i64 - 1) as usize, part)
                    })
                    .collect();
                let sum: f32 = v.iter().map(|e| e.1).sum();
                v.iter_mut().for_each(|e| e.1 /= sum.max(1e-6));
                v
            })
            .collect()
    };
    let (xs, ys) = (spans(w, iw), spans(h, ih));
    let edge = |i: u32, n: u32, of: usize| {
        let at = (i as f32 + 0.5) * of as f32 / n as f32;
        let t = (at.min(of as f32 - at) / FADE).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for (y, rows) in ys.iter().enumerate() {
        let fy = edge(y as u32, h, ih);
        for (x, cols) in xs.iter().enumerate() {
            let mut c = [0f32; 4];
            for (j, wy) in rows {
                for (i, wx) in cols {
                    let k = (j * iw + i) * 4;
                    for (c, v) in c.iter_mut().zip(&img.rgba[k..k + 4]) {
                        *c += f32::from(*v) * wx * wy;
                    }
                }
            }
            c[3] *= fy * edge(x as u32, w, iw);
            out.extend(c.map(|v| v.round().clamp(0.0, 255.0) as u8));
        }
    }
    out
}

/// The title's font.
fn font() -> Res<skrifa::FontRef<'static>> {
    skrifa::FontRef::new(epaint_default_fonts::UBUNTU_LIGHT).map_err(|e| format!("the title's font: {e}"))
}

/// The outlines of `s` at `size` pixels an em (the pen at 0, 0; y down) and its width.
fn outline(s: &str, size: f32) -> Res<(Vec<Poly>, f32)> {
    use skrifa::MetadataProvider;
    use skrifa::instance::{LocationRef, Size};
    use skrifa::outline::DrawSettings;
    let f = font()?;
    let size = Size::new(size);
    let (map, glyphs, wide) = (f.charmap(), f.outline_glyphs(), f.glyph_metrics(size, LocationRef::default()));
    let mut pen = Pen::default();
    for c in s.chars() {
        let Some(g) = map.map(c) else { continue };
        if let Some(o) = glyphs.get(g) {
            o.draw(DrawSettings::unhinted(size, LocationRef::default()), &mut pen)
                .map_err(|e| format!("the title's font: {e}"))?;
        }
        pen.x += f64::from(wide.advance_width(g).unwrap_or(0.0));
    }
    let x = pen.x as f32;
    Ok((pen.done, x))
}

fn words_width(s: &str, size: f32) -> Res<f32> {
    Ok(outline(s, size)?.1)
}

/// `s` at `size`, its pen starting at `at`.
fn words(p: &mut Page, s: &str, size: f32, at: [f32; 2], color: Rgb) -> Res<()> {
    let w = words_width(s, size)?;
    let b = [at[0] - 2.0, at[1] - size, w + 4.0, size * 1.3];
    p.sharp(&format!("title words {s} {size} {color:?}"), b, |w, h| {
        let k = h as f32 / b[3];
        let (dx, dy) = (f64::from(2.0 * k), f64::from(size * k));
        let mut polys = match outline(s, size * k) {
            Ok((v, _)) => v,
            Err(e) => {
                log(&e);
                Vec::new()
            }
        };
        polys.iter_mut().flatten().for_each(|q| *q = (q.0 + dx, q.1 + dy));
        raster::coverage(&polys, w as usize, h as usize)
            .iter()
            .flat_map(|a| [color[0], color[1], color[2], (a.clamp(0.0, 1.0) * 255.0).round() as u8])
            .collect()
    })
}

/// Collects a font's outlines as polygons.
#[derive(Default)]
struct Pen {
    /// Where the glyph being drawn starts.
    x: f64,
    at: (f64, f64),
    poly: Poly,
    done: Vec<Poly>,
}

impl Pen {
    fn point(&self, x: f32, y: f32) -> (f64, f64) {
        (self.x + f64::from(x), -f64::from(y))
    }

    fn curve(&mut self, a: (f64, f64), b: (f64, f64), p: (f64, f64)) {
        raster::cubic(&mut self.poly, self.at, a, b, p);
        self.at = p;
    }
}

impl skrifa::outline::OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.at = self.point(x, y);
        self.poly = vec![self.at];
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.at = self.point(x, y);
        self.poly.push(self.at);
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let (c, p, s) = (self.point(cx, cy), self.point(x, y), self.at);
        let toward = |e: (f64, f64)| (e.0 + (c.0 - e.0) * 2.0 / 3.0, e.1 + (c.1 - e.1) * 2.0 / 3.0);
        self.curve(toward(s), toward(p), p);
    }

    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        let (a, b, p) = (self.point(ax, ay), self.point(bx, by), self.point(x, y));
        self.curve(a, b, p);
    }

    fn close(&mut self) {
        let p = std::mem::take(&mut self.poly);
        if p.len() > 2 {
            self.done.push(p);
        }
    }
}

#[cfg(test)]
mod tests;
