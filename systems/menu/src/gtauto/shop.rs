//! GT Auto's Shop: the categories, a category's kinds, a kind's page (the stages across, the makers down), and the lists
//! of the new parts and of the kits. Where the cursor is and what the buttons do; the drawing is in `draw/shop.rs`.

use input::prompt::{CIRCLE, CROSS, L1_R1, SQUARE, START, TRIANGLE};
use input::{Dir, MenuAction, PointerButton};

use super::{Grade, GtAuto, Hint, Hit, Kind, Outcome, PartRow, Space, State, at, wheels};
use crate::list::{self, inside};

/// Tiles a line, their size and the room between, and the bars under them.
pub(crate) const TILE: [f32; 2] = [348.0, 284.0];
pub(crate) const GAP: f32 = 16.0;
const TILES_Y: f32 = 272.0;
const BAR_Y: f32 = TILES_Y + 2.0 * (TILE[1] + GAP);
const BAR_H: f32 = 84.0;
/// A category's kinds.
pub(super) const SUB: [f32; 2] = [469.0, 314.0];
const SUB_Y: f32 = 344.0;
/// A line of them, and of more than two such lines' kinds.
const SUBS: usize = 3;
const SUBS_MANY: usize = 4;
/// A part page: the makers' column, the stages' line, the lines under it.
pub(crate) const NAME_W: f32 = 340.0;
pub(crate) const HEAD: [f32; 2] = [344.0, 62.0];
const LINES_Y: f32 = 412.0;
const LINE_GAP: f32 = 5.0;
/// The box with the drawing, under the lines.
pub(crate) const ART_W: f32 = 430.0;
/// The line that says what else comes off.
pub(crate) const WARN_H: f32 = 44.0;
/// The new parts' and the kits' lines, and the box beside them.
pub(crate) const LIST_W: f32 = 760.0;
pub(crate) const LIST_Y: f32 = 340.0;
const LIST_H: f32 = 72.0;
const LIST_STEP: f32 = 80.0;
pub(crate) const LIST_VIS: usize = 8;

/// The Shop's pages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Level {
    #[default]
    Cats,
    /// The kinds of the category the cursor is on.
    Kinds,
    /// One kind's parts.
    Part,
    New,
    Kits,
}

/// Where the Shop is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Place {
    pub level: Level,
    /// The category (past the last: the new parts, the kits) and the kind in it.
    pub tile: usize,
    pub sub: usize,
    /// The part page's kind (a place in the model's kinds), its line and its column, the first line on screen.
    pub kind: usize,
    pub line: usize,
    pub col: usize,
    top: usize,
    /// The part picked out of a cell with several, while one is.
    pub pick: Option<usize>,
    /// The part page shows the power curve where its drawing is.
    pub graph: bool,
    /// The lines of the new parts and of the kits, and the first ones on screen.
    pub row: [usize; 2],
    tops: [usize; 2],
    /// The part page was opened from the Installed page: Circle goes back there.
    pub(super) from_installed: bool,
}

impl Place {
    pub(super) fn text(&self) -> String {
        match self.level {
            Level::Cats => format!("cats tile {}", self.tile),
            Level::Kinds => format!("kinds tile {} sub {}", self.tile, self.sub),
            Level::Part => format!(
                "part kind {} line {} col {} top {} pick {:?} graph {}",
                self.kind, self.line, self.col, self.top, self.pick, self.graph
            ),
            Level::New => format!("new {} top {}", self.row[0], self.tops[0]),
            Level::Kits => format!("kits {} top {}", self.row[1], self.tops[1]),
        }
    }
}

/// A kind's parts by stage and maker.
pub(crate) struct Grid {
    /// The stages, the original part first.
    pub cols: Vec<(u8, String)>,
    /// The makers: GT2's Standard parts (the original part alone where there are none), then each maker and grade with a part here.
    pub lines: Vec<(String, Grade)>,
    /// The parts of each cell (line by line), places in the kind's rows: the one on the car first, then the owned.
    cells: Vec<Vec<usize>>,
    /// A line's height, and the lines on screen.
    pub line_h: f32,
    gap: f32,
    pub vis: usize,
}

impl Grid {
    pub(crate) fn of(k: &Kind) -> Grid {
        let standard = k.rows.iter().any(|r| r.grade == Grade::Standard && r.key.stage > 0);
        let mut lines = vec![(if standard { "Standard" } else { "Original" }.to_string(), Grade::Standard)];
        let mut makers: Vec<(String, Grade)> =
            k.rows.iter().filter(|r| r.grade != Grade::Standard).map(|r| (r.maker.clone(), r.grade)).collect();
        makers.sort_by(|a, b| (a.1, &a.0).cmp(&(b.1, &b.0)));
        makers.dedup();
        lines.extend(makers);
        let order = |s: &State| match s {
            State::Fitted => 0,
            State::Owned | State::Under => 1,
            _ => 2,
        };
        let cells = lines
            .iter()
            .flat_map(|l| k.stages.iter().map(move |s| (l, s.0)))
            .map(|(l, stage)| {
                let here = |r: &PartRow| {
                    r.col == stage && r.grade == l.1 && (r.grade == Grade::Standard || r.maker == l.0)
                };
                let mut v: Vec<usize> = (0..k.rows.len()).filter(|&i| here(&k.rows[i])).collect();
                v.sort_by_key(|&i| order(&k.rows[i].state));
                v
            })
            .collect();
        let low = lines.len() > 5;
        // (the engine's vendors: one line fewer, lower and closer, so that the part's own lines have room under them)
        let (most, low_h, low_gap) =
            if lines.iter().any(|l| l.1 == Grade::Budget) { (6, 36.0, 3.0) } else { (7, 38.0, LINE_GAP) };
        Grid {
            cols: k.stages.clone(),
            line_h: if low { low_h } else { 58.0 },
            gap: if low { low_gap } else { LINE_GAP },
            vis: lines.len().min(if low { most } else { 5 }),
            cells,
            lines,
        }
    }

    pub(crate) fn cell(&self, line: usize, col: usize) -> &[usize] {
        self.cells.get(line * self.cols.len() + col).map_or(&[], Vec::as_slice)
    }

    /// Where the kind's part `i` is.
    fn find(&self, i: usize) -> Option<(usize, usize)> {
        let k = self.cells.iter().position(|c| c.contains(&i))?;
        Some((k / self.cols.len().max(1), k % self.cols.len().max(1)))
    }

    pub(crate) fn col_rect(&self, col: usize) -> [f32; 2] {
        let w = (at::W - NAME_W) / self.cols.len().max(1) as f32;
        [at::X + NAME_W + col as f32 * w + 2.0, w - 4.0]
    }

    /// Where line `k` from the top of the screen is.
    pub(crate) fn line_y(&self, k: usize) -> f32 {
        LINES_Y + k as f32 * (self.line_h + self.gap)
    }

    /// The end of the lines.
    pub(crate) fn bottom(&self) -> f32 {
        self.line_y(self.vis) + 3.0
    }
}

impl GtAuto {
    /// The kind of the part page, while that is open.
    pub(super) fn shop_kind(&self) -> Option<usize> {
        (self.shop.level == Level::Part).then_some(self.shop.kind).filter(|k| *k < self.model.kinds.len())
    }

    pub(crate) fn page_kind(&self) -> Option<&Kind> {
        self.model.kinds.get(self.shop_kind()?)
    }

    /// The kinds of the category the cursor is on.
    pub(crate) fn kinds_here(&self) -> &[usize] {
        self.model.cats.get(self.shop.tile).map_or(&[], |c| c.kinds.as_slice())
    }

    /// The parts under the part page's cursor (places in the kind's rows).
    pub(crate) fn parts_here(&self) -> Vec<usize> {
        self.page_kind().map_or(Vec::new(), |k| Grid::of(k).cell(self.shop.line, self.shop.col).to_vec())
    }

    /// The part the page is about: the one picked, else the cell's only one.
    pub(crate) fn part(&self) -> Option<&PartRow> {
        match self.shop.level {
            Level::Part => {
                let all = self.parts_here();
                let i = match self.shop.pick {
                    Some(k) => *all.get(k)?,
                    None if all.len() == 1 => all[0],
                    None => return None,
                };
                self.page_kind()?.rows.get(i)
            }
            Level::New | Level::Kits => self.list().get(self.shop.row[self.list_no()]).copied(),
            Level::Cats | Level::Kinds => None,
        }
    }

    fn list_no(&self) -> usize {
        usize::from(self.shop.level == Level::Kits)
    }

    /// The open list's parts.
    pub(crate) fn list(&self) -> Vec<&PartRow> {
        match self.shop.level {
            Level::New => self.model.fresh().collect(),
            Level::Kits => self.model.kits.iter().collect(),
            _ => Vec::new(),
        }
    }

    pub(crate) fn list_rects(&self) -> Vec<(usize, [f32; 4])> {
        let top = self.shop.tops[self.list_no()];
        (top..self.list().len().min(top + LIST_VIS))
            .map(|i| (i, [at::X, LIST_Y + (i - top) as f32 * LIST_STEP, LIST_W, LIST_H]))
            .collect()
    }

    pub(crate) fn list_top(&self) -> usize {
        self.shop.tops[self.list_no()]
    }

    pub(crate) fn grid_top(&self) -> usize {
        self.shop.top
    }

    /// The categories' tiles, then the two bars (those there are).
    pub(crate) fn tile_rects(&self) -> Vec<(usize, [f32; 4])> {
        let n = self.model.cats.len();
        let tile = |i: usize| {
            let (x, y) = ((i % 4) as f32, (i / 4) as f32);
            (i, [at::X + x * (TILE[0] + GAP), TILES_Y + y * (TILE[1] + GAP), TILE[0], TILE[1]])
        };
        let w = (at::W - GAP) * 0.5;
        let bar = |b: usize| (n + b, [at::X + b as f32 * (w + GAP), BAR_Y, w, BAR_H]);
        (0..n).map(tile).chain((0..2).filter(|b| self.has_bar(*b)).map(bar)).collect()
    }

    /// The new parts (0) and the kits (1) are sold.
    pub(crate) fn has_bar(&self, b: usize) -> bool {
        match b {
            0 => self.model.days.is_some(),
            _ => !self.model.kits.is_empty(),
        }
    }

    /// The kinds a line of the open category.
    fn subs(&self) -> usize {
        if self.kinds_here().len() > 2 * SUBS { SUBS_MANY } else { SUBS }
    }

    pub(crate) fn sub_rects(&self) -> Vec<[f32; 4]> {
        let line = self.subs();
        let w = if line == SUBS { SUB[0] } else { TILE[0] };
        (0..self.kinds_here().len())
            .map(|i| {
                let (x, y) = ((i % line) as f32, (i / line) as f32);
                [at::X + x * (w + GAP), SUB_Y + y * (SUB[1] + GAP), w, SUB[1]]
            })
            .collect()
    }

    /// The top of the boxes under the part page's lines, and whether the line about what comes off is over them.
    pub(crate) fn detail_y(&self, g: &Grid) -> (f32, Option<Vec<super::Off>>) {
        let off = self.page_kind().and_then(|k| k.rows.iter().map(|r| &r.off).max_by_key(|o| o.len()));
        match off.filter(|o| !o.is_empty()) {
            Some(o) => (g.bottom() + WARN_H + 8.0, Some(o.clone())),
            None => (g.bottom(), None),
        }
    }

    /// The columns of the comparison: how many, how wide; the last ends at the box's right edge. The fitted part has the
    /// first one unless it is in the cell itself. Gives each part's place in the cell (None: the fitted one, for
    /// comparison) with its left edge, and the width.
    pub(crate) fn card_cols(&self) -> (Vec<(Option<usize>, f32)>, f32) {
        let all = self.parts_here();
        let on = self.page_kind().and_then(|k| all.first().map(|&i| k.rows[i].state == State::Fitted)).unwrap_or(false);
        let most = if on && all.len() > 1 { 4 } else { 3 };
        // (more of them than fit: the picked one is on screen)
        let first = list::keep(0, self.shop.pick.unwrap_or(0), all.len(), most);
        let mut cols: Vec<Option<usize>> = (first..all.len().min(first + most)).map(Some).collect();
        if !(on && all.len() > 1) {
            cols.insert(0, None);
        }
        let w = match cols.len() {
            0..=2 => 240.0,
            3 => 220.0,
            _ => 174.0,
        };
        let x0 = at::X + at::W - 14.0 - w * cols.len() as f32;
        (cols.into_iter().enumerate().map(|(k, c)| (c, x0 + w * k as f32)).collect(), w)
    }

    pub(super) fn shop_hit(&self, p: (f32, f32)) -> Option<Hit> {
        match self.shop.level {
            Level::Cats => self.tile_rects().into_iter().find(|(_, r)| inside(*r, p)).map(|(i, _)| Hit::Tile(i)),
            Level::Kinds => self.sub_rects().iter().position(|r| inside(*r, p)).map(Hit::Tile),
            Level::New | Level::Kits => self.list_rects().into_iter().find(|(_, r)| inside(*r, p)).map(|(i, _)| Hit::Row(i)),
            Level::Part => {
                let g = Grid::of(self.page_kind()?);
                for k in 0..g.vis {
                    for c in 0..g.cols.len() {
                        let [x, w] = g.col_rect(c);
                        if inside([x, g.line_y(k), w, g.line_h], p) {
                            return Some(Hit::Grid(self.shop.top + k, c));
                        }
                    }
                }
                let y = self.detail_y(&g).0;
                let (cols, w) = self.card_cols();
                let over = |x: f32| inside([x, y + 50.0, w, at::BOTTOM - y - 50.0], p);
                cols.into_iter().find(|(c, x)| c.is_some() && over(*x)).and_then(|(c, _)| c).map(Hit::Card)
            }
        }
    }

    /// The pointer is over something of the Shop: the cursor follows it (not out of an opened cell).
    pub(super) fn shop_point(&mut self, h: Hit) {
        let n = self.list_no();
        match (h, self.shop.level) {
            (Hit::Tile(i), Level::Cats) => self.shop.tile = i,
            (Hit::Tile(i), Level::Kinds) => self.shop.sub = i,
            (Hit::Grid(l, c), Level::Part) if self.shop.pick.is_none() => (self.shop.line, self.shop.col) = (l, c),
            (Hit::Card(i), Level::Part) if self.shop.pick.is_some() => self.shop.pick = Some(i),
            (Hit::Row(i), Level::New | Level::Kits) => self.shop.row[n] = i,
            _ => {}
        }
    }

    /// The part page of kind `k`, the cursor on the fitted part (a kind that is not offered has no page).
    pub(super) fn open_kind(&mut self, k: usize) {
        let Some(kind) = self.model.kinds.get(k).filter(|k| k.offered) else { return };
        if let Some((tile, sub)) =
            self.model.cats.iter().enumerate().find_map(|(t, c)| Some((t, c.kinds.iter().position(|x| *x == k)?)))
        {
            (self.shop.tile, self.shop.sub) = (tile, sub);
        }
        if kind.id == wheels::KIND {
            // (the wheels' own sheet, over the category's kinds)
            let opens = kind.rows.first().is_some_and(|r| r.state == State::Opens);
            self.shop.level = Level::Kinds;
            if opens {
                self.open_wheels();
            }
            return;
        }
        let on = kind.rows.iter().position(|r| r.state == State::Fitted);
        let (line, col) = on.and_then(|i| Grid::of(kind).find(i)).unwrap_or((0, 0));
        self.shop = Place { level: Level::Part, kind: k, line, col, top: 0, pick: None, ..self.shop.clone() };
        self.keep_line();
    }

    /// The part page at the part `r`.
    pub(super) fn open_part(&mut self, r: &PartRow) {
        let Some((k, _)) = self.model.kind(&r.key.kind) else { return };
        self.open_kind(k);
        self.shop_back(Some((r.maker.clone(), r.grade, r.col)));
    }

    /// The cursor inside the grid, and its line on screen.
    fn keep_line(&mut self) {
        if let Some(k) = self.page_kind() {
            let g = Grid::of(k);
            let (n, cols) = (g.lines.len(), g.cols.len());
            let p = &mut self.shop;
            p.line = p.line.min(n.saturating_sub(1));
            p.col = p.col.min(cols.saturating_sub(1));
            p.top = list::keep(p.top, p.line, n, g.vis);
        }
        let many = self.parts_here().len();
        self.shop.pick = self.shop.pick.filter(|_| many > 1).map(|k| k.min(many - 1));
    }

    /// The maker, the grade and the stage under the part page's cursor.
    pub(super) fn shop_mark(&self) -> Option<(String, Grade, u8)> {
        let g = Grid::of(self.page_kind()?);
        let (maker, grade) = g.lines.get(self.shop.line)?.clone();
        Some((maker, grade, g.cols.get(self.shop.col)?.0))
    }

    /// The cursor back on that maker and stage (a maker with nothing left: on the fitted part).
    pub(super) fn shop_back(&mut self, mark: Option<(String, Grade, u8)>) {
        if let (Some((maker, grade, stage)), Some(k)) = (mark, self.page_kind()) {
            let g = Grid::of(k);
            let line = g.lines.iter().position(|l| l.1 == grade && (grade == Grade::Standard || l.0 == maker));
            let on = || k.rows.iter().position(|r| r.state == State::Fitted).and_then(|i| g.find(i)).unwrap_or((0, 0));
            (self.shop.line, self.shop.col) = match (line, g.cols.iter().position(|c| c.0 == stage)) {
                (Some(l), Some(c)) => (l, c),
                _ => on(),
            };
            self.keep_line();
        }
        for (level, k) in [(Level::New, 0), (Level::Kits, 1)] {
            let n = if level == Level::New { self.model.fresh().count() } else { self.model.kits.len() };
            self.shop.row[k] = self.shop.row[k].min(n.saturating_sub(1));
            self.shop.tops[k] = list::keep(self.shop.tops[k], self.shop.row[k], n, LIST_VIS);
        }
    }

    pub(super) fn shop_action(&mut self, a: MenuAction) -> Outcome {
        let over = self.pointer.and_then(|p| self.hit(p));
        let click = a == MenuAction::PointerPress(PointerButton::Primary);
        match self.shop.level {
            Level::Cats => self.cats_action(a, over.filter(|_| click)),
            Level::Kinds => self.kinds_action(a, over.filter(|_| click)),
            Level::Part => self.part_action(a, over.filter(|_| click)),
            Level::New | Level::Kits => self.list_action(a, over.filter(|_| click)),
        }
    }

    fn cats_action(&mut self, a: MenuAction, click: Option<Hit>) -> Outcome {
        let n = self.model.cats.len();
        let t = self.shop.tile;
        match a {
            MenuAction::Back => return Outcome::Leave,
            MenuAction::ButtonY => return self.go_space(Space::Installed),
            MenuAction::Move(d) => {
                let to = match d {
                    Dir::Left if t >= n => (t > n).then(|| t - 1),
                    Dir::Right if t >= n => Some(t + 1),
                    Dir::Up if t >= n => Some((n.saturating_sub(4) + 2 * (t - n)).min(n.saturating_sub(1))),
                    Dir::Left => (!t.is_multiple_of(4)).then(|| t - 1),
                    Dir::Right => (t % 4 < 3).then_some(t + 1).filter(|t| *t < n),
                    Dir::Up => t.checked_sub(4),
                    Dir::Down if t >= n => None,
                    Dir::Down if t + 4 < n => Some(t + 4),
                    // the bar under the tile, or the one there is
                    Dir::Down => [(t % 4) / 2, 0, 1].into_iter().find(|b| self.has_bar(*b)).map(|b| n + b),
                };
                if let Some(to) = to.filter(|to| self.tile_rects().iter().any(|(i, _)| i == to)) {
                    self.shop.tile = to;
                }
            }
            MenuAction::Select => self.open_tile(),
            _ => {
                if let Some(Hit::Tile(i)) = click {
                    self.shop.tile = i;
                    self.open_tile();
                }
            }
        }
        Outcome::Stay
    }

    /// The category has a kind the car is offered.
    pub(crate) fn tile_open(&self, t: usize) -> bool {
        let offered = |k: &usize| self.model.kinds.get(*k).is_some_and(|k| k.offered);
        self.model.cats.get(t).is_some_and(|c| c.kinds.iter().any(offered))
    }

    fn open_tile(&mut self) {
        let (t, n) = (self.shop.tile, self.model.cats.len());
        self.shop.from_installed = false;
        if t >= n {
            self.shop.level = if t == n { Level::New } else { Level::Kits };
        } else if self.tile_open(t) {
            match *self.kinds_here() {
                [only] => self.open_kind(only),
                _ => {
                    let offered = |k: &usize| self.model.kinds.get(*k).is_some_and(|k| k.offered);
                    self.shop.sub = self.kinds_here().iter().position(offered).unwrap_or(0);
                    self.shop.level = Level::Kinds;
                }
            }
        }
    }

    fn kinds_action(&mut self, a: MenuAction, click: Option<Hit>) -> Outcome {
        let n = self.kinds_here().len();
        let (s, line) = (self.shop.sub, self.subs());
        let kind = self.kinds_here().get(s).copied();
        match a {
            MenuAction::Back => self.shop.level = Level::Cats,
            MenuAction::ButtonX => {
                if let Some(k) = kind {
                    return self.original_back(k);
                }
            }
            MenuAction::ButtonY => {
                if let Some(k) = kind {
                    return self.go_installed(k);
                }
            }
            MenuAction::Move(Dir::Left) if !s.is_multiple_of(line) => self.shop.sub -= 1,
            MenuAction::Move(Dir::Right) if s % line < line - 1 && s + 1 < n => self.shop.sub += 1,
            MenuAction::Move(Dir::Up) if s >= line => self.shop.sub -= line,
            MenuAction::Move(Dir::Down) if s / line < n.saturating_sub(1) / line => self.shop.sub = (s + line).min(n - 1),
            MenuAction::Select => {
                if let Some(k) = kind {
                    self.shop.from_installed = false;
                    self.open_kind(k);
                }
            }
            _ => {
                if let Some(Hit::Tile(i)) = click
                    && let Some(&k) = self.kinds_here().get(i)
                {
                    self.shop.sub = i;
                    self.shop.from_installed = false;
                    self.open_kind(k);
                }
            }
        }
        Outcome::Stay
    }

    /// Circle on a part page.
    fn part_back(&mut self) -> Outcome {
        if self.shop.from_installed {
            let out = self.go_space(Space::Installed);
            self.shop.level = Level::Cats;
            return out;
        }
        self.shop.level = if self.kinds_here().len() > 1 { Level::Kinds } else { Level::Cats };
        Outcome::Stay
    }

    fn part_action(&mut self, a: MenuAction, click: Option<Hit>) -> Outcome {
        let kind = self.shop.kind;
        match a {
            MenuAction::ButtonX => return self.original_back(kind),
            MenuAction::ButtonY => return self.go_installed(kind),
            MenuAction::Start => self.shop.graph = !self.shop.graph,
            MenuAction::PointerWheel(lines) => {
                let by = self.turned(lines);
                if let Some(g) = self.page_kind().map(Grid::of) {
                    self.shop.top = list::wheel(self.shop.top, by, g.lines.len(), g.vis);
                }
            }
            MenuAction::Back if self.shop.pick.is_some() => self.shop.pick = None,
            MenuAction::Back => return self.part_back(),
            // in an opened cell
            MenuAction::Move(d) if self.shop.pick.is_some() => {
                let (k, n) = (self.shop.pick.unwrap_or(0), self.parts_here().len());
                self.shop.pick = match d {
                    Dir::Left => Some(k.saturating_sub(1)),
                    Dir::Right => Some((k + 1).min(n.saturating_sub(1))),
                    Dir::Up => None,
                    Dir::Down => Some(k),
                };
            }
            MenuAction::Move(d) => {
                match d {
                    Dir::Left => self.shop.col = self.shop.col.saturating_sub(1),
                    Dir::Right => self.shop.col += 1,
                    Dir::Up => self.shop.line = self.shop.line.saturating_sub(1),
                    Dir::Down => self.shop.line += 1,
                }
                self.keep_line();
            }
            MenuAction::Select => return self.part_choose(),
            _ => match click {
                Some(Hit::Grid(l, c)) => {
                    (self.shop.line, self.shop.col, self.shop.pick) = (l, c, None);
                    return self.part_choose();
                }
                Some(Hit::Card(i)) => {
                    self.shop.pick = Some(i).filter(|_| self.parts_here().len() > 1);
                    return self.part_choose();
                }
                _ => {}
            },
        }
        Outcome::Stay
    }

    /// Cross on the part page: the part, or a cell with several opened (at the first that is not on the car).
    fn part_choose(&mut self) -> Outcome {
        if let Some(r) = self.part().cloned() {
            return self.choose(&r);
        }
        let all = self.parts_here();
        if let Some(k) = self.page_kind().filter(|_| all.len() > 1) {
            self.shop.pick = all.iter().position(|&i| k.rows[i].state != State::Fitted);
        }
        Outcome::Stay
    }

    fn list_action(&mut self, a: MenuAction, click: Option<Hit>) -> Outcome {
        let (no, n) = (self.list_no(), self.list().len());
        let to = |g: &mut GtAuto, i: usize| {
            g.shop.row[no] = i.min(n.saturating_sub(1));
            g.shop.tops[no] = list::keep(g.shop.tops[no], g.shop.row[no], n, LIST_VIS);
        };
        let here = self.shop.row[no];
        match a {
            MenuAction::Back => self.shop.level = Level::Cats,
            MenuAction::Move(Dir::Up) => to(self, here.saturating_sub(1)),
            MenuAction::Move(Dir::Down) => to(self, here + 1),
            MenuAction::PointerWheel(lines) => {
                let by = self.turned(lines);
                self.shop.tops[no] = (self.shop.tops[no] as i32 - by).clamp(0, n.saturating_sub(LIST_VIS) as i32) as usize;
            }
            // the part's own page
            MenuAction::ButtonY => {
                if let Some(r) = self.part().cloned()
                    && self.model.kind(&r.key.kind).is_some_and(|(_, k)| k.offered)
                {
                    self.open_part(&r);
                    self.shop.from_installed = false;
                }
            }
            MenuAction::Select => {
                if let Some(r) = self.part().cloned() {
                    return self.choose(&r);
                }
            }
            _ => {
                if let Some(Hit::Row(i)) = click {
                    to(self, i);
                    if let Some(r) = self.part().cloned() {
                        return self.choose(&r);
                    }
                }
            }
        }
        Outcome::Stay
    }

    pub(super) fn shop_hints(&self) -> Vec<Hint> {
        let back = |w| (CIRCLE, w, Some(MenuAction::Back));
        let open = (CROSS, "Open", Some(MenuAction::Select));
        let installed = (TRIANGLE, "Installed", Some(MenuAction::ButtonY));
        let original = |k: Option<&Kind>| {
            let has = k.and_then(Kind::original).is_some_and(|r| r.state == State::Owned);
            has.then_some((SQUARE, "Original", Some(MenuAction::ButtonX)))
        };
        match self.shop.level {
            Level::Cats => vec![("D-pad", "Choose", None), open, installed, (L1_R1, "Page", None), back("Back")],
            Level::Kinds => {
                let k = self.kinds_here().get(self.shop.sub).and_then(|k| self.model.kinds.get(*k));
                let mut v = vec![("D-pad", "Choose", None), open];
                v.extend(original(k));
                v.extend([installed, (L1_R1, "Page", None), back("Categories")]);
                v
            }
            Level::Part => {
                let mut v = Vec::new();
                if self.shop.pick.is_some() {
                    v.push(("Left / Right", "Part", None));
                } else {
                    v.push(("D-pad", "Stage, maker", None));
                }
                match self.part() {
                    Some(r) => v.extend(Self::verb(r)),
                    None if self.parts_here().len() > 1 => v.push((CROSS, "Pick", Some(MenuAction::Select))),
                    None => {}
                }
                v.extend(original(self.page_kind()));
                v.push((TRIANGLE, "Installed", Some(MenuAction::ButtonY)));
                v.push((START, if self.shop.graph { "Drawing" } else { "Curve" }, Some(MenuAction::Start)));
                v.push(back(if self.shop.pick.is_some() {
                    "Stages"
                } else if self.shop.from_installed {
                    "Installed"
                } else {
                    "Back"
                }));
                v
            }
            Level::New | Level::Kits => {
                let mut v = vec![("Up / Down", "Choose", None)];
                v.extend(self.part().and_then(Self::verb));
                if self.part().is_some_and(|r| self.model.kind(&r.key.kind).is_some_and(|(_, k)| k.offered)) {
                    v.push((TRIANGLE, "Its page", Some(MenuAction::ButtonY)));
                }
                v.push(back("Categories"));
                v
            }
        }
    }
}
