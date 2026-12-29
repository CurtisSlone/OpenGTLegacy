//! Drawing the Shop: the tiles, a kind's stages and makers with the part under the cursor, and the lists.

use super::super::shop::{ART_W, Grid, HEAD, Level, NAME_W, SUB, WARN_H};
use super::super::{Category, State, Which};
use super::*;

/// What a cell of the part page says, and how it looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Look {
    On,
    Own,
    Sale,
    /// A stage not reached yet.
    Yet,
    Dim,
}

/// The words of a cell with these parts, longest first, and its look.
fn cell_words(parts: &[&PartRow]) -> (Vec<String>, Look) {
    let n = parts.len();
    let on = parts.iter().any(|r| r.state == State::Fitted);
    if let Some(needs) = parts.iter().map(|r| &r.needs).min_by_key(|n| n.len()).filter(|n| !n.is_empty()) {
        // (the next one to get, when they do not all fit)
        let all: Vec<String> = needs.iter().map(u8::to_string).collect();
        return (vec![format!("Needs {}", all.join(", ")), format!("Needs {}", needs[0])], Look::Yet);
    }
    match parts {
        [] => (vec!["-".into()], Look::Dim),
        [r] => match &r.state {
            State::Fitted if r.for_good => (vec!["FOR GOOD".into(), "ON CAR".into()], Look::On),
            State::Fitted => (vec!["ON CAR".into()], Look::On),
            State::Under => (vec!["Under it".into(), "Under".into()], Look::Own),
            State::Owned => (vec!["Owned".into()], Look::Own),
            State::ForSale => (vec![thousands(r.price)], Look::Sale),
            State::Blocked(_) if matches!(r.key.which, Which::Owned(_)) => (vec!["Owned".into()], Look::Own),
            State::Blocked(_) if r.price > 0 => (vec![thousands(r.price)], Look::Dim),
            State::Blocked(_) | State::Opens => (vec!["-".into()], Look::Dim),
        },
        _ if on => (vec![format!("ON CAR +{}", n - 1), format!("ON +{}", n - 1)], Look::On),
        _ => {
            let sale = parts.iter().filter(|r| matches!(r.key.which, Which::Stock(_))).count();
            match sale {
                0 => (vec![format!("{n} owned")], Look::Own),
                s if s == n => (vec![format!("{n} for sale"), format!("{n} parts")], Look::Sale),
                s if n - s == 1 => (vec![format!("Owned +{s}"), format!("{n} parts")], Look::Own),
                s => (vec![format!("{} owned +{s}", n - s), format!("{n} parts")], Look::Own),
            }
        }
    }
}

/// A part's state in a word (a price for one for sale).
fn state_word(r: &PartRow) -> String {
    match &r.state {
        State::Fitted => "ON CAR".into(),
        State::Under => "Under the one on the car".into(),
        State::Owned => "Owned".into(),
        State::Blocked(_) if matches!(r.key.which, Which::Owned(_)) => "Owned".into(),
        State::Blocked(_) if r.price == 0 => String::new(),
        State::Blocked(_) | State::ForSale => cr(r.price),
        State::Opens => String::new(),
    }
}

/// `2 owned, 1 for sale`: the parts beside the one on the car, and the makers' parts on sale.
fn counts<'a>(rows: impl Iterator<Item = &'a PartRow>) -> String {
    let (mut own, mut sale) = (0, 0);
    for r in rows {
        match (&r.state, &r.key.which) {
            (State::Owned, _) if r.key.stage > 0 => own += 1,
            (_, Which::Stock(_)) => sale += 1,
            _ => {}
        }
    }
    let say = |n: i32, w: &str| (n > 0).then(|| format!("{n} {w}"));
    [say(own, "owned"), say(sale, "for sale")].into_iter().flatten().collect::<Vec<_>>().join(", ")
}

/// The category's photo over `r`: GT3's, else GT2's background of it.
fn category_photo(p: &mut Page<'_>, id: &str, r: [f32; 4], k: f32) -> bool {
    let name = match id {
        "muffler" => "engine",
        "brakes" | "suspension" => "chassis",
        "others" => "cabin",
        id => id,
    };
    pictures::photo(p, &format!("photo-{name}"), Tone::Photo, r, k)
        || pictures::photo(p, &format!("back-{id}"), Tone::Back, r, k)
}

impl GtAuto {
    fn category(&self) -> Option<&Category> {
        self.model.cats.get(self.shop.tile)
    }

    /// The Shop's pages' dark photo.
    pub(super) fn shop_photo(&self, p: &mut Page<'_>) -> bool {
        match (self.shop.level, self.category()) {
            (Level::Kinds, Some(c)) => {
                pictures::photo(p, &format!("back-{}", c.id), Tone::Back, ROOM, 0.46) || category_photo(p, &c.id, ROOM, 0.3)
            }
            (Level::Part, Some(c)) => category_photo(p, &c.id, ROOM, 0.28),
            (Level::Cats, _) => pictures::photo(p, "back-shop", Tone::Back, ROOM, 0.45),
            _ => pictures::photo(p, "back-shop", Tone::Back, ROOM, 0.34),
        }
    }

    pub(super) fn draw_shop(&self, p: &mut Page<'_>, c: &Colors, panel: &CarPanel) -> Res<()> {
        match self.shop.level {
            Level::Cats => self.draw_cats(p, c),
            Level::Kinds => self.draw_kinds(p, c),
            Level::Part => self.draw_part(p, c, panel),
            Level::New | Level::Kits => self.draw_list(p, c),
        }
    }

    /// A tile's frame: white and thick around the cursor.
    fn tile_frame(p: &mut Page<'_>, c: &Colors, r: [f32; 4], on: bool) {
        p.frame(r, if on { [255; 3] } else { c.amber }, if on { 5.0 } else { 2.0 });
    }

    fn draw_cats(&self, p: &mut Page<'_>, c: &Colors) -> Res<()> {
        let g = &*self.model;
        for (i, r) in self.tile_rects() {
            let on = i == self.shop.tile;
            let [x, y, w, h] = r;
            let Some(cat) = g.cats.get(i) else {
                // the bars
                let (word, line) = if i == g.cats.len() { self.new_parts() } else { ("Kits", self.kits_line()) };
                p.rect(r, c.bar, None, false, Some(0.95))?;
                put(p, "sub-ink", word, [x + 20.0, y + 36.0], Align::Left, w - 40.0, on.then_some(c.amber))?;
                put(p, "sub", &line, [x + 20.0, y + 70.0], Align::Left, w - 40.0, Some(c.ink))?;
                Self::tile_frame(p, c, r, on);
                continue;
            };
            let open = self.tile_open(i);
            p.rect(r, DARK, None, false, Some(0.9))?;
            category_photo(p, &cat.id, r, if !open { 0.2 } else if on { 0.8 } else { 0.55 });
            p.rect([x, y + h - 124.0, w, 124.0], c.black, None, false, Some(0.72))?;
            let icon = [x + 14.0, y + 14.0, 78.0, 96.0];
            pictures::draw(p, &format!("icon-{}", cat.id), Tone::Plain, icon, Fit::Inside, [if open { 255 } else { 90 }; 3]);
            let kinds = || cat.kinds.iter().filter_map(|k| g.kinds.get(*k));
            let offered: Vec<&Kind> = kinds().filter(|k| k.offered).collect();
            let what = match &offered[..] {
                [] => "Not offered".to_string(),
                // (a long stage and maker: the maker alone)
                [one] if cat.kinds.len() == 1 => match one.on() {
                    Some(r) if p.width("sub", &r.title())? > w - 30.0 => maker_words(p, "sub", r, w - 30.0)?.1.to_string(),
                    r => r.map(PartRow::title).unwrap_or_default(),
                },
                all => {
                    let up = all.iter().filter(|k| k.on().is_some_and(|r| r.key.stage > 0)).count();
                    format!("{up} of {} upgraded", all.len())
                }
            };
            let st = if on { "panel-title" } else { "page-title" };
            let st = if p.width(st, &cat.name)? > w - 30.0 { "sub-ink" } else { st };
            put(p, st, &cat.name, [x + 16.0, y + h - 82.0], Align::Left, w - 30.0, (!open).then_some(c.ink))?;
            put(p, "sub", &what, [x + 16.0, y + h - 50.0], Align::Left, w - 30.0, None)?;
            put(p, "small-label", &counts(kinds().flat_map(|k| &k.rows)), [x + 16.0, y + h - 11.0], Align::Left, w - 30.0, None)?;
            Self::tile_frame(p, c, r, on);
        }
        Ok(())
    }

    /// The new parts' bar.
    fn new_parts(&self) -> (&'static str, String) {
        let n = self.model.fresh().count() - usize::from(self.model.one_off.is_some());
        let once = self.model.fresh().next().is_some_and(|r| r.grade == Grade::OneOff);
        let some = match n - usize::from(once && self.model.one_off.is_none()) {
            0 if once => "A one-off.".to_string(),
            0 => "None for this car.".to_string(),
            n if once => format!("{n} and a one-off."),
            n => format!("{n} for this car."),
        };
        let when = match self.model.days {
            Some(1) => " New ones in 1 day".to_string(),
            Some(d) => format!(" New ones in {d} days"),
            None => String::new(),
        };
        ("New parts", some + &when)
    }

    fn kits_line(&self) -> String {
        let mine = |r: &&PartRow| matches!(r.state, State::Fitted | State::Owned);
        match self.model.kits.iter().filter(mine).count() {
            0 => "Sets, and where their parts come from".into(),
            n => format!("{n} of {} parts yours", self.model.kits.len()),
        }
    }

    fn draw_kinds(&self, p: &mut Page<'_>, c: &Colors) -> Res<()> {
        let Some(cat) = self.category() else { return Ok(()) };
        let all: Vec<&Kind> = cat.kinds.iter().filter_map(|k| self.model.kinds.get(*k)).collect();
        let offered = all.iter().filter(|k| k.offered).count();
        let up = all.iter().filter(|k| k.offered && k.on().is_some_and(|r| r.key.stage > 0)).count();
        self.heading(p, Some(&cat.id), &cat.name, &format!("{up} of {offered} upgraded"))?;
        for (i, (k, r)) in all.iter().zip(self.sub_rects()).enumerate() {
            let on = i == self.shop.sub;
            let [x, y, w, h] = r;
            p.rect(r, DARK, None, false, Some(0.86))?;
            let row = k.on();
            let art = [x + 20.0, y + 8.0, w - 40.0, 168.0];
            let light = if !k.offered { 0.3 } else if on { 1.0 } else { 0.8 };
            if !part_art(p, &k.id, row.map_or(1, |r| r.key.stage), art, light) {
                slot_art(p, &k.id, art, [(220.0 * light) as u8; 3]);
            }
            p.rect([x, y + 180.0, w, h - 180.0], c.black, None, false, Some(0.78))?;
            let st = if on { "panel-title" } else { "page-title" };
            let st = if p.width(st, &k.name)? > w - 30.0 { "sub-ink" } else { st };
            put(p, st, &k.name, [x + 16.0, y + 222.0], Align::Left, w - 30.0, (!k.offered).then_some(c.ink))?;
            match row.filter(|_| k.offered) {
                None => {
                    let no = if w < SUB[0] { "Not offered" } else { "Not offered for this car" };
                    put(p, "sub", no, [x + 16.0, y + 260.0], Align::Left, w - 30.0, Some(c.ink))?;
                }
                Some(r) => {
                    let mut room = w - 32.0;
                    if r.key.stage > 0 && k.id != wheels::KIND {
                        room -= chip(p, r.grade, x + w - 16.0, y + 237.0)? + 12.0;
                    }
                    self.stage_and_maker(p, c, r, [x + 16.0, y + 260.0], room)?;
                }
            }
            put(p, "small-label", &counts(k.rows.iter()), [x + 16.0, y + 298.0], Align::Left, w - 30.0, None)?;
            Self::tile_frame(p, c, r, on);
        }
        Ok(())
    }

    /// `Stage 3  Corvane`, the maker in its grade's color.
    fn stage_and_maker(&self, p: &mut Page<'_>, c: &Colors, r: &PartRow, [x, y]: [f32; 2], room: f32) -> Res<()> {
        let (stage, maker) = match (r.stage.as_str(), r.grade) {
            // (GT2's own part has its badge)
            (s, Grade::Standard) if !s.is_empty() && r.key.stage > 0 => (s, ""),
            (s, _) => (s, r.maker.as_str()),
        };
        let w = match stage {
            "" => 0.0,
            s => put(p, "sub", s, [x, y], Align::Left, room, None)? + 16.0,
        };
        if room - w > 40.0 {
            let (st, maker) = if maker.is_empty() { ("sub-ink", maker) } else { maker_words(p, "sub-ink", r, room - w)? };
            put(p, st, maker, [x + w, y], Align::Left, room - w, Some(maker_color(r, c)))?;
        }
        Ok(())
    }

    fn draw_part(&self, p: &mut Page<'_>, c: &Colors, panel: &CarPanel) -> Res<()> {
        let Some(k) = self.page_kind() else { return Ok(()) };
        let g = Grid::of(k);
        let icon = self.category().map(|c| c.id.as_str());
        self.heading(p, icon, &k.name, "")?;
        if let Some(on) = k.on() {
            let r = [1130.0, 268.0, 750.0, 62.0];
            p.rect(r, c.black, None, false, Some(0.8))?;
            p.frame(r, c.amber, 2.0);
            let y = p.mid_line("small-label", r[1], r[3])?;
            p.text("small-label", "ON THE CAR", [r[0] + 16.0, y], Align::Left)?;
            let x = r[0] + 36.0 + p.width("small-label", "ON THE CAR")?;
            let mut room = r[0] + r[2] - 16.0 - x;
            if on.key.stage > 0 {
                room -= chip(p, on.grade, r[0] + r[2] - 14.0, r[1] + 16.0)? + 14.0;
            }
            let y = p.mid_line("sub-ink", r[1], r[3])?;
            self.stage_and_maker(p, c, on, [x, y], room)?;
        }
        self.draw_grid(p, c, k, &g)?;
        let (top, off) = self.detail_y(&g);
        if let Some(off) = off {
            let r = [at::X, g.bottom(), at::W, WARN_H];
            p.rect(r, [90, 30, 10], None, false, Some(0.95))?;
            p.frame(r, WARN, 2.0);
            let all: Vec<String> = off.iter().map(|o| format!("{} ({})", o.name, o.maker)).collect();
            let t = format!("Fitting one takes {} off: {}.", if off.len() > 1 { "these" } else { "this" }, all.join(" and "));
            let y = p.mid_line("sub-ink", r[1], r[3])?;
            put(p, "sub-ink", &t, [r[0] + 20.0, y], Align::Left, r[2] - 40.0, None)?;
        }
        let h = at::BOTTOM - top;
        let body = is_body(k);
        let art = if body {
            let k = (h / at::PANEL[3]).min(1.0);
            [at::X, top, at::PANEL[2] * k, at::PANEL[3] * k]
        } else {
            [at::X, top, ART_W, h]
        };
        let part = self.part();
        if body {
            self.picture(p, c, panel, art)?;
        } else {
            p.rect(art, DARK, None, false, Some(0.9))?;
            if self.shop.graph {
                let b = [art[0] + 2.0, art[1] + 2.0, art[2] - 4.0, art[3] - 4.0];
                if let Some(now) = &self.model.curve {
                    power_graph(p, c, b, now, part.and_then(|r| r.curve.as_ref()))?;
                }
            } else {
                let stage = g.cols.get(self.shop.col).map_or(1, |s| s.0);
                // (a kit's bonuses stand under the drawing)
                let kit = part.and_then(|r| r.kit.as_ref());
                let low = match kit {
                    Some(k) => (20.0 + kit_height(p, k, art[2] - 28.0)?).min(h * 0.75),
                    None => 0.0,
                };
                let inside = [art[0] + 10.0, art[1] + 8.0, art[2] - 20.0, art[3] - 16.0 - low];
                if !part_art(p, &k.id, stage, inside, 1.0) {
                    slot_art(p, &k.id, inside, [220; 3]);
                }
                if let Some(kit) = kit {
                    self.kit_lines(p, kit, [art[0] + 14.0, art[1] + h - low + 18.0], art[2] - 28.0, 28.0)?;
                }
            }
            p.frame(art, c.amber, 2.0);
        }
        self.draw_detail(p, c, &g, k, [art[0] + art[2] + 12.0, top, at::W - art[2] - 12.0, h])
    }

    /// A kit's name and its bonuses, the ones reached in yellow.
    fn kit_lines(&self, p: &mut Page<'_>, kit: &super::super::KitText, [x, y]: [f32; 2], w: f32, step: f32) -> Res<()> {
        put(p, "small-label", &kit.title, [x, y], Align::Left, w, None)?;
        let mut y = y;
        for (text, got) in &kit.bonuses {
            let st = if *got { "accent-small" } else { "small-label" };
            for t in wrap(p, st, text, w)? {
                y += step;
                p.text(st, &t, [x, y], Align::Left)?;
            }
        }
        Ok(())
    }

    /// The stages across, the makers down.
    fn draw_grid(&self, p: &mut Page<'_>, c: &Colors, k: &Kind, g: &Grid) -> Res<()> {
        for (i, (stage, word)) in g.cols.iter().enumerate() {
            let [x, w] = g.col_rect(i);
            let on = i == self.shop.col;
            p.rect([x, HEAD[0], w, HEAD[1]], if on { [40; 3] } else { c.black }, None, false, Some(0.9))?;
            let color = if on { p.color("gt2-value-yellow", [239, 173, 33]) } else { c.white };
            let tw = p.width("sub-ink", word)?;
            let icon = *stage > 0 && w > tw + 70.0;
            let mut tx = x + (w - tw) * 0.5;
            if icon {
                let r = [tx - 24.0, HEAD[0] + 10.0, 42.0, 42.0];
                if pictures::draw(p, &format!("stage-{}-{stage}", k.id), Tone::Dark, r, Fit::Inside, color) {
                    tx += 24.0;
                }
            }
            let y = p.mid_line("sub-ink", HEAD[0], HEAD[1])?;
            put(p, "sub-ink", word, [tx, y], Align::Left, w, Some(color))?;
        }
        let top = self.grid_top();
        for line in top..g.lines.len().min(top + g.vis) {
            let y = g.line_y(line - top);
            let (maker, grade) = &g.lines[line];
            // (a one-off's own name is in the box below)
            let maker = named(maker, *grade).0;
            let on = line == self.shop.line;
            p.rect([at::X, y, NAME_W - 4.0, g.line_h], if on { [40; 3] } else { c.black }, None, false, Some(0.9))?;
            p.rect([at::X, y, 8.0, g.line_h], grade_color(*grade), None, false, None)?;
            let mut room = NAME_W - 40.0;
            if *grade != Grade::Standard {
                let gap = if *grade == Grade::OneOff { 0.0 } else { 8.0 };
                room -= chip(p, *grade, at::X + NAME_W - 14.0, y + (g.line_h - 30.0) * 0.5)? + gap;
            }
            let color = on.then(|| p.color("gt2-value-yellow", [239, 173, 33]));
            let st = if p.width("sub-ink", maker)? > room { "small-label" } else { "sub-ink" };
            // (a name of two words that does not fit beside its badge: the first, the box below has both)
            let maker = if p.width(st, maker)? > room { maker.split(' ').next().unwrap_or(maker) } else { maker };
            // (in a low line the big letters go up a little: what hangs under them has to fit too)
            let up = if g.line_h < 40.0 && st == "sub-ink" { 3.0 } else { 0.0 };
            let ty = p.mid_line(st, y, g.line_h)? - up;
            put(p, st, maker, [at::X + 22.0, ty], Align::Left, room, color.or(Some(c.white)))?;
            for col in 0..g.cols.len() {
                let [x, w] = g.col_rect(col);
                let parts: Vec<&PartRow> = g.cell(line, col).iter().filter_map(|i| k.rows.get(*i)).collect();
                let r = [x, y, w, g.line_h];
                self.draw_cell(p, c, r, &parts)?;
                if self.over(Hit::Grid(line, col)) {
                    p.frame(r, c.amber, 2.0);
                }
            }
        }
        // the cursor over its neighbors (an opened cell: amber, the cursor is below)
        if (top..top + g.vis).contains(&self.shop.line) && !g.cols.is_empty() {
            let [x, w] = g.col_rect(self.shop.col);
            let y = g.line_y(self.shop.line - top);
            let color = if self.shop.pick.is_some() { c.amber } else { [255; 3] };
            p.frame([x - 4.0, y - 4.0, w + 8.0, g.line_h + 8.0], color, 5.0);
        }
        let h = g.bottom() - g.line_y(0) - 8.0;
        scrollbar(p, at::X + at::W + 6.0, g.line_y(0), h, top, g.vis, g.lines.len())
    }

    fn draw_cell(&self, p: &mut Page<'_>, c: &Colors, r: [f32; 4], parts: &[&PartRow]) -> Res<()> {
        let (words, look) = cell_words(parts);
        // (a low line has the narrow letters: the cursor's frame is over its edges)
        let low = r[3] < 40.0;
        let wide = r[2] > 160.0 && !low;
        let (st, color) = match look {
            Look::On => {
                p.rect(r, c.amber, Some(WARN), false, None)?;
                (if wide { "sub-black" } else { "badge" }, None)
            }
            Look::Own => {
                p.rect(r, c.gray, None, false, Some(0.95))?;
                let under = parts.iter().all(|r| r.state == State::Under);
                (if low { "small-label" } else { "sub-ink" }, Some(if under { c.ink } else { c.white }))
            }
            Look::Sale => {
                p.rect(r, c.bar, None, false, Some(0.95))?;
                ("accent-small", None)
            }
            Look::Yet => {
                p.rect(r, c.bar, None, false, Some(0.6))?;
                ("small-label", Some([150; 3]))
            }
            Look::Dim => {
                p.rect(r, [12; 3], None, false, Some(0.75))?;
                ("small-label", Some([110; 3]))
            }
        };
        // (the longest words that fit, else the shortest in the narrow letters)
        let room = r[2] - 10.0;
        let mut fits = None;
        for w in words.iter().rev() {
            if p.width(st, w)? <= room {
                fits = Some(w.clone());
            }
        }
        let (st, color) = match (&fits, st) {
            (None, "sub-ink") => ("small-label", color.or(Some(c.white))),
            (None, "sub-black") => ("badge", color),
            _ => (st, color),
        };
        let word = fits.or_else(|| words.last().cloned()).unwrap_or_default();
        let y = p.mid_line(st, r[1], r[3])?;
        put(p, st, &word, [r[0] + r[2] * 0.5, y], Align::Center, r[2] - 8.0, color)?;
        Ok(())
    }

    /// The cell's part beside the one on the car; of several parts, a column each, the cursor on one while the cell is open.
    fn draw_detail(&self, p: &mut Page<'_>, c: &Colors, g: &Grid, k: &Kind, r: [f32; 4]) -> Res<()> {
        let [x, y, w, h] = r;
        p.rect(r, c.black, None, false, Some(0.86))?;
        p.frame(r, c.amber, 2.0);
        let Some((maker, grade)) = g.lines.get(self.shop.line) else { return Ok(()) };
        let Some((_, stage)) = g.cols.get(self.shop.col) else { return Ok(()) };
        let parts: Vec<&PartRow> = g.cell(self.shop.line, self.shop.col).iter().filter_map(|i| k.rows.get(*i)).collect();
        let one = match &parts[..] {
            [r] => Some(*r),
            _ => None,
        };
        let title = match one {
            Some(r) if r.key.stage == 0 => "Original".to_string(),
            Some(r) if r.stage.is_empty() && *grade == Grade::Standard => k.name.clone(),
            Some(r) => r.title(),
            None if self.shop.col == 0 => maker.clone(),
            None => format!("{stage}, {maker}"),
        };
        let right = match (one, parts.len()) {
            (Some(r), _) => state_word(r),
            (_, 0) => String::new(),
            _ => cell_words(&parts).0.remove(0),
        };
        let rw = p.width("accent-small", &right)?;
        let badge = p.width("badge", grade.name())? + 36.0;
        // (the whole of it, else without the stage, which its column says, else a one-off's own name)
        let whole = w - rw - badge - 60.0;
        let title = match one.filter(|r| r.grade == Grade::OneOff) {
            Some(r) if p.width("panel-title", &title)? > whole => maker_words(p, "panel-title", r, whole)?.1.to_string(),
            _ => title,
        };
        p.text("accent-small", &right, [x + w - 18.0, y + 42.0], Align::Right)?;
        let tw = put(p, "panel-title", &title, [x + 18.0, y + 46.0], Align::Left, whole, None)?;
        // (the Standard line says it in words)
        if *grade != Grade::Standard {
            chip(p, *grade, x + 18.0 + tw + badge, y + 17.0)?;
        }
        if parts.is_empty() {
            let when = match self.model.days {
                Some(1) => " New parts come in 1 day.".to_string(),
                Some(d) => format!(" New parts come in {d} days."),
                None => String::new(),
            };
            let t = match grade {
                _ if self.shop.col == 0 => "The original part is in the first line.".to_string(),
                Grade::Standard => "None. The makers' parts are in the lines below.".to_string(),
                _ => format!("None now.{when}"),
            };
            put(p, "sub", &t, [x + 18.0, y + 96.0], Align::Left, w - 36.0, None)?;
            return Ok(());
        }
        let (cols, cw) = self.card_cols();
        // (a wide picture beside it: the first columns give way)
        // and the part on the car is not set beside itself
        let alone = one.is_some_and(|r| r.state == State::Fitted);
        let cols: Vec<_> = cols.into_iter().filter(|(i, cx)| *cx >= x + 190.0 && !(alone && i.is_none())).collect();
        let on = k.on();
        let of = |i: Option<usize>| i.map_or(on, |i| parts.get(i).copied());
        let shown: Vec<&PartRow> = cols.iter().filter_map(|(i, _)| of(*i)).collect();
        // the lines: the car's figures where they differ, every modifier one of them has, the limit
        let mut lines: Vec<(String, Vec<String>)> = Vec::new();
        let all_mods = || shown.iter().flat_map(|r| &r.mods);
        for (n, word) in ["Power", "Weight"].into_iter().enumerate() {
            let v: Vec<String> = shown.iter().map(|r| r.figures[n].clone()).collect();
            if all_mods().count() < 5 || v.iter().any(|t| *t != v[0]) {
                lines.push((word.into(), v));
            }
        }
        for m in all_mods() {
            if !lines.iter().any(|l| l.0 == m.name) {
                let value = |r: &&PartRow| r.mods.iter().find(|x| x.name == m.name).map_or("-".into(), |x| x.value.clone());
                lines.push((m.name.clone(), shown.iter().map(value).collect()));
            }
        }
        if shown.iter().any(|r| r.grade != Grade::Standard) {
            let l = |r: &&PartRow| if r.limit >= 1.0 { "full".into() } else { format!("{:.0}%", r.limit * 100.0) };
            lines.push(("Limit used".into(), shown.iter().map(l).collect()));
        }
        // (several that all wait for the same stages: why is the same for each)
        let wait = || parts.iter().all(|r| !r.needs.is_empty()).then(|| parts[0]);
        let picked = self.part().or_else(wait);
        let foot = picked.map(|r| match &r.state {
            State::Blocked(why) => (why.clone(), true),
            _ if r.for_good && r.state != State::Fitted => ("It cannot be taken off again.".into(), true),
            _ if !r.note.is_empty() => (r.note.clone(), false),
            _ => (r.serial.clone(), false),
        });
        let foot = foot.filter(|f| !f.0.is_empty());
        let first = y + 118.0;
        let last = y + h - if foot.is_some() { 50.0 } else { 16.0 };
        // (a low box, as the tires': the car's figures give way where every part leaves them alike)
        if (last - first) / (lines.len().max(2) - 1) as f32 <= 30.0 {
            lines.retain(|(word, v)| !["Power", "Weight"].contains(&word.as_str()) || v.iter().any(|t| *t != v[0]));
        }
        let n = lines.len().max(2) as f32;
        let step = ((last - first) / (n - 1.0)).clamp(26.0, 34.0);
        for (n, (i, cx)) in cols.iter().enumerate() {
            let edge = cx + cw - 4.0;
            let here = *i;
            let many = parts.len() > 1;
            let lit = here.is_some() && many && here == self.shop.pick;
            let this = of(here);
            if many && here.is_some() {
                let b = [cx + 4.0, y + 50.0, cw - 4.0, h - 60.0 - if foot.is_some() { 32.0 } else { 0.0 }];
                p.rect(b, if lit { [70, 36, 6] } else { DARK }, None, false, Some(0.95))?;
                let over = here.is_some_and(|i| self.over(Hit::Card(i)));
                p.frame(b, if lit { [255; 3] } else if over { c.amber } else { c.gray }, if lit { 4.0 } else { 2.0 });
            }
            let (head, color) = match (here, this) {
                (None, _) => ("On the car".to_string(), None),
                (_, Some(r)) if many && r.state == State::Fitted => ("ON CAR".to_string(), Some(c.amber)),
                (_, Some(r)) if many => (state_word(r), None),
                _ => ("This part".to_string(), None),
            };
            put(p, "small-label", &head, [edge - 10.0, y + 82.0], Align::Right, cw - 20.0, color)?;
            for (l, (_, values)) in lines.iter().enumerate() {
                let ly = first + step * l as f32;
                if ly > last + 2.0 {
                    break;
                }
                let color = if here.is_none() && this.is_some_and(|r| r.state == State::Fitted) { c.ink } else { c.white };
                let value = values.get(n).map_or("", String::as_str);
                put(p, "sub", value, [edge - 10.0, ly], Align::Right, cw - 20.0, Some(color))?;
            }
        }
        let room = cols.first().map_or(w, |(_, cx)| cx - x) - 24.0;
        for (l, (word, _)) in lines.iter().enumerate() {
            let ly = first + step * l as f32;
            if ly <= last + 2.0 {
                put(p, "sub", word, [x + 18.0, ly], Align::Left, room, None)?;
            }
        }
        if let Some((t, warn)) = foot {
            put(p, "small-label", &t, [x + 18.0, y + h - 14.0], Align::Left, w - 36.0, warn.then_some(WARN))?;
        }
        Ok(())
    }

    /// The new parts or the kits: the list, and the part under the cursor beside it.
    fn draw_list(&self, p: &mut Page<'_>, c: &Colors) -> Res<()> {
        use super::super::shop::{LIST_VIS, LIST_W, LIST_Y};
        let rows = self.list();
        let (name, note) = match self.shop.level {
            Level::New => self.new_parts(),
            _ => ("Kits", self.kits_line()),
        };
        self.heading(p, None, name, &note)?;
        let sel = self.shop.row[usize::from(self.shop.level == Level::Kits)];
        for (i, r) in self.list_rects() {
            let row = rows[i];
            let on = i == sel;
            let [x, y, w, h] = r;
            p.rect(r, if on { [40; 3] } else { c.black }, None, false, Some(0.88))?;
            p.rect([x, y, 8.0, h], grade_color(row.grade), None, false, None)?;
            // (a stage not reached yet says what it needs, as its cell does)
            let yet = (!row.needs.is_empty()).then(|| cell_words(&[row]).0.swap_remove(0));
            let state = yet.unwrap_or_else(|| state_word(row));
            let sw = p.width("accent-small", &state)?;
            let dim = matches!(row.state, State::Owned | State::Blocked(_));
            let st = if dim { "small-label" } else { "accent-small" };
            p.text(st, &state, [x + w - 14.0, y + 30.0], Align::Right)?;
            let color = on.then(|| p.color("gt2-value-yellow", [239, 173, 33]));
            put(p, "sub-ink", &row.name, [x + 22.0, y + 29.0], Align::Left, w - sw - 60.0, color)?;
            let cw = chip(p, row.grade, x + w - 14.0, y + 37.0)?;
            let sub = if row.sub.is_empty() { &row.maker } else { &row.sub };
            let color = row.sub.is_empty().then(|| maker_color(row, c));
            put(p, "sub", sub, [x + 22.0, y + 59.0], Align::Left, w - cw - 60.0, color)?;
            if on {
                p.frame(r, [255; 3], 4.0);
            }
        }
        if rows.is_empty() {
            put(p, "panel-body", "Nothing here for this car now.", [at::X, LIST_Y + 40.0], Align::Left, LIST_W, None)?;
        }
        let x = at::X + LIST_W + 4.0;
        scrollbar(p, x, LIST_Y, at::BOTTOM - LIST_Y - 8.0, self.list_top(), LIST_VIS, rows.len())?;
        let x = x + 20.0;
        let Some(row) = self.part() else { return Ok(()) };
        let r = [x, LIST_Y, at::X + at::W - x, at::BOTTOM - LIST_Y];
        self.draw_sheet(p, c, row, r)
    }

    /// Everything about one part, in box `r`: the drawing, its name and maker, what it changes, its modifiers and its kit.
    fn draw_sheet(&self, p: &mut Page<'_>, c: &Colors, row: &PartRow, r: [f32; 4]) -> Res<()> {
        let [x, y, w, h] = r;
        p.rect(r, c.black, None, false, Some(0.86))?;
        p.frame(r, c.amber, 2.0);
        part_art(p, &row.key.kind, row.key.stage, [x + 20.0, y + 12.0, w - 40.0, 180.0], 1.0);
        let (left, room) = (x + 20.0, w - 40.0);
        put(p, "panel-title", &row.name, [left, y + 236.0], Align::Left, room, None)?;
        let cw = chip(p, row.grade, x + w - 18.0, y + 252.0)?;
        let wide = if row.grade == Grade::OneOff { room - cw - 14.0 } else { room - 110.0 };
        let (st, who) = maker_words(p, "sub-ink", row, wide)?;
        put(p, st, who, [left, y + 274.0], Align::Left, wide, Some(maker_color(row, c)))?;
        let mut ly = y + 314.0;
        let end = y + h - 20.0;
        let kit = match &row.kit {
            Some(k) => kit_height(p, k, room)? + 8.0,
            None => 0.0,
        };
        // (a one-off always has two lines at the foot: its other lines are closer where they are many)
        let step = match row.grade {
            Grade::OneOff => ((end - 24.0 - ly - kit) / (2 + row.mods.len()) as f32).clamp(26.0, 34.0),
            _ => 34.0,
        };
        let g = &self.model.figures;
        for (k, word) in ["Power", "Weight"].into_iter().enumerate() {
            p.text("sub", word, [left, ly], Align::Left)?;
            let t = if row.figures[k] == g[k] { g[k].clone() } else { format!("{} to {}", g[k], row.figures[k]) };
            put(p, "sub-ink", &t, [left + room, ly], Align::Right, room * 0.7, None)?;
            ly += step;
        }
        for m in &row.mods {
            if ly > end - kit - 30.0 {
                break;
            }
            put(p, "sub", &m.name, [left, ly], Align::Left, room * 0.65, None)?;
            put(p, "sub-ink", &m.value, [left + room, ly], Align::Right, room * 0.33, None)?;
            ly += step;
        }
        if let Some(k) = &row.kit {
            self.kit_lines(p, k, [left, ly + 4.0], room, 28.0)?;
        }
        // (why it cannot go on has the line to itself)
        let sw = match row.state {
            State::Blocked(_) => 0.0,
            // (a one-off's is long: a line over the days it has left)
            _ if row.grade == Grade::OneOff => {
                put(p, "small-label", &row.serial, [left, end - 28.0], Align::Left, room, None)?;
                0.0
            }
            _ => put(p, "small-label", &row.serial, [left + room, end], Align::Right, room * 0.5, None)?,
        };
        let foot = match &row.state {
            State::Blocked(why) => why.clone(),
            _ if !row.note.is_empty() => row.note.clone(),
            _ => used(row.limit),
        };
        let warn = matches!(row.state, State::Blocked(_)).then_some(WARN);
        let lines = wrap(p, "small-label", &foot, room - sw - 16.0)?;
        for (k, t) in lines.iter().rev().take(2).enumerate() {
            put(p, "small-label", t, [left, end - 28.0 * k as f32], Align::Left, room, warn)?;
        }
        Ok(())
    }
}

/// How high [`GtAuto::kit_lines`] are in width `w`.
fn kit_height(p: &mut Page<'_>, kit: &super::super::KitText, w: f32) -> Res<f32> {
    let mut lines = 1;
    for (text, got) in &kit.bonuses {
        lines += wrap(p, if *got { "accent-small" } else { "small-label" }, text, w)?.len();
    }
    Ok(28.0 * lines as f32)
}

#[cfg(test)]
mod tests;
