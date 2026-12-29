//! GT Auto's Installed page: the car's slots with what is on, and the parts owned for the slot under the cursor. The last
//! line has the loose parts that do not fit this car, to sell.

use input::prompt::{CIRCLE, CROSS, L1_R1, SQUARE, START, TRIANGLE};
use input::{Dir, MenuAction, PointerButton};

use super::{GtAuto, Hint, Hit, Outcome, PartKey, PartRow, Space, State, at, wheels};
use crate::list::{self, inside};

/// The slots: lines a column, a box, the room between the columns.
const LINES: usize = 11;
const SLOTS_W: f32 = 950.0;
const SLOT_GAP: f32 = 10.0;
const SLOTS_Y: f32 = 272.0;
/// The box with the slot's parts, its lines and how many fit.
pub(crate) const PANEL: [f32; 4] = [1404.0, 272.0, 476.0, 712.0];
const OWN_Y: f32 = PANEL[1] + 98.0;
const OWN_STEP: f32 = 84.0;
pub(crate) const OWN_H: f32 = 78.0;
pub(crate) const OWN_VIS: usize = 5;

/// Where the Installed page is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Inst {
    /// The slot (past the last: the loose parts).
    pub slot: usize,
    /// The cursor is in the slot's parts, on this one.
    pub inside: bool,
    pub sel: usize,
    top: usize,
}

impl Inst {
    pub(super) fn text(&self) -> String {
        format!("slot {} inside {} sel {} top {}", self.slot, self.inside, self.sel, self.top)
    }
}

impl GtAuto {
    /// The parts owned for slot `k`: the one on the car, the original, the others. Past the last slot: the loose parts.
    pub(crate) fn own_rows(&self, k: usize) -> Vec<&PartRow> {
        let Some(kind) = self.model.kinds.get(k) else { return self.model.loose.iter().collect() };
        if kind.id == wheels::KIND {
            return Vec::new();
        }
        let mut v: Vec<&PartRow> = kind.rows.iter().filter(|r| r.mine()).collect();
        v.sort_by_key(|r| (r.state != State::Fitted, r.key.stage > 0));
        v
    }

    /// The parts owned for slot `k` besides the one on and the original.
    pub(crate) fn spares(&self, k: usize) -> usize {
        self.own_rows(k).iter().filter(|r| r.state != State::Fitted && r.key.stage > 0).count()
    }

    /// The part under the cursor of the slot's list.
    pub(crate) fn own_row(&self) -> Option<&PartRow> {
        (self.inst.inside && self.space == Space::Installed)
            .then(|| self.own_rows(self.inst.slot).get(self.inst.sel).copied())
            .flatten()
    }

    /// The slots' boxes, then the loose parts' line.
    pub(crate) fn slot_boxes(&self) -> Vec<(usize, [f32; 4])> {
        let n = self.model.kinds.len();
        let loose = !self.model.loose.is_empty();
        let (h, step) = if loose { (59.0, 61.0) } else { (62.0, 65.0) };
        // (two columns, three with the kinds of part GT2 never sold)
        let cols = n.div_ceil(LINES).max(2) as f32;
        let slot_w = ((SLOTS_W + SLOT_GAP) / cols - SLOT_GAP).floor();
        let slot = |i: usize| {
            let (c, l) = ((i / LINES) as f32, (i % LINES) as f32);
            (i, [at::X + c * (slot_w + SLOT_GAP), SLOTS_Y + l * step, slot_w, h])
        };
        let last = (n, [at::X, SLOTS_Y + LINES as f32 * step, SLOTS_W, 41.0]);
        (0..n).map(slot).chain(loose.then_some(last)).collect()
    }

    pub(crate) fn own_rects(&self) -> Vec<(usize, [f32; 4])> {
        let n = self.own_rows(self.inst.slot).len();
        let top = self.inst.top;
        (top..n.min(top + OWN_VIS))
            .map(|i| (i, [PANEL[0] + 10.0, OWN_Y + (i - top) as f32 * OWN_STEP, PANEL[2] - 20.0, OWN_H]))
            .collect()
    }

    pub(crate) fn own_top(&self) -> usize {
        self.inst.top
    }

    pub(super) fn installed_hit(&self, p: (f32, f32)) -> Option<Hit> {
        let own = || self.own_rects().into_iter().find(|(_, r)| inside(*r, p)).map(|(i, _)| Hit::Own(i));
        self.slot_boxes().into_iter().find(|(_, r)| inside(*r, p)).map(|(i, _)| Hit::Slot(i)).or_else(own)
    }

    /// The pointer is on part `i` of the list: the cursor goes there.
    pub(super) fn own_point(&mut self, i: usize) {
        (self.inst.inside, self.inst.sel) = (true, i);
    }

    /// The cursor back on the part `key` of the list, when it is still there.
    pub(super) fn own_back(&mut self, key: Option<PartKey>) {
        let slots = self.model.kinds.len() + usize::from(!self.model.loose.is_empty());
        self.inst.slot = self.inst.slot.min(slots.saturating_sub(1));
        let rows = self.own_rows(self.inst.slot);
        let n = rows.len();
        let sel = key.and_then(|k| rows.iter().position(|r| r.key == k)).unwrap_or(self.inst.sel).min(n.saturating_sub(1));
        self.inst.sel = sel;
        self.inst.inside &= n > 0;
        self.inst.top = list::keep(self.inst.top, sel, n, OWN_VIS);
    }

    fn go_to_slot(&mut self, k: usize) {
        self.inst = Inst { slot: k, ..Inst::default() };
    }

    /// The Installed page at kind `k`'s slot.
    pub(super) fn go_installed(&mut self, k: usize) -> Outcome {
        let out = self.go_space(Space::Installed);
        if self.space == Space::Installed {
            self.go_to_slot(k);
        }
        out
    }

    /// Cross on the slot: its parts (the wheels: their sheet).
    fn enter(&mut self) {
        let k = self.inst.slot;
        if let Some(kind) = self.model.kinds.get(k) {
            if !kind.offered {
                return;
            }
            if kind.id == wheels::KIND {
                if kind.rows.first().is_some_and(|r| r.state == State::Opens) {
                    self.open_wheels();
                }
                return;
            }
        }
        if !self.own_rows(k).is_empty() {
            self.inst = Inst { slot: k, inside: true, ..Inst::default() };
        }
    }

    /// The Shop at the part or the slot under the cursor.
    fn go_to_shop(&mut self) -> Outcome {
        let slot = self.inst.slot;
        let Some(kind) = self.model.kinds.get(slot).filter(|k| k.offered) else { return Outcome::Stay };
        let wheels = kind.id == wheels::KIND;
        let row = self.own_row().cloned();
        let out = self.go_space(Space::Shop);
        match row {
            Some(r) => self.open_part(&r),
            None => self.open_kind(slot),
        }
        self.shop.from_installed = !wheels;
        out
    }

    pub(super) fn installed_action(&mut self, a: MenuAction) -> Outcome {
        let over = self.pointer.and_then(|p| self.hit(p));
        let click = over.filter(|_| a == MenuAction::PointerPress(PointerButton::Primary));
        match (a, click) {
            (MenuAction::ButtonY, _) => return self.go_to_shop(),
            (_, Some(Hit::Slot(k))) => {
                self.go_to_slot(k);
                self.enter();
                return Outcome::Stay;
            }
            (_, Some(Hit::Own(i))) => {
                self.own_point(i);
                return match self.own_row().cloned() {
                    Some(r) => self.choose(&r),
                    None => Outcome::Stay,
                };
            }
            (MenuAction::PointerWheel(lines), _) => {
                let by = self.turned(lines);
                let n = self.own_rows(self.inst.slot).len();
                self.inst.top = list::wheel(self.inst.top, by, n, OWN_VIS);
                return Outcome::Stay;
            }
            _ => {}
        }
        if self.inst.inside { self.own_action(a) } else { self.slot_action(a) }
    }

    fn slot_action(&mut self, a: MenuAction) -> Outcome {
        let n = self.model.kinds.len();
        let k = self.inst.slot;
        match a {
            MenuAction::Back => return Outcome::Leave,
            MenuAction::ButtonX if k < n => return self.original_back(k),
            MenuAction::Select => self.enter(),
            MenuAction::Move(d) => {
                let to = match d {
                    // from the loose parts' line up to the first column's end
                    Dir::Up if k >= n => Some(LINES.min(n).saturating_sub(1)),
                    Dir::Up => (!k.is_multiple_of(LINES)).then(|| k - 1),
                    Dir::Down if k >= n => None,
                    Dir::Down if k % LINES + 1 < LINES && k + 1 < n => Some(k + 1),
                    Dir::Down => (!self.model.loose.is_empty()).then_some(n),
                    Dir::Left => (k < n).then(|| k.checked_sub(LINES)).flatten(),
                    Dir::Right => Some(k + LINES).filter(|t| k < n && *t < n),
                };
                if let Some(to) = to {
                    self.go_to_slot(to);
                }
            }
            _ => {}
        }
        Outcome::Stay
    }

    fn own_action(&mut self, a: MenuAction) -> Outcome {
        let n = self.own_rows(self.inst.slot).len();
        let row = self.own_row().cloned();
        match a {
            MenuAction::Back | MenuAction::Move(Dir::Left) => self.inst.inside = false,
            MenuAction::Move(d @ (Dir::Up | Dir::Down)) => {
                let i = &mut self.inst;
                i.sel = if d == Dir::Up { i.sel.saturating_sub(1) } else { (i.sel + 1).min(n.saturating_sub(1)) };
                i.top = list::keep(i.top, i.sel, n, OWN_VIS);
            }
            MenuAction::Select => {
                if let Some(r) = row {
                    return self.choose(&r);
                }
            }
            // (Start has no key: Square is one, and does nothing else here)
            MenuAction::Start | MenuAction::ButtonX => {
                if let Some(r) = row {
                    self.ask_sale(&r);
                }
            }
            _ => {}
        }
        Outcome::Stay
    }

    pub(super) fn installed_hints(&self) -> Vec<Hint> {
        let shop = (TRIANGLE, "Shop", Some(MenuAction::ButtonY));
        let kind = self.model.kinds.get(self.inst.slot);
        let offered = kind.is_some_and(|k| k.offered);
        if !self.inst.inside {
            let mut v = vec![("D-pad", "Slot", None)];
            if offered || kind.is_none() {
                v.push((CROSS, "Parts", Some(MenuAction::Select)));
            }
            if kind.and_then(|k| k.original()).is_some_and(|r| r.state == State::Owned) {
                v.push((SQUARE, "Original", Some(MenuAction::ButtonX)));
            }
            v.extend(offered.then_some(shop));
            v.extend([(L1_R1, "Page", None), (CIRCLE, "Back", Some(MenuAction::Back))]);
            return v;
        }
        let mut v = vec![("Up / Down", "Part", None)];
        v.extend(self.own_row().and_then(Self::verb));
        if self.own_row().is_some_and(|r| r.sell.is_some()) {
            v.push((START, "Sell", Some(MenuAction::Start)));
        }
        v.extend(offered.then_some(shop));
        v.push((CIRCLE, "Slots", Some(MenuAction::Back)));
        v
    }
}
