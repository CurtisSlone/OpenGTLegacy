use super::*;

fn layout() -> Layout {
    Layout::from_json(include_str!("../../../../assets/menu/gt-menu-v2.json")).unwrap()
}

/// The repo layout with the Leagues and Buy Cars as main pages beside GT Mode: a mode of several pages.
fn paged() -> Layout {
    let mut l = layout();
    for p in l.pages.iter_mut().filter(|p| p.name == "Leagues" || p.name == "Buy Cars") {
        p.parent = None;
    }
    l
}

fn row_of(l: &Layout, id: &str) -> usize {
    l.focus_rows().iter().position(|&h| l.hotspots[h].id == id).unwrap()
}

/// Left from the left-most tile of any page (not only the first) reaches the left column at the current
/// mode's row; Right goes back into the page at the row's height.
#[test]
fn left_from_the_left_most_tile_of_any_page_reaches_the_column() {
    let l = layout();
    let k = Source::Pad(0);
    for name in ["GT Mode", "Leagues", "Legacy Races", "Buy Cars", "Tools"] {
        let p = l.page_index(name).unwrap();
        let mut m = Menu::new(&l);
        m.go_page(&l, p, 0.0);
        // from the right-most tile: Left steps through the page first, then into the column
        let rects = Menu::rects(&l, p);
        m.selected[p] = entry_tile(&rects, Dir::Left, 0.0);
        for _ in 0..rects.len() + 1 {
            if m.side.is_some() {
                break;
            }
            m.apply(&l, MenuAction::Move(Dir::Left), k, 0.0);
        }
        assert_eq!(m.page, p, "{name}: Left never leaves for another page");
        let row = m.side.unwrap_or_else(|| panic!("{name}: the column not reached"));
        assert_eq!(
            l.hotspots[l.focus_rows()[row]].id,
            l.mode_of(p),
            "{name}: the page's own row"
        );
        // Right: back into the same page, on a tile of its left edge
        m.apply(&l, MenuAction::Move(Dir::Right), k, 0.0);
        assert_eq!((m.side, m.page), (None, p), "{name}");
        let x = rects[m.selected[p]][0];
        assert!(rects.iter().all(|r| r[0] >= x - 1.0), "{name}: a left edge tile");
    }
}

/// The first page's first tile (Go Race, where the menu starts) is a left-most tile: one Left reaches the column.
#[test]
fn one_left_from_the_starting_tile_reaches_the_column() {
    let l = layout();
    let mut m = Menu::new(&l);
    m.apply(&l, MenuAction::Move(Dir::Left), Source::Pad(0), 0.0);
    assert_eq!((m.side, m.selected[0]), (Some(0), 0));
}

/// Each left column item owns a page: Up / Down on the column show each item's page in the content area
/// (another mode's pages are not drawn or hit), and the column keeps the focus.
#[test]
fn up_and_down_on_the_column_swap_the_page() {
    let l = layout();
    let mut m = Menu::new(&l);
    let k = Source::Keyboard;
    m.apply(&l, MenuAction::Move(Dir::Left), k, 0.0);
    m.apply(&l, MenuAction::Move(Dir::Left), k, 0.0);
    assert_eq!(m.side, Some(0));
    let mut seen = Vec::new();
    for _ in 0..l.focus_rows().len() + 2 {
        m.apply(&l, MenuAction::Move(Dir::Down), k, 1.0);
        let row = m.side.unwrap();
        assert_eq!(
            l.mode_of(m.page),
            l.hotspots[l.focus_rows()[row]].id,
            "the row's own page"
        );
        // a swap, not a slide
        assert!(!m.sliding(1.0));
        seen.push(l.pages[m.page].name.clone());
    }
    seen.dedup();
    assert_eq!(
        seen,
        [
            "Arcade Mode",
            "Garage",
            "Options",
            "Saves",
            "Manual",
            "Music",
            "Library",
            "Tools"
        ]
    );
    // the pages of other modes are not hit (GT Mode's first tile place on the Tools page is Tools' tile)
    let t0 = &l.pages[0].tiles[0];
    let p = (l.strip.x + t0.rect[0] + 10.0, l.strip.y + t0.rect[1] + 10.0);
    let tools = l.page_index("Tools").unwrap();
    assert_eq!(
        hit_test(&l, l.mode_of(m.page), m.scroll(1.0), p),
        Some(Hit::Tile { page: tools, tile: 0 })
    );
    // Up to the top: GT Mode shows its page again
    for _ in 0..20 {
        m.apply(&l, MenuAction::Move(Dir::Up), k, 2.0);
    }
    assert_eq!((m.side, m.page), (Some(0), 0));
}

/// GT Mode's row shows the GT page last shown (Buy Cars), not always the first one.
#[test]
fn a_row_shows_its_mode_s_last_page() {
    let l = paged();
    let cars = l.page_index("Buy Cars").unwrap();
    let mut m = Menu::new(&l);
    m.go_page(&l, cars, 0.0);
    m.apply(&l, MenuAction::Back, Source::Pad(0), 0.0);
    assert_eq!(m.side, Some(row_of(&l, "mode-gt")), "B on a main page: the column");
    m.apply(&l, MenuAction::Move(Dir::Down), Source::Pad(0), 1.0);
    assert_eq!(l.pages[m.page].name, "Arcade Mode");
    m.apply(&l, MenuAction::Move(Dir::Up), Source::Pad(0), 2.0);
    assert_eq!(m.page, cars);
}

/// An item with no page content yet (Manual) shows an empty page with its title; the focus stays in the
/// column there (nothing to select), and nothing panics on its empty tile list.
#[test]
fn an_empty_page_keeps_the_focus_in_the_column() {
    let l = layout();
    let mut m = Menu::new(&l);
    let k = Source::Pad(0);
    let manual = l.page_index("Manual").unwrap();
    assert!(l.pages[manual].tiles.is_empty() && l.view_of(manual).is_none());
    assert!(l.empty_page.is_some());
    m.to_side(&l);
    while l.hotspots[l.focus_rows()[m.side.unwrap()]].id != "mode-manual" {
        m.apply(&l, MenuAction::Move(Dir::Down), k, 0.0);
    }
    assert_eq!(m.page, manual);
    for a in [
        MenuAction::Move(Dir::Right),
        MenuAction::Select,
        MenuAction::Back,
        MenuAction::Start,
    ] {
        m.apply(&l, a, k, 0.0);
        assert!(m.side.is_some(), "{a:?}");
        assert_eq!((m.page, m.panel.as_ref()), (manual, None));
    }
    // with the focus on the page (a click on the row does that), every action is safe
    m.side = None;
    for a in [
        MenuAction::Move(Dir::Up),
        MenuAction::Move(Dir::Right),
        MenuAction::Select,
    ] {
        m.apply(&l, a, k, 0.0);
    }
    m.apply(&l, MenuAction::Move(Dir::Left), k, 0.0);
    assert!(m.side.is_some());
}

/// Arcade Mode is a page: moving onto its row shows it (nothing asked of the game yet); A or Right enters it
/// (the game takes the input from there); a click on the row or on the page's content does the same.
#[test]
fn the_arcade_page_is_entered_from_the_column_or_the_mouse() {
    let l = layout();
    let arcade = l.page_index("Arcade Mode").unwrap();
    assert_eq!(l.view_of(arcade), Some(crate::layout::ARCADE_VIEW));
    assert_eq!(crate::layout::ARCADE_VIEW, crate::ARCADE_SCREEN);
    let k = Source::Pad(0);
    for enter in [MenuAction::Select, MenuAction::Move(Dir::Right), MenuAction::Start] {
        let mut m = Menu::new(&l);
        m.to_side(&l);
        m.apply(&l, MenuAction::Move(Dir::Down), k, 0.0);
        assert_eq!((m.page, m.side), (arcade, Some(row_of(&l, "mode-arcade"))));
        assert!(m.take_screens().is_empty(), "only shown");
        m.apply(&l, enter, k, 0.0);
        assert_eq!(m.take_screens(), vec!["arcade".to_string()], "{enter:?}");
        assert_eq!((m.side, m.page), (None, arcade));
        // the game hands the focus back (B on its first page)
        m.to_side(&l);
        assert_eq!(m.side, Some(row_of(&l, "mode-arcade")));
    }
    // the mouse: the row, then the page's content
    let mut m = Menu::new(&l);
    let h = l.hotspots.iter().position(|h| h.id == "mode-arcade").unwrap();
    let c = center(l.hotspots[h].rect);
    m.apply(&l, MenuAction::PointerMove { x: c.0, y: c.1 }, Source::Mouse, 0.0);
    m.apply(&l, MenuAction::PointerPress(PointerButton::Primary), Source::Mouse, 0.0);
    assert_eq!((m.page, m.take_screens()), (arcade, vec!["arcade".to_string()]));
    m.apply(&l, MenuAction::PointerMove { x: 1100.0, y: 500.0 }, Source::Mouse, 0.0);
    assert_eq!(m.hover, Some(Hit::View(arcade)));
    m.apply(&l, MenuAction::PointerPress(PointerButton::Primary), Source::Mouse, 0.0);
    assert_eq!(m.take_screens(), vec!["arcade".to_string()]);
    // the dump text shows `side` only while set
    assert!(!format!("{m:?}").contains("side"));
}

#[test]
fn slide_eases_out_and_retargets() {
    let s = Slide::rest(0.0).retarget(1440.0, 10.0, 0.3);
    assert_eq!(s.at(10.0), 0.0);
    let half = s.at(10.15);
    // ease out: past the middle at half time (1 - 0.5^3 = 0.875)
    assert!((half - 1260.0).abs() < 0.01, "{half}");
    assert_eq!(s.at(10.3), 1440.0);
    assert_eq!(s.at(99.0), 1440.0);
    assert!(s.at(10.1) < 1440.0);
    // redirected mid-slide: starts where the strip is
    let r = s.retarget(2880.0, 10.15, 0.3);
    assert_eq!(r.at(10.15), half);
    assert_eq!(r.at(10.45), 2880.0);
    assert_eq!(Slide::rest(5.0).at(0.0), 5.0);
}

#[test]
fn sliding_is_while_the_strip_moves() {
    let l = layout();
    let mut m = Menu::new(&l);
    assert!(!m.sliding(0.0));
    m.slide = Slide::rest(0.0).retarget(1440.0, 10.0, 0.3);
    assert!(!m.sliding(9.9));
    assert!(m.sliding(10.0) && m.sliding(10.29));
    assert!(!m.sliding(10.31));
    // a slide to where the strip already is does not move it
    m.slide = Slide::rest(1440.0).retarget(1440.0, 20.0, 0.3);
    assert!(!m.sliding(20.1));
}

/// Only the shown mode's dots take a click: the place is empty in a mode of one page.
#[test]
fn the_dots_take_a_click_only_where_they_are_drawn() {
    let l = paged();
    let dot = |j: usize| MenuAction::PointerMove {
        x: l.dots.x + j as f32 * l.dots.step,
        y: l.dots.y,
    };
    for (page, to) in [("GT Mode", Some("Buy Cars")), ("Tools", None), ("Options", None)] {
        let mut m = Menu::new(&l);
        let k = l.page_index(page).unwrap();
        m.go_page(&l, k, 0.0);
        m.apply(&l, dot(2), Source::Mouse, 5.0);
        m.apply(&l, MenuAction::PointerPress(PointerButton::Primary), Source::Mouse, 5.0);
        let want = to.map_or(k, |n| l.page_index(n).unwrap());
        assert_eq!(m.page, want, "{page}");
    }
}

#[test]
fn hit_testing_follows_the_strip() {
    let l = paged();
    let s = &l.strip;
    // the first tile of page 0 at rest
    let t0 = &l.pages[0].tiles[0];
    let p = (s.x + t0.rect[0] + 10.0, s.y + t0.rect[1] + 10.0);
    assert_eq!(hit_test(&l, "mode-gt", 0.0, p), Some(Hit::Tile { page: 0, tile: 0 }));
    // the same screen point with the next main page at rest is that page's
    let next = l.main_pages()[1];
    let t1 = &l.pages[next].tiles[0];
    let p1 = (s.x + t1.rect[0] + 10.0, s.y + t1.rect[1] + 10.0);
    assert_eq!(
        hit_test(&l, "mode-gt", s.rest(1), p1),
        Some(Hit::Tile { page: next, tile: 0 })
    );
    // under the left column: never a tile, even when a page lies under it
    assert!(!matches!(
        hit_test(&l, "mode-gt", s.rest(1), (200.0, 300.0)),
        Some(Hit::Tile { .. })
    ));
    // the top bar covers the strip
    assert_eq!(hit_test(&l, "mode-gt", 0.0, (s.x + 10.0, 50.0)), None);
    // the left column's modes
    assert_eq!(hit_test(&l, "mode-gt", 0.0, (200.0, 160.0)), Some(Hit::Hotspot(0)));
    assert_eq!(
        hit_test(&l, "mode-gt", 0.0, (200.0, 150.0 + 7.0 * 84.0 + 5.0)),
        Some(Hit::Hotspot(7))
    );
    // the dots: main pages only (the third is Buy Cars, past the Legacy Races sub-page)
    let d = &l.dots;
    assert_eq!(
        hit_test(&l, "mode-gt", 0.0, (d.x + 2.0 * d.step, d.y)),
        Some(Hit::PageJump(l.page_index("Buy Cars").unwrap()))
    );
}

#[test]
fn neighbors_by_geometry() {
    // a big tile left over two stacked ones on the right
    let r = [
        [0.0, 0.0, 400.0, 820.0],
        [420.0, 0.0, 400.0, 400.0],
        [420.0, 420.0, 400.0, 400.0],
    ];
    assert_eq!(neighbor(&r, 0, Dir::Right), Some(1));
    assert_eq!(neighbor(&r, 1, Dir::Down), Some(2));
    assert_eq!(neighbor(&r, 2, Dir::Left), Some(0));
    assert_eq!(neighbor(&r, 0, Dir::Left), None);
    assert_eq!(neighbor(&r, 1, Dir::Up), None);
    // entering from the left: the left edge's tile nearest the row
    assert_eq!(entry_tile(&r, Dir::Right, 600.0), 0);
    // entering from the right: the right edge's, nearest y
    assert_eq!(entry_tile(&r, Dir::Left, 610.0), 2);
}

#[test]
fn moves_pages_and_panel() {
    let mut l = paged();
    let next = l.page_index("Leagues").unwrap();
    // (a tile that opens nothing)
    l.pages[next].tiles[0].screen = None;
    let mut m = Menu::new(&l);
    m.apply(&l, MenuAction::PageNext, Source::Keyboard, 0.0);
    assert_eq!(m.page, next);
    assert!(m.scroll(0.1) > 0.0 && m.scroll(0.1) < 1440.0);
    m.apply(&l, MenuAction::PagePrev, Source::Pad(0), 1.0);
    assert_eq!(m.page, 0);
    // right from License Center along page 0's top row, off its edge onto the next page
    m.selected[0] = 1;
    for _ in 0..3 {
        m.apply(&l, MenuAction::Move(Dir::Right), Source::Keyboard, 2.0);
    }
    assert_eq!(m.page, next);
    m.selected[next] = 0;
    m.apply(&l, MenuAction::Select, Source::Keyboard, 3.0);
    assert!(m.panel.is_some());
    m.apply(&l, MenuAction::PageNext, Source::Keyboard, 3.1);
    assert_eq!(m.page, next, "the panel takes input while open");
    m.apply(&l, MenuAction::Back, Source::Keyboard, 3.2);
    assert!(m.panel.is_none());
    // the wheel: one line down is the next main page (past the sub-page)
    m.apply(&l, MenuAction::PointerWheel(-1.0), Source::Mouse, 4.0);
    assert_eq!(m.page, l.page_index("Buy Cars").unwrap());
    // the cursor shows after the mouse, hides after a key
    m.apply(&l, MenuAction::PointerMove { x: 900.0, y: 300.0 }, Source::Mouse, 5.0);
    assert!(m.cursor().is_some());
    m.apply(&l, MenuAction::Move(Dir::Down), Source::Keyboard, 5.1);
    assert!(m.cursor().is_none());
}

/// Go Race, the leagues, the Legacy Races, and Back the same way.
#[test]
fn a_tile_opens_its_sub_page_and_back_returns() {
    let l = layout();
    let k = Source::Pad(0);
    let [leagues, legacy] = ["Leagues", "Legacy Races"].map(|n| l.page_index(n).unwrap());
    let mut m = Menu::new(&l);
    m.apply(&l, MenuAction::Select, k, 1.0);
    assert_eq!((m.page, m.selected[leagues]), (leagues, 0), "on the first league");
    assert_eq!(l.main_of(m.page), 0, "GT Mode stays lit");
    // a league's row asks for its hall; down the rows to the last
    m.apply(&l, MenuAction::Select, k, 2.0);
    assert_eq!(m.take_screens(), vec!["events-open".to_string()]);
    for row in 1..l.pages[leagues].tiles.len() {
        m.apply(&l, MenuAction::Move(Dir::Down), k, 2.1);
        assert_eq!(m.selected[leagues], row);
    }
    // LB / RB go by main pages, and GT Mode has one
    m.apply(&l, MenuAction::PageNext, k, 2.2);
    assert_eq!(m.page, leagues);
    m.apply(&l, MenuAction::Select, k, 3.0);
    assert_eq!((m.page, m.panel.as_ref()), (legacy, None));
    m.apply(&l, MenuAction::Back, k, 4.0);
    assert_eq!((m.page, m.selected[leagues]), (leagues, 5));
    m.apply(&l, MenuAction::Back, k, 5.0);
    assert_eq!((m.page, m.selected[0], m.side), (0, 0, None));
    m.apply(&l, MenuAction::Back, k, 6.0);
    assert_eq!((m.page, m.side), (0, Some(0)));
}

/// GT Mode's tiles under the stick as they lie on the page.
#[test]
fn the_stick_moves_over_gt_mode_s_four_tiles() {
    let l = layout();
    let ids: Vec<&str> = l.pages[0].tiles.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["go-race", "license", "buy-cars", "gtauto"]);
    let rects = Menu::rects(&l, 0);
    let to = |from: &str, d| neighbor(&rects, ids.iter().position(|i| *i == from).unwrap(), d).map(|k| ids[k]);
    assert_eq!(to("license", Dir::Right), Some("buy-cars"));
    assert_eq!(to("buy-cars", Dir::Right), Some("gtauto"));
    assert_eq!(to("license", Dir::Down), Some("go-race"));
    assert_eq!(to("buy-cars", Dir::Down), Some("go-race"));
    assert_eq!(to("go-race", Dir::Right), Some("gtauto"));
    assert!(to("go-race", Dir::Up).is_some() && to("gtauto", Dir::Left).is_some());
    assert_eq!((to("license", Dir::Left), to("go-race", Dir::Left)), (None, None));
}

#[test]
fn the_tools_mode_has_its_own_pages_and_starts_tools() {
    let l = layout();
    let tools = l.page_index("Tools").unwrap();
    let hs = l.hotspots.iter().position(|h| h.id == "mode-tools").unwrap();
    assert_eq!(l.mode_of(tools), "mode-tools");
    assert_eq!(l.mode_of(0), "mode-gt");
    assert!(
        !l.main_pages().contains(&tools),
        "LB / RB in GT Mode pass the Tools page by"
    );
    let mut m = Menu::new(&l);
    m.open(&l, Hit::Hotspot(hs), 0.0);
    assert_eq!((m.page, m.panel.as_ref()), (tools, None));
    // one page in this mode: LB / RB stay
    m.apply(&l, MenuAction::PageNext, Source::Pad(0), 1.0);
    assert_eq!(m.page, tools);
    // a tool tile asks for its screen once
    m.apply(&l, MenuAction::Select, Source::Pad(0), 2.0);
    assert_eq!(m.take_screens(), vec!["showroom".to_string()]);
    assert!(m.take_screens().is_empty());
    assert!(m.panel.is_none());
    // Back: the left column on Tools' row (the page still shown)
    m.apply(&l, MenuAction::Back, Source::Pad(0), 3.0);
    assert_eq!((m.page, m.side), (tools, Some(row_of(&l, "mode-tools"))));
}
