//! Drawing the Installed page: the slots, the parts owned for the one under the cursor, and the loose parts' line.

use super::super::State;
use super::super::installed::{OWN_H, OWN_VIS, PANEL};
use super::*;

/// A long name of a slot in the three columns' room, whole instead of cut.
fn short(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "brake_controller" => "Brake control",
        "weight_reduction" => "Weight",
        "racing_modification" => "Racing mod",
        "exhaust_manifold" => "Manifold",
        _ => return None,
    })
}

impl GtAuto {
    pub(super) fn draw_installed(&self, p: &mut Page<'_>, c: &Colors) -> Res<()> {
        for (i, r) in self.slot_boxes() {
            match self.model.kinds.get(i) {
                Some(k) => self.draw_slot(p, c, i, k, r)?,
                None => self.draw_loose(p, c, i, r)?,
            }
        }
        self.draw_own(p, c)
    }

    /// A slot's box: filled while the cursor is on it, framed while it is in its list.
    fn slot_box(&self, p: &mut Page<'_>, c: &Colors, i: usize, r: [f32; 4], dim: bool) -> Res<bool> {
        let on = i == self.inst.slot;
        let lit = on && !self.inst.inside;
        if lit {
            p.rect(r, c.amber, Some(c.deep), false, None)?;
        } else {
            p.rect(r, if on { [40; 3] } else { c.black }, None, false, Some(if dim { 0.6 } else { 0.86 }))?;
        }
        if on && !lit || self.over(Hit::Slot(i)) {
            p.frame(r, if on { [255; 3] } else { c.amber }, 2.0);
        }
        Ok(lit)
    }

    fn draw_slot(&self, p: &mut Page<'_>, c: &Colors, i: usize, k: &Kind, r: [f32; 4]) -> Res<()> {
        let [x, y, w, h] = r;
        let on = k.on().filter(|_| k.offered);
        let lit = self.slot_box(p, c, i, r, !k.offered)?;
        p.rect([x, y, 7.0, h], on.map_or([60; 3], edge_color), None, false, None)?;
        let ink = if lit { c.black } else if k.offered { c.white } else { [100; 3] };
        slot_art(p, &k.id, [x + 14.0, y + (h - 46.0) * 0.5, 46.0, 46.0], ink);
        // (the two kinds of letters sit on their line differently: each has its own place, off the box's edges)
        let a = y + 28.0;
        let (small, big) = if lit { ("badge", "sub-black") } else { ("small-label", "sub-ink") };
        let spare = self.spares(i);
        let room = w - if spare > 0 { 130.0 } else { 80.0 };
        let name = if p.width(small, &k.name)? <= room { k.name.as_str() } else { short(&k.id).unwrap_or(&k.name) };
        put(p, small, name, [x + 70.0, a], Align::Left, room, None)?;
        if spare > 0 {
            p.text(if lit { "badge" } else { "accent-small" }, &format!("+{spare}"), [x + w - 12.0, a], Align::Right)?;
        }
        match on {
            None => {
                put(p, big, "Not offered", [x + 70.0, y + h - 8.0], Align::Left, w - 80.0, (!lit).then_some([120; 3]))?;
            }
            Some(r) => {
                let plain = r.key.stage == 0;
                let color = if lit { c.black } else if plain { c.ink } else { c.white };
                let stage = if plain || r.stage.is_empty() { String::new() } else { format!("{}, ", r.stage) };
                // (a long stage and maker go in the narrow letters)
                let narrow = p.width(big, &stage)? + p.width(big, &r.maker)? + 4.0 > w - 80.0;
                let small = if lit { "badge" } else { "small-label" };
                let room = w - 84.0 - p.width(small, &stage)?;
                let who = if narrow { maker_words(p, small, r, room)?.1 } else { &r.maker };
                // (a one-off's own name before its stage, which the box beside says)
                let stage = if r.grade == Grade::OneOff && narrow && p.width(small, who)? > room { String::new() } else { stage };
                // (a maker that does not fit beside the stage is left to that box too)
                let alone = narrow && !stage.is_empty() && p.width(small, who)? > room;
                let stage = if alone { stage.trim_end_matches(", ").to_string() } else { stage };
                let big = if narrow { small } else { big };
                let b = y + h - if narrow { 5.0 } else { 8.0 };
                let sw = match stage.as_str() {
                    "" => 0.0,
                    s => put(p, big, s, [x + 70.0, b], Align::Left, w - 80.0, Some(color))? + 4.0,
                };
                let color = if lit || plain { color } else { maker_color(r, c) };
                if !alone && w - 80.0 - sw > 30.0 {
                    put(p, big, who, [x + 70.0 + sw, b], Align::Left, w - 80.0 - sw, Some(color))?;
                }
            }
        }
        Ok(())
    }

    /// The loose parts that do not fit this car, in a line under the slots.
    fn draw_loose(&self, p: &mut Page<'_>, c: &Colors, i: usize, r: [f32; 4]) -> Res<()> {
        let [x, y, w, h] = r;
        let lit = self.slot_box(p, c, i, r, false)?;
        p.rect([x, y, 7.0, h], c.ink, None, false, None)?;
        let n = self.model.loose.len();
        let t = format!("{n} loose {} for other cars", if n == 1 { "part" } else { "parts" });
        let line = p.mid_line("sub-ink", y, h)?;
        let st = if lit { "sub-black" } else { "sub-ink" };
        put(p, st, &t, [x + 20.0, line], Align::Left, w * 0.6, None)?;
        let st = if lit { "badge" } else { "small-label" };
        put(p, st, "Open them to sell", [x + w - 14.0, line], Align::Right, w * 0.38, None)?;
        Ok(())
    }

    /// The parts owned for the slot.
    fn draw_own(&self, p: &mut Page<'_>, c: &Colors) -> Res<()> {
        let [x, y, w, h] = PANEL;
        p.rect(PANEL, c.black, None, false, Some(0.88))?;
        p.frame(PANEL, c.amber, 2.0);
        let kind = self.model.kinds.get(self.inst.slot);
        let (name, under) = match kind {
            Some(k) => (k.name.as_str(), "Your parts for this car"),
            None => ("Loose parts", "They do not fit this car"),
        };
        put(p, "panel-title", name, [x + 18.0, y + 46.0], Align::Left, w - 30.0, None)?;
        put(p, "small-label", under, [x + 18.0, y + 80.0], Align::Left, w - 30.0, None)?;
        let left = x + 18.0;
        let mut text = y + 98.0;
        if let Some(k) = kind {
            if !k.offered {
                for t in wrap(p, "sub", "The shops sell none for this car.", w - 36.0)? {
                    text += 34.0;
                    p.text("sub", &t, [left, text], Align::Left)?;
                }
                return Ok(());
            }
            if k.id == wheels::KIND {
                if let Some(r) = k.on() {
                    put(p, "sub-ink", &r.maker, [left, text + 34.0], Align::Left, w - 36.0, None)?;
                    put(p, "sub", &r.sub, [left, text + 72.0], Align::Left, w - 36.0, None)?;
                }
                return Ok(());
            }
        }
        let rows = self.own_rows(self.inst.slot);
        for (i, r) in self.own_rects() {
            let row = rows[i];
            let on = self.inst.inside && i == self.inst.sel;
            let [rx, ry, rw, rh] = r;
            p.rect(r, if on { [44; 3] } else { c.bar }, None, false, None)?;
            p.rect([rx, ry, 7.0, rh], edge_color(row), None, false, None)?;
            // (two of one maker and stage: their first modifier tells them apart)
            let twin = row.key.stage > 0
                && rows.iter().filter(|o| o.stage == row.stage && o.maker == row.maker && o.name == row.name).count() > 1;
            let told = row.mods.first().filter(|_| twin).map(Mod::text);
            let state = match row.state {
                State::Fitted => ("accent-small", "ON CAR".to_string()),
                _ if kind.is_none() => ("small-label", row.sell.map(cr).unwrap_or_default()),
                _ if told.is_some() => ("small-label", told.unwrap_or_default()),
                // what it would make of the car: the figure that moves
                _ => match (0..2).find(|k| row.figures[*k] != self.model.figures[*k]) {
                    Some(k) => ("small-label", row.figures[k].clone()),
                    None => ("small-label", "Owned".into()),
                },
            };
            let sw = p.width(state.0, &state.1)?;
            p.text(state.0, &state.1, [rx + rw - 12.0, ry + 32.0], Align::Right)?;
            let first = match (kind, row.key.stage) {
                (None, _) => row.name.clone(),
                (_, 0) => "Original".into(),
                // (a kind with one part has no stages: the grid's word for its column)
                _ if row.stage.is_empty() => "Upgrade".into(),
                _ => row.stage.clone(),
            };
            put(p, "sub-ink", &first, [rx + 20.0, ry + 33.0], Align::Left, rw - sw - 44.0, None)?;
            if row.key.stage > 0 {
                let cw = chip(p, row.grade, rx + rw - 12.0, ry + 42.0)?;
                let (st, who) = maker_words(p, "sub-ink", row, rw - cw - 44.0)?;
                put(p, st, who, [rx + 20.0, ry + 66.0], Align::Left, rw - cw - 44.0, Some(maker_color(row, c)))?;
            }
            if on {
                p.frame(r, [255; 3], 4.0);
            } else if self.over(Hit::Own(i)) {
                p.frame(r, c.amber, 2.0);
            }
            text = ry + OWN_H;
        }
        let y0 = PANEL[1] + 98.0;
        scrollbar(p, x + w - 9.0, y0, 84.0 * OWN_VIS as f32 - 6.0, self.own_top(), OWN_VIS, rows.len())?;
        // the part under the cursor, else the one on the car
        let end = y + h - 14.0;
        let Some(row) = self.own_row().or(kind.and_then(Kind::on)) else { return Ok(()) };
        let mut ly = text + 34.0;
        let mut line = |p: &mut Page<'_>, st: &str, t: &str, color: Option<Rgb>| -> Res<()> {
            for t in wrap(p, st, t, w - 36.0)? {
                if ly <= end {
                    put(p, st, &t, [left, ly], Align::Left, w - 36.0, color)?;
                    ly += 32.0;
                }
            }
            Ok(())
        };
        if let State::Blocked(why) = &row.state {
            line(p, "small-label", why, Some(WARN))?;
        }
        if row.state != State::Fitted && kind.is_some() {
            for k in 0..2 {
                if row.figures[k] != self.model.figures[k] {
                    line(p, "sub", &format!("{} to {}", self.model.figures[k], row.figures[k]), None)?;
                }
            }
            for o in &row.off {
                line(p, "small-label", &format!("Takes off: {} ({})", o.name, o.maker), Some(WARN))?;
            }
        }
        for m in &row.mods {
            line(p, "sub", &m.text(), None)?;
        }
        if let Some(k) = &row.kit {
            line(p, "small-label", &k.title, None)?;
            for (t, got) in &k.bonuses {
                line(p, if *got { "accent-small" } else { "small-label" }, t, None)?;
            }
        }
        line(p, "small-label", &row.note, None)?;
        if let Some(s) = row.sell {
            line(p, "small-label", &format!("Sells for {}", cr(s)), None)?;
        }
        line(p, "small-label", &row.serial, None)
    }
}
