use std::sync::Arc;

use super::*;

/// Stage `stage` of `kind`, made by `maker`.
pub(super) fn part(kind: &str, stage: u8, grade: Grade, maker: &str, state: State) -> PartRow {
    PartRow {
        key: PartKey { kind: kind.into(), stage, which: Which::Standard },
        name: format!("{kind} stage {stage}"),
        stage: if stage == 0 { String::new() } else { format!("Stage {stage}") },
        maker: maker.into(),
        col: stage,
        sub: String::new(),
        note: String::new(),
        state,
        price: i64::from(stage) * 5000,
        for_good: false,
        changes: Vec::new(),
        curve: None,
        bodies: Vec::new(),
        grade,
        mods: Vec::new(),
        serial: String::new(),
        figures: ["100 hp".into(), "1,000 lbs.".into()],
        sell: None,
        limit: 0.0,
        kit: None,
        off: Vec::new(),
        needs: Vec::new(),
        later: false,
    }
}

fn kind(id: &str, stages: u8, rows: Vec<PartRow>) -> Kind {
    let stages = (0..=stages).map(|s| (s, if s == 0 { "Original".into() } else { format!("Stage {s}") })).collect();
    Kind { id: id.into(), name: id.into(), offered: rows.len() > 1, stages, rows }
}

fn owned(n: u32, r: PartRow) -> PartRow {
    PartRow { key: PartKey { which: Which::Owned(n), ..r.key }, sell: Some(1000), ..r }
}

pub(super) fn sale(r: PartRow) -> PartRow {
    PartRow { key: PartKey { which: Which::Stock(format!("{}-{}", r.maker, r.key.stage)), ..r.key }, ..r }
}

/// A car with a Corvane turbo of stage 3 on and two Shiroku stage 1 owned, an NA tune for sale that takes the turbo off, a
/// suspension of its own, no brakes to be had, wheels, and a loose part for another car.
pub(super) fn model() -> Model {
    use Grade::{Standard, Tuned, Works};
    use State::{Fitted, ForSale, Owned};
    let off = vec![Off { kind: "turbo".into(), stage: 3, name: "turbo stage 3".into(), maker: "Corvane".into(), grade: Works }];
    let na = |r: PartRow| PartRow { off: off.clone(), ..r };
    let kinds = vec![
        kind("suspension", 1, vec![
            part("suspension", 0, Standard, "Original", Fitted),
            part("suspension", 1, Standard, "Standard", ForSale),
        ]),
        kind("brakes", 0, vec![part("brakes", 0, Standard, "Original", Fitted)]),
        kind("na_tune", 1, vec![
            part("na_tune", 0, Standard, "Original", Fitted),
            na(part("na_tune", 1, Standard, "Standard", ForSale)),
            na(owned(9, part("na_tune", 1, Tuned, "Shiroku", Owned))),
        ]),
        kind("turbo", 3, vec![
            part("turbo", 0, Standard, "Original", Owned),
            part("turbo", 1, Standard, "Standard", ForSale),
            part("turbo", 3, Standard, "Standard", State::Blocked("Not enough credits.".into())),
            owned(1, part("turbo", 1, Tuned, "Shiroku", Owned)),
            owned(2, part("turbo", 1, Tuned, "Shiroku", Owned)),
            sale(part("turbo", 3, Tuned, "Shiroku", ForSale)),
            owned(3, part("turbo", 3, Works, "Corvane", Fitted)),
        ]),
        Kind { offered: true, ..kind(wheels::KIND, 0, vec![part(wheels::KIND, 0, Standard, "Original", State::Opens)]) },
    ];
    let cat = |id: &str, kinds: &[usize]| Category { id: id.into(), name: id.into(), kinds: kinds.to_vec() };
    let cell = |at, value, came| Cell { at, value, came, min: 100, max: 200, text: value.to_string(), ..Cell::default() };
    let springs = |setting, v: [i32; 2]| SetRow {
        setting,
        art: "spring",
        name: "Springs".into(),
        cells: vec![cell(0, v[0], 120), cell(1, v[1], 120)],
        help: String::new(),
    };
    let wheel = |id, state| wheels::Wheel {
        id,
        key: String::new(),
        maker: "A".into(),
        name: String::new(),
        sub: String::new(),
        state,
        price: 2000,
    };
    Model {
        cats: vec![
            cat("muffler", &[]),
            cat("brakes", &[1]),
            cat("engine", &[2]),
            cat("drivetrain", &[]),
            cat("turbo", &[3]),
            cat("suspension", &[0]),
            cat("tires", &[4]),
            cat("others", &[]),
        ],
        kinds,
        days: Some(3),
        figures: ["100 hp".into(), "1,000 lbs.".into()],
        loose: vec![owned(20, part("clutch", 1, Tuned, "Brakkel", State::Blocked("It does not fit this car.".into())))],
        kits: vec![part("turbo", 2, Grade::Kit, "Shiroku Halcyon", State::Blocked("Not yours yet.".into()))],
        wheels: vec![wheel(0, State::Fitted), wheel(7, ForSale)],
        sets: vec![
            SetTab {
                name: "Suspension".into(),
                axles: true,
                rows: vec![springs(0, [150, 150]), springs(1, [120, 180])],
                opened_by: "suspension".into(),
                ..SetTab::default()
            },
            SetTab { name: "Gearbox".into(), opened_by: "turbo".into(), ..SetTab::default() },
        ],
        tests: vec![TestRow::default(), TestRow::default()],
        ..Model::default()
    }
}

struct Pad(GtAuto);

impl Pad {
    fn new() -> Pad {
        let mut g = GtAuto::default();
        g.open(model(), 0.0);
        Pad(g)
    }

    /// The actions one after the other; gives the last one's outcome (the ones before ask for nothing but another page).
    fn go(&mut self, all: &[MenuAction]) -> Outcome {
        let mut out = Outcome::Stay;
        for a in all {
            assert!(matches!(out, Outcome::Stay | Outcome::Space), "{out:?} before {a:?}");
            out = self.0.apply(*a, Source::Pad(0));
        }
        out
    }

    /// The mouse on a place of the page, and a click there.
    fn click(&mut self, at: Hit) -> Outcome {
        let [x, y] = self.find(at);
        self.0.apply(MenuAction::PointerMove { x, y }, Source::Mouse);
        assert_eq!(self.0.hover, Some(at));
        self.0.apply(MenuAction::PointerPress(PointerButton::Primary), Source::Mouse)
    }

    /// The middle of the place `at` (looked for on a 4-unit grid).
    fn find(&self, at: Hit) -> [f32; 2] {
        let mut all = Vec::new();
        for y in 0..270 {
            for x in 0..480 {
                let p = (x as f32 * 4.0 + 1.0, y as f32 * 4.0 + 1.0);
                if self.0.hit(p) == Some(at) {
                    all.push(p);
                }
            }
        }
        let p = *all.get(all.len() / 2).unwrap_or_else(|| panic!("{at:?} is nowhere on the page"));
        [p.0, p.1]
    }

    fn cell(&self) -> (usize, usize) {
        (self.0.shop.line, self.0.shop.col)
    }
}

const UP: MenuAction = MenuAction::Move(Dir::Up);
const DOWN: MenuAction = MenuAction::Move(Dir::Down);
const LEFT: MenuAction = MenuAction::Move(Dir::Left);
const RIGHT: MenuAction = MenuAction::Move(Dir::Right);
use MenuAction::{Back, ButtonX, ButtonY, PageNext, PagePrev, Select, Start};

fn key(kind: &str, stage: u8, which: Which) -> PartKey {
    PartKey { kind: kind.into(), stage, which }
}

/// On the turbo's page: the cursor is on the part that is on the car.
fn turbo() -> Pad {
    let mut p = Pad::new();
    p.go(&[DOWN, Select]);
    assert_eq!(p.0.shop.level, Level::Part);
    p
}

#[test]
fn a_kinds_page_opens_on_the_part_on_the_car() {
    let p = turbo();
    let k = p.0.page_kind().unwrap();
    assert_eq!(k.id, "turbo");
    let g = shop::Grid::of(k);
    let lines: Vec<&str> = g.lines.iter().map(|l| l.0.as_str()).collect();
    assert_eq!(lines, ["Standard", "Shiroku", "Corvane"], "a line for each maker, Tuned before Works");
    assert_eq!(p.cell(), (2, 3));
    assert_eq!(p.0.part().map(|r| &r.state), Some(&State::Fitted));
    assert_eq!(g.cell(1, 1).len(), 2, "both of one maker and stage in one cell");
}

#[test]
fn the_engine_s_vendors_go_by_tier_under_the_original_part() {
    use Grade::{Budget, Club, Kit, Standard, Tuned, Works};
    let of = |g, maker| sale(part("na_tune", 1, g, maker, State::ForSale));
    let all = [(Works, "Corvane"), (Budget, "Tolvarez"), (Club, "Quetzara"), (Kit, "Shiroku Halcyon"), (Tuned, "Auvrelle"), (Budget, "Dunhollow")];
    let mut rows = vec![part("na_tune", 0, Standard, "Original", State::Fitted)];
    rows.extend(all.map(|(g, m)| of(g, m)));
    let lines = |rows: &[PartRow]| shop::Grid::of(&kind("na_tune", 1, rows.to_vec())).lines.into_iter().map(|l| l.0).collect::<Vec<_>>();
    let want = ["Original", "Dunhollow", "Tolvarez", "Quetzara", "Auvrelle", "Corvane", "Shiroku Halcyon"];
    assert_eq!(lines(&rows), want);
    // a car that has GT2's own part has its line
    rows.push(part("na_tune", 1, Standard, "Standard", State::Owned));
    assert_eq!(lines(&rows)[0], "Standard");
    // the new parts are those that come and go
    let mut m = model();
    m.kinds[2].rows = rows;
    let new: Vec<&str> = m.fresh().filter(|r| r.key.kind == "na_tune").map(|r| r.maker.as_str()).collect();
    assert_eq!(new, ["Corvane", "Shiroku Halcyon", "Auvrelle"]);
    // and can go on now
    m.kinds[2].rows.iter_mut().filter(|r| r.maker == "Corvane").for_each(|r| r.later = true);
    assert_eq!(m.fresh().filter(|r| r.key.kind == "na_tune").count(), 2);
}

#[test]
fn a_one_off_has_its_maker_and_its_own_name() {
    assert_eq!(draw::named("Calder Voss Dusty Quilt", Grade::OneOff), ("Calder Voss", "Dusty Quilt"));
    assert_eq!(draw::named("Garra Dusty Quilt", Grade::OneOff), ("Garra", "Dusty Quilt"));
    assert_eq!(draw::named("Calder Voss", Grade::Works), ("Calder Voss", ""));
}

#[test]
fn the_one_off_is_the_first_of_the_new_parts_whatever_it_waits_for() {
    let of = |g, maker| sale(part("na_tune", 1, g, maker, State::ForSale));
    let once = PartRow { later: true, ..of(Grade::OneOff, "Shiroku Dusty Quilt") };
    let first = |m: &Model| m.fresh().next().map(|r| r.maker.clone()).unwrap();
    let mut m = model();
    m.kinds[2].rows = vec![part("na_tune", 0, Grade::Standard, "Original", State::Fitted), of(Grade::Tuned, "Auvrelle"), once.clone()];
    assert_eq!(first(&m), "Shiroku Dusty Quilt");
    let n = m.fresh().count();
    // one for another car is not among the car's kinds
    m.kinds[2].rows.pop();
    m.one_off = Some(once);
    assert_eq!((first(&m), m.fresh().count()), ("Shiroku Dusty Quilt".into(), n));
}

#[test]
fn makers_are_up_and_down_and_stages_left_and_right() {
    let mut p = turbo();
    p.go(&[UP]);
    assert_eq!(p.0.part().unwrap().maker, "Shiroku");
    assert_eq!(p.go(&[Select]), Outcome::Stay, "it asks first");
    let yes = Outcome::Buy { key: key("turbo", 3, Which::Stock("Shiroku-3".into())), fit: true, body: 1 };
    assert_eq!(p.go(&[Select]), yes);
    // bought, not fitted; and Cancel
    assert_eq!(p.go(&[Select, RIGHT, Select]), Outcome::Buy { key: key("turbo", 3, Which::Stock("Shiroku-3".into())), fit: false, body: 1 });
    assert_eq!(p.go(&[Select, RIGHT, RIGHT, Select]), Outcome::Stay);
    assert_eq!(p.go(&[Select, Back]), Outcome::Stay);
    assert!(p.0.sheet.is_none() && p.cell() == (1, 3), "the question closed, the cursor where it was");
    // one that cannot be bought, an empty cell, the part on the car: nothing
    assert_eq!(p.go(&[UP, Select]), Outcome::Stay);
    assert_eq!(p.go(&[LEFT, Select]), Outcome::Stay);
    assert_eq!(p.go(&[RIGHT, DOWN, DOWN, Select]), Outcome::Stay);
    assert!(p.0.sheet.is_none());
    // the original part back from anywhere
    assert_eq!(p.go(&[ButtonX]), Outcome::Fit(key("turbo", 0, Which::Standard)));
    p.go(&[Back]);
    assert_eq!((p.0.shop.level, p.0.shop.tile), (Level::Cats, 4));
    assert_eq!(p.go(&[Back]), Outcome::Leave);
}

#[test]
fn a_cell_with_two_parts_opens_into_them() {
    let mut p = turbo();
    p.go(&[UP, LEFT, LEFT]);
    assert_eq!(p.0.parts_here().len(), 2);
    assert!(p.0.part().is_none());
    assert_eq!(p.go(&[Select]), Outcome::Stay);
    assert_eq!(p.0.shop.pick, Some(0));
    p.go(&[RIGHT, RIGHT]);
    assert_eq!(p.0.shop.pick, Some(1), "no part after the last");
    assert_eq!(p.go(&[Select]), Outcome::Fit(key("turbo", 1, Which::Owned(2))));
    assert_eq!(p.go(&[LEFT, Select]), Outcome::Fit(key("turbo", 1, Which::Owned(1))));
    p.go(&[Back]);
    assert_eq!((p.0.shop.pick, p.0.shop.level), (None, Level::Part), "Circle closes the cell first");
    // by mouse: each part has its place beside the one on the car, with no click on the cell before
    assert_eq!(p.click(Hit::Card(1)), Outcome::Fit(key("turbo", 1, Which::Owned(2))));
    p.go(&[Back]);
    assert_eq!(p.click(Hit::Grid(1, 1)), Outcome::Stay);
    assert_eq!(p.0.shop.pick, Some(0));
    // the mouse goes over other cells on its way to the parts: the open cell stays
    let [x, y] = p.find(Hit::Grid(2, 2));
    p.0.apply(MenuAction::PointerMove { x, y }, Source::Mouse);
    assert_eq!((p.cell(), p.0.shop.pick), ((1, 1), Some(0)));
    assert_eq!(p.click(Hit::Card(0)), Outcome::Fit(key("turbo", 1, Which::Owned(1))));
}

#[test]
fn a_fit_that_takes_another_part_off_asks_with_cancel_lit() {
    let mut p = Pad::new();
    // the engine's only kind here
    p.go(&[RIGHT, RIGHT, Select]);
    assert_eq!(p.0.page_kind().unwrap().id, "na_tune");
    let shiroku = key("na_tune", 1, Which::Owned(9));
    p.go(&[RIGHT, DOWN]);
    assert_eq!(p.0.part().unwrap().key, shiroku);
    assert_eq!(p.go(&[Select]), Outcome::Stay, "an owned one asks too");
    assert!(matches!(&p.0.sheet, Some(Sheet::Ask { what: Ask::Fit, answer: 2, .. })));
    assert_eq!(p.go(&[Select]), Outcome::Stay, "Cancel");
    assert_eq!(p.go(&[Select, LEFT, Select]), Outcome::Fit(shiroku.clone()));
    p.go(&[UP, Select]);
    assert!(matches!(&p.0.sheet, Some(Sheet::Ask { what: Ask::Buy, answer: 2, .. })));
    p.go(&[Back]);
    // by mouse
    assert_eq!(p.click(Hit::Grid(1, 1)), Outcome::Stay);
    assert_eq!(p.click(Hit::Answer(0)), Outcome::Fit(shiroku));
}

#[test]
fn the_shops_tiles_by_pad_and_mouse() {
    let mut p = Pad::new();
    p.go(&[Select]);
    assert_eq!(p.0.shop.level, Level::Cats, "nothing offered: the tile does not open");
    p.go(&[RIGHT, RIGHT, RIGHT, RIGHT, DOWN, DOWN]);
    assert_eq!(p.0.shop.tile, 9, "the bar under the tile");
    p.go(&[LEFT, UP]);
    assert_eq!(p.0.shop.tile, 4);
    p.click(Hit::Tile(8));
    assert_eq!((p.0.shop.level, p.0.list().len()), (Level::New, 1));
    assert_eq!(p.0.part().unwrap().maker, "Shiroku");
    p.go(&[ButtonY]);
    assert_eq!((p.0.shop.level, p.cell()), (Level::Part, (1, 3)), "the part's own page");
    p.go(&[Back]);
    p.click(Hit::Tile(9));
    assert_eq!((p.0.shop.level, p.0.list().len()), (Level::Kits, 1));
    assert_eq!(p.go(&[Select, Back]), Outcome::Stay);
    // the wheels' sheet from their tile
    p.click(Hit::Tile(6));
    assert!(p.0.wheels().is_some());
    p.click(Hit::Wheel(1));
    assert_eq!(p.click(Hit::Answer(0)), Outcome::Wheel(7));
    assert_eq!(p.click(Hit::Back), Outcome::Stay);
    assert!(p.0.wheels().is_none());
}

#[test]
fn installed_shows_the_slots_and_sells() {
    let mut p = Pad::new();
    assert_eq!(p.go(&[PageNext]), Outcome::Space);
    p.go(&[DOWN, DOWN, DOWN]);
    let all: Vec<&State> = p.0.own_rows(3).iter().map(|r| &r.state).collect();
    assert_eq!(all, [&State::Fitted, &State::Owned, &State::Owned, &State::Owned], "nothing that is only for sale");
    assert_eq!(p.0.spares(3), 2);
    p.go(&[Select, DOWN, DOWN]);
    assert_eq!(p.go(&[Select]), Outcome::Fit(key("turbo", 1, Which::Owned(1))));
    // selling asks, Cancel lit
    assert_eq!(p.go(&[Start, Select]), Outcome::Stay);
    assert_eq!(p.go(&[Start, LEFT, Select]), Outcome::Sell(key("turbo", 1, Which::Owned(1))));
    // (the keys have no Start: Square is one in the list)
    p.go(&[ButtonX]);
    assert!(matches!(&p.0.sheet, Some(Sheet::Ask { what: Ask::Sell, .. })));
    p.go(&[Back]);
    // the same part in the Shop, and back
    p.go(&[ButtonY]);
    assert_eq!((p.0.space, p.cell()), (Space::Shop, (1, 1)));
    p.go(&[Back]);
    assert_eq!(p.0.space, Space::Installed);
    p.go(&[Back]);
    assert_eq!(p.go(&[ButtonX]), Outcome::Fit(key("turbo", 0, Which::Standard)), "the original part back, from the slots");
    // the parts that do not fit, in the last line
    p.go(&[DOWN, DOWN, Select]);
    assert!(p.0.own_row().is_some_and(|r| r.key.kind == "clutch"));
    assert_eq!(p.go(&[Select]), Outcome::Stay);
    assert_eq!(p.go(&[Start, LEFT, Select]), Outcome::Sell(key("clutch", 1, Which::Owned(20))));
    // by mouse: the slot, the part, and Sell in the hints
    p.click(Hit::Slot(3));
    assert_eq!(p.click(Hit::Own(3)), Outcome::Fit(key("turbo", 1, Which::Owned(2))));
    let sell = p.0.hints().iter().position(|h| h.1 == "Sell").unwrap();
    p.click(Hit::Hint(sell));
    assert_eq!(p.click(Hit::Answer(0)), Outcome::Sell(key("turbo", 1, Which::Owned(2))));
    p.click(Hit::Slot(4));
    assert!(p.0.wheels().is_some(), "the wheels have their sheet");
}

#[test]
fn every_button_in_the_hints_has_a_place_for_the_mouse() {
    let mut p = turbo();
    for (pages, a) in [(0, ButtonX), (0, ButtonY), (2, ButtonY)] {
        for _ in 0..pages {
            p.0.apply(PageNext, Source::Pad(0));
        }
        let k = p.0.hints().iter().position(|h| h.2 == Some(a)).unwrap();
        let mut by_pad = p.0.clone();
        let out = by_pad.apply(a, Source::Pad(0));
        assert_eq!(p.click(Hit::Hint(k)), out, "{a:?}");
        assert_eq!((p.0.space, p.0.sheet.is_some()), (by_pad.space, by_pad.sheet.is_some()));
        (p, _) = (turbo(), ());
    }
    // no hint is past the page's edges, and none over another
    for space in Space::ALL {
        let mut p = Pad::new();
        p.0.go_space(space.0);
        let all = p.0.hint_rects();
        assert!(all[0].1[0] >= at::X - 1.0);
        assert!(all.windows(2).all(|w| w[0].1[0] + w[0].1[2] <= w[1].1[0] + 1.0));
    }
}

#[test]
fn settings_by_steps_and_by_the_mouse() {
    let mut p = Pad::new();
    p.go(&[PageNext, PageNext]);
    assert!(p.0.on_value());
    assert_eq!(p.go(&[RIGHT]), Outcome::Step { setting: 0, at: 0, by: 1 });
    assert_eq!(p.go(&[DOWN, LEFT]), Outcome::Step { setting: 0, at: 1, by: -1 }, "front, then rear");
    assert_eq!(p.go(&[DOWN, Start]), Outcome::Reset(vec![1]));
    assert_eq!(p.go(&[ButtonX]), Outcome::Reset(vec![0, 1]));
    // the knob of the first line's rear value, pulled over the whole bar and past its end
    let [_, y] = p.find(Hit::Bar(0, 1));
    let x = |v: f32| settings::BAR[0] + settings::BAR[1] * (v - 100.0) / 100.0;
    let mut act = |a| p.0.apply(a, Source::Mouse);
    act(MenuAction::PointerMove { x: x(150.0), y });
    assert_eq!(act(MenuAction::PointerPress(PointerButton::Primary)), Outcome::Stay, "it is there already");
    assert_eq!(act(MenuAction::PointerMove { x: x(163.4), y }), Outcome::Step { setting: 0, at: 1, by: 13 });
    assert_eq!(act(MenuAction::PointerMove { x: x(400.0), y: y + 300.0 }), Outcome::Step { setting: 0, at: 1, by: 50 });
    act(MenuAction::PointerRelease);
    assert_eq!(act(MenuAction::PointerMove { x: x(120.0), y }), Outcome::Stay, "let go");
    // a click on the bar puts the value there; one on the name lights the line
    act(MenuAction::PointerMove { x: x(110.0), y });
    assert_eq!(act(MenuAction::PointerPress(PointerButton::Primary)), Outcome::Step { setting: 0, at: 1, by: -40 });
    act(MenuAction::PointerRelease);
    act(MenuAction::PointerMove { x: at::X + 20.0, y });
    assert_eq!(act(MenuAction::PointerPress(PointerButton::Primary)), Outcome::Stay);
    assert!(!p.0.dragging());
    // a group with nothing to set opens its part
    p.click(Hit::Tab(1));
    assert!(p.0.on_tabs && !p.0.on_value());
    p.go(&[Select]);
    assert_eq!(p.0.page_kind().map(|k| k.id.as_str()), Some("turbo"));
}

#[test]
fn presets_and_the_machine_test() {
    let mut p = Pad::new();
    p.go(&[PageNext, PageNext, ButtonY]);
    assert_eq!(p.go(&[Select]), Outcome::Stay, "an empty preset does not load");
    assert_eq!(p.go(&[DOWN, RIGHT, Select]), Outcome::Save(1));
    p.go(&[ButtonY]);
    assert_eq!(p.click(Hit::Preset(2, 1)), Outcome::Save(2));
    assert_eq!(p.go(&[PageNext]), Outcome::Space);
    assert_eq!(p.go(&[DOWN, Select]), Outcome::Run(1));
    assert_eq!(p.click(Hit::Row(0)), Outcome::Run(0));
    assert_eq!(p.go(&[PagePrev]), Outcome::Space);
}

#[test]
fn the_cursor_stays_when_the_car_changes() {
    let mut p = turbo();
    p.go(&[UP]);
    // the Shiroku is bought: its line and stage stay under the cursor
    let mut m = model();
    m.kinds[3].rows[5].state = State::Fitted;
    m.kinds[3].rows[6].state = State::Owned;
    p.0.set_model(m);
    assert_eq!((p.0.part().unwrap().maker.as_str(), p.cell()), ("Shiroku", (1, 3)));
    // sold from Installed: the cursor stays in the list, on a part that is there
    p.0.go_space(Space::Installed);
    p.go(&[DOWN, DOWN, DOWN, Select, DOWN, DOWN, DOWN, DOWN]);
    let mut m = model();
    m.kinds[3].rows.retain(|r| r.key.which != Which::Owned(2));
    p.0.set_model(m);
    assert!(p.0.own_row().is_some());
}

#[test]
fn a_car_that_cannot_have_parts_says_why_and_goes_back() {
    let mut p = Pad::new();
    p.0.open(Model { refused: Some("No parts.".into()), ..Model::default() }, 0.0);
    assert_eq!(p.go(&[PageNext, Select, DOWN]), Outcome::Stay);
    assert_eq!(p.go(&[Back]), Outcome::Leave);
    assert_eq!(Arc::strong_count(&p.0.model), 1);
}
