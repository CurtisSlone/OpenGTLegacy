//! Tests of saves: a failed save, memory cards that come and go, and careers made, changed and played again.

use menu::Layout;

use super::support::{LAYOUT, layout, quiet};
use crate::script::{Options, Run};
use crate::{Game, GameState, Session};

/// A save that cannot be written is said once and stays marked until one is written.
#[test]
fn a_failed_save_is_known() {
    use crate::garage::{SaveBytes, Writer};
    use engine_core::Observer;
    let dir = std::env::temp_dir().join(format!("gtl-save-health-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_file(&dir);
    // a file where the save folder should be: nothing can be written
    std::fs::write(&dir, b"x").unwrap();
    let store = engine_storage::Store::new(&dir);
    assert!(store.check_writable().is_err());
    let mut w = Writer {
        race: Default::default(),
        store: store.clone(),
        file: "career.gtls".into(),
        log: quiet,
        health: Default::default(),
    };
    let health = w.health.clone();
    let mut save = || {
        w.observe(&crate::GameEvent::Save(SaveBytes(vec![1, 2, 3])));
        assert!(engine_storage::writer::flush(std::time::Duration::from_secs(20)));
    };
    assert!(!health.failing());
    save();
    assert!(health.failing() && health.news().is_some());
    save();
    assert!(health.failing() && health.news().is_none(), "said once");
    std::fs::remove_file(&dir).unwrap();
    save();
    assert!(!health.failing());
    assert!(store.check_writable().is_ok());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Memory cards put into the folder, spoiled and taken out while New Game and the Garage show them. The recording has
/// what the pages showed, and replays without the folder.
#[test]
fn memory_cards_come_and_go_while_they_are_shown() {
    use crate::garage::{cards, careers};
    use crate::record::{Recorder, Recording, replay};
    let d = std::env::temp_dir().join(format!("gtl-cards-run-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let store = d.join("saves");
    std::fs::create_dir_all(d.join("ovol/gt2")).unwrap();
    std::fs::create_dir_all(&store).unwrap();
    let put = |n: &str, b: &[u8]| std::fs::write(store.join(n), b).unwrap();
    put("z.mcr", b"not a card");
    let mut place = cards::Place { dir: Some(store.clone()), ..Default::default() };
    place.listing = place.look();
    let offers = place.read(&place.listing, quiet);
    let session = Session {
        roots: vec![d.join("ovol")],
        careers: Some(careers::scan(&store, &[], 1)),
        store: Some(store.clone()),
        imports: offers.good,
        refused: offers.bad,
        cards: Some(place),
        ..Session::default()
    };
    let o = Options { display_hz: 60, size: (1920, 1080), out: d.clone() };
    let mut r = Run::new(Game::new(session, layout()), None, &o, quiet);
    let (to, layout_text) = (d.join("rec"), LAYOUT);
    let make = move |s: &Session| Recorder::create(&to, s, layout_text, &[]);
    r.recorder = Some(make(&r.game.session).unwrap());
    r.recorders = Some(Box::new(make));
    let row = |r: &Run, key: &str| {
        let rows = r.game.saves_model().tabs[0].sheets[0].rows.clone();
        rows.into_iter().find(|r| r.key == key).map(|r| (r.value, r.note))
    };
    r.script("wait 0.2\nkey enter\nwait 0.3\nkey down\nkey right\nwait 0.2").unwrap();
    let (value, note) = row(&r, "start").unwrap();
    assert_eq!((value.as_str(), note.contains("not a memory card")), ("z.mcr", true), "{note}");
    assert!(row(&r, "go").is_none() && row(&r, "no-card").is_some());
    // a card comes before it: the choice stays on its file; then that file is a card too
    put("a.ddf", &cards::tests::us());
    r.script("wait 2.5").unwrap();
    assert_eq!((r.game.session.imports.len(), row(&r, "start").unwrap().0.as_str()), (1, "z.mcr"));
    put("z.mcr", &cards::tests::us());
    r.script("wait 2.5").unwrap();
    assert_eq!((row(&r, "start").unwrap().0.as_str(), row(&r, "go").is_some()), ("z.mcr, 2 cars", true));
    // gone: a fresh start
    std::fs::remove_file(store.join("z.mcr")).unwrap();
    r.script("wait 2.5").unwrap();
    assert!(row(&r, "start").unwrap().0.starts_with("Fresh start"));
    r.script("key right\nwait 0.2\nkey down\nkey enter\nwait 0.5").unwrap();
    assert_eq!(r.game.garage.cars.len(), 2, "the career began with the card's cars");
    // the Garage's list, in the career's own game
    put("b.mcd", &[b'M', b'C', 0]);
    r.game.menu.garage.open(0.0);
    r.script("wait 0.1").unwrap();
    assert!(r.game.session.refused.is_empty(), "the cars are shown, not the cards");
    r.recorder.take().unwrap().end().unwrap();
    let mut n = 0;
    for e in std::fs::read_dir(d.join("rec")).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_some_and(|x| x == "rec") && std::fs::read_to_string(&p).unwrap().contains(" cards ") {
            let rec = Recording::read(&p).unwrap();
            assert!(rec.session(None).cards.is_none() && rec.refused.len() == 1);
            let rep = replay(&rec, Game::new(rec.session(None), layout()), &mut []);
            assert!(rep.exact(), "{:?}", rep.diverged);
            n += 1;
        }
    }
    assert_eq!(n, 1);
    std::fs::remove_dir_all(&d).unwrap();
}

/// The Saves page in a headless run, as the window does it: New Game from the title, a change, a second career, the
/// first again with what it had, a name, a copy, a delete. Each career has its own recording, and each replays exactly.
#[test]
fn careers_are_made_changed_and_gone_back_to() {
    use crate::garage::{careers, file};
    use crate::record::{Recorder, Recording, replay};
    let d = std::env::temp_dir().join(format!("gtl-careers-run-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let (store, rec) = (d.join("saves"), d.join("rec"));
    let layout_text = LAYOUT;
    // (a folder that counts as GT2 installed)
    std::fs::create_dir_all(d.join("ovol/gt2")).unwrap();
    let session = Session {
        roots: vec![d.join("ovol")],
        careers: Some(careers::scan(&store, &[], careers::last(&store))),
        store: Some(store.clone()),
        ..Session::default()
    };
    let o = Options { display_hz: 60, size: (1920, 1080), out: d.clone() };
    let mut r = Run::new(Game::new(session, layout()), None, &o, quiet);
    let to = rec.clone();
    let make = move |s: &Session| Recorder::create(&to, s, layout_text, &[]);
    r.recorder = Some(make(&r.game.session).unwrap());
    r.recorders = Some(Box::new(make));
    let title = |r: &Run| match r.game.state {
        GameState::Title(t) => t.list.map(|l| l.row()),
        _ => None,
    };
    let page = |r: &Run| r.game.menu.layout.pages[r.game.menu.menu.page].name.clone();
    // (a save is written on the writer thread, whenever that gets to it)
    let read = |f: &str| {
        assert!(engine_storage::writer::flush(std::time::Duration::from_secs(20)));
        file::decode(&std::fs::read(store.join(f)).unwrap()).unwrap()
    };
    let is = |r: &Run| (r.game.garage.name.clone().unwrap_or_default(), r.game.garage.progress.credits);
    // the highlight moved to the first row of that key, or its nth, and Enter
    let choose = |r: &mut Run, key: &str, nth: usize| {
        let rows: Vec<&str> = r.game.menu.saves.rows().iter().map(|r| r.key).collect();
        let found = rows.iter().enumerate().filter(|(_, k)| **k == key).nth(nth);
        let at = found.unwrap_or_else(|| panic!("{key}: {rows:?}")).0;
        while r.game.menu.saves.sel != at {
            let way = if r.game.menu.saves.sel < at { "down" } else { "up" };
            r.script(&format!("key {way}\nwait 0.05")).unwrap();
        }
        r.script("key enter\nwait 0.2").unwrap();
    };
    let open = |r: &mut Run| {
        r.script("move 100 525\nwait 0.1\nclick\nwait 0.3").unwrap();
        assert!(r.game.menu.saves.is_open());
    };
    r.script("wait 0.2").unwrap();
    assert_eq!(title(&r), Some(menu::title::Row::New), "content and no career");
    assert!(!store.exists(), "nothing is written before there is something");
    // back from New Game is the title
    r.script("key enter\nwait 0.2\nkey escape\nwait 0.2").unwrap();
    assert_eq!(title(&r), Some(menu::title::Row::New));
    r.script("key enter\nwait 0.2").unwrap();
    assert!(r.script("type x").is_err(), "no text is wanted yet");
    choose(&mut r, "name", 0);
    r.script("erase 8\ntype  My first\nkey enter\nwait 0.1").unwrap();
    choose(&mut r, "go", 0);
    assert_eq!((page(&r).as_str(), is(&r)), ("Buy Cars", ("My first".into(), 10_000)));
    r.script("career spend 4000\nwait 0.1").unwrap();
    open(&mut r);
    choose(&mut r, "new", 0);
    r.script("key escape\nwait 0.1").unwrap();
    assert_eq!(r.game.menu.saves.row().map(|r| r.key), Some("new"), "back to the list, not the side menu");
    choose(&mut r, "new", 0);
    choose(&mut r, "go", 0);
    assert_eq!(is(&r), ("Career 2".into(), 10_000));
    // an autosave asked for in the tick before the change lands in the career it is from
    open(&mut r);
    choose(&mut r, "career", 0);
    r.script("career earn 518\nkey enter\nwait 0.3").unwrap();
    assert_eq!(is(&r), ("My first".into(), 6_000));
    assert_eq!((read("career.gtls").progress.credits, read("career-2.gtls").progress.credits), (6_000, 10_518));
    assert_eq!(careers::last(&store), 1);
    // the other one copied; the copy deleted, which is not the first answer
    open(&mut r);
    choose(&mut r, "career", 1);
    choose(&mut r, "copy", 0);
    assert_eq!(read("career-3.gtls").name.as_deref(), Some("Career 2 copy"));
    r.script("key escape\nwait 0.1").unwrap();
    choose(&mut r, "career", 2);
    choose(&mut r, "delete", 0);
    r.script("key enter\nwait 0.2").unwrap();
    assert!(store.join("career-3.gtls").exists(), "the first answer is no");
    choose(&mut r, "delete", 0);
    choose(&mut r, "yes", 0);
    assert!(!store.join("career-3.gtls").exists());
    assert_eq!(r.game.menu.saves.rows().iter().filter(|r| r.key == "career").count(), 2);
    // names: another career's in its file, the played one's with the next autosave (a controller: A to B)
    choose(&mut r, "career", 1);
    choose(&mut r, "rename", 0);
    r.script("erase 99\ntype Two\nkey enter\nwait 0.2\nkey escape\nwait 0.1").unwrap();
    assert_eq!(read("career-2.gtls").name.as_deref(), Some("Two"));
    choose(&mut r, "career", 0);
    assert!(r.game.menu.saves.rows().iter().all(|r| r.key != "delete"), "not the one that is played");
    r.script("connect 0\npad down\nwait 0.1\npad a\nwait 0.1\npad up\nwait 0.1\npad a\nwait 0.2").unwrap();
    assert_eq!(read("career.gtls").name.as_deref(), Some("Ny first"));
    // back to the save before that, which is the career played
    choose(&mut r, "backup", 0);
    choose(&mut r, "yes", 0);
    assert_eq!((is(&r).0, read("career.gtls").name), ("My first".into(), Some("My first".into())));
    r.recorder.take().unwrap().end().unwrap();
    drop(r);
    let mut n = 0;
    for p in std::fs::read_dir(&rec).unwrap().flatten().map(|e| e.path()) {
        if p.extension().is_some_and(|e| e == "rec") {
            let rec = Recording::read(&p).unwrap();
            let l = Layout::from_json(&std::fs::read_to_string(&rec.layout).unwrap()).unwrap();
            let rep = replay(&rec, Game::new(rec.session(None), l), &mut []);
            assert_eq!(rep.diverged, None, "{}", p.display());
            n += 1;
        }
    }
    assert_eq!(n, 5, "a recording each time a career begins");
    std::fs::remove_dir_all(&d).unwrap();
}
