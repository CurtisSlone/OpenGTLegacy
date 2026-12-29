//! Tests of the boot and title states, the title list, the Library page and which titles count as installed.

use input::{MenuAction, Source};

use super::support::{game, layout};
use crate::{Game, GameState, Session, TickInput};

#[test]
fn boot_title_menu() {
    // (the title of the recordings from before its list)
    let mut g = game(false);
    g.session.controls.title_list = false;
    assert_eq!(g.state.name(), "Boot");
    g.tick(TickInput::default(), &mut []);
    assert_eq!(g.state.name(), "Title");
    for _ in 0..5 {
        g.tick(TickInput::default(), &mut []);
    }
    assert!(matches!(g.state, GameState::Title(t) if t.idle_ticks == 5));
    assert_eq!(format!("{:?}", g.state), "Title(Title { idle_ticks: 5 })", "as the recordings' dumps have it");
    let mut i = TickInput::default();
    i.action(MenuAction::Move(input::Dir::Right), Source::Keyboard);
    g.tick(i, &mut []);
    assert_eq!(g.state.name(), "Title", "a move does not leave the title");
    let mut i = TickInput::default();
    i.action(MenuAction::Start, Source::Pad(0));
    g.tick(i, &mut []);
    assert_eq!(g.state, GameState::Menu);
    // two players' views, the first one shown
    assert!(g.views.players[0].active && !g.views.players[1].active);
}

/// The title screen's list: with nothing installed it starts on Library and Start Game cannot be chosen; Library and
/// Options open their pages, where Back is the title again as it was; Exit ends the game.
#[test]
fn the_title_lists_rows_do_what_they_say() {
    use menu::title::Row;
    let act = |g: &mut Game, a: MenuAction| {
        let mut i = TickInput::default();
        i.action(a, Source::Pad(0));
        g.tick(i, &mut []);
        g.tick(TickInput::default(), &mut []);
    };
    let row = |g: &Game| match g.state {
        GameState::Title(t) => t.list.map(|l| l.row()),
        _ => None,
    };
    let (down, back) = (MenuAction::Move(input::Dir::Down), MenuAction::Back);
    let mut g = game(false);
    g.tick(TickInput::default(), &mut []);
    assert_eq!(row(&g), Some(Row::Library));
    act(&mut g, MenuAction::Select);
    assert_eq!(g.state, GameState::Menu);
    assert_eq!(g.menu.layout.pages[g.menu.menu.page].name, "Library");
    assert!(g.menu.library.is_open(), "the focus is in the page");
    act(&mut g, back);
    assert!(row(&g) == Some(Row::Library) && !g.menu.library.is_open());
    act(&mut g, down);
    act(&mut g, MenuAction::Select);
    assert!(g.state == GameState::Menu && g.menu.options.is_open());
    act(&mut g, back);
    assert!(row(&g) == Some(Row::Options) && !g.menu.options.is_open());
    // another page shown from there: the title is no longer behind Back
    act(&mut g, MenuAction::Select);
    let tools = g.menu.layout.page_index("Tools").unwrap();
    let l = g.menu.layout.clone();
    g.menu.menu.go_page(&l, tools, 0.0);
    g.tick(TickInput::default(), &mut []);
    act(&mut g, back);
    assert_eq!(g.state, GameState::Menu);

    let mut g = game(false);
    g.tick(TickInput::default(), &mut []);
    act(&mut g, down);
    act(&mut g, down);
    assert!(row(&g) == Some(Row::Exit) && !g.quit());
    act(&mut g, MenuAction::Start);
    assert!(g.quit());
}

/// The Library page asks the window's service: to look when it is entered, to install or stop on its first row, for
/// another file on a title's row, and the state holds no more than where the highlight is.
#[test]
fn the_library_page_asks_and_changes_nothing() {
    use crate::GameEvent;
    struct Asks(Vec<crate::library::Ask>);
    impl engine_core::Observer<GameEvent> for Asks {
        fn observe(&mut self, e: &GameEvent) {
            if let GameEvent::Library(a) = e {
                self.0.push(*a);
            }
        }
    }
    use crate::library::Ask;
    let mut asks = Asks(Vec::new());
    let mut g = game(true);
    let l = g.menu.layout.clone();
    g.tick(TickInput::default(), &mut [&mut asks]);
    g.menu.menu.go_page(&l, l.page_index("Library").unwrap(), g.now());
    g.menu.menu.to_side(&l);
    g.tick(TickInput::default(), &mut [&mut asks]);
    assert!(!g.dump().contains("library "), "the focus on the side menu: nothing of the page in the dump");
    let mut act = |g: &mut Game, a: MenuAction| {
        let mut i = TickInput::default();
        i.action(a, Source::Pad(0));
        g.tick(i, &mut [&mut asks]);
        g.tick(TickInput::default(), &mut [&mut asks]);
        std::mem::take(&mut asks.0)
    };
    assert_eq!(act(&mut g, MenuAction::Select), [Ask::Look]);
    assert!(g.menu.library.is_open() && g.dump().contains("library "));
    let garage = g.garage.clone();
    assert_eq!(act(&mut g, MenuAction::Select), [Ask::Main]);
    assert_eq!(act(&mut g, MenuAction::Move(input::Dir::Down)), []);
    assert_eq!(act(&mut g, MenuAction::Select), [Ask::Pick { title: 0, step: 1 }]);
    assert_eq!(act(&mut g, MenuAction::Move(input::Dir::Left)), [Ask::Pick { title: 0, step: -1 }]);
    assert_eq!(act(&mut g, MenuAction::Move(input::Dir::Down)), []);
    assert_eq!(act(&mut g, MenuAction::Move(input::Dir::Right)), [Ask::Pick { title: 1, step: 1 }]);
    assert_eq!(act(&mut g, MenuAction::Back), []);
    assert!(!g.menu.library.is_open() && g.state == GameState::Menu && g.garage == garage);
}

/// Without a list of careers (a recording from before them, no save folder) the title is as it was; with one, what can
/// be chosen goes by it.
#[test]
fn the_title_goes_by_the_careers() {
    use crate::garage::careers::{Career, Careers, Found, Summary};
    use menu::title::Row;
    let d = std::env::temp_dir().join(format!("gtl-title-careers-{}", std::process::id()));
    std::fs::create_dir_all(d.join("gt2")).unwrap();
    std::fs::create_dir_all(d.join("other/gt1")).unwrap();
    let first = |root: &std::path::Path, careers: Option<Careers>| {
        let session = Session { roots: vec![root.to_path_buf()], careers, ..Session::default() };
        let mut g = Game::new(session, layout());
        g.tick(TickInput::default(), &mut []);
        let GameState::Title(t) = g.state else { panic!("{:?}", g.state) };
        t.list.unwrap().row()
    };
    let one = Career { slot: 1, save: Found::Good(Summary::default()), ..Career::default() };
    let list = |running, list: &[&Career]| Some(Careers { running, list: list.iter().map(|c| (*c).clone()).collect() });
    let bad = Career { save: Found::Unread, ..one.clone() };
    assert_eq!(first(&d, None), Row::Start);
    assert_eq!(first(&d, list(1, &[&one])), Row::Start);
    assert_eq!(first(&d, list(1, &[])), Row::New);
    assert_eq!(first(&d, list(1, &[&bad])), Row::New);
    assert_eq!(first(&d.join("other"), list(1, &[])), Row::Library, "GT2 is needed for a career");
    assert_eq!(first(&d.join("none"), list(1, &[&one])), Row::Library, "nothing installed");
    std::fs::remove_dir_all(&d).unwrap();
}

/// An install stopped before its end leaves its folder and the lock: the title counts as not installed.
#[test]
fn a_stopped_install_is_no_installed_title() {
    let d = std::env::temp_dir().join(format!("gtl-titles-{}", std::process::id()));
    for t in ["gt1", "gt2"] {
        std::fs::create_dir_all(d.join(t)).unwrap();
    }
    assert_eq!(crate::installed_titles(std::slice::from_ref(&d)), ["gt1", "gt2"]);
    std::fs::write(d.join("gt2").join("install.lock"), "").unwrap();
    assert_eq!(crate::installed_titles(std::slice::from_ref(&d)), ["gt1"]);
    std::fs::remove_dir_all(&d).unwrap();
}
