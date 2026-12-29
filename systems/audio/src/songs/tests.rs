use super::*;

fn words(v: &[u32]) -> Vec<u8> {
    v.iter().flat_map(|w| w.to_le_bytes()).collect()
}

#[test]
fn an_ads_list_has_its_groups_songs() {
    for (title, head, size) in [(Title::Gt3, 0x10, 5), (Title::Gt4, 0x14, 6)] {
        // two groups: none, and one song
        let songs = head + 16;
        let names = songs + 4 * size;
        let mut b = b"MADS".to_vec();
        b.extend(words(&vec![0; head as usize / 4 - 1]));
        b.extend(words(&[songs, 0, songs, 1]));
        let mut song = vec![names, names + 2, names + 8, names + 10];
        song.resize(size as usize, 0);
        b.extend(words(&song));
        b.extend(b"g\0f.ads\0T\0An Artist\0");
        let l = ads_list(&b, title).unwrap();
        assert_eq!(l, vec![vec![], vec![["f.ads".to_string(), "T".into(), "An Artist".into()]]]);
        b.truncate(names as usize - 4);
        assert!(ads_list(&b, title).is_err());
    }
    assert!(ads_list(b"MADS", Title::Gt3).is_err());
}

#[test]
fn gt2s_list_is_found_in_either_build() {
    for moved in GT2_MOVED {
        let load = GT2_TABLE - 0x100;
        let mut b = vec![0u8; 0x1000];
        b[..8].copy_from_slice(b"PS-X EXE");
        b[0x18..0x1C].copy_from_slice(&load.to_le_bytes());
        b[0x810..0x81F].copy_from_slice(b"A Band - A Song");
        let table = 0x900 + moved as usize;
        for k in 0..21 {
            let row = words(&[load + 0x10, k, k + 100]);
            b[table + 12 * k as usize..][..12].copy_from_slice(&row);
        }
        let l = gt2_list(&b).unwrap();
        assert_eq!(l.len(), GT2_RACE + GT2_MENU.len());
        assert_eq!((l[1].name.as_str(), l[1].artist.as_str(), l[1].start, l[1].end), ("A Song", "A Band", 1, 101));
        assert_eq!((l[9].name.as_str(), l[9].start, l[9].plays), ("License Results", 20, Use::Menu));
    }
    assert!(gt2_list(b"PS-X EXE").is_err());
    assert!(gt1_list(b"@(#)GTENV").is_err());
}

#[test]
fn a_title_without_songs_borrows_another_titles() {
    let song = |plays| Song { plays, ..Song::default() };
    let titles = vec![
        TitleSongs { title: Title::Gt2, songs: vec![song(Use::Menu)] },
        TitleSongs { title: Title::Gt3, songs: vec![song(Use::Menu), song(Use::Race)] },
    ];
    let s = Songs { titles, said: Vec::new() };
    let gt3 = SongId { title: Title::Gt3, song: 1 };
    assert_eq!(s.of(Title::Gt3, Use::Race), [gt3]);
    assert_eq!(s.of(Title::Gt1, Use::Race), [gt3]);
    assert_eq!(s.all(Use::Menu).len(), 2);
    assert!(Songs::default().of(Title::Gt2, Use::Race).is_empty());
}

#[test]
fn the_groups_of_race_songs() {
    let song = |plays, artist: &str| Song { plays, artist: artist.into(), ..Song::default() };
    let race = |a: &str| song(Use::Race, a);
    let titles = vec![
        TitleSongs { title: Title::Gt2, songs: vec![race("A Band"), song(Use::Menu, "")] },
        TitleSongs { title: Title::Gt3, songs: vec![race("Daiki Kasho"), race("A Band"), race("Synthetic")] },
        TitleSongs { title: Title::Gt4, songs: vec![race("Masahiro Andoh")] },
    ];
    let s = Songs { titles, said: Vec::new() };
    let id = |title, song| SongId { title, song };
    let gt3 = |k| id(Title::Gt3, k);
    assert_eq!(s.race(Title::Gt3, RaceMusic::Course), [gt3(0), gt3(1), gt3(2)]);
    assert_eq!(s.race(Title::Gt3, RaceMusic::Game), [gt3(0), gt3(2)]);
    assert_eq!(s.race(Title::Gt3, RaceMusic::Artists), [gt3(1)]);
    // (a title with none of them takes every other title's)
    assert_eq!(s.race(Title::Gt2, RaceMusic::Game), [gt3(0), gt3(2), id(Title::Gt4, 0)]);
    assert_eq!(s.race(Title::Gt4, RaceMusic::Artists), [id(Title::Gt2, 0), gt3(1)]);
    assert!(s.race(Title::Gt2, RaceMusic::Mine).is_empty() && s.mine().is_none());
    let s = s.with_mine(vec![race("Synthetic"), race("")]);
    assert_eq!(s.race(Title::Gt2, RaceMusic::Mine), [id(Title::Mine, 0), id(Title::Mine, 1)]);
    assert_eq!(s.race(Title::Gt2, RaceMusic::Everything).len(), 7);
    assert_eq!(s.race(Title::Gt2, RaceMusic::Game).len(), 3, "the player's own are no game music");
    assert_eq!(s.all(Use::Menu).len(), 1);
    assert_eq!(s.beside(gt3(2)), [gt3(0), gt3(2)]);
    assert_eq!(s.beside(id(Title::Gt2, 1)), [id(Title::Gt2, 1)]);
    assert_eq!(s.beside(id(Title::Mine, 1)).len(), 2);
    for (r, word) in RaceMusic::ALL {
        assert_eq!((RaceMusic::of(word), r.id()), (Some(r), word));
    }
}

#[test]
fn an_ads_head() {
    let mut b = b"SShd".to_vec();
    b.extend(words(&[0x18, 0x10, 44_100, 2, 0x400, u32::MAX, u32::MAX]));
    b.extend(b"SSbd");
    b.extend(words(&[0x800 * 100]));
    let h = AdsHead::of(&b).unwrap();
    assert_eq!(h, AdsHead { rate: 44_100, turn: 0x400, body: 0x28, bytes: 0x800 * 100 });
    assert!((h.seconds() - 100.0 * 1792.0 / 44_100.0).abs() < 1e-3);
    b[8] = 1;
    assert!(AdsHead::of(&b).is_err());
    assert!(AdsHead::of(b"SShd").is_err());
}
