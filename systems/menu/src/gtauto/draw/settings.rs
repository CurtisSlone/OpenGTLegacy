//! Drawing the Settings: the groups, a slider for each value, and the box that tells about the one under the cursor.

use super::super::settings::{BAR, HELP, VALUE_X};
use super::super::{Cell, SetRow};
use super::*;

impl GtAuto {
    pub(super) fn draw_settings(&self, p: &mut Page<'_>, c: &Colors) -> Res<()> {
        for (i, r) in self.tab_rects().into_iter().enumerate() {
            let Some(t) = self.model.sets.get(i) else { continue };
            let on = i == self.tab;
            let lit = on && self.on_tabs;
            if lit {
                p.rect(r, c.amber, Some(c.deep), false, None)?;
            } else {
                p.rect(r, c.black, None, false, Some(0.9))?;
            }
            if on {
                p.rect([r[0], r[1] + r[3] - 6.0, r[2], 6.0], c.amber, None, false, None)?;
            }
            if self.over(Hit::Tab(i)) {
                p.frame(r, c.amber, 2.0);
            }
            let st = if lit { "badge" } else if on { "accent-small" } else { "small-label" };
            let dim = (t.rows.is_empty() && !lit).then_some([110; 3]);
            let y = p.mid_line(st, r[1], r[3])?;
            put(p, st, &t.name, [r[0] + r[2] * 0.5, y], Align::Center, r[2] - 10.0, dim)?;
        }
        let Some(tab) = self.set_tab() else { return Ok(()) };
        for (i, r) in self.line_rects().into_iter().enumerate() {
            self.draw_setting(p, c, i, &tab.rows[i], r, tab.axles)?;
        }
        p.rect(HELP, c.black, None, false, Some(0.88))?;
        p.frame(HELP, c.amber, 2.0);
        let [x, y, w, _] = HELP;
        let art = [x + 14.0, y + 14.0, w - 28.0, 270.0];
        if self.model.gear_tab == Some(self.tab) && !self.model.gears.gears.is_empty() {
            gear_graph(p, c, art, &self.model.gears)?;
        } else {
            let name = match tab.opened_by.as_str() {
                "racing_modification" => "car-side",
                "lsd" | "transmission" => "car-top",
                _ => "car-front",
            };
            pictures::draw(p, name, Tone::Plain, art, Fit::Inside, [255; 3]);
        }
        let mut ly = y + 328.0;
        let mut say = |p: &mut Page<'_>, st: &str, t: &str, most: usize| -> Res<()> {
            for t in wrap(p, st, t, w - 36.0)?.iter().take(most) {
                p.text(st, t, [x + 18.0, ly], Align::Left)?;
                ly += 34.0;
            }
            ly += 8.0;
            Ok(())
        };
        if tab.rows.is_empty() {
            say(p, "panel-title", &tab.name, 1)?;
            return say(p, "sub", &tab.empty, 8);
        }
        let Some(row) = self.setting().filter(|_| !self.on_tabs) else {
            say(p, "panel-title", &tab.name, 1)?;
            return say(p, "sub", "The white tick is where the part came set. Start puts a setting back there.", 5);
        };
        let Some(v) = self.value() else { return Ok(()) };
        let side = if tab.axles && row.cells.len() > 1 { [", front", ", rear"][usize::from(v.at.min(1))] } else { "" };
        say(p, "panel-title", &row.name, 1)?;
        if !side.is_empty() {
            say(p, "small-label", &side[2..].replacen(['f', 'r'], if v.at == 0 { "F" } else { "R" }, 1), 1)?;
        }
        say(p, "sub-ink", &v.text, 1)?;
        say(p, "small-label", &format!("Came set at {}", v.came_text), 1)?;
        say(p, "small-label", &format!("{} to {}", v.least, v.most), 1)?;
        if let Some((_, _, g)) = v.wider {
            say(p, "small-label", &format!("The {} part opens the colored ends", g.name()), 2)?;
        }
        say(p, "sub", &row.help, 6)
    }

    /// A setting's line: its icon and name, then a slider for each value.
    fn draw_setting(&self, p: &mut Page<'_>, c: &Colors, i: usize, row: &SetRow, r: [f32; 4], axles: bool) -> Res<()> {
        let [x, y, w, h] = r;
        let on = i == self.line && !self.on_tabs;
        p.rect(r, if on { c.bar } else { c.black }, None, false, Some(0.9))?;
        let s = (h - 8.0).min(46.0);
        let icon = pictures::draw(p, &format!("set-{}", row.art), tone_of(row.art), [x + 10.0, y + (h - s) * 0.5, s, s], Fit::Inside, c.white);
        let tx = x + if icon { 66.0 } else { 20.0 };
        let color = on.then(|| p.color("gt2-value-yellow", [239, 173, 33]));
        let line = p.mid_line("sub-ink", y, h)?;
        let room = VALUE_X - tx - 6.0;
        let st = if p.width("sub-ink", &row.name)? > room { "small-label" } else { "sub-ink" };
        put(p, st, &row.name, [tx, line], Align::Left, room, color.or(Some(c.white)))?;
        for (k, v) in row.cells.iter().enumerate() {
            let b = Self::value_rect(r, k, row.cells.len());
            let lit = on && k == self.cell;
            if lit {
                let b = [b[0], b[1] + 1.0, b[2] - 2.0, b[3] - 2.0];
                p.rect(b, [70, 36, 6], None, false, Some(0.95))?;
                p.frame(b, c.amber, 2.0);
            } else if self.over(Hit::Bar(i, k)) {
                p.frame(b, c.gray, 2.0);
            }
            if axles && row.cells.len() > 1 {
                let y = p.mid_line("small-label", b[1], b[3])?;
                let color = lit.then_some(c.white);
                put(p, "small-label", ["Front", "Rear"][usize::from(v.at.min(1))], [b[0] + 10.0, y], Align::Left, 76.0, color)?;
            }
            self.slider(p, c, b, v, lit)?;
            let y = p.mid_line("sub-ink", b[1], b[3])?;
            let color = lit.then(|| p.color("gt2-value-yellow", [239, 173, 33]));
            put(p, "sub-ink", &v.text, [x + w - 12.0, y], Align::Right, x + w - 12.0 - BAR[0] - BAR[1] - 96.0, color)?;
        }
        Ok(())
    }

    /// The range with its ends, where the part came set (the white tick), and the knob.
    fn slider(&self, p: &mut Page<'_>, c: &Colors, b: [f32; 4], v: &Cell, lit: bool) -> Res<()> {
        let m = (b[1] + b[3] * 0.5).round();
        let y = p.mid_line("small-label", b[1], b[3])?;
        let [x0, w] = BAR;
        // (the unit stands with the value)
        let bare = |t: &str| t.split(' ').next().unwrap_or_default().to_string();
        put(p, "small-label", &bare(&v.least), [x0 - 12.0, y], Align::Right, 84.0, None)?;
        put(p, "small-label", &bare(&v.most), [x0 + w + 12.0, y], Align::Left, 84.0, None)?;
        let at = |n: i32| x0 + w * v.place(n);
        p.rect([x0, m - 7.0, w, 14.0], c.gray, None, false, None)?;
        if let Some((lo, hi, g)) = v.wider {
            let color = grade_color(g);
            p.rect([x0, m - 7.0, at(lo) - x0, 14.0], color, None, false, None)?;
            p.rect([at(hi), m - 7.0, x0 + w - at(hi), 14.0], color, None, false, None)?;
        }
        let (came, knob) = (at(v.came), at(v.value));
        let fill = if lit { c.amber } else { [150, 96, 20] };
        if came != knob {
            p.rect([came.min(knob), m - 7.0, (came - knob).abs(), 14.0], fill, None, false, None)?;
        }
        p.rect([came - 2.0, m - 16.0, 4.0, 32.0], c.white, None, false, None)?;
        let k = (b[3] * 0.5 - 2.0).min(19.0);
        p.rect([knob - 10.0, m - k, 20.0, 2.0 * k], c.black, None, false, None)?;
        p.rect([knob - 8.0, m - k + 2.0, 16.0, 2.0 * k - 4.0], if lit { [255; 3] } else { c.amber }, None, false, None)
    }
}

/// The control boxes' icons have lettering under them.
fn tone_of(art: &str) -> Tone {
    if matches!(art, "asc" | "tcs") { Tone::LightTop } else { Tone::Light }
}
