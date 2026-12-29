use super::*;

const UP: MenuAction = MenuAction::Move(Dir::Up);
const DOWN: MenuAction = MenuAction::Move(Dir::Down);
const CLICK: MenuAction = MenuAction::PointerPress(PointerButton::Primary);

/// The middle of shown row `k`.
fn row_at(k: usize) -> (f32, f32) {
    (TEXT_X + 20.0, ROW_Y + PITCH * k as f32 + 30.0)
}

#[test]
fn the_list_scrolls_and_stops_at_its_ends() {
    let mut l = TitleList::new(|_| true);
    assert_eq!((l.row(), l.top), (Row::Start, 0));
    l.apply(UP, None);
    assert_eq!((l.row(), l.top), (Row::Start, 0));
    for _ in 0..4 {
        l.apply(DOWN, None);
    }
    assert_eq!((l.row(), l.top), (Row::Options, 1));
    for _ in 0..4 {
        l.apply(DOWN, None);
    }
    assert_eq!((l.row(), l.top), (Row::Exit, 2));
    assert_eq!(l.apply(MenuAction::Select, None), Some(Row::Exit));
    for _ in 0..6 {
        l.apply(UP, None);
    }
    assert_eq!((l.row(), l.top), (Row::Start, 0));
}

/// With nothing installed the list starts on Library, and the rows that cannot be chosen are passed over.
#[test]
fn closed_rows_are_shown_and_passed_over() {
    let open = |r: Row| matches!(r, Row::Library | Row::Options | Row::Exit);
    let mut l = TitleList::new(open);
    assert_eq!((l.row(), l.top), (Row::Library, 0));
    assert_eq!(l.apply(CLICK, Some(row_at(0))), None, "Start Game cannot be chosen");
    for _ in 0..3 {
        l.apply(DOWN, None);
    }
    assert_eq!((l.row(), l.top), (Row::Exit, 2));
    for _ in 0..3 {
        l.apply(UP, None);
    }
    assert_eq!((l.row(), l.top), (Row::Library, 0), "the rows above it show again");
    let mut none = TitleList::new(|_| false);
    none.apply(DOWN, None);
    assert_eq!(none.apply(MenuAction::Select, None), None);
}

#[test]
fn the_pointer_picks_rows_and_arrows() {
    let mut l = TitleList::new(|_| true);
    let (x, y) = row_at(2);
    assert_eq!(l.apply(MenuAction::PointerMove { x, y }, None), None);
    assert_eq!(l.row(), Row::Load);
    assert_eq!(l.apply(CLICK, Some((x, y))), Some(Row::Load));
    // no up arrow while the list is at its top; the down arrow goes on
    assert_eq!(l.hit((MIDDLE, UP_Y + 20.0)), None);
    for _ in 0..3 {
        l.apply(CLICK, Some((MIDDLE, DOWN_Y + 10.0)));
    }
    assert_eq!((l.row(), l.top), (Row::Exit, 2));
    assert_eq!(l.hit((MIDDLE, DOWN_Y + 10.0)), None);
    assert_eq!(l.hit((MIDDLE, UP_Y + 20.0)), Some(Hit::Up));
    assert_eq!(l.apply(CLICK, Some((100.0, 100.0))), None);
}

#[test]
fn the_words_have_outlines_and_a_width() {
    for r in Row::ALL {
        let (p, w) = outline(r.name(), TEXT).unwrap();
        assert!(p.len() >= r.name().chars().filter(|c| *c != ' ').count(), "{r:?}");
        assert!(w > 60.0 && w < 320.0, "{r:?} {w}");
    }
}

#[test]
fn the_logo_fades_at_its_edges_only() {
    let img = engine_render::Image { width: 400, height: 300, rgba: [200, 100, 50, 255].repeat(400 * 300) };
    for (w, h) in [(200u32, 150u32), (400, 300), (800, 600)] {
        let px = faded(&img, w, h);
        assert_eq!(px.len(), (w * h * 4) as usize);
        let at = |x: u32, y: u32| &px[((y * w + x) * 4) as usize..][..4];
        assert_eq!(at(w / 2, h / 2), [200, 100, 50, 255]);
        assert!(at(0, h / 2)[3] < 3 && at(w / 2, h - 1)[3] < 3);
    }
}
