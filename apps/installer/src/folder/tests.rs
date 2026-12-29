use super::*;
use crate::all::{Change, What};

fn words(w: &[&str]) -> Vec<String> {
    w.iter().map(|s| s.to_string()).collect()
}

#[test]
fn lines_for_a_mod_of_any_kind() {
    // (a mod may hold only a track: the line names no kind)
    let line = replaces_line("Laguna Seca");
    assert_eq!(line, "this replaces the installed Laguna Seca. Recordings and best laps made with the earlier version were on that version.");
    assert!(!line.contains("car"));
    assert_eq!(whole_line(&[]), "");
    assert_eq!(whole_line(&words(&["cars/gt4-x/textures/t03.png"])), " It holds all of cars/gt4-x/textures/t03.png.");
    assert_eq!(whole_line(&words(&["tracks/a/textures/t00.png", "tracks/a/textures/t01.png"])), " It holds all of 2 pictures, tracks/a/textures/t00.png the first.");
}

#[test]
fn the_folder_words() {
    let none = Path::new("/nowhere");
    assert!(command(none, &words(&["gt1", "add", "x.iso"])).is_none());
    assert!(command(none, &words(&["gt1", "remove", "tag"])).is_none());
    for bad in [&["gt1", "export"][..], &["gt1", "export", "gt1-car-001"], &["gt1", "check"], &["gt1", "pack"]] {
        assert!(matches!(command(none, &words(bad)), Some(Err(_))), "{bad:?}");
    }
    let e = command(none, &words(&["gt5", "check", "x"])).unwrap().unwrap_err();
    assert!(e.starts_with("Mods can be added to"), "{e}");
    let e = command(none, &words(&["gt1", "check", "x"])).unwrap().unwrap_err();
    assert_eq!(e, "Gran Turismo is not installed. Install Gran Turismo first.");
    let e = command(none, &words(&["gt2", "export", "gt2-nr34n~aspec", "to", "x"])).unwrap().unwrap_err();
    assert!(e.contains("belongs to a mod"), "{e}");
}

/// A folder is added under the name and tag its own `mod.txt` says, whatever the folder is called.
#[test]
fn a_folder_names_itself() {
    let dir = std::env::temp_dir().join(format!("gtl-folder-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let folder = dir.to_string_lossy().into_owned();
    assert!(Change::of(&words(&["gt2", "add", &folder])).is_err(), "not a mod yet");
    std::fs::write(dir.join("mod.txt"), "gtl-mod 1\nname = Blue Skyline\ntag = blueskyline\ngame = gt2\nid = 0123456789abcdef\nitem = car gt2-nr34n\n").unwrap();
    let c = Change::of(&words(&["gt2", "add", &folder])).unwrap();
    let What::Add(path, ed) = &c.what else { panic!("{c:?}") };
    assert_eq!((path.as_path(), ed.tag.as_str(), ed.label.as_str()), (dir.as_path(), "blueskyline", "Blue Skyline"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A track with nothing changed is not installed; with another name alone it is, beside the original, with the
/// original's road; its mod file installs as the folder does.
#[test]
#[ignore = "needs GT2 installed (GTL_INSTALLED: the folder of gt1 .. gt4)"]
fn a_track_with_another_name_is_installed() {
    let home = std::path::PathBuf::from(std::env::var_os("HOME").unwrap()).join(".cache/gt-legacy");
    let root = std::env::var_os("GTL_INSTALLED").map_or(home.join("ovol"), std::path::PathBuf::from).join("gt2");
    let dir = std::env::temp_dir().join(format!("gtl-track-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (folder, id) = (dir.join("MODS/m"), "gt2-laguna");
    let none = Decided::default();
    export(&root, VolumeName::Gt2, id, &folder, Some("Name Only")).unwrap();
    assert!(check(&root, VolumeName::Gt2, &folder).unwrap().0.starts_with("Nothing is changed yet"));
    let a = dir.join("a");
    assert!(add(&folder, VolumeName::Gt2, (&root, Some(&a)), (1, &none), false).is_err(), "an untouched track is not added");
    let txt = folder.join("tracks").join(id).join("track.txt");
    let text = std::fs::read_to_string(&txt).unwrap();
    let named: Vec<String> = text.lines().map(|l| if l.starts_with("name.en-US = ") { "name.en-US = Name Only Raceway".into() } else { l.to_string() }).collect();
    std::fs::write(&txt, named.join("\n")).unwrap();
    assert!(check(&root, VolumeName::Gt2, &folder).unwrap().1);
    add(&folder, VolumeName::Gt2, (&root, Some(&dir.join("a"))), (1, &none), false).unwrap();
    let tag = modfile::manifest::Manifest::parse(&std::fs::read_to_string(folder.join("mod.txt")).unwrap()).0.tag;
    let (stock, made) = (open(&root, VolumeName::Gt2).unwrap(), open(&dir.join("a"), VolumeName::Gt2).unwrap());
    let (was, mut now) = (CourseRecords::read(&stock, id).unwrap(), CourseRecords::read(&made, &format!("{id}~{tag}")).unwrap());
    assert_eq!(now.course.names.iter().find(|n| n.0 == "en-US").map(|n| n.1.as_str()), Some("Name Only Raceway"));
    // (the installed records carry the mod's ID; under the original's they are the original's)
    let course = now.course.clone();
    now.physics.id = id.to_string();
    now.classic.iter_mut().for_each(|c| c.id = id.to_string());
    let same = [now.cells == was.cells, now.textures == was.textures, now.physics == was.physics, now.classic == was.classic];
    assert_eq!(same, [true; 4], "the cells, the pictures, the road and the classic block are the original's");
    assert_eq!(CourseRecords::read(&made, id).unwrap().course, was.course, "the original is as it was");
    // the mod file: the same mod on another copy
    share(&root, VolumeName::Gt2, &folder).unwrap();
    let file = dir.join("MODS").join(format!("{tag}.gtmod"));
    add(&file, VolumeName::Gt2, (&root, Some(&dir.join("b"))), (1, &none), false).unwrap();
    let other = open(&dir.join("b"), VolumeName::Gt2).unwrap();
    assert_eq!(CourseRecords::read(&other, &format!("{id}~{tag}")).unwrap().course, course);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The `edit` mark covers a GT2 car's changed rows: most of them reach no field of the car record, so two
/// edits that differ only in a damper step or the brake balance are two marks. Without rows it is as before.
#[test]
fn the_edit_mark_covers_the_rows() {
    use modfile::specs::RowEdit;
    let row = |slot: &str, field: &str, value: i64| RowEdit { slot: slot.into(), field: field.into(), value };
    let mark = |rows: &[RowEdit]| edit_mark(std::iter::once((b"car".to_vec(), b"textures".to_vec(), rows)));
    let (a, b) = (mark(&[row("suspension", "bound_f_lo_max", 5)]), mark(&[row("suspension", "bound_f_lo_max", 6)]));
    assert!(a != b && a.len() == 16, "{a} {b}");
    assert_ne!(mark(&[row("brake_controller", "max_f", 10)]), mark(&[row("brake_controller", "max_f", 11)]));
    // the order of the lines in the file is no change
    let two = [row("gear", "ratio1", 3000), row("brake_controller", "default", 3)];
    assert_eq!(mark(&two), mark(&[two[1].clone(), two[0].clone()]));
    // a mod with no changed row keeps the mark it had: the hash of the two records' hashes
    let plain: Vec<u8> = [sha256(b"car"), sha256(b"textures")].concat();
    assert_eq!(mark(&[]), sha256(&plain)[..8].iter().map(|b| format!("{b:02x}")).collect::<String>());
    assert_ne!(mark(&[]), a);
}

/// The resized pictures of all a mod's cars together have the limit one car's have.
#[test]
fn resized_pictures_are_counted_over_the_whole_mod() {
    use modfile::texture::{Picture, Resized, TexOp};
    let car = Edit {
        textures: vec![TexOp::Resized(Resized { texture: 0, picture: Picture { width: 16, height: 16, rgba: vec![0; 1024] } })],
        ..Edit::default()
    };
    let mut total = 0;
    assert_eq!((add_resized(&mut total, &car.textures, 2048), add_resized(&mut total, &car.textures, 2048), total), (Ok(()), Ok(()), 2048));
    let e = add_resized(&mut total, &car.textures, 2048).unwrap_err();
    assert!(e.starts_with("the mod's resized pictures are over") && total == 3072, "{e}");
    assert_eq!(add_resized(&mut total, &[], 4096), Ok(()));
}

/// The reader of a mod file is not told to edit the `mod.txt` inside it.
#[test]
fn a_taken_tag_says_what_its_reader_can_do() {
    let (kind, folder) = tag_faults("blue", true);
    assert!(!kind.contains("mod.txt") && !folder.contains("mod.txt") && kind.ends_with("Remove that mod first.") && folder.ends_with("Remove that mod first."));
    let (kind, folder) = tag_faults("blue", false);
    assert!(kind.contains("Change the tag line in mod.txt") && folder.contains("Change the tag line in mod.txt"));
}

/// A folder mod's disc is the install's serial with a hash no stock file has, the same each time.
#[test]
fn a_folder_mods_disc() {
    let ed = Edition::new("blue", "Blue").unwrap();
    let stock = "SCUS-94488#e042c1fc";
    let d = folder_disc(stock, &ed);
    assert!(d.starts_with("SCUS-94488#") && d != stock && d == folder_disc(stock, &ed), "{d}");
    // A disc mod with the game's own identity (a GT1 mod disc, a GT2 one that moved no file) and the same tag
    // is another thing: its tag is never taken for this folder's earlier install.
    assert_ne!(d, edition::disc_of(stock, stock, &BTreeMap::new(), &ed));
    assert_ne!(d, folder_disc(stock, &Edition::new("blue2", "Blue").unwrap()));
}

/// The game hands Export a car's whole name: it is cut to a mod's name at a letter, never refused.
#[test]
fn a_long_name_is_cut_to_a_mods_name() {
    let long = label_of("Nissan SKYLINE GT-R V-spec (R34) `99");
    assert_eq!((long.as_str(), manifest::name_fault(&long)), ("Nissan SKYLINE GT-R V-sp", None));
    assert_eq!(label_of("スカイライン GT-R Vスペック II Nür"), "スカイライン GT-R");
    assert_eq!(label_of("  Blue\tTest  "), "BlueTest");
    assert_eq!(manifest::name_fault(&label_of("ランサーエボリューション")), None);
}

#[test]
fn car_codes_pack_as_written() {
    // pinned (systems/physics/profiles/classic/cardb/tests/car_codes.rs pins GT2's other car code packers): no
    // padding
    let want = [
        ("00000", Some(0x0104_1041)),
        ("t2t1n", Some(0x1E0D_E098)),
        ("ab---", Some(0x0B30_0000)),
        ("ab", Some(0x2CC)),
        ("-", Some(0)),
        ("", None),
        ("abcdef", None),
        ("T2T1N", None),
        ("t2t1!", None),
    ];
    for (code, n) in want {
        assert_eq!(car_code(code), n, "{code:?}");
    }
}
