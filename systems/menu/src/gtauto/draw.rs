//! Drawing the GT Auto page (its state is in the parent module): the frame, what every page has, the question, the presets and the
//! Machine Test. The other pages are drawn in their own files.

mod installed;
mod settings;
mod shop;

use std::path::PathBuf;
use std::sync::Arc;

use engine_render::{Quad2d, Renderer};
use draw::wheels::Hub;

use super::pictures::{self, Fit, Tone};
use super::{Ask, GearChart, Grade, GtAuto, Hit, Kind, Mod, Only, PartRow, Sheet, Space, at, wheels};
use crate::arcade::{PowerCurve, axis, rpm_axis, rpm_span, segment, wrap};
use crate::dealers::CarPanel;
use crate::draw::page::Page;
use crate::draw::{Assets, View};
use crate::garage::thousands;
use crate::layout::{Align, Layout, Rgb};
use crate::list;
use crate::list::look::{Colors, RowText, scrollbar, two_line_row};
use crate::paint::Trim;
use crate::state::Menu;

type Res<T> = Result<T, String>;

/// The room the page is on: right of the side menu, under the top bar.
const ROOM: [f32; 4] = [402.0, 122.0, 1518.0, 958.0];
/// The tiles' and boxes' dark.
const DARK: Rgb = [16, 16, 18];
const WARN: Rgb = [242, 112, 31];
const GOES: Rgb = [80, 200, 90];

pub(super) fn cr(n: i64) -> String {
    format!("{} Cr.", thousands(n))
}

/// `s` cut to `room` and drawn, in `color` or the style's own; gives its width.
fn put(p: &mut Page<'_>, st: &str, s: &str, at: [f32; 2], align: Align, room: f32, color: Option<Rgb>) -> Res<f32> {
    let s = p.fit(st, s, room)?;
    match color {
        Some(c) => p.text_in(st, &s, at, align, c)?,
        None => p.text(st, &s, at, align)?,
    }
    p.width(st, &s)
}

/// A grade's color on its edges, its badge and its maker's name.
fn grade_color(g: Grade) -> Rgb {
    match g {
        Grade::Standard => [165, 165, 165],
        Grade::Budget => [228, 104, 124],
        Grade::Club => [180, 108, 230],
        Grade::Tuned => [70, 140, 240],
        Grade::Works => [240, 220, 70],
        Grade::Kit => [60, 190, 90],
        Grade::Exclusive => crate::dealers::exclusive::GOLD,
        Grade::OneOff => [90, 235, 230],
    }
}

/// A maker's name is in its grade's color (GT2's own parts: white).
fn maker_color(r: &PartRow, c: &Colors) -> Rgb {
    if r.grade == Grade::Standard { c.white } else { grade_color(r.grade) }
}

/// A one-off's maker (`Rauhfeld`) and its own name, always two words (`Copper Lantern`); another part's maker and nothing.
pub(super) fn named(maker: &str, g: Grade) -> (&str, &str) {
    let mut gaps = maker.rmatch_indices(' ').map(|(i, _)| i);
    match gaps.nth(1).filter(|_| g == Grade::OneOff) {
        Some(i) => (&maker[..i], &maker[i + 1..]),
        None => (maker, ""),
    }
}

/// The letters and the words for a part's maker in `room`: a one-off's is long, so it goes in the narrow letters where it does
/// not fit, then its own name alone. Every other maker's is as it is.
fn maker_words<'a>(p: &mut Page<'_>, st: &'static str, r: &'a PartRow, room: f32) -> Res<(&'static str, &'a str)> {
    let own = named(&r.maker, r.grade).1;
    if own.is_empty() || p.width(st, &r.maker)? <= room {
        return Ok((st, &r.maker));
    }
    let narrow = if st == "sub-ink" { "small-label" } else { st };
    if p.width(narrow, &r.maker)? <= room {
        return Ok((narrow, &r.maker));
    }
    Ok((if p.width(st, own)? <= room { st } else { narrow }, own))
}

/// The edge of a part's line: its grade's color, dim for the original part.
fn edge_color(r: &PartRow) -> Rgb {
    if r.key.stage == 0 { [110; 3] } else { grade_color(r.grade) }
}

/// A grade's badge, its right end at `right`; gives its width.
fn chip(p: &mut Page<'_>, g: Grade, right: f32, y: f32) -> Res<f32> {
    let w = p.width("badge", g.name())? + 20.0;
    p.rect([right - w, y, w, 30.0], grade_color(g), None, false, None)?;
    let line = p.mid_line("badge", y, 30.0)?;
    p.text("badge", g.name(), [right - w * 0.5, line], Align::Center)?;
    Ok(w)
}

/// The drawing and the icon of a kind with none of its own: those of the part nearest to it.
fn stand_in(kind: &str) -> (&str, &str) {
    match kind {
        "air_intake" => ("port_polish", "slot-port_polish"),
        "exhaust_manifold" => ("muffler", "slot-muffler"),
        "camshafts" | "torque_camshafts" => ("engine_balance", "slot-engine_balance"),
        "rev_limiter" => ("computer", "slot-computer"),
        "supercharger" => ("turbo", "slot-turbo"),
        "final_drive" => ("transmission", "slot-transmission"),
        "light_wheels" => ("tires", "slot-wheels"),
        "anti_roll_bars" => ("suspension", "set-stabilizer"),
        "ballast" => ("weight_reduction", "slot-weight_reduction"),
        "wing" | "underbody" => ("", "set-downforce"),
        _ => ("", ""),
    }
}

/// The drawing of a part: its kind's at stage `stage`, at brightness `k`.
fn part_art(p: &mut Page<'_>, kind: &str, stage: u8, r: [f32; 4], k: f32) -> bool {
    let name = match kind {
        "asc" | "tcs" => "control_box",
        k => match stand_in(k) {
            ("", "") => k,
            (near, _) => near,
        },
    };
    let color = [(255.0 * k) as u8; 3];
    let stage = stage.max(1);
    pictures::draw(p, &format!("part-{name}-{stage}"), Tone::Plain, r, Fit::Inside, color)
        || pictures::draw(p, &format!("part-{name}-1"), Tone::Plain, r, Fit::Inside, color)
}

/// The icon of slot `kind`.
fn slot_art(p: &mut Page<'_>, kind: &str, r: [f32; 4], color: Rgb) -> bool {
    let tone = if matches!(kind, "asc" | "tcs") { Tone::LightTop } else { Tone::Light };
    match stand_in(kind) {
        (_, "") => pictures::draw(p, &format!("slot-{kind}"), tone, r, Fit::Inside, color),
        (_, near) => pictures::draw(p, near, tone, r, Fit::Inside, color),
    }
}

impl GtAuto {
    fn cursor(&self) -> Option<((f32, f32), bool)> {
        list::cursor(self.pointer_active && self.open, self.pointer, self.hover.is_some())
    }

    /// The car in the picture: the body asked about in the question, else the car.
    fn shown_car(&self) -> &str {
        match &self.sheet {
            Some(Sheet::Ask { row, body, .. }) => row.bodies.get(usize::from(*body).saturating_sub(1)),
            _ => None,
        }
        .unwrap_or(&self.model.car_id)
    }

    /// The page has the car's picture on it.
    fn shows_car(&self) -> bool {
        self.model.refused.is_some()
            || match &self.sheet {
                Some(Sheet::Ask { row, .. }) => !row.bodies.is_empty(),
                Some(Sheet::Wheels(_)) => true,
                Some(Sheet::Presets { .. }) => false,
                None => self.space == Space::Tests || self.page_kind().is_some_and(is_body) && self.space == Space::Shop,
            }
    }

    fn over(&self, h: Hit) -> bool {
        self.cursor().is_some() && self.hover == Some(h)
    }

    /// The page's frame in target pixels: the side menu and the top bar around the page.
    /// `roots`: the installed content opened by the draw side (the car is read from its root).
    #[allow(clippy::too_many_arguments)]
    pub fn frame(
        &self,
        panel: &mut CarPanel,
        roots: &[(PathBuf, Arc<ovol::io::Ovol>)],
        r: &mut dyn Renderer,
        a: &mut Assets,
        l: &Layout,
        m: &Menu,
        now: f64,
        view: &View,
    ) -> Res<Vec<Quad2d>> {
        let g = &*self.model;
        let ovol = g.car_root.as_ref().and_then(|p| roots.iter().find(|(q, _)| q == p)).map(|(_, o)| &**o);
        let car = self.shows_car();
        if car {
            let wheel = self.wheel_shown().map_or(g.wheel, |w| Some(w.id).filter(|id| *id != 0));
            let trim = Trim { color: g.color, wheel };
            panel.load_car(self.shown_car(), &g.car_title, trim, ovol, self.since, r, a, l, now)?;
        }
        let hubs = match (ovol, self.wheels()) {
            (Some(o), Some(_)) => panel.wheels(o),
            _ => Arc::default(),
        };
        if car {
            panel.render(r, l, now)?;
        }
        let mut p = Page::new(r, a, l, view);
        if !self.back(&mut p)? {
            p.background(m.scroll(now));
            p.ghost(if self.only == Only::No { "GT AUTO" } else { "SETTINGS" }, at::X)?;
        }
        let c = Colors::of(&p);
        self.draw(&mut p, &c, panel, &hubs)?;
        self.draw_hints(&mut p, &c)?;
        // the last thing done, beside the car's figures
        if let Some((text, _)) = self.said.as_ref().filter(|(_, until)| *until > now) {
            // (a long one in the narrow letters, so the credits stay in view)
            let st = if p.width("sub-ink", text)? > 430.0 { "small-label" } else { "sub-ink" };
            let w = (p.width(st, text)? + 40.0).min(at::W);
            let r = [at::X + at::W - w, 208.0, w, 52.0];
            p.rect(r, c.black, None, false, None)?;
            p.frame(r, c.amber, 2.0);
            let y = p.mid_line(st, r[1], r[3])?;
            put(&mut p, st, text, [r[0] + 20.0, y], Align::Left, w - 30.0, Some(c.white))?;
        }
        p.chrome(l.mode_of(m.page))?;
        Ok(p.finish(self.cursor()))
    }

    /// The dark photo behind the page (false: none is installed).
    fn back(&self, p: &mut Page<'_>) -> Res<bool> {
        let black = p.color("gt2-black", [0, 0, 0]);
        p.rect(ROOM, black, None, false, None)?;
        let back = |p: &mut Page<'_>| pictures::photo(p, "back-shop", Tone::Back, ROOM, 0.34);
        Ok(match self.space {
            Space::Shop => self.shop_photo(p),
            Space::Installed => back(p),
            Space::Settings => pictures::photo(p, "back-settings", Tone::Gray, ROOM, 0.28) || back(p),
            Space::Tests => pictures::photo(p, "photo-engine", Tone::Photo, ROOM, 0.28) || back(p),
        })
    }

    fn draw(&self, p: &mut Page<'_>, c: &Colors, panel: &CarPanel, hubs: &[(String, Hub)]) -> Res<()> {
        let g = &*self.model;
        let own = self.only == Only::No;
        p.text("page-title", if own { "GT Auto" } else { "Car Settings" }, [at::X, at::TITLE_Y], Align::Left)?;
        let cr = if own { format!("    {}", cr(g.credits)) } else { String::new() };
        let info = format!("{}    {}{cr}", g.car_name, g.figures.join("    "));
        let limit = if g.limit > 0.0 { used(g.limit) } else { String::new() };
        let room = at::W - p.width("small-label", &limit)? - 30.0;
        // (a long car's name gives way, not its figures)
        let tail = format!("    {}{cr}", g.figures.join("    "));
        let info = if p.width("sub", &info)? <= room {
            info
        } else {
            format!("{}{tail}", p.fit("sub", &g.car_name, room - p.width("sub", &tail)?)?)
        };
        p.text("sub", &info, [at::X, at::INFO_Y], Align::Left)?;
        p.text("small-label", &limit, [at::X + at::W, at::INFO_Y], Align::Right)?;
        self.button(p, c, at::BACK, "Back", false, self.over(Hit::Back))?;
        if let Some(why) = &g.refused {
            let mut y = at::TOP + 40.0;
            for line in wrap(p, "panel-body", why, at::ROW_W)? {
                p.text("panel-body", &line, [at::X, y], Align::Left)?;
                y += 40.0;
            }
            return self.picture(p, c, panel, at::PANEL);
        }
        for (r, (s, word)) in at::SPACE.into_iter().zip(Space::ALL).filter(|_| own) {
            self.button(p, c, r, word, self.space == s, self.over(Hit::Space(s)))?;
        }
        match &self.sheet {
            Some(Sheet::Presets { line, button }) => return self.presets_sheet(p, c, *line, *button),
            Some(Sheet::Wheels(w)) => {
                self.wheels_sheet(p, c, *w, hubs)?;
                self.picture(p, c, panel, at::PANEL)?;
                return self.wheel_text(p);
            }
            _ => {}
        }
        match self.space {
            Space::Shop => self.draw_shop(p, c, panel)?,
            Space::Installed => self.draw_installed(p, c)?,
            Space::Settings => self.draw_settings(p, c)?,
            Space::Tests => self.draw_tests(p, c, panel)?,
        }
        if let Some(Sheet::Ask { what, row, answer, body }) = &self.sheet {
            p.rect(ROOM, c.black, None, false, Some(0.62))?;
            self.draw_ask(p, c, panel, (*what, row), *answer, *body)?;
        }
        Ok(())
    }

    fn button(&self, p: &mut Page<'_>, c: &Colors, r: [f32; 4], word: &str, lit: bool, over: bool) -> Res<()> {
        if lit {
            p.rect(r, c.amber, Some(c.deep), false, None)?;
        } else {
            p.rect(r, c.bar, None, false, Some(0.9))?;
        }
        p.frame(r, if over { c.white } else { c.amber }, 2.0);
        let st = if lit { "sub-black" } else { "sub-ink" };
        let y = p.mid_line(st, r[1], r[3])?;
        put(p, st, word, [r[0] + r[2] * 0.5, y], Align::Center, r[2] - 12.0, None)?;
        Ok(())
    }

    /// The buttons of the page, each in its box (a click on one is that button).
    fn draw_hints(&self, p: &mut Page<'_>, c: &Colors) -> Res<()> {
        let all = self.hint_rects();
        let Some((_, first)) = all.first() else { return Ok(()) };
        p.rect([first[0], at::HINT_Y, at::X + at::W - first[0], at::HINT_H], c.black, None, false, Some(0.8))?;
        let y = p.mid_line("hint", at::HINT_Y, at::HINT_H)?;
        for (k, ((key, word, _), r)) in all.iter().enumerate() {
            let kw = p.width("hint-key", key)?;
            let word = p.fit("hint", word, r[2] - kw - 14.0)?;
            let w = kw + 12.0 + p.width("hint", &word)?;
            let x = r[0] + ((r[2] - w) * 0.5).max(0.0);
            p.text("hint-key", key, [x, y], Align::Left)?;
            let lit = self.over(Hit::Hint(k));
            put(p, "hint", &word, [x + kw + 12.0, y], Align::Left, r[2], lit.then_some(c.amber))?;
            if lit {
                p.rect([x, at::HINT_Y + at::HINT_H - 8.0, w, 4.0], c.amber, None, false, None)?;
            }
        }
        Ok(())
    }

    /// A page's name: its icon (`icon`, `x` wide) and the words, and gray words at the right.
    pub(super) fn heading(&self, p: &mut Page<'_>, icon: Option<&str>, name: &str, note: &str) -> Res<()> {
        let icon = icon.is_some_and(|i| {
            pictures::draw(p, &format!("icon-{i}"), Tone::Plain, [at::X, 266.0, 52.0, 64.0], Fit::Inside, [255; 3])
        });
        let x = at::X + if icon { 70.0 } else { 0.0 };
        put(p, "page-title", name, [x, 314.0], Align::Left, 600.0, None)?;
        put(p, "sub", note, [at::X + at::W, 312.0], Align::Right, 760.0, None)?;
        Ok(())
    }

    /// The Machine Test's runs, each with the car's best, and the lit one's text under the car.
    fn draw_tests(&self, p: &mut Page<'_>, c: &Colors, panel: &CarPanel) -> Res<()> {
        for (i, rect) in self.test_rects() {
            let Some(row) = self.model.tests.get(i) else { continue };
            let text = RowText { name: &row.name, top_right: &row.best, sub: &row.sub, bottom_right: "" };
            two_line_row(p, rect, &text, i == self.test, i == self.test, false)?;
        }
        let r = at::PANEL;
        self.picture(p, c, panel, r)?;
        if let Some(now) = &self.model.curve {
            power_graph(p, c, [r[0] + 2.0, r[1] + r[3] * 0.44, r[2] - 4.0, r[3] * 0.56 - 2.0], now, None)?;
        }
        let Some(row) = self.model.tests.get(self.test) else { return Ok(()) };
        let mut y = r[1] + r[3] + 46.0;
        put(p, "panel-title", &row.name, [r[0], y], Align::Left, r[2], None)?;
        y += 44.0;
        for line in &row.lines {
            for t in wrap(p, "panel-body", line, r[2])? {
                p.text("panel-body", &t, [r[0], y], Align::Left)?;
                y += 38.0;
            }
        }
        Ok(())
    }

    /// The car turning.
    fn picture(&self, p: &mut Page<'_>, c: &Colors, panel: &CarPanel, r: [f32; 4]) -> Res<()> {
        p.rect(r, c.black, None, false, Some(0.85))?;
        let idle = if self.model.car_root.is_none() { "This car is not installed" } else { "Loading..." };
        panel.draw(p, r, Some(self.shown_car()), idle)?;
        p.frame(r, c.amber, 2.0);
        Ok(())
    }

    /// The question: the part that comes off and the one that goes on, the car before and after, and the answers.
    fn draw_ask(
        &self,
        p: &mut Page<'_>,
        c: &Colors,
        panel: &CarPanel,
        (what, row): (Ask, &PartRow),
        answer: u8,
        body: u8,
    ) -> Res<()> {
        let [x, y, w, h] = at::ASK;
        let g = &*self.model;
        p.rect(at::ASK, [10; 3], None, false, None)?;
        p.frame(at::ASK, c.amber, 2.0);
        let left = x + 30.0;
        let full = w - 60.0;
        let off = &row.off;
        let title = match what {
            Ask::Sell => "Sell this part?".to_string(),
            _ if !off.is_empty() => format!("This takes the {} off", off.iter().map(|o| kind_word(o, g)).collect::<Vec<_>>().join(" and the ")),
            Ask::Buy => "Buy this part?".to_string(),
            Ask::Fit => "Fit this part?".to_string(),
        };
        put(p, "panel-title", &title, [left, y + 56.0], Align::Left, full, None)?;
        let tunes = |k: &str| k == "na_tune" || k == "turbo";
        let under = match what {
            Ask::Sell => "It is gone for good.".to_string(),
            _ if tunes(&row.key.kind) && off.iter().any(|o| tunes(&o.kind)) => {
                "A car has an NA tune or a turbo, not both. You keep what comes off.".to_string()
            }
            _ if !off.is_empty() => "They do not go together. What comes off stays yours.".to_string(),
            _ if row.for_good => "This part stays on the car for good.".to_string(),
            _ => String::new(),
        };
        put(p, "sub", &under, [left, y + 98.0], Align::Left, full, None)?;
        let money = match what {
            Ask::Buy => Some((row.price, g.credits.saturating_sub(row.price))),
            Ask::Sell => row.sell.map(|s| (s, g.credits.saturating_add(s))),
            Ask::Fit => None,
        };
        let top = y + 124.0;
        // (a racing body: the car in it, the words beside it)
        let lines_at = if row.bodies.is_empty() {
            let (cw, ch) = (560.0, 344.0);
            let first = [left, top, cw, ch];
            let second = [x + w - 30.0 - cw, top, cw, ch];
            let on = g.kind(&row.key.kind).and_then(|(_, k)| k.on());
            match (what, off.first()) {
                (Ask::Sell, _) => self.ask_card(p, c, first, ("You sell", WARN), row)?,
                (_, Some(_)) => {
                    let each = (ch - 12.0 * (off.len() as f32 - 1.0)) / off.len() as f32;
                    for (k, o) in off.iter().enumerate() {
                        let r = [first[0], top + k as f32 * (each + 12.0), cw, each];
                        let fitted = g.kind(&o.kind).and_then(|(_, kind)| kind.on());
                        if let Some(f) = fitted {
                            self.ask_card(p, c, r, ("Comes off", WARN), f)?;
                        }
                    }
                }
                (_, None) => {
                    if let Some(f) = on {
                        self.ask_card(p, c, first, ("On the car", c.gray), f)?;
                    }
                }
            }
            if what != Ask::Sell {
                self.ask_card(p, c, second, ("Goes on", GOES), row)?;
                let (ax, ay) = (x + w * 0.5 - 22.0, top + ch * 0.5);
                p.poly([[ax, ay - 28.0], [ax + 44.0, ay], [ax + 44.0, ay], [ax, ay + 28.0]], c.amber)?;
            }
            (top + ch + 52.0, left)
        } else {
            self.picture(p, c, panel, [left, top, at::PANEL[2], at::PANEL[3]])?;
            let rx = left + at::PANEL[2] + 24.0;
            let room = x + w - 30.0 - rx;
            put(p, "sub-ink", &row.name, [rx, top + 30.0], Align::Left, room, None)?;
            if row.bodies.len() > 1 {
                put(p, "sub", &format!("Body {body} of {}", row.bodies.len()), [rx, top + 72.0], Align::Left, room, None)?;
                put(p, "small-label", "Up / Down, or L1 / R1", [rx, top + 106.0], Align::Left, room, None)?;
            }
            for (k, (a, t)) in [("Power", 0), ("Weight", 1)].into_iter().enumerate() {
                let y = top + 170.0 + 96.0 * k as f32;
                p.text("small-label", a, [rx, y], Align::Left)?;
                p.text("sub", &g.figures[t], [rx, y + 36.0], Align::Left)?;
                let to = format!("to {}", row.figures[t]);
                put(p, "sub-ink", &to, [rx + room, y + 36.0], Align::Right, room * 0.6, None)?;
            }
            (top + at::PANEL[3] + 46.0, left)
        };
        let (mut ly, lx) = lines_at;
        if row.bodies.is_empty() {
            if what != Ask::Sell {
                p.text("small-label", "Now", [lx + 560.0, ly], Align::Right)?;
                p.text("small-label", "After", [lx + 860.0, ly], Align::Right)?;
                for (k, word) in ["Power", "Weight"].into_iter().enumerate() {
                    ly += 36.0;
                    p.text("sub", word, [lx, ly], Align::Left)?;
                    p.text_in("sub", &g.figures[k], [lx + 560.0, ly], Align::Right, c.ink)?;
                    p.text("sub-ink", &row.figures[k], [lx + 860.0, ly], Align::Right)?;
                }
                ly += 36.0;
            }
        } else {
            ly += 12.0;
        }
        if let Some((sum, after)) = money {
            let word = if what == Ask::Sell { "You get" } else { "Price" };
            if what == Ask::Sell || !row.bodies.is_empty() {
                p.text("sub", word, [lx, ly], Align::Left)?;
                p.text("accent-small", &cr(sum), [lx + 560.0, ly], Align::Right)?;
                p.text("small-label", "Credits after", [lx + 620.0, ly], Align::Left)?;
                p.text("small-label", &cr(after), [x + w - 30.0, ly], Align::Right)?;
            } else {
                let (px, py) = (x + w - 30.0, top + 344.0 + 52.0);
                p.text("small-label", "Price", [px, py], Align::Right)?;
                p.text("accent-small", &cr(sum), [px, py + 38.0], Align::Right)?;
                p.text("sub", "Credits", [lx, ly], Align::Left)?;
                p.text_in("sub", &cr(g.credits), [lx + 560.0, ly], Align::Right, c.ink)?;
                p.text("sub-ink", &cr(after), [lx + 860.0, ly], Align::Right)?;
            }
        }
        debug_assert!(ly < y + h - 90.0, "the question's lines end above its buttons");
        for (a, r) in Self::ask_rects(what, row) {
            let word = match (what, a) {
                (_, 2) => "Cancel",
                (Ask::Buy, 0) => "Buy and fit",
                (Ask::Buy, _) => "Buy only",
                (Ask::Fit, _) => "Fit",
                (Ask::Sell, _) => "Sell",
            };
            self.button(p, c, r, word, answer == a, self.over(Hit::Answer(a)))?;
        }
        Ok(())
    }

    /// One part of the question: what happens to it, its drawing, its name and maker, and what is to be said of it.
    fn ask_card(&self, p: &mut Page<'_>, c: &Colors, r: [f32; 4], (head, color): (&str, Rgb), row: &PartRow) -> Res<()> {
        let [x, y, w, h] = r;
        p.rect(r, [20, 20, 22], None, false, None)?;
        p.rect([x, y, w, 44.0], color.map(|v| (f32::from(v) * 0.42) as u8), None, false, None)?;
        let line = p.mid_line("sub-ink", y, 44.0)?;
        p.text("sub-ink", head, [x + 16.0, line], Align::Left)?;
        let low = h < 300.0;
        if row.grade != Grade::Standard {
            chip(p, row.grade, x + w - 14.0, y + 7.0)?;
        }
        // (two parts come off: each is low, its drawing beside the words)
        let (art, tx, ty) = match low {
            true => ([x + 10.0, y + 50.0, 170.0, h - 58.0], x + 196.0, y + 82.0),
            false => ([x + 20.0, y + 50.0, w - 40.0, 126.0], x + 18.0, y + 218.0),
        };
        if row.key.stage > 0 || row.key.kind != wheels::KIND {
            let k = if row.key.stage == 0 { 0.55 } else { 1.0 };
            if !part_art(p, &row.key.kind, row.key.stage, art, k) {
                slot_art(p, &row.key.kind, art, [(220.0 * k) as u8; 3]);
            }
        }
        let room = x + w - 14.0 - tx;
        // (its own part: the kind's name, since the line under it says Original)
        let name = match self.model.kind(&row.key.kind) {
            Some((_, k)) if row.key.stage == 0 => &k.name,
            _ => &row.name,
        };
        put(p, if low { "sub-ink" } else { "page-title" }, name, [tx, ty], Align::Left, room, None)?;
        let ty = ty + if low { 34.0 } else { 42.0 };
        let (st, who) = maker_words(p, "sub-ink", row, room)?;
        put(p, st, who, [tx, ty], Align::Left, room, Some(maker_color(row, c)))?;
        let mods: Vec<String> = row.mods.iter().map(Mod::text).collect();
        let foot = if mods.is_empty() && !low { row.note.clone() } else { mods.join(", ") };
        for (k, t) in wrap(p, "small-label", &foot, room)?.iter().take(if low { 1 } else { 2 }).enumerate() {
            p.text("small-label", t, [tx, ty + 38.0 + 30.0 * k as f32], Align::Left)?;
        }
        p.frame(r, color, 2.0);
        Ok(())
    }

    fn sheet_box(&self, p: &mut Page<'_>, c: &Colors, title: &str) -> Res<()> {
        p.rect(at::SHEET, c.black, None, false, Some(0.85))?;
        p.frame(at::SHEET, c.amber, 2.0);
        put(p, "panel-title", title, [at::X + at::PAD, at::TOP + 58.0], Align::Left, at::ROW_W - 2.0 * at::PAD, None)?;
        Ok(())
    }

    /// The wheels' question: its facts and two answers (0 and 2).
    pub(super) fn ask_sheet(
        &self,
        p: &mut Page<'_>,
        c: &Colors,
        title: &str,
        lines: &[(&str, String)],
        words: [&str; 2],
        answer: u8,
    ) -> Res<()> {
        self.sheet_box(p, c, title)?;
        let (x, right) = (at::X + at::PAD, at::X + at::ROW_W - at::PAD);
        for (k, (label, value)) in lines.iter().enumerate() {
            let y = at::TOP + 120.0 + 46.0 * k as f32;
            p.text("panel-body", label, [x, y], Align::Left)?;
            let room = right - x - p.width("panel-body", label)? - 24.0;
            put(p, "sub-ink", value, [right, y], Align::Right, room, None)?;
        }
        let [first, _, last] = Self::answer_rects();
        for (k, r, word) in [(0, first, words[0]), (2, last, words[1])] {
            self.button(p, c, r, word, answer == k, self.over(Hit::Answer(k)))?;
        }
        Ok(())
    }

    fn presets_sheet(&self, p: &mut Page<'_>, c: &Colors, line: u8, button: u8) -> Res<()> {
        self.sheet_box(p, c, "Presets of this car")?;
        for (l, b, r) in Self::slot_rects() {
            let lit = l == line && (l == 3 || b == button);
            let held = self.model.presets.get(usize::from(l)).is_some_and(Option::is_some);
            let word = match (l, b) {
                (3, _) => "Back to how it was on entering",
                (_, 0) => "Load",
                (_, 1) => "Save",
                _ => "Clear",
            };
            let open = if l == 3 { self.model.changed } else { b == 1 || held };
            if b == 0 && l < 3 {
                let y = p.mid_line("sub-ink", r[1], r[3])?;
                let st = if held { "sub-ink" } else { "small-label" };
                let room = at::SLOT_X - at::X - at::PAD - 10.0;
                put(p, st, &format!("Preset {}", l + 1), [at::X + at::PAD, y], Align::Left, room, None)?;
            }
            if open || lit {
                self.button(p, c, r, word, lit, self.over(Hit::Preset(l, b)))?;
            } else {
                p.rect(r, c.bar, None, false, Some(0.5))?;
                let y = p.mid_line("small-label", r[1], r[3])?;
                p.text("small-label", word, [r[0] + r[2] * 0.5, y], Align::Center)?;
            }
        }
        // what the lit preset holds
        if let Some(Some(what)) = self.model.presets.get(usize::from(line)) {
            for (k, t) in wrap(p, "note", what, at::ROW_W - 2.0 * at::PAD)?.iter().take(3).enumerate() {
                p.text("note", t, [at::X + at::PAD, at::TOP + 450.0 + 38.0 * k as f32], Align::Left)?;
            }
        }
        Ok(())
    }
}

/// A racing modification is shown as the car in it.
fn is_body(k: &Kind) -> bool {
    k.rows.iter().any(|r| !r.bodies.is_empty())
}

/// What a part that comes off is called in a line (`NA tune`).
fn kind_word(o: &super::Off, g: &super::Model) -> String {
    g.kind(&o.kind).map_or_else(|| o.name.clone(), |(_, k)| k.name.clone())
}

/// How much of the car's limit on graded parts is used.
fn used(limit: f32) -> String {
    if limit >= 1.0 { "Limit reached".into() } else { format!("Limit {:.0}% used", limit * 100.0) }
}

/// The power against the rpm in box `b`, now (gray when a part is compared, else amber) and with the part (amber), on one
/// scale.
fn power_graph(p: &mut Page<'_>, c: &Colors, b: [f32; 4], now: &PowerCurve, with: Option<&PowerCurve>) -> Res<()> {
    if now.points.len() < 2 {
        return Ok(());
    }
    p.rect(b, c.black, None, false, Some(0.6))?;
    let base = b[1] + 34.0;
    let with = with.filter(|w| w.points.len() >= 2);
    let word = if with.is_some() { "With it" } else { "Power now" };
    p.rect([b[0] + 20.0, base - 12.0, 28.0, 6.0], c.amber, None, false, None)?;
    p.text("small-label", word, [b[0] + 58.0, base], Align::Left)?;
    if with.is_some() {
        p.rect([b[0] + 220.0, base - 12.0, 28.0, 6.0], c.ink, None, false, None)?;
        p.text("small-label", "Now", [b[0] + 258.0, base], Align::Left)?;
    }
    let plot = [b[0] + 24.0, base + 24.0, b[2] - 48.0, b[3] - 98.0];
    let bottom = plot[1] + plot[3];
    let (mut lo, mut hi) = rpm_span(now);
    let mut top = now.peak_w[0];
    if let Some(w) = with {
        let (l, h) = rpm_span(w);
        (lo, hi) = (lo.min(l), hi.max(h));
        top = top.max(w.peak_w[0]);
    }
    let top = (top * 1.1).max(1.0);
    let xs = |rpm: f32| plot[0] + (rpm - lo) / (hi - lo) * plot[2];
    let ys = |v: f32| bottom - (v / top).clamp(0.0, 1.0) * plot[3];
    p.rect([plot[0], bottom, plot[2], 2.0], c.gray, None, false, None)?;
    rpm_axis(p, c, plot, (lo, hi))?;
    let mut line = |cv: &PowerCurve, w: f32, color| -> Res<()> {
        for q in cv.points.windows(2) {
            segment(p, [xs(q[0][0]), ys(q[0][1])], [xs(q[1][0]), ys(q[1][1])], w, color)?;
        }
        Ok(())
    };
    match with {
        Some(w) => {
            line(now, 3.0, c.ink)?;
            line(w, 5.0, c.amber)
        }
        None => line(now, 5.0, c.amber),
    }
}

/// The power in each gear against the speed, in box `b`.
fn gear_graph(p: &mut Page<'_>, c: &Colors, b: [f32; 4], g: &GearChart) -> Res<()> {
    let base = b[1] + 34.0;
    put(p, "small-label", &g.note, [b[0] + 20.0, base], Align::Left, b[2] - 30.0, None)?;
    let plot = [b[0] + 24.0, base + 24.0, b[2] - 48.0, b[3] - 98.0];
    let bottom = plot[1] + plot[3];
    let all = || g.gears.iter().flatten();
    let step = 50.0f32;
    let hi = (all().map(|q| q[0]).fold(0.0, f32::max) / step).ceil().max(1.0) * step;
    let top = (all().map(|q| q[1]).fold(0.0, f32::max) * 1.1).max(1.0);
    let xs = |v: f32| plot[0] + v / hi * plot[2];
    let ys = |v: f32| bottom - (v / top).clamp(0.0, 1.0) * plot[3];
    p.rect([plot[0], bottom, plot[2], 2.0], c.gray, None, false, None)?;
    let n = (hi / step).round() as i32;
    let every = 1 + n / if b[2] < 600.0 { 4 } else { 7 };
    let ticks: Vec<_> =
        (0..=n).map(|k| (xs(k as f32 * step), (k % every == 0).then(|| format!("{}", k * 50)))).collect();
    axis(p, c, plot, &ticks, &g.unit)?;
    for (k, gear) in g.gears.iter().enumerate() {
        let color = if k % 2 == 0 { c.amber } else { c.white };
        for q in gear.windows(2) {
            segment(p, [xs(q[0][0]), ys(q[0][1])], [xs(q[1][0]), ys(q[1][1])], 4.0, color)?;
        }
    }
    Ok(())
}
