use super::*;
use audio::songs::{TitleSongs, Use};

fn song(name: &str, artist: &str, plays: Use) -> Song {
    let mut s = Song::default();
    (s.name, s.artist, s.seconds, s.plays) = (name.into(), artist.into(), 75.4, plays);
    s
}

fn songs() -> Songs {
    let race = |n: &str, a: &str| song(n, a, Use::Race);
    let titles = vec![
        TitleSongs { title: Title::Gt1, songs: Vec::new() },
        TitleSongs { title: Title::Gt3, songs: vec![race("A", "daiki kasho"), race("B", "A Band"), song("C", "", Use::Menu)] },
        TitleSongs { title: Title::Gt4, songs: vec![race("D", "")] },
    ];
    Songs { titles, said: Vec::new() }
}

fn rows(m: &Model, tab: usize, sheet: usize) -> Vec<(&str, &str)> {
    m.tabs[tab].sheets[sheet].rows.iter().map(|r| (r.name.as_str(), r.value.as_str())).collect()
}

#[test]
fn a_tab_for_each_title_with_songs_and_the_one_that_plays() {
    let id = |title, song| Some(SongId { title, song });
    // as it was before the player's own songs
    let m = model(&songs(), None, None);
    assert_eq!(m.tabs.iter().map(|t| (t.name, t.sheets.len())).collect::<Vec<_>>(), [
        ("Gran Turismo 3", 1),
        ("Gran Turismo 4", 1)
    ]);
    assert_eq!(rows(&m, 0, 0), [("A", "daiki kasho   1:15"), ("B", "A Band   1:15"), ("C", "1:15")]);
    assert_eq!(rows(&model(&songs(), None, id(Title::Gt3, 1)), 0, 0)[1], ("B", "A Band   Playing"));
    assert!(model(&Songs::default(), None, None).tabs[0].sheets[0].rows.is_empty());
}

#[test]
fn two_lists_a_title_and_the_players_own() {
    let id = |title, song| Some(SongId { title, song });
    let m = model(&songs(), Some(0), id(Title::Gt3, 2));
    assert_eq!(m.tabs.iter().map(|t| t.name).collect::<Vec<_>>(), ["GT3", "GT4", "My Music"]);
    let heads = |m: &Model, k: usize| m.tabs[k].sheets.iter().map(|s| s.name).collect::<Vec<_>>();
    assert_eq!((heads(&m, 0), heads(&m, 1)), (vec!["Artists", "Game Music"], vec!["Artists"]));
    assert_eq!(rows(&m, 0, 0), [("B", "A Band   1:15")]);
    assert_eq!(rows(&m, 0, 1), [("A", "daiki kasho   1:15"), ("C", "Playing")]);
    assert_eq!(rows(&m, 2, 0), [("No songs yet", "")]);
    // the game has as many rows as there are songs, the drawing their names
    let game = model(&songs(), Some(2), None);
    assert_eq!(rows(&game, 2, 0), [("", ""), ("", "")]);
    let mut f = song("F", "", Use::Race);
    f.seconds = 0.0;
    let mine = vec![song("E", "Me", Use::Race), f];
    let all = Arc::new(songs().with_mine(mine));
    let mut shown = Shown::default();
    let now = |title, song| Some(Now { id: SongId { title, song }, begun: 1, played: 3.0 });
    assert_eq!(rows(shown.page(&game, &all, None), 2, 0), [("E", "Me   1:15"), ("F", "")]);
    assert_eq!(rows(shown.page(&game, &all, now(Title::Mine, 1)), 2, 0)[1], ("F", "Playing"));
    assert_eq!(rows(shown.page(&m, &all, now(Title::Mine, 1)), 2, 0), [("No songs yet", "")]);
    let old = model(&songs(), None, None);
    assert_eq!(**shown.page(&old, &Arc::new(songs()), None), old);
}

#[test]
fn select_with_r1_or_l1_skips_and_nothing_else() {
    let state = |back, rb, lb| PadSnapshot { back, rb, lb, ..PadSnapshot::default() };
    let mut c = Combo::default();
    // (back, rb, lb) held, then (rb, lb) as the game sees them and the skip
    let mut step = |held: (bool, bool, bool), seen: (bool, bool), skip: Option<Skip>| {
        let mut s = state(held.0, held.1, held.2);
        let got = c.take(&mut s);
        assert_eq!(((s.rb, s.lb), got, s.back), (seen, skip, held.0), "{held:?}");
    };
    let (no, next, prev) = (None, Some(Skip::Next), Some(Skip::Previous));
    step((false, false, false), (false, false), no);
    step((false, true, false), (true, false), no);
    step((true, true, false), (true, false), no); // R1 was there first: it stays R1
    step((true, false, false), (false, false), no);
    step((true, true, false), (false, false), next);
    step((true, true, false), (false, false), no); // once a press
    step((true, true, true), (false, false), prev);
    step((false, true, true), (false, false), no); // Select up first: still hidden
    step((false, false, true), (false, false), no);
    step((false, true, true), (true, false), no); // R1 alone again
    step((false, false, false), (false, false), no);
    step((false, false, true), (false, true), no);
    // held as the controller comes: no press
    let mut c = Combo::default();
    let mut s = state(true, true, false);
    assert_eq!((c.take(&mut s), s.rb), (None, true));
}
