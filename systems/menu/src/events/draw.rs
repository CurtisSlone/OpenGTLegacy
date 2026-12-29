//! Drawing an event hall (its state is in the parent module).

use input::prompt::{CIRCLE, CROSS, L1_R1, SQUARE, TRIANGLE};
use std::path::PathBuf;
use std::sync::Arc;

use engine_render::{Quad2d, Renderer};

use super::{EventHall, Focus, Hall, Hit, ROWS, at};
use crate::arcade::{Outlines, outline, wrap};
use crate::dealers::CarPanel;
use crate::draw::page::{HINT_TOP, Page};
use crate::draw::{Assets, View};
use crate::layout::{Align, Layout};
use crate::list;
use crate::list::look::{Colors, RowText, two_line_row};
use crate::paint::Trim;
use crate::state::Menu;

type Res<T> = Result<T, String>;

impl EventHall {
    fn cursor(&self) -> Option<((f32, f32), bool)> {
        list::cursor(self.pointer_active && self.open, self.pointer, self.hover.is_some())
    }

    fn over(&self, h: Hit) -> bool {
        self.cursor().is_some() && self.hover == Some(h)
    }

    /// The page's frame in target pixels: the menu's background, side menu and top bar around the page.
    /// `roots`: the installed content opened by the draw side; `outlines`: the course outlines made so far.
    #[allow(clippy::too_many_arguments)]
    pub fn frame(
        &self,
        panel: &mut CarPanel,
        roots: &[(PathBuf, Arc<ovol::io::Ovol>)],
        outlines: &Outlines,
        r: &mut dyn Renderer,
        a: &mut Assets,
        l: &Layout,
        m: &Menu,
        now: f64,
        view: &View,
    ) -> Res<Vec<Quad2d>> {
        if let Some(c) = self.prize() {
            let ovol = c
                .root
                .as_ref()
                .and_then(|p| roots.iter().find(|(q, _)| q == p))
                .map(|(_, o)| &**o);
            panel.load_car(&c.id, &c.title, Trim::default(), ovol, self.since, r, a, l, now)?;
            panel.render(r, l, now)?;
        }
        let mut p = Page::new(r, a, l, view);
        p.background(m.scroll(now));
        let ghost = match self.model.hall {
            Hall::License => "LICENSES",
            h if h.is_league() => "LEAGUES",
            _ => "EVENTS",
        };
        p.ghost(ghost, at::X)?;
        self.draw(&mut p, panel, outlines)?;
        p.chrome(l.mode_of(m.page))?;
        Ok(p.finish(self.cursor()))
    }

    fn draw(&self, p: &mut Page<'_>, panel: &CarPanel, outlines: &Outlines) -> Res<()> {
        let c = Colors::of(p);
        let g = &*self.model;
        p.text("page-title", g.hall.title(), [at::X, at::TITLE_Y], Align::Left)?;
        let info = g.tabs.get(self.tab).map(|t| &t.info).filter(|i| !i.is_empty()).unwrap_or(&g.info);
        let info = p.fit("sub", info, at::W - 20.0)?;
        p.text("sub", &info, [at::X, at::INFO_Y], Align::Left)?;
        p.rect(at::BACK, c.bar, None, false, Some(0.9))?;
        p.frame(at::BACK, if self.over(Hit::Back) { c.red } else { c.amber }, 2.0);
        let y = p.mid_line("sub-ink", at::BACK[1], at::BACK[3])?;
        p.text("sub-ink", "Back", [at::BACK[0] + at::BACK[2] * 0.5, y], Align::Center)?;
        if let Some(t) = g.tabs.get(self.tab).filter(|_| self.has_titles()) {
            p.rect(at::GAME, c.bar, None, false, Some(0.9))?;
            p.frame(at::GAME, if self.over(Hit::Game) { c.red } else { c.amber }, 2.0);
            let y = p.mid_line("sub-ink", at::GAME[1], at::GAME[3])?;
            p.text("sub-ink", &t.game, [at::GAME[0] + at::GAME[2] * 0.5, y], Align::Center)?;
        }
        if let Some(why) = &g.empty {
            let mut y = at::TOP + 40.0;
            for line in wrap(p, "panel-body", why, at::ROW_W)? {
                p.text("panel-body", &line, [at::X, y], Align::Left)?;
                y += 40.0;
            }
            return p.hint_bar(&[(CIRCLE, "Back")], at::HINTS_RIGHT, HINT_TOP, at::HINTS_MIN_W);
        }
        self.tabs_strip(p, &c)?;
        for (i, rect) in self.row_rects() {
            let row = &self.rows()[i];
            let on = i == self.sel;
            let text = RowText {
                name: &row.name,
                top_right: &row.best,
                sub: &row.sub,
                bottom_right: &row.license,
            };
            two_line_row(p, rect, &text, on, on && self.focus == Focus::List, row.won)?;
        }
        ROWS.scrollbar(p, at::X + at::ROW_W + 8.0, self.top, self.rows().len())?;
        self.picture(p, &c, panel, outlines)?;
        self.facts(p)?;
        let mut hints = vec![];
        if self.shown().len() > 1 {
            hints.push(("Left / Right", "Page"));
        }
        if g.hall.is_league() && self.rows().len() > ROWS.vis() {
            hints.push((L1_R1, "Skip"));
        }
        if self.has_titles() {
            hints.push((SQUARE, if g.hall.is_league() { "Next game" } else { "Next title" }));
        }
        if self.row().is_some_and(|r| r.cars.len() > 1) {
            hints.push((TRIANGLE, if g.hall == Hall::License { "Next car" } else { "Next prize car" }));
        }
        if self.row().is_some_and(|r| r.refused.is_none()) {
            if g.hall == Hall::License {
                hints.push((SQUARE, "Demonstration"));
            }
            hints.push((CROSS, if g.hall == Hall::License { "Start" } else { "Enter" }));
        }
        hints.push((CIRCLE, "Back"));
        p.hint_bar(&hints, at::HINTS_RIGHT, HINT_TOP, at::HINTS_MIN_W)
    }

    fn tabs_strip(&self, p: &mut Page<'_>, c: &Colors) -> Res<()> {
        for (i, r) in self.tab_rects() {
            let on = i == self.tab;
            let lit = on && self.focus == Focus::Tabs;
            if lit {
                p.rect(r, c.amber, Some(c.deep), false, None)?;
            } else {
                p.rect(r, c.bar, None, false, Some(0.9))?;
            }
            if on {
                p.rect([r[0], r[1] + r[3] - 6.0, r[2], 6.0], c.amber, None, false, None)?;
            }
            if self.over(Hit::Tab(i)) {
                p.frame(r, c.red, 2.0);
            }
            let st = if lit { "badge" } else { "small-label" };
            let word = p.fit(st, &self.model.tabs[i].name, r[2] - 10.0)?;
            let y = p.mid_line(st, r[1], r[3])?;
            p.text(st, &word, [r[0] + r[2] * 0.5, y], Align::Center)?;
        }
        Ok(())
    }

    /// The prize car turning with the course in the corner, or the course alone.
    fn picture(&self, p: &mut Page<'_>, c: &Colors, panel: &CarPanel, outlines: &Outlines) -> Res<()> {
        let r = at::PANEL;
        p.rect(r, c.black, None, false, Some(0.85))?;
        let course = self.row().and_then(|x| x.course.as_deref());
        match self.prize() {
            Some(car) => {
                let idle = if car.root.is_none() { "This car is not installed" } else { "Loading..." };
                panel.draw(p, r, Some(&car.id), idle)?;
                if let Some(id) = course {
                    p.rect(at::CORNER, c.black, None, false, Some(0.6))?;
                    outline(p, c, id, at::CORNER, outlines, c.white, 2)?;
                }
                // the prize car's name along the foot
                let foot = [r[0] + 2.0, r[1] + r[3] - 52.0, r[2] - 4.0, 50.0];
                p.rect(foot, c.black, None, false, Some(0.6))?;
                let y = p.mid_line("sub-ink", foot[1], foot[3])?;
                let word = match car.label.as_str() {
                    "" if car.given => "Won: ",
                    "" => "Prize: ",
                    label => label,
                };
                let name = p.fit_car("sub-ink", &car.name, "", r[2] - 40.0 - p.width("sub-ink", word)?)?;
                let t = format!("{word}{name}");
                p.text("sub-ink", &t, [r[0] + 20.0, y], Align::Left)?;
            }
            None => match course {
                Some(id) => outline(p, c, id, [r[0] + 60.0, r[1] + 30.0, r[2] - 120.0, r[3] - 60.0], outlines, c.white, 4)?,
                None => {
                    let y = p.mid_line("sub", r[1], r[3])?;
                    let t = "The course is drawn at the start";
                    p.text("sub", t, [r[0] + r[2] * 0.5, y], Align::Center)?;
                }
            },
        }
        // the part it gives, along the foot or over the car's name
        if let Some(part) = self.row().map(|x| &x.part).filter(|t| !t.is_empty()) {
            let up = if self.prize().is_some() { 102.0 } else { 52.0 };
            let foot = [r[0] + 2.0, r[1] + r[3] - up, r[2] - 4.0, 50.0];
            p.rect(foot, c.black, None, false, Some(0.6))?;
            let y = p.mid_line("sub-ink", foot[1], foot[3])?;
            let t = p.fit("sub-ink", part, r[2] - 40.0)?;
            p.text("sub-ink", &t, [r[0] + 20.0, y], Align::Left)?;
        }
        p.frame(r, if self.over(Hit::Picture) { c.red } else { c.amber }, 2.0);
        Ok(())
    }

    /// Under the picture: what the event asks for and pays, then why the car cannot enter.
    fn facts(&self, p: &mut Page<'_>) -> Res<()> {
        let Some(row) = self.row() else { return Ok(()) };
        let (x, w) = (at::PANEL[0], at::PANEL[2]);
        // (a value too long for its line goes on in the next one at a comma, while there are lines)
        let room = x + w - 14.0 - at::FACT_X;
        let mut facts: Vec<(&str, &str)> = row.facts.iter().take(at::FACTS).map(|(l, t)| (l.as_str(), t.as_str())).collect();
        let mut k = 0;
        while k < facts.len() && facts.len() < at::FACTS {
            let (label, text) = facts[k];
            if p.width("panel-body", text)? > room {
                let mut cut = None;
                for (i, _) in text.match_indices(", ") {
                    if p.width("panel-body", &text[..=i])? <= room {
                        cut = Some(i);
                    }
                }
                if let Some(i) = cut {
                    facts[k] = (label, &text[..=i]);
                    facts.insert(k + 1, ("", &text[i + 2..]));
                }
            }
            k += 1;
        }
        if !self.model.physics.is_empty() {
            facts.push(("Physics", &self.model.physics));
        }
        let lines = facts.len() + usize::from(row.refused.is_some());
        // (closer together when there are more than fit over the hints)
        let step = at::FACT_STEP.min((at::FACTS_H - 18.0) / lines.max(1) as f32);
        if lines > 0 {
            let black = Colors::of(p).black;
            let box_ = [x, at::PANEL[1] + at::PANEL[3] + 4.0, w, step * lines as f32 + 18.0];
            p.rect(box_, black, None, false, Some(0.75))?;
        }
        let (x, w) = (x + 14.0, w - 28.0);
        let mut y = at::PANEL[1] + at::PANEL[3] + 40.0;
        for (label, text) in facts {
            p.text("small-label", label, [x, y], Align::Left)?;
            let t = p.fit("panel-body", text, room)?;
            p.text("panel-body", &t, [at::FACT_X, y], Align::Left)?;
            y += step;
        }
        if let Some(why) = &row.refused {
            let t = p.fit("accent-small", why, w)?;
            p.text("accent-small", &t, [x, y + 4.0], Align::Left)?;
        }
        Ok(())
    }
}
