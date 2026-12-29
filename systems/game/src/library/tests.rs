use super::*;

fn title(is: Is, pick: Option<&str>) -> Title {
    Title { is, pick: pick.map(String::from), ..Title::default() }
}

const LONG: &str = "Gran Turismo 2 (USA) (Disc 2) (Gran Turismo Mode) (a name of some length).cue";

fn rows(s: &State, tab: usize) -> Vec<Row> {
    model(s, tab, crate::pad::GENERATION).tabs[tab].sheets[0].rows.clone()
}

fn spec_ii() -> Mod {
    Mod { title: 3, tag: "specii".into(), name: "Spec II".into() }
}

/// Titles in every way they can be.
fn all() -> Vec<State> {
    let failed = Title { failed: Some(format!("{LONG} {LONG}: it broke")), ..title(Is::Old, Some(LONG)) };
    let partly = Title { partly: Some("not in this image or not readable: menu art, events and licenses, x, y and 12 more".into()), ..title(Is::Installed(None), None) };
    let titles = [
        Default::default(),
        [title(Is::Missing, Some(LONG)), title(Is::Installed(Some(LONG.into())), None), failed, partly.clone()],
        [title(Is::Old, None), title(Is::Old, Some("a.iso")), title(Is::Installed(None), Some("b.iso")), partly],
    ];
    let doing = [
        Doing::Nothing,
        Doing::Installing { at: Some(1), files: 3 },
        Doing::Adding { at: 3, percent: 99 },
        Doing::Removing { at: 0 },
        Doing::Stopping,
    ];
    let long = Mod { name: "A mod with a long name ab".into(), ..spec_ii() };
    let mods = [
        Mods::default(),
        Mods { pick: Some(Chosen { file: LONG.into(), name: "A mod with a long name a".into(), tag: "specii".into() }), installed: vec![spec_ii(), long], shown: 1, ..Mods::default() },
        Mods { pick: Some(Chosen { file: "x.iso".into(), name: "Spec II".into(), tag: "specii".into() }), game: 3, installed: vec![spec_ii()], said: Some(LONG.repeat(2)), ..Mods::default() },
    ];
    let of = |t: &[Title; 4]| {
        let (t, mods) = (t.clone(), mods.clone());
        doing.into_iter().flat_map(move |doing| {
            let t = t.clone();
            mods.clone().map(|mods| State { doing, titles: t.clone(), images: 3, mods, ..State::default() })
        })
    };
    titles.iter().flat_map(of).collect()
}

#[test]
fn the_rows_never_depend_on_the_disk() {
    let mods = [&MOD_KEYS[..], &[MOD_KEYS_MORE[0], MOD_KEY_TRACK, MOD_KEYS_MORE[1], MOD_KEYS_MORE[2]]].concat();
    for (tab, names) in [&KEYS[..], &mods[..]].into_iter().enumerate() {
        let keys = |s: &State| rows(s, tab).iter().map(|r| (r.key, r.kind)).collect::<Vec<_>>();
        let plain = keys(&State::default());
        assert_eq!(plain.iter().map(|k| k.0).collect::<Vec<_>>(), names);
        for s in all() {
            assert_eq!(keys(&s), plain);
        }
        // (each of them asks for something)
        for (key, kind) in plain {
            assert!(kind == Kind::Act || Ask::of(key, Some(-1)).is_some(), "{key}");
            assert!(kind == Kind::Choice || Ask::of(key, None).is_some(), "{key}");
        }
    }
}

#[test]
fn the_page_says_what_is_there() {
    let value = |s: &State, k: usize| rows(s, 0)[k].value.clone();
    let note = |s: &State, k: usize| rows(s, 0)[k].note.clone();
    let mut s = State::default();
    assert_eq!((value(&s, 0), value(&s, 1)), ("No file chosen".into(), "Not installed".into()));
    assert!(note(&s, 0).contains("ROMS folder"));
    s.images = 2;
    s.titles[1].pick = Some("gt1.cue".into());
    assert_eq!((value(&s, 0), value(&s, 2)), ("1 game".into(), "gt1.cue".into()));
    assert!(note(&s, 0).starts_with("Gran Turismo 2 is needed first"));
    s.titles[0].pick = Some(LONG.into());
    assert_eq!(value(&s, 0), "2 games");
    assert!(value(&s, 1).chars().count() == NAME && value(&s, 1).ends_with("length).cue"));
    s.titles[0] = title(Is::Installed(None), Some("a.iso"));
    assert!(note(&s, 1).contains("takes the place of the installed files"));
    s.doing = Doing::Installing { at: Some(0), files: 631 };
    assert_eq!((value(&s, 0), value(&s, 1)), ("Gran Turismo 2, 50%".into(), "Installing 50%".into()));
    assert_eq!(percent(0, 5000), 99, "done is said when it is done");
    assert_eq!(percent(9, 5000), 0);
}

#[test]
fn the_mods_tab_says_what_is_there() {
    let row = |s: &State, k: usize| rows(s, 1)[k].clone();
    let mut s = State { images: 1, ..State::default() };
    assert_eq!((row(&s, 0).value, row(&s, 2).note, row(&s, 3).value), ("None".into(), "Choose the mod file first.".into(), "None".into()));
    s.mods.pick = Some(Chosen { file: "Gran Turismo 4 Spec II.iso".into(), name: "Spec II".into(), tag: "specii".into() });
    s.mods.game = 3;
    assert_eq!((row(&s, 0).value, row(&s, 1).value), ("Gran Turismo 4 Spec II.iso".into(), "Gran Turismo 4".into()));
    assert!(row(&s, 2).note.starts_with("Install Gran Turismo 4 first"));
    s.titles[3] = title(Is::Installed(None), None);
    assert!(row(&s, 2).note.is_empty() && model(&s, 1, crate::pad::GENERATION).about.is_empty());
    s.mods.installed = vec![spec_ii()];
    assert!(row(&s, 2).note.contains("replaces it"));
    // another name with the same tag takes its place too
    s.mods.pick.as_mut().unwrap().name = "SpecII".into();
    assert_eq!(row(&s, 2).note, "This replaces Spec II, which is installed.");
    s.mods.pick.as_mut().unwrap().tag = "speciiv2".into();
    assert!(row(&s, 2).note.is_empty(), "another mod");
    assert_eq!(row(&s, 3).value, "Spec II, Gran Turismo 4");
    // the game's own row says what a new install takes with it
    assert!(rows(&s, 0)[4].note.starts_with("With Spec II."));
    s.titles[3].pick = Some("a.iso".into());
    assert!(rows(&s, 0)[4].note.contains("add Spec II again"));
    s.doing = Doing::Adding { at: 3, percent: 40 };
    for (tab, k) in [(0, 0), (1, 2)] {
        let r = rows(&s, tab)[k].clone();
        assert_eq!((r.name.as_str(), r.value.as_str()), ("Stop", "Mod for Gran Turismo 4, 40%"));
    }
    assert_eq!(s.news().as_deref(), Some("Adding a mod to Gran Turismo 4, 40%"));
}

/// The rows of a player's own mods are there from generation [`MORE_ROWS`] on, after the four of before.
#[test]
fn own_mod_rows_come_with_their_generation() {
    let keys = |g: u8| model(&State::default(), 1, g).tabs[1].sheets[0].rows.iter().map(|r| r.key).collect::<Vec<_>>();
    assert_eq!(keys(MORE_ROWS - 1), MOD_KEYS);
    assert_eq!(keys(MORE_ROWS), [&MOD_KEYS[..], &MOD_KEYS_MORE[..]].concat());
    assert_eq!(keys(TRACK_ROW), [&MOD_KEYS[..], &["mod-export-car", MOD_KEY_TRACK, "mod-check", "mod-share"]].concat());
    assert_eq!(TRACK_ROW, 10);
    assert_eq!([Ask::of(MOD_KEY_TRACK, None), Ask::of(MOD_KEY_TRACK, Some(1))], [Some(Ask::ExportTrack), None]);
    assert_eq!([Ask::of("mod-export-car", None), Ask::of("mod-check", None)], [Some(Ask::ExportCar), Some(Ask::ModCheck)]);
    assert_eq!([Ask::of("mod-share", None), Ask::of("mod-share", Some(1))], [Some(Ask::ShareMod), None]);
    assert_eq!([Ask::of("mod-export-car", Some(1)), Ask::of("mod-check", Some(-1))], [None, None]);
    let mut s = State::default();
    // (the rows of generation 9 by their place; Export track is looked at after them)
    let row = |s: &State, k: usize| model(s, 1, MORE_ROWS).tabs[1].sheets[0].rows[k].clone();
    assert_eq!((row(&s, 4).note.as_str(), row(&s, 4).value.as_str()), ("Drive a car in Arcade Mode first.", ""));
    assert!(row(&s, 5).note.starts_with("Choose a folder of the MODS folder") && row(&s, 6).note == row(&s, 5).note);
    s.mods.last_car = Some("Skyline GT-R V-spec II Nur (R34)".into());
    s.mods.pick = Some(Chosen { file: "MODS/gt4-niss0034".into(), name: "My Skyline".into(), tag: "myskyline".into() });
    s.mods.folder = true;
    s.mods.more = [Some("In MODS/gt4-niss0034. Written: 719 files.".into()), None, None, None];
    assert_eq!((row(&s, 4).note.as_str(), row(&s, 5).note.as_str()), ("In MODS/gt4-niss0034. Written: 719 files.", ""));
    assert!(!row(&s, 4).value.is_empty() && row(&s, 1).note.contains("made for"));
    // a mod file is checked and installed as a folder is, and is what Share mod writes: not shared again
    assert_eq!((row(&s, 6).name.as_str(), row(&s, 6).note.as_str()), ("Share mod", ""));
    s.mods.more[2] = Some("Wrote MODS/myskyline.gtmod.".into());
    assert_eq!(row(&s, 6).note, "Wrote MODS/myskyline.gtmod.");
    s.mods.more[2] = None;
    s.mods.pick = Some(Chosen { file: "MODS/myskyline.gtmod".into(), name: "My Skyline".into(), tag: "myskyline".into() });
    assert!(row(&s, 5).note.is_empty() && row(&s, 6).note.starts_with("Choose a folder"));
    // Export track: the course last driven, and what the export said
    let track = |s: &State| rows(s, 1)[5].clone();
    assert_eq!((track(&s).name.as_str(), track(&s).value.as_str(), track(&s).note.as_str()), ("Export track", "", "Drive a race in Arcade Mode first."));
    s.mods.last_course = Some("Laguna Seca Raceway".into());
    s.mods.more[3] = Some("In MODS/gt2-laguna. Written: 185 files.".into());
    assert_eq!((track(&s).value.as_str(), track(&s).note.as_str()), ("Laguna Seca Raceway", "In MODS/gt2-laguna. Written: 185 files."));
    assert_eq!((rows(&s, 1)[6].name.as_str(), rows(&s, 1)[7].name.as_str()), ("Check mod", "Share mod"));
}

#[test]
fn every_line_fits_the_page() {
    for s in all().into_iter().chain([State::default()]) {
        for m in [model(&s, 0, crate::pad::GENERATION), model(&s, 1, crate::pad::GENERATION)] {
            let notes = m.tabs.iter().flat_map(|t| &t.sheets[0].rows).map(|r| &r.note).chain(&m.about);
            notes.for_each(|t| assert!(t.chars().count() <= LINE, "{t}"));
            assert!(m.about.len() <= 8);
        }
    }
    assert!(AGAIN.len() <= LINE);
    assert_eq!(lines("a b", 4), ["a b"]);
    assert_eq!(short("abcdefghij", 9), "ab...ghij");
}

#[test]
fn the_game_starts_again_when_the_player_is_done() {
    let status = Status::default();
    let fresh = State { fresh: true, doing: Doing::Stopping, ..State::default() };
    status.change(|x| *x = fresh);
    assert!(!status.fresh(false), "not while it installs");
    status.change(|x| x.doing = Doing::Nothing);
    assert!(status.fresh(true) && status.fresh(false));
    status.change(|x| x.titles[2].pick = Some("c.iso".into()));
    assert!(!status.fresh(true) && status.fresh(false), "a file is chosen: not while the page is open");
}
