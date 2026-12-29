//! Tests of the mouse in the menus: clicks on the side menu, after a full page, and silent moves.

use input::{MenuAction, Source};

use super::support::{game, layout, run};
use crate::script::Run;
use crate::{Game, GameState, TickInput};

/// `g` ticked with the mouse at `to` and, with `click`, pressed there.
fn mouse(g: &mut Game, to: (f32, f32), click: bool) {
    let mut i = TickInput::default();
    i.action(MenuAction::PointerMove { x: to.0, y: to.1 }, Source::Mouse);
    if click {
        i.action(MenuAction::PointerPress(input::PointerButton::Primary), Source::Mouse);
    }
    g.tick(i, &mut []);
}

/// A click on Garage (or Options) in the side menu leaves Arcade Mode for that page, entered; one on Arcade Mode stays.
#[test]
fn the_side_menu_leaves_arcade_mode_by_mouse() {
    let l = layout();
    let at = |id: &str| {
        let r = l.hotspots.iter().find(|h| h.id == id).unwrap().rect;
        (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5)
    };
    for (id, state, garage, options) in [
        ("mode-garage", GameState::Menu, true, false),
        ("mode-options", GameState::Menu, false, true),
        ("mode-arcade", GameState::Arcade, false, false),
    ] {
        let mut g = game(true);
        g.tick(TickInput::default(), &mut []);
        g.menu.menu.go_page(&l, l.page_index("Arcade Mode").unwrap(), g.now());
        g.state = GameState::Arcade;
        mouse(&mut g, at(id), true);
        g.tick(TickInput::default(), &mut []);
        assert_eq!(g.state, state, "{id}");
        assert_eq!((g.menu.garage.is_open(), g.menu.options.is_open()), (garage, options), "{id}");
    }
}

/// The mouse moved while the Dealerships filled the screen: the next click in the menu acts where the mouse is now.
#[test]
fn a_click_after_a_full_page_acts_where_the_mouse_is() {
    let l = layout();
    let cars = l.page_index("Buy Cars").unwrap();
    let mut g = game(true);
    g.tick(TickInput::default(), &mut []);
    g.menu.menu.go_page(&l, cars, g.now());
    for _ in 0..60 {
        g.tick(TickInput::default(), &mut []);
    }
    let t = l.pages[cars].tiles.iter().find(|t| t.id == "dealers").unwrap().rect;
    let scroll = g.menu.menu.scroll(g.now());
    let tile = (l.page_x(cars, scroll, 1.0) + t[0] + 50.0, l.strip.y + t[1] + 50.0);
    mouse(&mut g, tile, true);
    g.menu.dealers.open();
    let r = l.hotspots.iter().find(|h| h.id == "mode-tools").unwrap().rect;
    let item = (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5);
    mouse(&mut g, item, false);
    while g.menu.dealers.is_open() {
        let mut i = TickInput::default();
        i.action(MenuAction::Back, Source::Keyboard);
        g.tick(i, &mut []);
    }
    let mut i = TickInput::default();
    i.action(MenuAction::PointerPress(input::PointerButton::Primary), Source::Mouse);
    g.tick(i, &mut []);
    assert!(!g.menu.dealers.is_open(), "opened again from the old place");
    assert_eq!(g.menu.menu.pointer, Some(item));
    assert_eq!(l.pages[g.menu.menu.page].name, "Tools");
}

/// A mouse that only moves makes no sound, on an item or off it; a key and a click are heard.
#[test]
fn moving_the_mouse_is_silent() {
    let mut r = run("wait 0.1\n", 60);
    r.script("connect 0\nwait 0.3\n").unwrap();
    let heard = |r: &mut Run, s: &str| {
        let n = r.game.cues.0;
        r.script(s).unwrap();
        r.game.cues.0.wrapping_sub(n)
    };
    assert_eq!(heard(&mut r, "move 1140 300\nwait 0.2\n"), 0, "onto a tile");
    assert!(r.game.menu.menu.hover.is_some());
    assert_eq!(heard(&mut r, "move 20 1060\nwait 0.2\n"), 0, "onto nothing");
    let moves = "move 700 500\nwait 0.2\nmove 1500 300\nwait 0.2\nmove 300 300\nwait 0.2\n";
    assert_eq!(heard(&mut r, moves), 0, "over the page");
    assert_eq!(heard(&mut r, "key left\nwait 0.2\n"), 1, "a key");
    assert_eq!(heard(&mut r, "move 1140 300\nclick\nwait 0.2\n"), 1, "a click");
}
