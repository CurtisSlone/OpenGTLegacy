use std::sync::Arc;

use super::*;
use crate::gtauto::Model;
use input::Source;

fn wheel(id: u32, maker: &str, state: State) -> Wheel {
    Wheel { id, key: String::new(), maker: maker.into(), name: String::new(), sub: String::new(), state, price: 2000 }
}

/// The car's own wheels (not on it), 8 of maker A (the second one on the car), 30 of maker B.
fn page() -> GtAuto {
    let mut wheels = vec![wheel(0, "Original", State::Owned)];
    wheels.extend((1..=8).map(|i| wheel(i, "A", if i == 2 { State::Fitted } else { State::ForSale })));
    wheels.extend((9..=38).map(|i| wheel(i, "B", State::ForSale)));
    let mut g = GtAuto::default();
    g.open(Model { wheels, ..Model::default() }, 0.0);
    g.open_wheels();
    g
}

#[test]
fn the_sheet_opens_on_the_fitted_wheel_and_goes_by_maker() {
    let mut g = page();
    let mut act = |a| {
        let out = g.apply(a, Source::Keyboard);
        (out, g.wheels().map(|w| (w.sel, w.top)))
    };
    use MenuAction::{Back, Move, PageNext, PagePrev};
    assert_eq!(act(Move(Dir::Up)).1, Some((2, 0)));
    assert_eq!(act(PageNext).1, Some((9, 0)));
    assert_eq!(act(PageNext).1, Some((9, 0)), "no maker after the last");
    for _ in 0..5 {
        act(Move(Dir::Down));
    }
    assert_eq!(act(Move(Dir::Down)).1, Some((38, 2)), "a short last line");
    assert_eq!(act(PagePrev).1, Some((1, 0)), "the maker before, not B's first");
    assert_eq!(act(PagePrev).1, Some((0, 0)));
    assert_eq!(act(Back), (Outcome::Stay, None));
}

#[test]
fn buying_asks_and_the_cars_own_wheels_go_straight_on() {
    let mut g = page();
    use MenuAction::{Back, Move, Select};
    let act = |g: &mut GtAuto, a| g.apply(a, Source::Keyboard);
    assert_eq!(act(&mut g, Select), Outcome::Stay, "it is on the car");
    assert_eq!(g.wheels().and_then(|w| w.ask), None);
    act(&mut g, Move(Dir::Right));
    act(&mut g, Select);
    assert_eq!(g.wheels().and_then(|w| w.ask), Some(0));
    act(&mut g, Move(Dir::Down));
    assert_eq!(act(&mut g, Select), Outcome::Stay, "Cancel");
    act(&mut g, Select);
    assert_eq!(act(&mut g, Back), Outcome::Stay);
    assert!(g.wheels().is_some_and(|w| w.ask.is_none() && w.sel == 3), "back from the question only");
    act(&mut g, Select);
    assert_eq!(act(&mut g, Select), Outcome::Wheel(3));
    // the game hands the car over again: the sheet stays where it was
    g.set_model((*Arc::clone(&g.model)).clone());
    assert_eq!(g.wheels().map(|w| w.sel), Some(3));
    g.select_wheel(0);
    assert_eq!(act(&mut g, Select), Outcome::Wheel(0));
}
