//! Full-screen native pages drawn with the menu's own look (the Dealerships screen): the background map, the left
//! column and the top bar from the layout, then whatever the page draws through [`Page`]'s calls (text in GT2's
//! fonts, pixel-art boxes, slashes, a texture), then the letterbox bars and the game's cursor. The same snapping and
//! text setting as the menu's frame; nothing here reads the strip or the tiles.

use engine_render::{Image, Quad2d, Renderer, TextureId};

use super::{Assets, Out, View};
use crate::layout::{Align, Blend, Layout, Rgb};
use crate::state::Menu;

type Res<T> = Result<T, String>;

/// The hint bar's height, its inner margin, the room between a button's name and its word and between two pairs,
/// design units (the layout's `hint` styles draw GT2's menu font at 2 units per texel).
pub const HINT_H: f32 = 64.0;
const HINT_PAD: f32 = 24.0;
const HINT_KEY_GAP: f32 = 12.0;
const HINT_GAP: f32 = 40.0;
/// The hint bar's top on a 1080-unit-high page.
pub const HINT_TOP: f32 = 996.0;

/// How near a line of text comes to the page's side, design units.
const EDGE: f32 = 20.0;
/// The most lines kept in [`Assets::cut`].
const MOST_CUT: usize = 200;

/// The room a line at `x` has on a page `w` wide. None: it begins outside of it.
fn room(w: f32, x: f32, align: Align) -> Option<f32> {
    let (left, right) = (x - EDGE, w - EDGE - x);
    let room = match align {
        Align::Left => right,
        Align::Right => left,
        Align::Center => 2.0 * left.min(right),
    };
    (room > 0.0).then_some(room)
}

/// The frame of a page shown in the menu's content area: the menu at `now` (side menu, top bar), then what
/// `draw` adds, the letterbox bars and `cursor`. `focus`: the page has the focus, so the menu under it shows
/// no pointer of its own.
#[allow(clippy::too_many_arguments)]
pub fn view_frame(
    r: &mut dyn Renderer,
    a: &mut Assets,
    l: &Layout,
    m: &Menu,
    focus: bool,
    now: f64,
    view: &View,
    cursor: Option<((f32, f32), bool)>,
    draw: impl FnOnce(&mut Page<'_>) -> Res<()>,
) -> Res<Vec<Quad2d>> {
    let mut hidden;
    let shown = if focus {
        hidden = m.clone();
        hidden.pointer = None;
        hidden.hover = None;
        &hidden
    } else {
        m
    };
    let mut quads = super::frame(r, a, l, shown, now, view)?;
    let mut p = Page::new(r, a, l, view);
    draw(&mut p)?;
    quads.extend(p.finish(cursor));
    Ok(quads)
}

/// One page frame being built.
pub struct Page<'a> {
    o: Out<'a>,
}

impl<'a> Page<'a> {
    pub fn new(r: &'a mut dyn Renderer, a: &'a mut Assets, l: &'a Layout, view: &View) -> Page<'a> {
        Page {
            o: Out {
                r,
                a,
                l,
                view: *view,
                q: Vec::with_capacity(2048),
                ink: None,
                dim: super::Dim::default(),
            },
        }
    }

    /// A page over what `o` holds so far: [`Page::finish`] ends the menu's own frame too.
    pub(super) fn over(o: Out<'a>) -> Page<'a> {
        Page { o }
    }

    pub fn layout(&self) -> &Layout {
        self.o.l
    }

    /// The background map at the strip's `scroll` (as the menu draws it there).
    pub fn background(&mut self, scroll: f32) {
        self.o.background(scroll);
    }

    /// A ghost word (the layout's ghost style and height) with its left end at `x`.
    pub fn ghost(&mut self, word: &str, x: f32) -> Res<()> {
        let g = &self.o.l.ghost;
        let (style, y) = (g.style.clone(), g.y);
        self.o.text(&style, word, [x, y], Align::Left)
    }

    /// The fixed chrome: the left column with mode `mode` lit, then the top bar.
    pub fn chrome(&mut self, mode: &str) -> Res<()> {
        let l = self.o.l;
        self.o.elements(&l.left_column, [0.0, 0.0])?;
        if let Some(on) = l.mode_on.get(mode) {
            self.o.elements(on, [0.0, 0.0])?;
        }
        self.o.elements(&l.top_bar, [0.0, 0.0])
    }

    /// A palette color by name (`gt2-amber`), else `or`.
    pub fn color(&self, name: &str, or: Rgb) -> Rgb {
        self.o.l.palette.get(name).copied().unwrap_or(or)
    }

    /// A line of text. One that would leave the page at its side is cut to end at [`EDGE`] from it, and kept in
    /// [`Assets::cut`]: a page fits or breaks its own lines, this only holds what was missed.
    pub fn text(&mut self, style: &str, s: &str, at: [f32; 2], align: Align) -> Res<()> {
        match self.held(style, s, at, align)? {
            Some(t) => self.o.text(style, &t, at, align),
            None => self.o.text(style, s, at, align),
        }
    }

    /// `s` cut to stay on the page, when it would not.
    fn held(&mut self, style: &str, s: &str, at: [f32; 2], align: Align) -> Res<Option<String>> {
        let Some(room) = room(self.o.l.design[0], at[0], align) else { return Ok(None) };
        // (a line short enough for letters as wide as they are tall, and half again, is not measured)
        if s.chars().count() as f32 * self.cap(style)? * 1.5 <= room || self.width(style, s)? <= room {
            return Ok(None);
        }
        let line = format!("{style}: {s}");
        if self.o.a.cut.len() < MOST_CUT && !self.o.a.cut.contains(&line) {
            self.o.a.cut.push(line);
        }
        self.fit(style, s, room).map(Some)
    }

    /// `parts` in lines at most `w` wide in style `style`, `gap` between two on a line. A part wider than `w` is cut.
    pub fn flow(&self, style: &str, parts: &[String], gap: &str, w: f32) -> Res<Vec<String>> {
        let mut out: Vec<String> = Vec::new();
        for part in parts {
            let joined = out.last().map(|l| format!("{l}{gap}{part}"));
            match (joined, out.last_mut()) {
                (Some(j), Some(last)) if self.width(style, &j)? <= w => *last = j,
                _ => out.push(self.fit(style, part, w)?),
            }
        }
        Ok(out)
    }

    /// [`Page::text`] in `color` instead of the style's own.
    pub fn text_in(&mut self, style: &str, s: &str, at: [f32; 2], align: Align, color: Rgb) -> Res<()> {
        self.o.ink = Some(color);
        let done = self.text(style, s, at, align);
        self.o.ink = None;
        done
    }

    /// The width of `s` in style `style`, design units.
    pub fn width(&self, style: &str, s: &str) -> Res<f32> {
        self.o.width(style, s)
    }

    /// `s` cut to fit `max_w` in style `style` (ending in "..." when cut).
    pub fn fit(&self, style: &str, s: &str, max_w: f32) -> Res<String> {
        let s = &*input::prompt::say(s, self.o.a.keys);
        if self.width(style, s)? <= max_w {
            return Ok(s.to_string());
        }
        let chars: Vec<char> = s.chars().collect();
        let mut n = chars.len();
        while n > 0 {
            n -= 1;
            let t: String = chars[..n].iter().collect::<String>().trim_end().to_string() + "...";
            if self.width(style, &t)? <= max_w {
                return Ok(t);
            }
        }
        Ok(String::new())
    }

    /// Car name `name` to fit `max_w`: whole, else without its maker's name (`maker`, shown beside it), else also without
    /// the year at its end, else cut.
    pub fn fit_car(&self, style: &str, name: &str, maker: &str, max_w: f32) -> Res<String> {
        let short = without_maker(name, maker);
        for s in [name, short] {
            if self.width(style, s)? <= max_w {
                return Ok(s.to_string());
            }
        }
        self.fit(style, without_year(short), max_w)
    }

    /// `s` to fit `max_w`; when it is too long, what is before its last comma is cut and the rest kept ("Rome Circuit
    /// Full..., 99 laps").
    pub fn fit_keep_tail(&self, style: &str, s: &str, max_w: f32) -> Res<String> {
        if self.width(style, s)? <= max_w {
            return Ok(s.to_string());
        }
        let Some((head, tail)) = s.rsplit_once(',') else {
            return self.fit(style, s, max_w);
        };
        let tail = format!(",{tail}");
        let mut head = self.fit(style, head, max_w - self.width(style, &tail)?)?;
        // (at the end of a word)
        if let Some(cut) = head.strip_suffix("...").and_then(|h| h.rfind(' ')) {
            head.truncate(cut);
            head.push_str("...");
        }
        Ok(format!("{head}{tail}"))
    }

    /// The picture goes through the screen CRT ([`Assets::tube`]).
    pub fn through_tube(&self) -> bool {
        self.o.a.tube
    }

    /// A box: flat, or a gradient from `color` to `to` (left to right; `vertical` top to bottom); see-through by
    /// `opacity`.
    pub fn rect(&mut self, r: [f32; 4], color: Rgb, to: Option<Rgb>, vertical: bool, opacity: Option<f32>) -> Res<()> {
        let d = to.unwrap_or(color);
        let cs = if vertical {
            [color, color, d, d]
        } else {
            [color, d, color, d]
        };
        self.o.rect(r, cs, Blend::Opaque, opacity)
    }

    /// A frame inside `r`, `width` thick.
    pub fn frame(&mut self, r: [f32; 4], color: Rgb, width: f32) {
        self.o.frame(r, color, width);
    }

    /// A four-cornered shape (the "//" marker's slashes).
    pub fn poly(&mut self, pts: [[f32; 2]; 4], color: Rgb) -> Res<()> {
        self.o.poly(pts, color)
    }

    /// A texture of `tw` x `th` texels over `r` (snapped to the art grid), texel for texel.
    pub fn picture(&mut self, r: [f32; 4], texture: TextureId, tw: u32, th: u32) {
        self.picture_tinted(r, texture, tw, th, [128; 3]);
    }

    /// [`Page::picture`] with the texels times `color` / 128 (the PS1's sprite color: 128 as drawn, 32 a quarter).
    pub fn picture_tinted(&mut self, r: [f32; 4], texture: TextureId, tw: u32, th: u32, color: [u8; 3]) {
        let (sr, _, _) = self.o.snapped(r);
        self.o.art(sr, texture, tw, th, color);
    }

    /// A flat box mixed the PS1 way (`blend`) with what is under it.
    pub fn blend_rect(&mut self, r: [f32; 4], color: Rgb, blend: Blend) -> Res<()> {
        self.o.rect(r, [color; 4], blend, None)
    }

    /// The menu art piece `role` (first installed title of `titles`; empty: any) over `r`, texels times `color` /
    /// 128. False: no installed title has it (nothing drawn).
    pub fn art(&mut self, role: &str, titles: &[String], r: [f32; 4], color: [u8; 3]) -> bool {
        match self.o.a.art_piece(self.o.r, role, titles) {
            Some((t, w, h)) => {
                self.picture_tinted(r, t, w, h, color);
                true
            }
            None => false,
        }
    }

    /// The menu art piece `role` after `work` on its picture (done once, kept under the name `how`), drawn smooth (the
    /// texels mixed, not the art grid's whole ones), texels times `color` / 128. `fit` gives, for its size, the box to draw
    /// over and the texels of it. False: no installed title has it (nothing drawn).
    pub fn smooth_art(
        &mut self,
        role: &str,
        how: &str,
        work: impl FnOnce(Image) -> Image,
        fit: impl FnOnce(f32, f32) -> ([f32; 4], [f32; 4]),
        color: [u8; 3],
    ) -> bool {
        let Some((t, w, h)) = self.o.a.worked_piece(self.o.r, role, &[], how, work) else { return false };
        let (w, h) = (w as f32, h as f32);
        let ([x, y, rw, rh], [u, v, uw, vh]) = fit(w, h);
        self.o.push(
            Quad2d {
                pts: [[x, y], [x + rw, y], [x, y + rh], [x + rw, y + rh]],
                uvs: [[u, v], [u + uw, v], [u, v + vh], [u + uw, v + vh]],
                colors: [color; 4],
                texture: Some(t),
                semi: None,
            }
            .smooth(),
        );
        true
    }

    /// A picture made on the CPU (`make`: width, height, RGBA) and kept by `key` (made once, then reused), drawn over
    /// `r` (snapped to the art grid): course outlines and the car stand-in.
    pub fn shape(&mut self, key: String, r: [f32; 4], make: impl FnOnce() -> (u32, u32, Vec<u8>)) -> Res<()> {
        let (t, w, h) = self.o.a.shape(self.o.r, key, make)?;
        self.picture(r, t, w, h);
        Ok(())
    }

    /// A picture made at the screen's own size (`make`: RGBA of the width and height in pixels it is given) over `r`, not on
    /// the art grid: the title screen's smooth shapes. Kept by `key` and its size.
    pub fn sharp(&mut self, key: &str, r: [f32; 4], make: impl FnOnce(u32, u32) -> Vec<u8>) -> Res<()> {
        let v = self.o.view;
        let (x, y) = v.pixel(r[0], r[1]);
        let (w, h) = ((r[2] * v.scale).round().max(1.0), (r[3] * v.scale).round().max(1.0));
        let (pw, ph) = (w as u32, h as u32);
        let (t, _, _) = self.o.a.shape(self.o.r, format!("{key} {pw}x{ph}"), || (pw, ph, make(pw, ph)))?;
        let q = Quad2d {
            pts: [[x, y], [x + w, y], [x, y + h], [x + w, y + h]],
            uvs: [[0.0, 0.0], [w, 0.0], [0.0, h], [w, h]],
            colors: [[128; 3]; 4],
            texture: Some(t),
            semi: None,
        };
        self.o.q.push((q.smooth(), true));
        Ok(())
    }

    /// The size of menu art piece `role` in texels (None: not installed).
    pub fn art_size(&mut self, role: &str, titles: &[String]) -> Option<(u32, u32)> {
        self.o.a.art_piece(self.o.r, role, titles).map(|(_, w, h)| (w, h))
    }

    /// The cap height of style `style`, design units.
    pub fn cap(&self, style: &str) -> Res<f32> {
        self.o.cap(style)
    }

    /// The baseline that centers a line of style `style` in a box `h` tall from `top` (the cap's middle on the
    /// box's middle).
    pub fn mid_line(&self, style: &str, top: f32, h: f32) -> Res<f32> {
        Ok((top + (h + self.cap(style)?) * 0.5).round())
    }

    /// The pages' hint bar (one look and one text size for every page): the button names in `hint-key` (the
    /// marks of [`input::prompt`]: `(CROSS, "Buy")`), each before its word in `hint`, on a see-through black
    /// bar `HINT_H` tall from `top` whose right end is at `right`. The bar is at least `min_w` wide and grows
    /// to the left to hold the pairs.
    pub fn hint_bar(&mut self, pairs: &[(&str, &str)], right: f32, top: f32, min_w: f32) -> Res<()> {
        let mut w = 2.0 * HINT_PAD;
        for (k, (key, what)) in pairs.iter().enumerate() {
            if k > 0 {
                w += HINT_GAP;
            }
            w += self.width("hint-key", key)? + HINT_KEY_GAP + self.width("hint", what)?;
        }
        let w = w.max(min_w);
        let black = self.color("gt2-black", [0, 0, 0]);
        self.rect([right - w, top, w, HINT_H], black, None, false, Some(0.7))?;
        let y = self.mid_line("hint", top, HINT_H)?;
        let mut x = right - w + HINT_PAD;
        for (key, what) in pairs {
            let kw = self.width("hint-key", key)?;
            self.text("hint-key", key, [x + kw, y], Align::Right)?;
            x += kw + HINT_KEY_GAP;
            self.text("hint", what, [x, y], Align::Left)?;
            x += self.width("hint", what)? + HINT_GAP;
        }
        Ok(())
    }

    /// The frame's quads in target pixels with no letterbox bars and no cursor: an overlay over a picture that fills
    /// the window (the race's pause menu).
    pub fn finish_overlay(self) -> Vec<Quad2d> {
        let Page { o } = self;
        let view = o.view;
        o.q.into_iter()
            .map(|(mut q, placed)| {
                if !placed {
                    view.place(&mut q);
                }
                q
            })
            .collect()
    }

    /// The frame's quads in target pixels: what was drawn, the four letterbox bars, then `cursor` when it shows
    /// (its design point, and whether it is over something clickable).
    pub fn finish(self, cursor: Option<((f32, f32), bool)>) -> Vec<Quad2d> {
        let Page { o } = self;
        let (view, l, a) = (o.view, o.l, o.a);
        let mut quads: Vec<Quad2d> =
            o.q.into_iter()
                .map(|(mut q, placed)| {
                    if !placed {
                        view.place(&mut q);
                    }
                    q
                })
                .collect();
        let [w, h] = view.size;
        let (x0, y0) = (view.origin[0].round(), view.origin[1].round());
        let (x1, y1) = (
            (view.origin[0] + l.design[0] * view.scale).round(),
            (view.origin[1] + l.design[1] * view.scale).round(),
        );
        let bar = |x: f32, y: f32, x2: f32, y2: f32| Quad2d::shaded([[x, y], [x2, y], [x, y2], [x2, y2]], [l.clear; 4]);
        if x0 > 0.0 {
            quads.push(bar(0.0, 0.0, x0, h));
        }
        if x1 < w {
            quads.push(bar(x1, 0.0, w, h));
        }
        if y0 > 0.0 {
            quads.push(bar(0.0, 0.0, w, y0));
        }
        if y1 < h {
            quads.push(bar(0.0, y1, w, h));
        }
        if let Some(((px, py), hover)) = cursor {
            let s = (2.0 * view.scale).round().max(1.0);
            let sp = if hover { a.hover } else { a.arrow };
            let x = (view.origin[0] + px * view.scale).round() - sp.hot[0] * s;
            let y = (view.origin[1] + py * view.scale).round() - sp.hot[1] * s;
            let [u, v, cw, ch] = sp.rect;
            quads.push(Quad2d {
                pts: [[x, y], [x + cw * s, y], [x, y + ch * s], [x + cw * s, y + ch * s]],
                uvs: [[u, v], [u + cw, v], [u, v + ch], [u + cw, v + ch]],
                colors: [[128; 3]; 4],
                texture: Some(a.cursor),
                semi: None,
            });
        }
        quads
    }
}

impl Assets {
    /// The lines cut at a page's side since it was last asked, for the log.
    pub fn newly_cut(&mut self) -> &[String] {
        let from = std::mem::replace(&mut self.cut_told, self.cut.len());
        &self.cut[from..]
    }

    /// Forgets the cached textures (glyphs, atlases, shapes) made at or past texture `first`: a page cleared the
    /// renderer back to a mark (its 3D car), and they are made again when next drawn. Older ones stay.
    pub fn forget_after(&mut self, first: u32) {
        self.glyphs.retain(|_, t| t.raw() < first);
        self.atlases.retain(|_, (t, _)| t.raw() < first);
        self.shapes.retain(|_, (t, _, _)| t.raw() < first);
        self.runtime_art
            .retain(|_, p| p.is_none_or(|p| p.texture.raw() < first));
    }
}

/// Car name `name` without its maker's name in front ("Alfa Romeo 156" of Alfa Romeo: "156").
fn without_maker<'a>(name: &'a str, maker: &str) -> &'a str {
    match name.get(..maker.len()) {
        Some(m) if !maker.is_empty() && m.eq_ignore_ascii_case(maker) => {
            let rest = &name[maker.len()..];
            match rest.strip_prefix(' ').map(str::trim_start) {
                Some(r) if !r.is_empty() => r,
                _ => name,
            }
        }
        _ => name,
    }
}

/// Car name `name` without the year at its end ("Giulia Sprint GTA 1600 `65").
fn without_year(name: &str) -> &str {
    let t = name.trim_end();
    let b = t.as_bytes();
    match b.len().checked_sub(3) {
        Some(i) if i > 0 && matches!(b[i], b'\'' | b'`') && b[i + 1..].iter().all(u8::is_ascii_digit) => t[..i].trim_end(),
        _ => name,
    }
}

#[cfg(test)]
mod tests;
